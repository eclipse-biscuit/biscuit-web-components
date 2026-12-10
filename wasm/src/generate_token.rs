/*
 * SPDX-FileCopyrightText: 2021 Geoffroy Couprie <contact@geoffroycouprie.com>, Clément Delafargue <clement@delafargue.name>
 *
 * SPDX-License-Identifier: Apache-2.0
 */
use crate::{get_parse_errors, ParseErrors};
use biscuit_auth::{
    builder::BlockBuilder,
    error,
    parser::{parse_block_source, SourceResult},
    Biscuit, PrivateKey,
};
use serde::{Deserialize, Serialize};
use std::default::Default;
use wasm_bindgen::prelude::*;

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
pub struct GenerateToken {
    pub token_blocks: Vec<String>,
    pub private_key: String,
    pub external_private_keys: Vec<Option<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum GenerateTokenError {
    Parse(ParseErrors),
    Biscuit(error::Token),
    KeyPairError(error::Format),
}

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
pub struct KeyPairJs {
    pub private_key: String,
    pub public_key: String,
}

#[wasm_bindgen]
pub fn generate_keypair() -> JsValue {
    let kp = PrivateKey::new();

    serde_wasm_bindgen::to_value(&KeyPairJs {
        private_key: kp.to_prefixed_string(),
        public_key: kp.public().to_string(),
    })
    .unwrap()
}

#[wasm_bindgen]
pub fn generate_ecdsa_keypair() -> JsValue {
    let kp = PrivateKey::new_with_algorithm(biscuit_auth::Algorithm::Secp256r1);

    serde_wasm_bindgen::to_value(&KeyPairJs {
        private_key: kp.to_prefixed_string(),
        public_key: kp.public().to_string(),
    })
    .unwrap()
}

#[wasm_bindgen]
pub fn generate_secp384r1_keypair() -> JsValue {
    let kp = PrivateKey::new_with_algorithm(biscuit_auth::Algorithm::Secp384r1);

    serde_wasm_bindgen::to_value(&KeyPairJs {
        private_key: kp.to_prefixed_string(),
        public_key: kp.public().to_string(),
    })
    .unwrap()
}

#[wasm_bindgen]
pub fn get_public_key(private_key: String) -> Result<String, JsValue> {
    let private: PrivateKey = private_key.as_str().parse().map_err(|err| {
        serde_wasm_bindgen::to_value(&GenerateTokenError::KeyPairError(err)).unwrap()
    })?;
    let public = private.public();
    Ok(public.to_string())
}

#[wasm_bindgen]
pub fn generate_token(query: &JsValue) -> Result<String, JsValue> {
    let query: GenerateToken = serde_wasm_bindgen::from_value(query.clone()).unwrap();

    generate_token_inner(query).map_err(|e| serde_wasm_bindgen::to_value(&e).unwrap())
}

pub fn generate_token_inner(query: GenerateToken) -> Result<String, GenerateTokenError> {
    let mut parse_errors = ParseErrors::new();
    let mut blocks = Vec::new();
    let mut has_errors = false;

    if query.token_blocks.is_empty() {
        return Err(GenerateTokenError::Biscuit(error::Token::InternalError));
    }

    for code in query.token_blocks.iter() {
        match parse_block_source(code) {
            Err(errors) => {
                parse_errors.blocks.push(get_parse_errors(code, &errors));
                has_errors = true;
            }
            Ok(block) => {
                blocks.push(block);
                parse_errors.blocks.push(Vec::new());
            }
        }
    }

    if has_errors {
        Err(GenerateTokenError::Parse(parse_errors))
    } else {
        let private_keys: Result<Vec<Option<PrivateKey>>, GenerateTokenError> = query
            .external_private_keys
            .clone()
            .into_iter()
            .map(|ok| {
                let res = ok.map(|k| {
                    k.parse()
                        .map_err(|_| GenerateTokenError::Biscuit(error::Token::InternalError))
                });
                res.transpose()
            })
            .collect();
        match private_keys {
            Ok(pks) => {
                generate_token_from_blocks(&query, blocks, pks).map_err(GenerateTokenError::Biscuit)
            }
            Err(e) => Err(e),
        }
    }
}

fn generate_token_from_blocks(
    query: &GenerateToken,
    blocks: Vec<SourceResult>,
    external_private_keys: Vec<Option<PrivateKey>>,
) -> Result<String, error::Token> {
    let root_key: PrivateKey = query.private_key.parse()?;
    let mut builder = Biscuit::builder();

    let authority_parsed = &blocks[0];

    for (_, fact) in authority_parsed.facts.iter() {
        builder = builder.fact(fact.clone()).unwrap();
    }

    for (_, rule) in authority_parsed.rules.iter() {
        builder = builder.rule(rule.clone()).unwrap();
    }

    for (_, check) in authority_parsed.checks.iter() {
        builder = builder.check(check.clone()).unwrap();
    }

    let mut token = builder.build(&root_key)?;

    for (i, block_parsed) in blocks.iter().enumerate().skip(1) {
        let external_key = external_private_keys.get(i);

        if let Some(Some(epk)) = &external_key {
            let req = token.third_party_request()?;

            let mut builder = BlockBuilder::new();

            for (_, fact) in block_parsed.facts.iter() {
                builder = builder.fact(fact.clone()).unwrap();
            }

            for (_, rule) in block_parsed.rules.iter() {
                builder = builder.rule(rule.clone()).unwrap();
            }

            for (_, check) in block_parsed.checks.iter() {
                builder = builder.check(check.clone()).unwrap();
            }

            let block = req.create_block(epk, builder)?;
            token = token.append_third_party(epk.public(), block)?;
        } else {
            let mut builder = BlockBuilder::new();

            for (_, fact) in block_parsed.facts.iter() {
                builder = builder.fact(fact.clone()).unwrap();
            }

            for (_, rule) in block_parsed.rules.iter() {
                builder = builder.rule(rule.clone()).unwrap();
            }

            for (_, check) in block_parsed.checks.iter() {
                builder = builder.check(check.clone()).unwrap();
            }
            token = token.append(builder)?;
        }
    }
    token.to_base64()
}
