//! `src/lib/x402/facilitator.ts`; unit `shared:lib/x402#1`, note `shared-lib_x402-1.md`.
//!
//! The two questions to the facilitator. A "no" (nothing moved) and an answer we could not hear (the money may have moved) are different
//! outcomes: the second must never be shown as a failed payment, and never as a paid one.

use std::time::Duration;

use eno_db::DbTime;
use eno_fetch::{Bounds, Call, Failure, Fetch, Redirects};
use serde::Serialize;
use serde_json::Value;
use url::Url;

use crate::x402_cdp_jwt::{JwtError, JwtFor, cdp_jwt};
use crate::x402_config::{X402Config, host, is_hex};
use crate::x402_wire::{PaymentPayload, PaymentRequirements, SettlementResponse, X402_VERSION};

/// TypeScript has no bound for the size; an answer is well under a kilobyte.
const BOUNDS: Bounds = Bounds::new(Duration::from_secs(30), 1 << 20);

#[derive(Clone, Debug, PartialEq)]
pub enum VerifyOutcome {
    Valid { payer: String },
    Invalid { reason: String },
    Error { detail: String },
}

#[derive(Clone, Debug, PartialEq)]
pub enum SettleOutcome {
    Settled {
        response: SettlementResponse,
    },
    /// Nothing moved.
    Refused {
        reason: String,
        response: Option<SettlementResponse>,
    },
    /// The money may have moved.
    Unknown {
        detail: String,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Question<'a> {
    x402_version: i64,
    payment_payload: &'a PaymentPayload,
    /// Always our own offer, never what the buyer says to accept.
    payment_requirements: &'a PaymentRequirements,
}

struct Answer {
    status: u16,
    /// `Null` when there is no JSON to read, for whatever reason: the status still counts.
    json: Value,
}

impl Answer {
    /// A field that is text; anything else is "".
    fn text(&self, key: &str) -> &str {
        self.json.get(key).and_then(Value::as_str).unwrap_or("")
    }

    fn some_text(&self, key: &str) -> Option<String> {
        Some(self.text(key).to_owned()).filter(|text| !text.is_empty())
    }

    fn flag(&self, key: &str) -> Option<bool> {
        self.json.get(key)?.as_bool()
    }
}

/// The error is the `name` JavaScript gives it: it goes into `ListingAd.failReason`.
async fn call(
    http: &Fetch,
    cfg: &X402Config,
    op: &str,
    payload: &PaymentPayload,
    ours: &PaymentRequirements,
) -> Result<Answer, &'static str> {
    let url = format!("{}/{op}", cfg.facilitator_url);
    let url = Url::parse(&url).map_err(|_| "TypeError")?;
    let mut call = Call::post(url.as_str())
        .json(&Question {
            x402_version: X402_VERSION,
            payment_payload: payload,
            payment_requirements: ours,
        })
        .header("accept", "application/json")
        .redirects(Redirects::Fail);
    if let Some(key) = &cfg.cdp {
        let token = cdp_jwt(
            JwtFor {
                key_id: &key.key_id,
                secret: &key.secret,
                method: "POST",
                host: &host(&url),
                path: url.path(),
            },
            DbTime::now().millis().div_euclid(1000),
        );
        call = call.bearer(&token.map_err(|error| match error {
            JwtError::Pair => "TypeError",
            _ => "Error",
        })?);
    }
    let reply = http.send(call, BOUNDS).await.map_err(|error| match error {
        Failure::Timeout => "TimeoutError",
        _ => "TypeError",
    })?;
    Ok(Answer {
        status: reply.status(),
        json: reply.json().await.unwrap_or(Value::Null),
    })
}

pub async fn facilitator_verify(
    http: &Fetch,
    cfg: &X402Config,
    payload: &PaymentPayload,
    ours: &PaymentRequirements,
) -> VerifyOutcome {
    let answer = match call(http, cfg, "verify", payload, ours).await {
        Ok(answer) => answer,
        Err(name) => {
            return VerifyOutcome::Error {
                detail: name.to_owned(),
            };
        }
    };
    match answer.flag("isValid") {
        Some(true) => VerifyOutcome::Valid {
            payer: answer
                .some_text("payer")
                .unwrap_or_else(|| payload.authorization.from.clone()),
        },
        Some(false) => VerifyOutcome::Invalid {
            reason: answer
                .some_text("invalidReason")
                .unwrap_or_else(|| "invalid_payload".to_owned()),
        },
        None => VerifyOutcome::Error {
            detail: format!("verify answered {}", answer.status),
        },
    }
}

