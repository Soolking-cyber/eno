//! `src/lib/ucp/vietqr-handler.ts`; unit `shared:lib/ucp#2`, note `shared-lib_ucp-2.md`.
//!
//! How an eno.vn ad is paid, in the words of the Universal Commerce Protocol: the handler `vn.eno.vietqr`. The listing's shop opens the
//! checkout's `continue_url`, signs in, presses Pay and scans a `VietQR` code; an admin confirms the transfer.
//!
//! ⛔ A platform has nothing to collect and nothing to send: an instrument that carries a credential or names another handler is refused,
//! and never stored, logged or echoed. ⛔ The code and the account number are not here: only the signed-in pay page draws them. ⛔ For eno's
//! own ads only; `item_id_prefix` says so to a machine that reads nothing but the profile.
#![warn(unused, clippy::all, clippy::todo)]

use eno_oauth::protected_resource::Site;
use serde_json::{Value, json};

pub const VIETQR_HANDLER: &str = "vn.eno.vietqr";
pub const VIETQR_HANDLER_ID: &str = "eno_vietqr";
pub const VIETQR_INSTRUMENT: &str = "vietqr_transfer";
pub const VIETQR_VERSION: &str = "2026-12-19";
pub const VIETQR_SPEC_PATH: &str = "/api/ucp/handlers/vietqr";
pub const VIETQR_SCHEMA_PATH: &str = "/api/ucp/handlers/vietqr/schema.json";

fn entry() -> Value {
    json!({
        "id": VIETQR_HANDLER_ID,
        "version": VIETQR_VERSION,
        "available_instruments": [{ "type": VIETQR_INSTRUMENT }],
        "config": {
            "currency": "VND",
            "network": "NAPAS 247",
            "hosted_by": "business",
            "confirmation": "manual",
            "item_id_prefix": "ad:",
        },
    })
}

/// For `/.well-known/ucp`: always there. What counts is a checkout's own answer.
#[must_use]
pub fn vietqr_profile_handlers(site: &Site) -> Value {
    let mut entry = entry();
    entry["spec"] = format!("{}{VIETQR_SPEC_PATH}", site.issuer).into();
    entry["schema"] = format!("{}{VIETQR_SCHEMA_PATH}", site.issuer).into();
    json!({ VIETQR_HANDLER: [entry] })
}

/// For a checkout that can still be paid.
#[must_use]
pub fn vietqr_checkout_handlers() -> Value {
    json!({ VIETQR_HANDLER: [entry()] })
}

/// Why the `payment` of a Complete request cannot be taken. The words never repeat what was sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentRefusal {
    pub path: &'static str,
    pub content: String,
}

/// `None`: no payment at all, because the buyer pays at `continue_url`, or one instrument of this handler.
#[must_use]
pub fn payment_refusal(body: Option<&Value>) -> Option<PaymentRefusal> {
    let refused = |path, content: &str| {
        let content = content.to_owned();
        Some(PaymentRefusal { path, content })
    };
    let payment = body?.as_object()?.get("payment")?;
    if payment.is_null() {
        return None;
    }
    let sent = payment.as_object();
    let list = sent.and_then(|payment| payment.get("instruments"));
    let one = match (
        sent,
        list,
        list.and_then(Value::as_array).map(Vec::as_slice),
    ) {
        (Some(_), None, _) | (Some(_), _, Some([])) => return None,
        (_, _, Some([one])) => one,
        _ => {
            return refused(
                "$.payment.instruments",
                "Send at most one payment instrument.",
            );
        }
    };
    let is = |name: &str, word: &str| one.get(name).and_then(Value::as_str) == Some(word);
    if !is("handler_id", VIETQR_HANDLER_ID) || !is("type", VIETQR_INSTRUMENT) {
        return refused(
            "$.payment.instruments[0]",
            &format!(
                "Only {VIETQR_HANDLER} (handler_id {VIETQR_HANDLER_ID}, type {VIETQR_INSTRUMENT}) is accepted: the shop pays by VietQR at continue_url."
            ),
        );
    }
    if one.get("credential").is_some_and(|sent| !sent.is_null()) {
        return refused(
            "$.payment.instruments[0].credential",
            &format!(
                "A {VIETQR_INSTRUMENT} instrument carries no credential: the shop pays by VietQR at continue_url."
            ),
        );
    }
    None
}

const UCP: &str = "https://ucp.dev/2026-08-25/schemas";

