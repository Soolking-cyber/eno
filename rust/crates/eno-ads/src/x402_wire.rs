//! `src/lib/x402/wire.ts`; unit `shared:lib/x402#1`, note `shared-lib_x402-1.md`.
//!
//! x402 v2 on the wire: what is sent, and what a buyer's payment must look like before anybody is asked about it.

use std::fmt;

use indexmap::IndexMap;
use js_compat::{base64, json, text};
use serde::{Deserialize, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::x402_config::{Extra, is_digits, is_hex};

pub const X402_VERSION: i64 = 2;

pub const HEADER_REQUIRED: &str = "PAYMENT-REQUIRED";
pub const HEADER_SIGNATURE: &str = "PAYMENT-SIGNATURE";
pub const HEADER_RESPONSE: &str = "PAYMENT-RESPONSE";
pub const MCP_META_PAYMENT: &str = "x402/payment";
pub const MCP_META_RESPONSE: &str = "x402/payment-response";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentRequirements {
    pub scheme: String,
    /// CAIP-2: `eip155:8453` is Base.
    pub network: String,
    /// Whole millionths of a USDC, in digits.
    pub amount: String,
    pub asset: String,
    pub pay_to: String,
    pub max_timeout_seconds: u32,
    pub extra: Extra,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceInfo {
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub service_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon_url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentRequired {
    /// [`X402_VERSION`]
    pub x402_version: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub resource: ResourceInfo,
    pub accepts: Vec<PaymentRequirements>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extensions: Option<IndexMap<String, Value>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettlementResponse {
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payer: Option<String>,
    pub transaction: String,
    pub network: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub amount: Option<String>,
}

/// Standard base64 of the JSON.
///
/// # Errors
/// When the value itself refuses to serialise. None of this file does.
pub fn encode_header<T: Serialize>(v: &T) -> serde_json::Result<String> {
    json::stringify(v).map(|text| base64::encode(text.as_bytes()))
}

/// The JSON in a header, in either base64 alphabet, padded or not. `None` when there is none, and for the text `null`. A header given
/// several times must arrive joined with ", ", as `Headers.get` does it: that is refused.
#[must_use]
pub fn decode_header(raw: Option<&str>) -> Option<Value> {
    let s = text::trim(raw?);
    let letters = s.trim_end_matches('=');
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"+/_-".contains(&b);
    if s.len() > 16_384 || letters.is_empty() || !letters.bytes().all(plain) {
        return None;
    }
    let bytes = base64::decode_lenient(s);
    // A byte-order mark stays, and so is not JSON.
    let value = json::parse(&String::from_utf8_lossy(&bytes)).ok()?;
    (!value.is_null()).then_some(value)
}

/// What the buyer says to accept.
#[derive(Clone)]
pub struct Accepted {
    pub scheme: String,
    pub network: String,
    pub amount: String,
    pub asset: String,
    pub pay_to: String,
}

/// The signed EIP-3009 permission to move the money. The numbers are digits, up to 78 of them.
#[derive(Clone)]
pub struct Authorization {
    pub from: String,
    pub to: String,
    pub value: String,
    pub valid_after: String,
    pub valid_before: String,
    pub nonce: String,
}

/// A payment that has the right shape. It serialises as the whole object the buyer sent, unknown fields too, with the known ones first:
/// that goes to the facilitator and into `ListingAd.payloadJson`.
#[derive(Clone)]
pub struct PaymentPayload {
    pub accepted: Accepted,
    pub signature: String,
    pub authorization: Authorization,
    json: Value,
}

impl PaymentPayload {
    #[must_use]
    pub fn as_json(&self) -> &Value {
        &self.json
    }
}

/// With what is in it, anybody can carry out the payment.
impl fmt::Debug for PaymentPayload {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PaymentPayload").finish_non_exhaustive()
    }
}

impl Serialize for PaymentPayload {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.json.serialize(serializer)
    }
}

type Fields = Map<String, Value>;

/// `paymentPayloadSchema.safeParse(raw)`
#[must_use]
pub fn parse_payload(raw: &Value) -> Option<PaymentPayload> {
    let top = raw.as_object()?;
    if top.get("x402Version")?.as_f64() != Some(2.0) {
        return None;
    }
    let resource = match top.get("resource") {
        None => None,
        Some(resource) => {
            let resource = resource.as_object()?;
            string(resource, "url")?;
            Some(known_first(resource, &["url"], []))
        }
    };
    let accepted_json = top.get("accepted")?.as_object()?;
    let accepted = Accepted {
        scheme: string(accepted_json, "scheme")?,
        network: string(accepted_json, "network")?,
        amount: string(accepted_json, "amount").filter(is_uint)?,
        asset: string(accepted_json, "asset")?,
        pay_to: string(accepted_json, "payTo")?,
    };
    if !accepted_json
        .get("maxTimeoutSeconds")
        .is_none_or(Value::is_number)
    {
        return None;
    }
    let extra = record(accepted_json, "extra")?;
    let payload = top.get("payload")?.as_object()?;
    let signature = string(payload, "signature").filter(|s| is_hex(s, None))?;
    let signed = payload.get("authorization")?.as_object()?;
    let address = |key: &str| string(signed, key).filter(|s| is_hex(s, Some(40)));
    let uint = |key: &str| string(signed, key).filter(is_uint);
    let authorization = Authorization {
        from: address("from")?,
        to: address("to")?,
        value: uint("value")?,
        valid_after: uint("validAfter")?,
        valid_before: uint("validBefore")?,
        nonce: string(signed, "nonce").filter(|s| is_hex(s, Some(64)))?,
    };
    let extensions = record(top, "extensions")?;

    let signed = known_first(
        signed,
        &["from", "to", "value", "validAfter", "validBefore", "nonce"],
        [],
    );
    let payload = known_first(
        payload,
        &["signature", "authorization"],
        [("authorization", Some(signed))],
    );
    let accepted_json = known_first(
        accepted_json,
        &[
            "scheme",
            "network",
            "amount",
            "asset",
            "payTo",
            "maxTimeoutSeconds",
            "extra",
        ],
        [("extra", extra)],
    );
    let whole = known_first(
        top,
        &[
            "x402Version",
            "resource",
            "accepted",
            "payload",
            "extensions",
        ],
        [
            ("resource", resource),
            ("accepted", Some(accepted_json)),
            ("payload", Some(payload)),
            ("extensions", extensions),
        ],
    );
    Some(PaymentPayload {
        accepted,
        signature,
        authorization,
        json: json::as_javascript(whole),
    })
}

fn string(fields: &Fields, key: &str) -> Option<String> {
    fields.get(key)?.as_str().map(str::to_owned)
}

/// `^\d{1,78}$`
#[allow(clippy::ptr_arg)]
fn is_uint(text: &String) -> bool {
    text.len() <= 78 && is_digits(text)
}

/// An optional `z.record`: `Some(None)` when absent, `None` when it is no object. Its copy has no `__proto__`.
fn record(fields: &Fields, key: &str) -> Option<Option<Value>> {
    match fields.get(key) {
        None => Some(None),
        Some(value) => value
            .as_object()
            .map(|record| Some(known_first(record, &[], []))),
    }
}

/// The copy a passthrough schema makes: its own keys first and in its order, then the others as they came, but no `__proto__`.
/// `read` holds the copies of what lies deeper.
fn known_first<const N: usize>(
    fields: &Fields,
    known: &[&str],
    mut read: [(&str, Option<Value>); N],
) -> Value {
    let mut out = Fields::new();
    for &key in known {
        let copy = read.iter_mut().find(|(name, _)| *name == key);
        if let Some(value) = copy
            .and_then(|(_, copy)| copy.take())
            .or_else(|| fields.get(key).cloned())
        {
            out.insert(key.to_owned(), value);
        }
    }
    for (key, value) in fields {
        if key != "__proto__" && !known.contains(&key.as_str()) {
            out.insert(key.clone(), value.clone());
        }
    }
    Value::Object(out)
}

/// The buyer's payment must name our offer and sign exactly it, within a short time. The facilitator is still sent our own requirements,
/// never the buyer's copy. Capitals in an address are only a checksum.
///
/// # Errors
/// The reason, in the words of x402.
pub fn check_payload(
    raw: &Value,
    ours: &PaymentRequirements,
    now_sec: i64,
) -> Result<PaymentPayload, &'static str> {
    const OTHER_VALUE: &str = "invalid_exact_evm_payload_authorization_value_mismatch";
    const OTHER_RECIPIENT: &str = "invalid_exact_evm_payload_recipient_mismatch";
    let payload = parse_payload(raw).ok_or("invalid_payload")?;
    let same = |a: &str, b: &str| text::to_lower_case(a) == text::to_lower_case(b);
    let accepted = &payload.accepted;
    if accepted.scheme != ours.scheme {
        return Err("unsupported_scheme");
    }
    if accepted.network != ours.network {
        return Err("invalid_network");
    }
    if !same(&accepted.asset, &ours.asset) {
        return Err("invalid_payment_requirements");
    }
    if !same(&accepted.pay_to, &ours.pay_to) {
        return Err(OTHER_RECIPIENT);
    }
    if accepted.amount != ours.amount {
        return Err(OTHER_VALUE);
    }
    let signed = &payload.authorization;
    if !same(&signed.to, &ours.pay_to) {
        return Err(OTHER_RECIPIENT);
    }
    if signed.value != ours.amount {
        return Err(OTHER_VALUE);
    }
    // It must be usable now and end soon: a payment that was never seen by then was never made, and the search for it stays small.
    let now = now_sec as f64;
    if js_compat::number::from_text(&signed.valid_after) > now + 5.0 {
        return Err("invalid_exact_evm_payload_authorization_valid_after");
    }
    let before = js_compat::number::from_text(&signed.valid_before);
    if before < now + 30.0 || before > now + f64::from(ours.max_timeout_seconds) + 120.0 {
        return Err("invalid_exact_evm_payload_authorization_valid_before");
    }
    Ok(payload)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::x402_config::testing::lines;

    #[test]
    fn a_payment_is_accepted_refused_and_copied_as_typescript_does_it() {
        let cases = lines("payload");
        let first = |name: &str| cases[0][name].as_str().unwrap();
        let ours: PaymentRequirements = serde_json::from_str(first("ours")).unwrap();
        let now = cases[0]["now"].as_i64().unwrap();
        let plain: Vec<char> = first("plain").chars().collect();
        for case in &cases[1..] {
            let mut raw = first("base").to_owned();
            for cut in case["cuts"].as_array().unwrap() {
                raw = raw.replacen(cut[0].as_str().unwrap(), cut[1].as_str().unwrap(), 1);
            }
            let raw = json::parse(&raw).unwrap();
            let shape = match &case["shape"] {
                Value::Bool(false) => None,
                Value::Bool(true) => Some(first("plain").to_owned()),
                part => {
                    let size = |i: usize| usize::try_from(part[i].as_u64().unwrap()).unwrap();
                    let mut text: String = plain[..size(0)].iter().collect();
                    text.push_str(part[2].as_str().unwrap());
                    text.extend(&plain[plain.len() - size(1)..]);
                    Some(text)
                }
            };
            let got = parse_payload(&raw).map(|payload| json::stringify(&payload).unwrap());
            assert_eq!(got, shape, "{case}");
            let got = check_payload(&raw, &ours, now);
            assert_eq!(
                got.as_ref().err().copied(),
                case["reason"].as_str(),
                "{case}"
            );
            if let Ok(payload) = got {
                assert_eq!(json::stringify(&payload).ok(), shape, "{case}");
            }
        }
    }

    #[test]
    fn headers_are_read_and_written_as_typescript_does_it() {
        for case in lines("header") {
            let ok = case["ok"].as_str();
            match case["f"].as_str().unwrap() {
                "decode" => {
                    let got = decode_header(case["raw"].as_str()).unwrap_or(Value::Null);
                    assert_eq!(json::stringify(&got).ok().as_deref(), ok, "{case}");
                }
                "encode" => {
                    let value = json::parse(case["t"].as_str().unwrap()).unwrap();
                    assert_eq!(encode_header(&value).ok().as_deref(), ok, "{case}");
                }
                "long" => {
                    let size = usize::try_from(case["n"].as_u64().unwrap()).unwrap();
                    let header = encode_header(&"y".repeat(size / 4 * 3 - 2)).unwrap();
                    assert_eq!(header.len(), size);
                    let got = decode_header(Some(&header)).unwrap_or(Value::Null);
                    let got = json::stringify(&got).unwrap().len();
                    assert_eq!(Some(got as u64), case["ok"].as_u64(), "{case}");
                }
                _ => unreachable!(),
            }
        }
    }

    #[test]
    fn what_was_left_out_is_not_written_as_null() {
        let offer = PaymentRequired {
            x402_version: X402_VERSION,
            error: None,
            resource: ResourceInfo {
                url: "u".to_owned(),
                mime_type: Some("m".to_owned()),
                ..ResourceInfo::default()
            },
            accepts: Vec::new(),
            extensions: None,
        };
        assert_eq!(
            json::stringify(&offer).unwrap(),
            r#"{"x402Version":2,"resource":{"url":"u","mimeType":"m"},"accepts":[]}"#
        );
    }

    /// JavaScript would read both; the caller's answer to a broken header is the right one here.
    #[test]
    fn what_only_javascript_reads_is_refused() {
        for text in ["[1e999]".to_owned(), "[".repeat(200) + &"]".repeat(200)] {
            assert_eq!(decode_header(Some(&base64::encode(text.as_bytes()))), None);
        }
        assert_eq!(
            check_payload(&json!(null), &ours(), 0).err(),
            Some("invalid_payload")
        );
    }

    fn ours() -> PaymentRequirements {
        serde_json::from_str(lines("payload")[0]["ours"].as_str().unwrap()).unwrap()
    }
}
