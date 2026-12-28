//! Every expected value here was written by the TypeScript.
#![allow(clippy::unwrap_used, clippy::panic)]

use serde_json::{Value, json};

use super::*;
use crate::{
    agent_auth as agent,
    discovery_links::{
        OPENAPI_MEDIA_TYPE, api_link_header, bearer_challenge, doc_paths as paths, doc_url,
    },
};

/// No text shaped like a key is stored.
fn hide(text: &str) -> String {
    text.replace("eno_live_", "L~").replace("eno_test_", "T~")
}

fn shown(text: &Value) -> String {
    let text = text.as_str().unwrap();
    text.replace("L~", "eno_live_").replace("T~", "eno_test_")
}

/// The rounds as they were recorded: `[how often, bytes]`. The last one comes again and again.
fn generate(env: KeyEnv, rounds: &Value) -> Value {
    let mut bytes = rounds.as_array().unwrap().iter().flat_map(|round| {
        let hex = round[1].as_str().unwrap();
        let round_bytes: [u8; 32] =
            std::array::from_fn(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap());
        std::iter::repeat_n(round_bytes, round[0].as_u64().unwrap() as usize)
    });
    let mut last = [0; 32];
    let key = generate_api_key(env, |out| {
        last = bytes.next().unwrap_or(last);
        *out = last;
    });
    match key {
        Ok(key) => {
            assert!(is_api_key(&key.secret));
            json!({ "secret": hide(&key.secret), "prefix": hide(&key.prefix), "hashedKey": key.hashed_key })
        }
        Err(error) => json!(error.to_string()),
    }
}

fn answer(name: &str, input: &Value) -> Value {
    let text = |i: usize| input[i].as_str().map(str::to_owned);
    match name {
        "email" => json!(agent::normalise_email(input)),
        "emailHash" => agent::email_hash(input.as_str().unwrap()),
        "isKey" => json!(is_api_key(&shown(input))),
        "hash" => json!(hash_api_key(&shown(input))),
        "live" => generate(KeyEnv::Live, input),
        "test" => generate(KeyEnv::Test, input),
        "link" => json!(api_link_header(input.as_str().unwrap())),
        "docUrl" => json!(doc_url(&text(0).unwrap(), &text(1).unwrap())),
        "challenge" => {
            let error = match text(1).as_deref() {
                None => None,
                Some("invalid_token") => Some(ChallengeError::InvalidToken),
                Some(_) => Some(ChallengeError::InsufficientScope),
            };
            let challenge = AuthChallenge {
                error,
                scope: text(2),
            };
            json!(bearer_challenge(&text(0).unwrap(), &challenge))
        }
        "constants" => json!([
            agent::REGISTRATION_TTL_SECONDS,
            agent::ATTEMPT_TTL_SECONDS,
            agent::POLL_INTERVAL_SECONDS,
            agent::MAX_ATTEMPTS,
            agent::AGENT_TICKET_TTL_SECONDS,
            agent::IDENTITY_RATE_PER_IP,
            agent::CODE_TRIES_PER_PROFILE,
            agent::CLAIM_GRANT,
            agent::JWT_BEARER_GRANT,
            agent::IDENTITY_PATH,
            agent::CLAIM_PATH,
            agent::VERIFICATION_PATH,
            API_RATE_PER_MIN,
            API_RATE_WINDOW_SEC,
            ANON_RATE_PER_MIN,
            OPENAPI_MEDIA_TYPE,
            {
                "developers": paths::DEVELOPERS, "mcp": paths::MCP, "cli": paths::CLI, "versioning": paths::VERSIONING,
                "sandbox": paths::SANDBOX, "sandboxOpenapi": paths::SANDBOX_OPENAPI, "openapi": paths::OPENAPI,
                "apiCatalog": paths::API_CATALOG, "status": paths::STATUS, "protectedResource": paths::PROTECTED_RESOURCE,
            },
        ]),
        other => panic!("{other}"),
    }
}

/// `ENO_API_FULL` names a longer recording, `oracle/full/pure.jsonl.gz` unpacked.
#[test]
fn the_same_answers_as_typescript() {
    let cases = match std::env::var("ENO_API_FULL") {
        Ok(path) => std::fs::read_to_string(path).unwrap(),
        Err(_) => include_str!("../tests/fixtures/agent-auth-pure.jsonl").to_owned(),
    };
    let mut count = 0;
    for line in cases.lines() {
        let (name, input, expected): (String, Value, Value) = serde_json::from_str(line).unwrap();
        assert_eq!(answer(&name, &input), expected, "{line}");
        count += 1;
    }
    assert!(count > 500, "{count}");
}

#[test]
fn a_new_key_is_a_good_one_and_nothing_prints_it() {
    let (a, b) = (new_api_key().unwrap(), new_api_key().unwrap());
    assert!(is_api_key(&a.secret) && a.secret != b.secret);
    assert_eq!(a.hashed_key, hash_api_key(&a.secret));
    assert_eq!(format!("{a:?}"), "NewKey { .. }");
}
