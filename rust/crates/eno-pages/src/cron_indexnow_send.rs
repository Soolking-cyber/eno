//! `src/app/api/cron/indexnow/send.ts`; unit `area:cron-indexnow#1`, note `area-cron-indexnow-1.md`.
//!
//! One POST for each batch of at most 10,000 URLs. `INDEXNOW_ENDPOINT` is for tests and local proofs: it counts only when it
//! names this machine, so that no value of the environment can send the key and the URL list anywhere but to Bing.
#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use eno_fetch::{Bounds, Call, Fetch, Redirects};
use js_compat::text::{trim, utf16_truncate};
use serde::Serialize;
use url::Url;

use crate::indexnow_diff::{INDEXNOW_HOST, batches};

pub const INDEXNOW_ENDPOINT: &str = "https://www.bing.com/indexnow";
/// For one batch, the body of the answer included.
const TIMEOUT: Duration = Duration::from_secs(30);
/// How much of a refusal is kept, in UTF-16 units.
const DETAIL_UNITS: usize = 300;
/// Enough bytes for that many units (three each at most) after a byte-order mark.
const DETAIL_BYTES: usize = 4 * DETAIL_UNITS;

/// `indexNowEndpoint()`, with the value of `INDEXNOW_ENDPOINT`. A loopback address is returned as it was written.
#[must_use]
pub fn index_now_endpoint(configured: Option<&str>) -> String {
    let local = configured.map(trim).filter(|o| {
        Url::parse(o).is_ok_and(|u| {
            matches!(u.scheme(), "http" | "https")
                && matches!(u.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))
        })
    });
    local.unwrap_or(INDEXNOW_ENDPOINT).to_owned()
}

/// How a run ends, from the engine's answers. `batches` is the number of parts, also of a run that stopped early.
#[derive(Clone, Debug, PartialEq)]
pub enum SendResult {
    /// Every batch answered 200 or 202.
    Accepted { batches: usize, statuses: Vec<u16> },
    /// A 429, a 5xx, a timeout or no connection: the same URLs go again next run.
    Deferred {
        batches: usize,
        statuses: Vec<u16>,
        status: Option<u16>,
        detail: String,
    },
    /// Anything else: it will not mend itself.
    Rejected {
        batches: usize,
        statuses: Vec<u16>,
        status: u16,
        detail: String,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Ping<'a> {
    host: &'a str,
    key: &'a str,
    key_location: &'a str,
    url_list: &'a [String],
}

/// `sendIndexNow`. A redirect is not followed (decision 7): a 3xx is a refusal.
pub async fn send_index_now(
    http: &Fetch,
    endpoint: &str,
    key: &str,
    url_list: &[String],
) -> SendResult {
    let parts = batches(url_list);
    let count = parts.len();
    let key_location = format!("https://{INDEXNOW_HOST}/{key}.txt");
    let mut statuses = Vec::new();
    for part in parts {
        let ping = Ping {
            host: INDEXNOW_HOST,
            key,
            key_location: &key_location,
            url_list: part,
        };
        let call = Call::post(endpoint)
            .json(&ping)
            .header("content-type", "application/json; charset=utf-8")
            .redirects(Redirects::HandBack);
        let reply = match http.send(call, Bounds::new(TIMEOUT, DETAIL_BYTES)).await {
            Ok(reply) => reply,
            Err(failure) => {
                return SendResult::Deferred {
                    batches: count,
                    statuses,
                    status: None,
                    detail: failure.to_string(),
                };
            }
        };
        let status = reply.status();
        statuses.push(status);
        if status == 200 || status == 202 {
            continue;
        }
        let detail = reply.first_text().await.unwrap_or_default();
        let detail = utf16_truncate(&detail, DETAIL_UNITS);
        return if status == 429 || status >= 500 {
            SendResult::Deferred {
                batches: count,
                statuses,
                status: Some(status),
                detail,
            }
        } else {
            SendResult::Rejected {
                batches: count,
                statuses,
                status,
                detail,
            }
        };
    }
    SendResult::Accepted {
        batches: count,
        statuses,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
#[path = "cron_indexnow_send_tests.rs"]
mod tests;
