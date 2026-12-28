//! `src/lib/tax-lookup.ts`; unit `shared:lib#56`, note `shared-lib-56.md`.
//!
//! The VietQR soft check of a tax code. Never a gate: the answer is only facts for the badge. "Not known to the registry"
//! ([`TaxLookup::NotFound`]) is never the same as "could not look" (`None`).

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use eno_fetch::{Bounds, Call, Fetch};
use js_compat::{
    text::{trim, utf16_len},
    url::encode_component,
};
use serde::Serialize;
use serde_json::Value;

use crate::fold::fold;

const API: &str = "https://api.vietqr.io/v2/business/";

const ACTIVE_STATUS: &str = "NNT đang hoạt động";

/// 12 s for head and body, as in TypeScript. TypeScript reads an answer of any size.
const BOUNDS: Bounds = Bounds::new(Duration::from_secs(12), 64 * 1024);

#[derive(Clone, Debug, PartialEq)]
pub enum TaxLookup {
    Found {
        registered_name: Option<String>,
        active: bool,
    },
    NotFound,
}

/// `lookupTaxCode`. `None`: nothing to store (no answer in time, a refusal, a malformed answer). `http` is [`Fetch::public`].
pub async fn lookup_tax_code(http: &Fetch, mst: &str) -> Option<TaxLookup> {
    lookup_at(http, API, mst).await
}

async fn lookup_at(http: &Fetch, api: &str, mst: &str) -> Option<TaxLookup> {
    let call =
        Call::get(format!("{api}{}", encode_component(mst))).header("accept", "application/json");
    let reply = http.send(call, BOUNDS).await.ok()?;
    if !reply.ok() {
        return None;
    }
    classify(&reply.json().await.ok()?)
}

/// What a 2xx body says. A `code` that is no string is a malformed answer, not a refusal.
fn classify(body: &Value) -> Option<TaxLookup> {
    let code = body.get("code")?.as_str()?;
    let data = body.get("data");
    // `!body.data`
    let none = match data {
        None | Some(Value::Null) => true,
        Some(Value::Bool(b)) => !b,
        Some(Value::Number(n)) => n.as_f64() == Some(0.0),
        Some(Value::String(s)) => s.is_empty(),
        Some(Value::Array(_) | Value::Object(_)) => false,
    };
    let Some(data) = data.filter(|_| code == "00" && !none) else {
        return Some(TaxLookup::NotFound);
    };
    let text = |key: &str| data.get(key).and_then(Value::as_str);
    Some(TaxLookup::Found {
        // A name that is no string reads as none.
        registered_name: text("name").map(str::to_owned),
        active: text("status") == Some(ACTIVE_STATUS),
    })
}

/// The facts of a `Seller` row that the verdict reads.
#[derive(Clone, Debug)]
pub struct TaxFacts<'a> {
    pub tax_code: Option<&'a str>,
    /// `taxCheckedAt` in epoch milliseconds; NaN for a text that is no date, `None` for `null` and `''`.
    pub checked_at_ms: Option<f64>,
    pub registered_name: Option<&'a str>,
    pub active: Option<bool>,
    pub legal_name: Option<&'a str>,
    pub name: &'a str,
}

/// `TAX_FACTS_TTL_MS`: facts older than 180 days read as unchecked, and the next save looks again.
pub const TAX_FACTS_TTL_MS: i64 = 15_552_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TaxVerdict {
    Verified,
    Mismatch,
    Inactive,
    NotFound,
    Unchecked,
}

/// `taxVerdict`, derived at read time. `now_ms` is `Date.now()`.
#[must_use]
pub fn tax_verdict(s: &TaxFacts<'_>, now_ms: f64) -> TaxVerdict {
    let present = |text: Option<&str>| text.is_some_and(|t| !t.is_empty());
    let Some(checked) = s.checked_at_ms.filter(|_| present(s.tax_code)) else {
        return TaxVerdict::Unchecked;
    };
    #[allow(clippy::cast_precision_loss)]
    let ttl = TAX_FACTS_TTL_MS as f64;
    // NaN is not older, as in JavaScript.
    if now_ms - checked > ttl {
        return TaxVerdict::Unchecked;
    }
    if s.active == Some(false) && !present(s.registered_name) {
        return TaxVerdict::NotFound;
    }
    if s.active != Some(true) {
        return TaxVerdict::Inactive;
    }
    let registered = fold(s.registered_name.unwrap_or(""));
    let claimed = fold(s.legal_name.filter(|n| !n.is_empty()).unwrap_or(s.name));
    let (registered, claimed) = (trim(&registered), trim(&claimed));
    if registered.is_empty() || claimed.is_empty() {
        return TaxVerdict::Mismatch;
    }
    let contained = (registered.contains(claimed) || claimed.contains(registered))
        && utf16_len(registered).min(utf16_len(claimed)) >= 8;
    if registered == claimed || contained {
        TaxVerdict::Verified
    } else {
        TaxVerdict::Mismatch
    }
}

#[cfg(test)]
#[path = "tax_lookup_tests.rs"]
mod tests;
