//! `src/lib/x402/chain.ts`; unit `shared:lib/x402#1`, note `shared-lib_x402-1.md`.
//!
//! Reads the chain for a payment whose answer was lost. An authorization that paid leaves `AuthorizationUsed(from, nonce)`, and right after
//! it, from the same contract, the `Transfer` to us.

use std::{fmt, time::Duration};

use eno_db::DbTime;
use eno_fetch::{Bounds, Call, Failure, Fetch, Redirects};
use js_compat::{number, text, value};
use serde_json::{Value, json};

use crate::x402_config::{Integer, is_hex};

const DEFAULT_RPC: [(&str, &str); 2] = [
    ("eip155:8453", "https://mainnet.base.org"),
    ("eip155:84532", "https://sepolia.base.org"),
];

// Keccak-256 of what stands above each.
/// `AuthorizationUsed(address,bytes32)`
const AUTHORIZATION_USED: &str =
    "0x98de503528ee59b575ef0c0a2576a82497bfc029a5685b209e9ec333479b10a5";
/// `AuthorizationCanceled(address,bytes32)`
const AUTHORIZATION_CANCELED: &str =
    "0x1cdd46ff242716cdaa72d159d339a485b3438398348d68f09d7c8c0a59353d81";
/// `Transfer(address,address,uint256)`
const TRANSFER: &str = "0xddf252ad1be2c89b69c2b068fc378daa952ba7f163c4a11628f55a4df523b3ef";
/// `authorizationState(address,bytes32)`, its first four bytes
const AUTH_STATE_SELECTOR: &str = "0xe94a0102";

/// Blocks one search may cover.
const WINDOW: u64 = 2_000;
const BLOCK_SECONDS: f64 = 2.0;
/// Half an hour on either side of the time the payment was possible.
const PAD_BLOCKS: f64 = 900.0;

/// A body of 1 MiB is more than any answer here; TypeScript has no bound.
const BOUNDS: Bounds = Bounds::new(Duration::from_secs(10), 1 << 20);

/// The authorization that is looked for, from the row.
#[derive(Clone)]
pub struct Lookup {
    pub from: String,
    pub nonce: String,
    pub amount: String,
    /// When the row was made.
    pub since: DbTime,
    /// Seconds since 1970, `Number(row.authValidBefore)`.
    pub valid_before: f64,
}

/// It names a person's wallet.
impl fmt::Debug for Lookup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Lookup").finish_non_exhaustive()
    }
}

/// What the row was bought with, never today's configuration.
#[derive(Clone, Debug)]
pub struct ChainTarget {
    pub network: String,
    pub asset: String,
    pub pay_to: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChainPayment {
    Found { tx_hash: String },
    NotFound { cancelled: bool },
}

/// The chain could not be read, which says nothing about the payment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChainError {
    NoRpc,
    Call {
        method: &'static str,
        failure: Failure,
    },
    /// The server answered with an error of its own, or without a result.
    Rpc {
        method: &'static str,
        said: String,
    },
    NotAState,
    /// An answer that has not the shape the method promises.
    Shape {
        method: &'static str,
    },
}

/// Never the address asked: a key can be in it.
impl fmt::Display for ChainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoRpc => f.write_str("no rpc for network"),
            Self::Call { method, failure } => write!(f, "rpc {method}: {failure}"),
            Self::Rpc { method, said } => write!(f, "rpc {method}: {said}"),
            Self::NotAState => f.write_str("authorizationState: unexpected answer"),
            Self::Shape { method } => write!(f, "rpc {method}: unexpected answer"),
        }
    }
}

impl std::error::Error for ChainError {}

/// `rpc_override`: `X402_RPC_URL`. Empty is as good as absent, blank is not.
fn rpc_url<'a>(rpc_override: Option<&'a str>, network: &str) -> Result<&'a str, ChainError> {
    let own = rpc_override.filter(|url| !url.is_empty());
    let known = || DEFAULT_RPC.iter().find(|rpc| rpc.0 == network);
    let url = own.or_else(|| known().map(|rpc| rpc.1)).unwrap_or("");
    Some(text::trim(url))
        .filter(|url| !url.is_empty())
        .ok_or(ChainError::NoRpc)
}

