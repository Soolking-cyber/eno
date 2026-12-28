#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeMap;

use axum::body::to_bytes;
use serde::Deserialize;
use serde_json::Value;

use super::*;

type Row = (i32, i32, i32, i32);

fn rate((limit, remaining, reset_sec, window_sec): Row) -> RateLimit {
    RateLimit {
        success: true,
        limit,
        remaining,
        reset_sec,
        window_sec,
    }
}

fn read<T: for<'de> Deserialize<'de>>(value: &Value) -> T {
    T::deserialize(value).unwrap()
}

/// `oracle/small.ts`: kind, input, status, headers, body.
#[tokio::test]
async fn the_answers_are_those_of_typescript() {
    let iss: Arc<str> = "https://eno.vn".into();
    let reply = PartnerReply { iss };
    let status = |value: &Value| StatusCode::from_u16(read(value)).unwrap();
    let mut done = 0;
    for line in include_str!("../tests/fixtures/respond.jsonl").lines() {
        let case: Vec<Value> = serde_json::from_str(line).unwrap();
        let of = |value: &Value| read::<Option<Row>>(value).map(rate);
        let input = &case[1];
        let answer = match case[0].as_str().unwrap() {
            "tightest" => {
                let (a, b): (Row, Row) = read(input);
                assert_eq!(tightest(rate(a), rate(b)), rate(read(&case[2])), "{line}");
                continue;
            }
            "ok" => reply.ok(&input[0], of(&input[1]).as_ref(), status(&input[2])),
            "error" => {
                let (code, message): (&str, &str) =
                    (input[1].as_str().unwrap(), input[2].as_str().unwrap());
                reply.error(status(&input[0]), code, message, of(&input[3]).as_ref())
            }
            "refused" => {
                let challenge: Option<(Option<String>, Option<String>)> = read(&input[4]);
                let codes = [
                    "unauthorized",
                    "insufficient_scope",
                    "account_restricted",
                    "rate_limited",
                    "unavailable",
                ];
                let error = |error: String| match &*error {
                    "invalid_token" => ChallengeError::InvalidToken,
                    _ => ChallengeError::InsufficientScope,
                };
                reply.refused(&ApiRefusal {
                    status: status(&input[0]),
                    code: codes.into_iter().find(|code| input[1] == *code).unwrap(),
                    message: read(&input[2]),
                    rate: of(&input[3]),
                    challenge: challenge.map(|(name, scope)| AuthChallenge {
                        error: name.map(error),
                        scope,
                    }),
                })
            }
            other => panic!("{other}"),
        };
        assert_eq!(answer.status(), status(&case[2]), "{line}");
        let headers = answer.headers().iter().map(|(name, value)| {
            let value = if *name == X_REQUEST_ID {
                assert_eq!(value.len(), 36);
                "ID"
            } else {
                value.to_str().unwrap()
            };
            (name.to_string(), value.to_owned())
        });
        let headers: BTreeMap<String, String> = headers.collect();
        assert_eq!(headers, read(&case[3]), "{line}");
        let body = to_bytes(answer.into_body(), 9999).await.unwrap();
        assert_eq!(body, case[4].as_str().unwrap(), "{line}");
        done += 1;
    }
    assert!(done > 100);
}
