//! `src/lib/apple-signin.ts`; unit `shared:lib#6`, note `shared-lib-6.md`.
//!
//! What the server needs of it: the rollout flag, and the marks of an identity that came from Apple. What may show in a browser or an
//! app is decided there and stays in TypeScript, as does the check of the flag at build time.

#![warn(unused, clippy::all, clippy::todo)]

use js_compat::text::{to_lower_case, trim};
use serde_json::Value;

/// `NEXT_PUBLIC_APPLE_SIGNIN`, a comma list. It must be the one the Next build had, or pages and routes disagree.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AppleFlag {
    pub ios: bool,
    pub web_test: bool,
    pub web: bool,
}

impl AppleFlag {
    /// `parseAppleSignInFlag`: a word it does not know is ignored.
    #[must_use]
    pub fn parse(raw: Option<&str>) -> Self {
        let mut flag = Self::default();
        for token in raw.unwrap_or_default().split(',') {
            match to_lower_case(trim(token)).as_str() {
                "ios" => flag.ios = true,
                "web-test" => flag.web_test = true,
                "web" => flag.web = true,
                _ => {}
            }
        }
        flag
    }

    /// `appleFlagSet`
    #[must_use]
    pub fn any(self) -> bool {
        self.ios || self.web_test || self.web
    }
}

/// The domains of "Hide My Email".
const RELAY_DOMAINS: [&str; 2] = ["privaterelay.appleid.com", "private.icloud.com"];

#[must_use]
pub fn is_apple_relay_email(email: Option<&str>) -> bool {
    let domain = email.and_then(|email| email.rsplit_once('@'));
    domain.is_some_and(|(_, domain)| RELAY_DOMAINS.contains(&&*to_lower_case(trim(domain))))
}

/// Whether the account has an Apple identity.
///
/// ⛔ In any case of letters: the auth server keeps a provider as the sign-in request spelled it. Read strictly, `Apple` would count as
/// not linked, and its shared address would go to Meta.
#[must_use]
pub fn is_apple_linked(app_metadata: Option<&Value>) -> bool {
    let Some(Value::Object(claims)) = app_metadata else {
        return false;
    };
    let is_apple = |v: &Value| {
        v.as_str()
            .is_some_and(|p| to_lower_case(trim(p)) == "apple")
    };
    let providers = claims.get("providers").and_then(Value::as_array);
    claims.get("provider").is_some_and(is_apple)
        || providers.is_some_and(|list| list.iter().any(is_apple))
}

/// Apple's own page on removing an app from "Sign in with Apple", in the reader's language.
#[must_use]
pub fn apple_support_url(lang: Option<&str>) -> &'static str {
    if to_lower_case(lang.unwrap_or_default()).starts_with("vi") {
        "https://support.apple.com/vi-vn/102571"
    } else {
        "https://support.apple.com/en-us/102571"
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn answers_as_typescript() {
        let n = crate::attr_match::tests::recorded("shared-lib-6-apple.jsonl", |name, given| {
            let text = given.as_str();
            match name {
                "flag" => {
                    let flag = AppleFlag::parse(text);
                    json!([flag.ios, flag.web_test, flag.web, flag.any()])
                }
                "relay" => json!(is_apple_relay_email(text)),
                "linked" => json!(is_apple_linked(Some(given))),
                "support" => json!(apple_support_url(text)),
                _ => Value::Null,
            }
        });
        assert!(n >= 200, "{n}");
        assert!(!is_apple_linked(None));
    }
}