/// The contract at `url` that is asked.
#[derive(Clone, Copy)]
struct Rpc<'a> {
    http: &'a Fetch,
    url: &'a str,
}

impl Rpc<'_> {
    /// The `result` of a JSON-RPC question. `null` is one.
    async fn ask(self, method: &'static str, params: Value) -> Result<Value, ChainError> {
        let failed = |failure| ChainError::Call { method, failure };
        let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
        let call = Call::post(self.url)
            .json(&body)
            .redirects(Redirects::Follow(5));
        let reply = self.http.send(call, BOUNDS).await.map_err(failed)?;
        let status = reply.status();
        let mut answer = reply.json().await.map_err(failed)?;
        if answer.is_null() {
            return Err(ChainError::Shape { method });
        }
        if !value::truthy(answer.get("error"))
            && let Some(result) = answer.get_mut("result")
        {
            return Ok(result.take());
        }
        let said = answer
            .get("error")
            .and_then(|error| error.get("message"))
            .filter(|message| !message.is_null());
        Err(ChainError::Rpc {
            method,
            said: said.map_or_else(|| status.to_string(), |said| value::to_text(Some(said))),
        })
    }

    async fn logs(
        self,
        asset: &str,
        from: u64,
        to: u64,
        topics: &[&str],
    ) -> Result<Vec<Value>, ChainError> {
        let range = json!({
            "address": asset, "fromBlock": format!("{from:#x}"), "toBlock": format!("{to:#x}"), "topics": topics,
        });
        let method = "eth_getLogs";
        match self.ask(method, json!([range])).await? {
            Value::Array(logs) => Ok(logs),
            // JavaScript would take text for a list of letters, and so for a sign that the payment was cancelled.
            _ => Err(ChainError::Shape { method }),
        }
    }
}

/// Whether the authorization was used or cancelled, from the contract's own storage: no search can miss it. "No" after `validBefore` is the
/// only proof that it never moved money and never will.
///
/// # Errors
/// When the chain cannot be read.
pub async fn authorization_used(
    http: &Fetch,
    rpc_override: Option<&str>,
    network: &str,
    asset: &str,
    from: &str,
    nonce: &str,
) -> Result<bool, ChainError> {
    let url = rpc_url(rpc_override, network)?;
    let data = format!("{AUTH_STATE_SELECTOR}{}{}", digits32(from), digits32(nonce));
    let question = json!([{ "to": asset, "data": data }, "latest"]);
    let out = Rpc { http, url }.ask("eth_call", question).await?;
    let out = value::to_text(Some(&out));
    if !is_hex(&out, Some(64)) {
        return Err(ChainError::NotAState);
    }
    Ok(out[2..].bytes().any(|digit| digit != b'0'))
}

/// Looks for the payment between the row's birth and the end of the authorization.
///
/// # Errors
/// When the chain cannot be read.
pub async fn find_authorization_payment(
    http: &Fetch,
    rpc_override: Option<&str>,
    c: &ChainTarget,
    p: &Lookup,
) -> Result<ChainPayment, ChainError> {
    let url = rpc_url(rpc_override, &c.network)?;
    find(Rpc { http, url }, c, p, DbTime::now().millis()).await
}

