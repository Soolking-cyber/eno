//! `src/lib/x402/config.ts`; unit `shared:lib/x402#1`, note `shared-lib_x402-1.md`.
//!
//! Where x402 payments go and through whom. Without `X402_PAY_TO` nothing is sold: there is never a default address.

use std::fmt;

use js_compat::{number, text, value};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;

use crate::x402_wire::PaymentRequirements;

pub const CDP_FACILITATOR_URL: &str = "https://api.cdp.coinbase.com/platform/v2/x402";
const CDP_HOST: &str = "api.cdp.coinbase.com";

pub const AD_DAYS: i64 = 7;
/// The owner's price in đồng, shown beside the USDC figure.
pub const AD_PRICE_VND: i64 = 99_000;
const DEFAULT_AD_PRICE_ATOMIC: &str = "3760000";

/// What an ad runs without a wish: a week.
pub const AD_WEEK_HOURS: u32 = 168;
/// 90 days.
pub const AD_MAX_HOURS: u32 = 2160;

/// USDC on one network: the contract and its EIP-712 domain.
struct Token {
    network: &'static str,
    asset: &'static str,
    name: &'static str,
    version: &'static str,
    label: &'static str,
}

const USDC: [Token; 2] = [
    Token {
        network: "eip155:8453",
        asset: "0x833589fCD6eDb6E08f4c7C32D4f71b54bdA02913",
        name: "USD Coin",
        version: "2",
        label: "Base",
    },
    Token {
        network: "eip155:84532",
        asset: "0x036CbD53842c5426634e7929541eC2318f3dCF7e",
        name: "USDC",
        version: "2",
        label: "Base Sepolia",
    },
];

/// `BigInt(text)` would throw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotAnInteger;

impl fmt::Display for NotAnInteger {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("not a whole number")
    }
}

impl std::error::Error for NotAnInteger {}

/// `X402_FACILITATOR_URL` is not an address. TypeScript throws here, it does not answer "not for sale".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadFacilitatorUrl;

impl fmt::Display for BadFacilitatorUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("X402_FACILITATOR_URL is not an address")
    }
}

impl std::error::Error for BadFacilitatorUrl {}

/// The token's EIP-712 domain, which the buyer signs against.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Extra {
    pub name: String,
    pub version: String,
}

#[derive(Clone, PartialEq, Eq)]
pub struct CdpKey {
    pub key_id: String,
    pub secret: String,
}

/// It holds a secret, which must not reach a log.
impl fmt::Debug for CdpKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CdpKey").finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct X402Config {
    pub network: String,
    pub network_label: &'static str,
    /// As written: its capitals are a checksum.
    pub pay_to: String,
    pub facilitator_url: String,
    /// Only when the facilitator is Coinbase's.
    pub cdp: Option<CdpKey>,
    /// The price of a week in millionths of a USDC.
    pub ad_price_atomic: u64,
    pub asset: &'static str,
    pub extra: Extra,
}

/// `Ok(None)`: not configured, so nothing is for sale.
///
/// # Errors
/// When the facilitator's address is none.
pub fn x402_config(
    env: &impl Fn(&str) -> Option<String>,
) -> Result<Option<X402Config>, BadFacilitatorUrl> {
    // `(env.X || otherwise).trim()`: a blank value is not an absent one.
    let read = |name: &str, otherwise: &str| {
        let set = env(name).filter(|value| !value.is_empty());
        text::trim(set.as_deref().unwrap_or(otherwise)).to_owned()
    };
    let pay_to = read("X402_PAY_TO", "");
    if !is_hex(&pay_to, Some(40)) {
        return Ok(None);
    }
    let network = read("X402_NETWORK", USDC[0].network);
    let Some(token) = USDC.iter().find(|token| token.network == network) else {
        return Ok(None);
    };
    let facilitator_url = read("X402_FACILITATOR_URL", CDP_FACILITATOR_URL);
    let facilitator_url = facilitator_url.trim_end_matches('/').to_owned();
    let key_id = read("CDP_API_KEY_ID", "");
    let secret = read("CDP_API_KEY_SECRET", "");
    let url = Url::parse(&facilitator_url).map_err(|_| BadFacilitatorUrl)?;
    let is_cdp = host(&url) == CDP_HOST;
    if is_cdp && (key_id.is_empty() || secret.is_empty()) {
        return Ok(None);
    }
    let price = read("X402_AD_PRICE_ATOMIC", DEFAULT_AD_PRICE_ATOMIC);
    if price.len() > 13 || price.starts_with('0') || !is_digits(&price) {
        return Ok(None);
    }
    let Ok(ad_price_atomic) = price.parse() else {
        return Ok(None);
    };
    Ok(Some(X402Config {
        network,
        network_label: token.label,
        pay_to,
        facilitator_url,
        cdp: is_cdp.then_some(CdpKey { key_id, secret }),
        ad_price_atomic,
        asset: token.asset,
        extra: Extra {
            name: token.name.to_owned(),
            version: token.version.to_owned(),
        },
    }))
}