/// The JSON schema that the handler's entry points at.
#[must_use]
pub fn vietqr_schema(site: &Site) -> Value {
    let variant = |name: &str, title: &str| {
        json!({
            "title": format!("VietQR ({title})"),
            "allOf": [
                { "$ref": format!("{UCP}/payment_handler.json#/$defs/{name}") },
                { "type": "object", "properties": { "config": { "$ref": "#/$defs/config" } } },
            ],
        })
    };
    let says = |word: &str, description: &str| json!({ "const": word, "description": description });
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$id": format!("{}{VIETQR_SCHEMA_PATH}", site.issuer),
        "title": "VietQR bank transfer on eno.vn",
        "description": format!("The {VIETQR_HANDLER} payment handler: a VietQR bank transfer the buyer makes on eno.vn."),
        "name": VIETQR_HANDLER,
        "version": VIETQR_VERSION,
        "$defs": {
            "config": {
                "type": "object",
                "description": "How eno.vn takes this payment. Nothing here needs setting up by a platform.",
                "properties": {
                    "currency": says("VND", "Amounts are whole đồng."),
                    "network": says("NAPAS 247", "The interbank transfer network the VietQR code uses."),
                    "hosted_by": says("business", "eno.vn shows the code on its own page, at the checkout's continue_url."),
                    "confirmation": says("manual", "eno.vn confirms the transfer by hand; the checkout is completed only then."),
                    "item_id_prefix": says("ad:", "Only items whose id starts with this are paid this way: ads on eno.vn. Goods are paid to their seller directly."),
                },
            },
            VIETQR_INSTRUMENT: {
                "title": "VietQR transfer",
                "description": "Says the buyer will pay by VietQR at continue_url. It carries no credential.",
                "allOf": [
                    { "$ref": format!("{UCP}/common/types/payment_instrument.json") },
                    {
                        "type": "object",
                        "properties": { "type": { "const": VIETQR_INSTRUMENT }, "handler_id": { "const": VIETQR_HANDLER_ID } },
                        "not": { "required": ["credential"] },
                    },
                ],
            },
            VIETQR_HANDLER: {
                "payment_instrument": { "$ref": format!("#/$defs/{VIETQR_INSTRUMENT}") },
                "platform_schema": variant("platform_schema", "Platform"),
                "business_schema": variant("business_schema", "Business"),
                "response_schema": variant("response_schema", "Response"),
            },
        },
    })
}

/// The spec that the handler's entry points at, for people, in markdown.
#[must_use]
pub fn vietqr_spec(site: &Site) -> String {
    let issuer = &site.issuer;
    format!(
        r#"# VietQR payment handler for UCP: `{VIETQR_HANDLER}`

Version {VIETQR_VERSION}, for UCP 2026-08-25. Schema: {issuer}{VIETQR_SCHEMA_PATH}

eno.vn takes this payment for its own product only: an ad on a listing. Goods on eno.vn are paid to their seller directly and have no checkout here.

## Who takes part

- **Business:** eno.vn. It shows the VietQR code and confirms the transfer.
- **Platform:** the agent or app that opens the checkout. It needs no account, key or agreement.
- **Buyer:** the shop that owns the listing. It signs in on eno.vn and pays from any Vietnamese banking app.

## How a payment runs

1. Create a checkout. It answers `requires_escalation` with a `continue_url` on eno.vn.
2. Send the buyer to `continue_url`. They sign in, press Pay and scan the VietQR code.
3. eno.vn confirms the transfer by hand. This can take time after the buyer has paid.
4. Get the checkout again. It is `completed` once the transfer is confirmed, and the ad starts then.

A platform does not have to list this handler in its own profile: the whole payment happens on eno.vn, so any platform that can open `continue_url` supports it. eno.vn lists the handler in a checkout's answer only while that checkout can be paid.

## What a platform sends

Nothing is needed. On Complete, `payment` may be empty or hold one instrument:

```json
{{ "payment": {{ "instruments": [{{ "id": "pay_1", "handler_id": "{VIETQR_HANDLER_ID}", "type": "{VIETQR_INSTRUMENT}" }}] }} }}
```

Complete does not take the money: while the transfer is not confirmed it answers `requires_escalation` with the same `continue_url`. Never send a card, a token or any other credential.

The API never returns the QR code or the bank account. Both are only on the signed-in page.

## When something goes wrong

| What happened | What the checkout says |
| --- | --- |
| The instrument has a credential, names another handler, or there is more than one | `payment_failed`, `requires_buyer_input`: send the buyer to `continue_url` |
| The transfer has not arrived or is not confirmed yet | `buyer_handoff`, `requires_buyer_input`: the code is still at `continue_url` |
| The order lapsed or the shop cancelled it | `buyer_handoff`, `requires_buyer_input`: money already sent is still matched by hand; otherwise start a new checkout |
| It was paid, but the listing is gone | `buyer_handoff`, `requires_buyer_review`: eno.vn refunds the transfer by hand |

## What ties a payment to its checkout

Each order has its own transfer reference and exact amount inside the VietQR code. eno.vn matches the transfer to the order by that reference.

## Currency

VND, in whole đồng.
"#
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use eno_core::cx::Config;
    use js_compat::json;

    use super::*;

    /// Every line was calculated by the TypeScript: `oracle/pure.ts`.
    #[test]
    fn as_in_typescript() {
        let cases = include_str!("../tests/fixtures/shared-lib_ucp-2-pure.jsonl");
        let mut seen = 0;
        for line in cases.lines() {
            let case: Value = json::parse(line).unwrap();
            let (of, want) = (&case[1], &case[2]);
            match case[0].as_str().unwrap() {
                "texts" => {
                    let url = of.as_str().unwrap().to_owned();
                    let config = Config::new([("NEXT_PUBLIC_APP_URL".to_owned(), url)]);
                    let site = Site::from_config(&config);
                    let got = [
                        vietqr_spec(&site),
                        json::stringify(&vietqr_schema(&site)).unwrap(),
                        json::stringify(&vietqr_profile_handlers(&site)).unwrap(),
                        json::stringify(&vietqr_checkout_handlers()).unwrap(),
                    ];
                    assert_eq!(json!(got), *want, "{of}");
                }
                // `no body`: the request had none.
                kind @ ("no body" | "refusal") => {
                    let got = payment_refusal((kind == "refusal").then_some(of));
                    let got = got.map_or(Value::Null, |r| json!([r.path, r.content]));
                    assert_eq!(got, *want, "{line}");
                }
                // For `ucp_checkout_tests.rs`.
                _ => continue,
            }
            seen += 1;
        }
        assert!(seen > 60, "{seen}");
    }
}