async fn find(
    rpc: Rpc<'_>,
    c: &ChainTarget,
    p: &Lookup,
    now_ms: i64,
) -> Result<ChainPayment, ChainError> {
    let latest = rpc.ask("eth_blockNumber", json!([])).await?;
    let latest = number::parse_int(&value::to_text(Some(&latest)), Some(16));
    // Beyond 2^53 JavaScript would count in steps that no longer move.
    if latest > 9_007_199_254_740_991.0 {
        return Err(ChainError::Shape {
            method: "eth_blockNumber",
        });
    }
    let Some((floor, ceil)) = blocks(latest, p, now_ms) else {
        return Ok(ChainPayment::NotFound { cancelled: false });
    };
    let from = pad32(&p.from);
    let nonce = text::to_lower_case(&p.nonce);

    for (first, last) in windows(floor, ceil) {
        let topics = [AUTHORIZATION_USED, &from, &nonce];
        let logs = rpc.logs(&c.asset, first, last, &topics).await?;
        let strange = || ChainError::Shape {
            method: "eth_getLogs",
        };
        for log in &logs {
            if log.is_null() {
                return Err(strange());
            }
            let hash = log.get("transactionHash").unwrap_or(&Value::Null);
            if paid_in(rpc, c, p, hash).await? {
                let tx_hash = hash.as_str().ok_or_else(strange)?.to_owned();
                return Ok(ChainPayment::Found { tx_hash });
            }
        }
    }
    // Not paid. A cancellation after the window is not seen here: such a row goes to a person, never to "failed".
    for (first, last) in windows(floor, ceil) {
        let topics = [AUTHORIZATION_CANCELED, &from, &nonce];
        let logs = rpc.logs(&c.asset, first, last, &topics).await?;
        if !logs.is_empty() {
            return Ok(ChainPayment::NotFound { cancelled: true });
        }
    }
    Ok(ChainPayment::NotFound { cancelled: false })
}

/// The first and the last block the payment can be in, estimated from the time between two blocks. `None` when there is nothing to search,
/// also when `latest` is no number.
fn blocks(latest: f64, p: &Lookup, now_ms: i64) -> Option<(u64, u64)> {
    let now = now_ms as f64 / 1000.0;
    let block_at = |sec: f64| number::round(latest - (now - sec) / BLOCK_SECONDS);
    let floor = block_at(p.since.millis() as f64 / 1000.0) - PAD_BLOCKS;
    let ceil = block_at(p.valid_before) + PAD_BLOCKS;
    if floor.is_nan() || ceil.is_nan() {
        return None;
    }
    let (floor, ceil) = (floor.max(0.0), ceil.min(latest));
    (floor <= ceil).then_some((floor as u64, ceil as u64))
}

/// From `floor` to `ceil` in pieces, the newest first.
fn windows(floor: u64, ceil: u64) -> impl Iterator<Item = (u64, u64)> {
    let next = move |last: &u64| last.checked_sub(WINDOW).filter(|last| *last >= floor);
    std::iter::successors(Some(ceil), next)
        .map(move |last| (floor.max((last + 1).saturating_sub(WINDOW)), last))
}

/// The transaction succeeded and this authorization paid: its own `AuthorizationUsed` is followed, as the token contract's very next log, by
/// the transfer of the amount to us. Not "some transfer in the receipt": one transaction can carry several authorizations.
async fn paid_in(
    rpc: Rpc<'_>,
    c: &ChainTarget,
    p: &Lookup,
    tx_hash: &Value,
) -> Result<bool, ChainError> {
    let method = "eth_getTransactionReceipt";
    let strange = || ChainError::Shape { method };
    let receipt = rpc.ask(method, json!([tx_hash])).await?;
    if receipt.get("status").and_then(Value::as_str) != Some("0x1") {
        return Ok(false);
    }
    let asset = text::to_lower_case(&c.asset);
    let mut token = Vec::new();
    for log in receipt["logs"].as_array().ok_or_else(strange)? {
        let address = log.get("address").and_then(Value::as_str);
        if text::to_lower_case(address.ok_or_else(strange)?) == asset {
            token.push(log);
        }
    }
    let from = pad32(&p.from);
    let nonce = text::to_lower_case(&p.nonce);
    let mut token = token.into_iter();
    loop {
        let Some(log) = token.next() else {
            return Ok(false);
        };
        if has_topics(log, AUTHORIZATION_USED, &from, &nonce).ok_or_else(strange)? {
            break;
        }
    }
    let Some(next) = token.next() else {
        return Ok(false);
    };
    if !has_topics(next, TRANSFER, &from, &pad32(&c.pay_to)).ok_or_else(strange)? {
        return Ok(false);
    }
    let moved = Integer::of(next.get("data")).map_err(|_| strange())?;
    Ok(moved == Integer::parse(&p.amount).map_err(|_| strange())?)
}