/// `url.host`: the port only when it is not the usual one.
pub(crate) fn host(url: &Url) -> String {
    let name = url.host_str().unwrap_or_default();
    url.port()
        .map_or_else(|| name.to_owned(), |port| format!("{name}:{port}"))
}

/// `^0x[0-9a-fA-F]+$`, or with exactly so many digits.
pub(crate) fn is_hex(text: &str, digits: Option<usize>) -> bool {
    text.strip_prefix("0x").is_some_and(|hex| {
        !hex.is_empty()
            && digits.is_none_or(|digits| hex.len() == digits)
            && hex.bytes().all(|b| b.is_ascii_hexdigit())
    })
}

/// `^\d+$`
pub(crate) fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

/// A buyer's `hours`, `None` when it is not a whole number from 1 to [`AD_MAX_HOURS`]. Only an absent value (`None`) means a week: null or
/// "" is refused, never read as a week the buyer did not ask for.
#[must_use]
pub fn ad_hours(v: Option<&Value>) -> Option<u32> {
    let hours = match v {
        None => return Some(AD_WEEK_HOURS),
        Some(Value::Number(n)) => n.as_f64()?,
        Some(Value::String(s)) => {
            let s = text::trim(s);
            if s.len() > 5 || !is_digits(s) {
                return None;
            }
            number::from_text(s)
        }
        Some(_) => return None,
    };
    (1..=AD_MAX_HOURS).find(|&whole| f64::from(whole) == hours)
}

/// The weekly price for `hours`, rounded up, so that a week costs exactly the weekly price.
#[must_use]
pub fn ad_price_atomic_for(cfg: &X402Config, hours: u32) -> String {
    let all = u128::from(cfg.ad_price_atomic) * u128::from(hours);
    all.div_ceil(u128::from(AD_WEEK_HOURS)).to_string()
}

/// USDC in millionths as text: `3760000` is "3.76".
///
/// # Errors
/// When `atomic` is not a whole number.
pub fn usdc_text(atomic: &str) -> Result<String, NotAnInteger> {
    let n = Integer::parse(atomic)?;
    let (cents, whole) = n.limbs.split_first().unwrap_or((&0, &[]));
    let mut out = String::new();
    if n.negative && !whole.is_empty() {
        out.push('-');
    }
    match whole.split_last() {
        None => out.push('0'),
        Some((top, rest)) => {
            out.push_str(&top.to_string());
            for limb in rest.iter().rev() {
                out.push_str(&format!("{limb:06}"));
            }
        }
    }
    // The minus sign of a negative rest takes a place, as in TypeScript.
    let sign = if n.negative && *cents > 0 { "-" } else { "" };
    let rest = format!("{:0>6}", format!("{sign}{cents}"));
    let rest = rest.trim_end_matches('0');
    if !rest.is_empty() {
        out.push_str(&format!(".{rest:0<2}"));
    }
    Ok(out)
}

/// The offer an ad of `hours` is sold at. `max_timeout_seconds` bounds how long a signed payment may wait.
#[must_use]
pub fn ad_requirements(cfg: &X402Config, hours: u32) -> PaymentRequirements {
    PaymentRequirements {
        scheme: "exact".to_owned(),
        network: cfg.network.clone(),
        amount: ad_price_atomic_for(cfg, hours),
        asset: cfg.asset.to_owned(),
        pay_to: cfg.pay_to.clone(),
        max_timeout_seconds: 300,
        extra: cfg.extra.clone(),
    }
}

/// A `BigInt`, as far as payments need one: read, compared, printed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Integer {
    /// Never for zero.
    negative: bool,
    /// To the base of a million, the smallest first, none in front that is zero.
    limbs: Vec<u32>,
}

impl Integer {
    const LIMB: u32 = 1_000_000;
    /// No amount has more; the time to read a number grows with the square of its length.
    const MOST_DIGITS: usize = 4096;

