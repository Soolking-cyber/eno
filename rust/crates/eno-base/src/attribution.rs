//! `src/lib/attribution.ts`; unit `shared:lib#6`, note `shared-lib-6.md`.
//!
//! The channel that first brought a visitor, from the cookie the browser writes when Analytics is allowed. Capturing it stays in
//! TypeScript.

#![warn(unused, clippy::all, clippy::todo)]

use js_compat::{json, text::trim_start, url::decode_component, value::truthy};
use serde_json::Value;

const COOKIE: &str = "eno_attr";

/// A cookie with a broken `%` escape, where a reader must tell it from none: Meta's cookies in `eno_core::meta_capi`.
#[derive(Clone, Debug)]
pub struct BadEscape {}

/// As the cookie has it: nobody checks types or lengths. `None` is a key that is missing, which is not the same as null.
#[derive(Clone, Debug, PartialEq)]
pub struct Attribution {
    pub source: Value,
    pub medium: Value,
    pub campaign: Option<Value>,
    pub referrer: Option<Value>,
    pub landing_at: Option<Value>,
}

/// From a request's `Cookie` header. A value that cannot be read counts as none.
///
/// ⚠️ It does not check the consent: the caller asks `server_consent(headers).a` first, because the cookie can outlive a withdrawal.
#[must_use]
pub fn parse_attribution_cookie(cookie: Option<&str>) -> Option<Attribution> {
    let mut o = json::parse(&decode_component(raw_cookie(cookie?)?)?).ok()?;
    let fields = o.as_object_mut()?;
    let mut take = |key: &str| fields.remove(key);
    let source = take("s").filter(|v| truthy(Some(v)))?;
    Some(Attribution {
        source,
        medium: take("m")
            .filter(|v| truthy(Some(v)))
            .unwrap_or_else(|| "none".into()),
        campaign: take("c"),
        referrer: take("r"),
        landing_at: take("t"),
    })
}

/// `/(?:^|;\s*)eno_attr=([^;]+)/`: the first of that name that is not empty.
fn raw_cookie(header: &str) -> Option<&str> {
    header.split(';').enumerate().find_map(|(place, part)| {
        let part = if place == 0 { part } else { trim_start(part) };
        let value = part.strip_prefix(COOKIE)?.strip_prefix('=')?;
        (!value.is_empty()).then_some(value)
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn answers_as_typescript() {
        let name = "shared-lib-6-attribution.jsonl";
        let n = crate::attr_match::tests::recorded(name, |_, given| {
            let Some(a) = parse_attribution_cookie(given.as_str()) else {
                return Value::Null;
            };
            let mut out = json!({ "source": a.source, "medium": a.medium });
            let rest = [
                ("campaign", a.campaign),
                ("referrer", a.referrer),
                ("landingAt", a.landing_at),
            ];
            for (key, value) in rest {
                if let Some(value) = value {
                    out[key] = value;
                }
            }
            out
        });
        assert!(n >= 200, "{n}");
    }
}