/// `None` where JavaScript would throw: no topics at all, or a second or third one that is no text and had to be compared.
fn has_topics(log: &Value, event: &str, second: &str, third: &str) -> Option<bool> {
    let topics = log.get("topics").filter(|topics| !topics.is_null())?;
    if topics.get(0).and_then(Value::as_str) != Some(event) {
        return Some(false);
    }
    for (at, wanted) in [(1, second), (2, third)] {
        match topics.get(at) {
            None | Some(Value::Null) => return Some(false),
            Some(topic) if text::to_lower_case(topic.as_str()?) != wanted => return Some(false),
            Some(_) => {}
        }
    }
    Some(true)
}

/// An address as a topic: 32 bytes in small letters. Longer text stays as long as it is.
fn pad32(address: &str) -> String {
    format!("0x{}", digits32(address))
}

fn digits32(hex: &str) -> String {
    let hex = text::to_lower_case(hex);
    format!("{:0>64}", hex.strip_prefix("0x").unwrap_or(&hex))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::x402_config::testing::{Server, lines};

    #[tokio::test]
    async fn the_chain_is_asked_and_read_as_typescript_does_it() {
        let server = Server::start();
        let here = format!(" http://{} ", server.at);
        let mut refused = 0;
        for case in lines("chain") {
            let of = |part: &str, name: &str| case[part][name].as_str().unwrap().to_owned();
            let rpc_override = case["env"]["X402_RPC_URL"].as_str();
            let url = rpc_url(rpc_override, &of("c", "network"));
            assert_eq!(url.clone().ok(), case["url"].as_str(), "{case}");
            if let Err(error) = url {
                assert_eq!(Some(error.to_string().as_str()), case["error"].as_str());
                continue;
            }
            let answers = case["answers"].as_array().unwrap().iter();
            server
                .give(answers.map(|a| (a[0].as_u64().unwrap(), a[1].as_str().unwrap().to_owned())));
            let (from, nonce, asset) = (of("p", "from"), of("p", "nonce"), of("c", "asset"));
            let got = if case["op"] == "used" {
                let network = of("c", "network");
                authorization_used(&server.http, Some(&here), &network, &asset, &from, &nonce)
                    .await
                    .map(Value::from)
            } else {
                let p = Lookup {
                    from,
                    nonce,
                    amount: of("p", "amount"),
                    since: DbTime::from_millis(case["p"]["since"].as_i64().unwrap()).unwrap(),
                    valid_before: case["p"]["validBefore"].as_f64().unwrap(),
                };
                let c = ChainTarget {
                    network: of("c", "network"),
                    asset,
                    pay_to: of("c", "payTo"),
                };
                let http = &server.http;
                let url = rpc_url(Some(&here), &c.network).unwrap();
                let found = find(Rpc { http, url }, &c, &p, case["now"].as_i64().unwrap()).await;
                found.map(|found| match found {
                    ChainPayment::Found { tx_hash } => json!({ "found": true, "txHash": tx_hash }),
                    ChainPayment::NotFound { cancelled } => {
                        json!({ "found": false, "cancelled": cancelled })
                    }
                })
            };
            let asked: Vec<String> = server.asked().into_iter().map(|asked| asked.1).collect();
            // Differences on purpose. TypeScript takes a text or an object for a list of logs, and hands on a transaction whose name is no
            // text. Here both are no answer.
            let theirs = case["asked"].as_array().unwrap();
            let no_list = std::iter::zip(&asked, case["answers"].as_array().unwrap())
                .filter(|(asked, _)| asked.contains("eth_getLogs"))
                .filter_map(|(_, answer)| {
                    js_compat::json::parse_bytes(answer[1].as_str().unwrap().as_bytes()).ok()
                })
                .any(|answer| answer.get("result").is_some_and(|logs| !logs.is_array()));
            let odd_name = case["ok"]["found"] == true && !case["ok"]["txHash"].is_string();
            if case["op"] == "find" && (no_list || odd_name) {
                assert!(
                    theirs.starts_with(&asked.into_iter().map(Value::from).collect::<Vec<_>>())
                );
                assert!(got.is_err(), "{case}");
                refused += 1;
                continue;
            }
            assert_eq!(json!(asked), case["asked"], "{case}");
            match got {
                Err(error) => {
                    let said = case.get("error");
                    assert!(said.is_some(), "{case}: {error}");
                    if let Some(said) = said.and_then(Value::as_str) {
                        assert_eq!(error.to_string(), said);
                    }
                }
                Ok(got) => assert_eq!(Some(&got), case.get("ok"), "{case}"),
            }
        }
        assert!(refused > 0);
        eprintln!("{refused} answers refused on purpose");
    }

    /// The numbers are what `chain.ts` asks for with the same row: `oracle/now.ts`.
    #[tokio::test]
    async fn the_search_is_around_the_present() {
        assert_eq!(BOUNDS.time.as_millis(), 10_000);
        let server = Server::start();
        let url = format!("http://{}", server.at);
        let c = ChainTarget {
            network: "eip155:8453".to_owned(),
            asset: "0xa".to_owned(),
            pay_to: "0xb".to_owned(),
        };
        // Seconds from now: the row's birth, the end of the authorization; then the blocks, `latest` being 1,000,000.
        for (since, until, from, to) in [
            (-600, -300, 998_800, 1_000_000),
            (-7200, -6900, 995_500, 997_450),
        ] {
            let none = || (200, r#"{"result":[]}"#.to_owned());
            server.give([(200, r#"{"result":"0xf4240"}"#.to_owned()), none(), none()]);
            let now = DbTime::now().millis();
            let p = Lookup {
                from: "0xc".to_owned(),
                nonce: "0xd".to_owned(),
                amount: "1".to_owned(),
                since: DbTime::from_millis(now + since * 1000).unwrap(),
                valid_before: (now / 1000 + until) as f64,
            };
            let got = find_authorization_payment(&server.http, Some(&url), &c, &p).await;
            assert_eq!(got, Ok(ChainPayment::NotFound { cancelled: false }));
            let asked = server.asked();
            assert_eq!(asked.len(), 3);
            for (_, body) in &asked[1..] {
                let body: Value = serde_json::from_str(body).unwrap();
                for (name, wanted) in [("fromBlock", from), ("toBlock", to)] {
                    let hex = body["params"][0][name].as_str().unwrap();
                    let block = i64::from_str_radix(&hex[2..], 16).unwrap();
                    // The clock may move on by some seconds between the row and the question.
                    assert!(
                        (wanted - 15..=wanted + 1).contains(&block),
                        "{name} {block}"
                    );
                }
            }
        }
    }

    #[tokio::test]
    async fn a_block_number_out_of_reach_ends_the_search() {
        let server = Server::start();
        server.give([(200, format!(r#"{{"result":"0x{}"}}"#, "f".repeat(400)))]);
        let p = Lookup {
            from: String::new(),
            nonce: String::new(),
            amount: "1".to_owned(),
            since: DbTime::now(),
            valid_before: 0.0,
        };
        let c = ChainTarget {
            network: "eip155:8453".to_owned(),
            asset: String::new(),
            pay_to: String::new(),
        };
        let url = format!("http://{}", server.at);
        let got = find_authorization_payment(&server.http, Some(&url), &c, &p).await;
        assert!(matches!(got, Err(ChainError::Shape { .. })));
        assert_eq!(server.asked().len(), 1);
    }
}