pub async fn facilitator_settle(
    http: &Fetch,
    cfg: &X402Config,
    payload: &PaymentPayload,
    ours: &PaymentRequirements,
) -> SettleOutcome {
    let answer = match call(http, cfg, "settle", payload, ours).await {
        Ok(answer) => answer,
        // Perhaps after the question had left: the transfer may be on its way.
        Err(name) => {
            return SettleOutcome::Unknown {
                detail: name.to_owned(),
            };
        }
    };
    let Some(success) = answer.flag("success") else {
        let said = format!("settle answered {}", answer.status);
        // A 4xx was refused before anything was sent to the chain. Any other answer without a settlement tells nothing.
        return if (400..500).contains(&answer.status) {
            SettleOutcome::Refused {
                reason: said,
                response: None,
            }
        } else {
            SettleOutcome::Unknown { detail: said }
        };
    };
    let response = SettlementResponse {
        success,
        error_reason: answer.some_text("errorReason"),
        payer: answer.some_text("payer"),
        transaction: answer.text("transaction").to_owned(),
        network: answer
            .some_text("network")
            .unwrap_or_else(|| ours.network.clone()),
        amount: answer.some_text("amount"),
    };
    if success && is_hex(&response.transaction, Some(64)) {
        return SettleOutcome::Settled { response };
    }
    // The transfer has been sent: on its way, not refused.
    if response.error_reason.as_deref() == Some("settlement_pending") {
        return SettleOutcome::Unknown {
            detail: format!("pending {}", response.transaction),
        };
    }
    if success {
        return SettleOutcome::Unknown {
            detail: "success without a transaction hash".to_owned(),
        };
    }
    SettleOutcome::Refused {
        reason: response
            .error_reason
            .clone()
            .unwrap_or_else(|| "settle_refused".to_owned()),
        response: Some(response),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use eno_fetch::HangUp;
    use js_compat::{base64, json};
    use serde_json::json;

    use super::*;
    use crate::x402_config::testing::{Server, lines};
    use crate::x402_config::{CdpKey, Extra};
    use crate::x402_wire::parse_payload;

    /// The public key of 32 bytes of 7.
    fn key() -> CdpKey {
        let secret = lines("jwt")[0]["p"]["secret"].as_str().unwrap().to_owned();
        CdpKey {
            key_id: "kid".to_owned(),
            secret,
        }
    }

    fn config(facilitator_url: String, cdp: Option<CdpKey>) -> X402Config {
        X402Config {
            network: "eip155:84532".to_owned(),
            network_label: "Base Sepolia",
            pay_to: String::new(),
            facilitator_url,
            cdp,
            ad_price_atomic: 1,
            asset: "",
            extra: Extra {
                name: String::new(),
                version: String::new(),
            },
        }
    }

    fn payment(first: &Value) -> (PaymentPayload, PaymentRequirements) {
        let payload = json::parse(first["payload"].as_str().unwrap()).unwrap();
        (
            parse_payload(&payload).unwrap(),
            serde_json::from_str(first["ours"].as_str().unwrap()).unwrap(),
        )
    }

    fn verified(outcome: VerifyOutcome) -> Value {
        match outcome {
            VerifyOutcome::Valid { payer } => json!({ "kind": "valid", "payer": payer }),
            VerifyOutcome::Invalid { reason } => json!({ "kind": "invalid", "reason": reason }),
            VerifyOutcome::Error { detail } => json!({ "kind": "error", "detail": detail }),
        }
    }

    fn settled(outcome: SettleOutcome) -> Value {
        match outcome {
            SettleOutcome::Settled { response } => {
                json!({ "kind": "settled", "response": response })
            }
            SettleOutcome::Refused { reason, response } => {
                json!({ "kind": "refused", "reason": reason, "response": response })
            }
            SettleOutcome::Unknown { detail } => json!({ "kind": "unknown", "detail": detail }),
        }
    }

    #[tokio::test]
    async fn questions_and_outcomes_are_those_of_typescript() {
        let cases = lines("facilitator");
        let (payload, ours) = payment(&cases[0]);
        let body = cases[1]["sent"]["body"].as_str().unwrap();
        let server = Server::start();
        for case in &cases[1..] {
            let text = |name: &str| case[name].as_str().unwrap();
            server.give([(case["status"].as_u64().unwrap(), text("body").to_owned())]);
            let cfg = config(
                format!("http://{}{}", server.at, text("path")),
                (case["cdp"] == true).then(key),
            );
            let got = if text("op") == "verify" {
                verified(facilitator_verify(&server.http, &cfg, &payload, &ours).await)
            } else {
                settled(facilitator_settle(&server.http, &cfg, &payload, &ours).await)
            };
            // As text: the order of the fields is stored and shown.
            assert_eq!(
                json::stringify(&got).ok(),
                json::stringify(&case["out"]).ok(),
                "{case}"
            );
            let now = DbTime::now().millis() / 1000;
            let asked = server.asked();
            assert_eq!(asked.len(), 1);
            let sent = &case["sent"];
            let mut head = asked[0].0.split("\r\n");
            assert_eq!(head.next(), sent["head"].as_str());
            let headers: Vec<(String, &str)> = head
                .map(|line| line.split_once(": ").unwrap())
                .map(|(name, value)| (name.to_lowercase(), value))
                .collect();
            let header = |name: &str| headers.iter().find(|h| h.0 == name).map(|h| h.1);
            assert_eq!(header("content-type"), sent["type"].as_str());
            assert_eq!(header("accept"), sent["accept"].as_str());
            assert_eq!(asked[0].1, body);
            let auth = header("authorization").map(|value| {
                let token = value.strip_prefix("Bearer ").unwrap();
                let part = |i| {
                    json::parse_bytes(&base64::decode_lenient(token.split('.').nth(i).unwrap()))
                        .unwrap()
                };
                let (head, claims) = (part(0), part(1));
                let iat = claims["iat"].as_i64().unwrap();
                assert!((now - 30..=now).contains(&iat), "{iat}");
                assert_eq!(claims["nbf"], json!(iat));
                assert_eq!(claims["exp"], json!(iat + 120));
                let uri = claims["uris"][0]
                    .as_str()
                    .unwrap()
                    .replace(&server.at, "HOST");
                json!({ "alg": head["alg"], "kid": head["kid"], "uris": [uri] })
            });
            assert_eq!(auth.unwrap_or(Value::Null), sent["auth"], "{case}");
        }
    }

    /// `TIMEOUT_MS`: a settlement may take that long, and one that is cut short counts as unknown.
    #[test]
    fn an_answer_has_as_long_as_in_typescript() {
        assert_eq!(BOUNDS.time.as_millis(), 30_000);
    }

    /// `oracle/names.ts` prints the same words for the same faults under Bun 1.5.0.
    #[tokio::test]
    async fn a_question_without_an_answer_is_never_a_refusal() {
        let (payload, ours) = payment(&lines("facilitator")[0]);
        let server = Server::start();
        let url = format!("http://{}/f", server.at);
        let bad = |secret: String| CdpKey {
            key_id: "k".to_owned(),
            secret,
        };
        let nobody = Fetch::inside(HangUp::Fails, &["http://127.0.0.1:1"]).unwrap();
        let here = &server.http;
        for (http, url, cdp, name) in [
            (&nobody, "http://127.0.0.1:1", None, "TypeError"),
            (here, "http://127.0.0.1:1", None, "TypeError"),
            (here, "not a url", None, "TypeError"),
            (here, &url, None, "TypeError"),
            (here, &url, Some(bad("s".to_owned())), "Error"),
            (here, &url, Some(bad("-----BEGIN X".to_owned())), "Error"),
            (here, &url, Some(bad(base64::encode(&[1; 64]))), "TypeError"),
        ] {
            server.give([]);
            let cfg = config(url.to_owned(), cdp);
            assert_eq!(
                facilitator_settle(http, &cfg, &payload, &ours).await,
                SettleOutcome::Unknown {
                    detail: name.to_owned()
                },
                "{url}"
            );
            assert_eq!(
                facilitator_verify(http, &cfg, &payload, &ours).await,
                VerifyOutcome::Error {
                    detail: name.to_owned()
                }
            );
        }
        for status in [301, 302, 303, 307, 308] {
            server.give([(status, String::new())]);
            let cfg = config(url.clone(), None);
            let got = facilitator_settle(here, &cfg, &payload, &ours).await;
            assert_eq!(
                settled(got),
                json!({ "kind": "unknown", "detail": "TypeError" })
            );
        }
    }
}