    /// `BigInt(text)`
    pub(crate) fn parse(text: &str) -> Result<Self, NotAnInteger> {
        let text = text::trim(text);
        let (radix, signed) = match text.get(..2) {
            Some("0x" | "0X") => (16, &text[2..]),
            Some("0o" | "0O") => (8, &text[2..]),
            Some("0b" | "0B") => (2, &text[2..]),
            _ => (10, text),
        };
        let digits = match radix {
            10 => signed.strip_prefix(['+', '-']).unwrap_or(signed),
            _ => signed,
        };
        if digits.is_empty() && !text.is_empty() {
            return Err(NotAnInteger);
        }
        let digits = digits
            .chars()
            .map(|c| c.to_digit(radix).ok_or(NotAnInteger))
            .collect::<Result<Vec<_>, _>>()?;
        let digits = digits
            .iter()
            .position(|digit| *digit != 0)
            .map_or(&[][..], |first| &digits[first..]);
        if digits.len() > Self::MOST_DIGITS {
            return Err(NotAnInteger);
        }
        let mut limbs: Vec<u32> = Vec::new();
        for digit in digits {
            let mut carry = *digit;
            for limb in &mut limbs {
                let next = *limb * radix + carry;
                *limb = next % Self::LIMB;
                carry = next / Self::LIMB;
            }
            if carry > 0 {
                limbs.push(carry);
            }
        }
        Ok(Self {
            negative: signed.starts_with('-') && !limbs.is_empty(),
            limbs,
        })
    }

    /// `BigInt(value)`; `None` is `undefined`.
    pub(crate) fn of(v: Option<&Value>) -> Result<Self, NotAnInteger> {
        match v {
            None | Some(Value::Null) => Err(NotAnInteger),
            Some(Value::Bool(b)) => Self::parse(if *b { "1" } else { "0" }),
            Some(Value::Number(n)) => match n.as_f64() {
                Some(n) if n.fract() == 0.0 => Self::parse(&format!("{n:.0}")),
                _ => Err(NotAnInteger),
            },
            some => Self::parse(&value::to_text(some)),
        }
    }
}

/// Recordings of the TypeScript (`oracle/cases.ts` of the unit) and a server that answers from them.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(crate) mod testing {
    use std::{
        collections::VecDeque,
        io::{Read, Write},
        net::{TcpListener, TcpStream},
        sync::{Arc, Mutex},
    };

    use eno_fetch::{Fetch, HangUp};
    use js_compat::json;
    use serde_json::Value;

    /// The lines of a fixture. `X402_FULL` names a folder with the full recordings, unpacked.
    pub(crate) fn lines(name: &str) -> Vec<Value> {
        let own = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/x402").to_owned();
        let folder = std::env::var("X402_FULL").unwrap_or(own);
        let mut text = std::fs::read_to_string(format!("{folder}/{name}.jsonl")).unwrap();
        text.push_str(
            &std::fs::read_to_string(format!("{folder}/{name}-2.jsonl")).unwrap_or_default(),
        );
        // `‹name›` stands for a longer text, which the first line gives.
        let mut lines = text.lines().peekable();
        let first: Value = json::parse(lines.peek().unwrap()).unwrap();
        let aliases: Vec<(String, String)> = match first.as_array() {
            Some(pairs) => {
                lines.next();
                let pair = |pair: &Value| {
                    let at = |i: usize| pair[i].as_str().unwrap().to_owned();
                    (format!("‹{}›", at(0)), at(1))
                };
                pairs.iter().map(pair).collect()
            }
            None => Vec::new(),
        };
        let lines: Vec<Value> = lines
            .map(|line| {
                let mut line = line.to_owned();
                if line.contains('‹') {
                    for (name, text) in &aliases {
                        line = line.replace(name, text);
                    }
                }
                json::parse(&line).unwrap()
            })
            .collect();
        assert!(lines.len() > 40, "{name}");
        lines
    }

    #[derive(Default)]
    struct Played {
        answers: VecDeque<(u64, String)>,
        asked: Vec<(String, String)>,
    }

    /// Gives the answers it was told, each on a connection of its own, and keeps the questions: head and body.
    pub(crate) struct Server {
        pub(crate) at: String,
        pub(crate) http: Fetch,
        played: Arc<Mutex<Played>>,
    }

    impl Server {
        pub(crate) fn start() -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let at = listener.local_addr().unwrap().to_string();
            let played = Arc::<Mutex<Played>>::default();
            let shared = played.clone();
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    answer(stream.unwrap(), &shared);
                }
            });
            let http = Fetch::inside(HangUp::Fails, &[&format!("http://{at}")]).unwrap();
            Self { at, http, played }
        }

        pub(crate) fn give(&self, answers: impl IntoIterator<Item = (u64, String)>) {
            *self.played.lock().unwrap() = Played {
                answers: answers.into_iter().collect(),
                asked: Vec::new(),
            };
        }

        /// What was asked since the last [`Server::give`].
        pub(crate) fn asked(&self) -> Vec<(String, String)> {
            let mut played = self.played.lock().unwrap();
            std::mem::take(&mut played.asked)
        }
    }

    fn answer(mut stream: TcpStream, played: &Mutex<Played>) {
        let mut got = Vec::new();
        let (head, body) = loop {
            let mut piece = [0; 8192];
            let size = stream.read(&mut piece).unwrap();
            assert!(size > 0);
            got.extend_from_slice(&piece[..size]);
            let text = String::from_utf8_lossy(&got).into_owned();
            let Some((head, body)) = text.split_once("\r\n\r\n") else {
                continue;
            };
            let lower = head.to_lowercase();
            let size = lower.split("content-length: ").nth(1).unwrap();
            let size: usize = size.lines().next().unwrap().parse().unwrap();
            if got.len() - head.len() - 4 >= size {
                break (head.to_owned(), body.to_owned());
            }
        };
        let mut played = played.lock().unwrap();
        played.asked.push((head, body));
        // Without an answer the connection just ends.
        if let Some((status, body)) = played.answers.pop_front() {
            drop(played);
            let head = format!(
                "HTTP/1.1 {status} X\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
                body.len()
            );
            stream.write_all((head + &body).as_bytes()).unwrap();
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::*;

    fn config(price: u64, network: &str) -> X402Config {
        let env = |name: &str| match name {
            "X402_PAY_TO" => Some("0x209693Bc6afc0C5328bA36FaF03C514EF312287C".to_owned()),
            "X402_NETWORK" => Some(network.to_owned()),
            "CDP_API_KEY_ID" | "CDP_API_KEY_SECRET" => Some("k".to_owned()),
            _ => None,
        };
        let cfg = x402_config(&env).unwrap().unwrap();
        X402Config {
            ad_price_atomic: price,
            ..cfg
        }
    }

    fn as_typescript(cfg: &X402Config) -> Value {
        json!({
            "network": cfg.network, "networkLabel": cfg.network_label, "payTo": cfg.pay_to, "facilitatorUrl": cfg.facilitator_url,
            "cdp": cfg.cdp.as_ref().map(|key| json!({ "keyId": key.key_id, "secret": key.secret })),
            "adPriceAtomic": cfg.ad_price_atomic.to_string(), "asset": cfg.asset, "extra": cfg.extra,
        })
    }

    #[test]
    fn prices_hours_and_the_configuration_are_those_of_typescript() {
        for case in testing::lines("config") {
            let ok = case.get("ok");
            let text = |name: &str| case[name].as_str().unwrap();
            match text("f") {
                "config" => {
                    let env = |name: &str| case["env"].get(name)?.as_str().map(str::to_owned);
                    let got = x402_config(&env).ok();
                    let got = got.map(|cfg| cfg.as_ref().map_or(Value::Null, as_typescript));
                    assert_eq!(got.as_ref(), ok, "{case}");
                }
                "hours" => {
                    let got = ad_hours(case.get("v")).map_or(Value::Null, Value::from);
                    assert_eq!(value::to_number(Some(&got)), value::to_number(ok), "{case}");
                }
                "usdc" => {
                    let got = usdc_text(text("a")).ok().map(Value::from);
                    assert_eq!(got.as_ref(), ok, "{case}");
                }
                "price" => {
                    let cfg = config(text("p").parse().unwrap(), "eip155:8453");
                    let hours = ad_hours(case.get("h")).unwrap();
                    assert_eq!(Some(&ad_price_atomic_for(&cfg, hours).into()), ok, "{case}");
                }
                "requirements" => {
                    let cfg = config(3_760_000, text("n"));
                    let got = ad_requirements(&cfg, ad_hours(case.get("h")).unwrap());
                    let got = js_compat::json::stringify(&got).unwrap();
                    assert_eq!(Some(&got.into()), ok, "{case}");
                }
                _ => unreachable!(),
            }
        }
    }

    #[test]
    fn the_key_is_not_printed() {
        assert_eq!(
            format!("{:?}", config(1, "eip155:8453").cdp),
            "Some(CdpKey { .. })"
        );
    }

    #[test]
    fn a_number_longer_than_any_amount_is_refused() {
        assert_eq!(
            Integer::parse(&format!("0x{}", "f".repeat(4097))),
            Err(NotAnInteger)
        );
        assert!(Integer::parse(&format!("0x{}1", "0".repeat(5000))).is_ok());
    }
}
