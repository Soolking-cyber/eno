//! `src/lib/app-review-gates.ts`; unit `shared:lib#5`, note `shared-lib-5.md`.
//!
//! The switches the owner sets for the app stores' reviews, and which app a user agent is. What only a browser can ask (is this page in
//! the app's sheet, does the bridge say iOS) is not here.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use crate::consent_value::is_native_ua;
use js_compat::text;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gate {
    IosHideGoogle,
    IosHideWallet,
    AppSigninTidy,
    AppNoGtm,
    SiteBrandCopy,
    UgcSafety,
    AppAiNotice,
    IosHideVisa,
    IosHideKyc,
}

impl Gate {
    /// `APP_REVIEW_GATES`, in its order.
    pub const ALL: [Self; 9] = [
        Self::IosHideGoogle,
        Self::IosHideWallet,
        Self::AppSigninTidy,
        Self::AppNoGtm,
        Self::SiteBrandCopy,
        Self::UgcSafety,
        Self::AppAiNotice,
        Self::IosHideVisa,
        Self::IosHideKyc,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::IosHideGoogle => "ios-hide-google",
            Self::IosHideWallet => "ios-hide-wallet",
            Self::AppSigninTidy => "app-signin-tidy",
            Self::AppNoGtm => "app-no-gtm",
            Self::SiteBrandCopy => "site-brand-copy",
            Self::UgcSafety => "ugc-safety",
            Self::AppAiNotice => "app-ai-notice",
            Self::IosHideVisa => "ios-hide-visa",
            Self::IosHideKyc => "ios-hide-kyc",
        }
    }

    fn named(token: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|gate| gate.as_str() == token)
    }
}

fn tokens(raw: &str) -> impl Iterator<Item = String> {
    raw.split(',')
        .map(|token| text::to_lower_case(text::trim(token)))
}

/// The gates that are on: `NEXT_PUBLIC_APP_REVIEW_GATES`, read once at the start. ⚠️ Next has the value from its build, so both must be
/// given the same.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gates(Vec<Gate>);

impl Gates {
    /// Names separated by commas; one that names no gate turns nothing on.
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        let on: Vec<Gate> = tokens(raw).filter_map(|t| Gate::named(&t)).collect();
        Self(on)
    }

    #[must_use]
    pub fn on(&self, gate: Gate) -> bool {
        self.0.contains(&gate)
    }
}

/// What names no gate. The Next build stops at one, so that a typing error does not leave a gate open.
#[must_use]
pub fn unknown_gates(raw: &str) -> Vec<String> {
    tokens(raw)
        .filter(|token| !token.is_empty() && Gate::named(token).is_none())
        .collect()
}

/// One of the apps, whichever.
#[must_use]
pub fn is_native_app_ua(ua: Option<&str>) -> bool {
    ua.is_some_and(is_native_ua)
}

/// The app on iOS. Not a question of the device: on a Mac the same app says `Macintosh`, and only the Android app names Android.
#[must_use]
pub fn is_ios_app_user_agent(ua: Option<&str>) -> bool {
    ua.is_some_and(|ua| {
        ua.contains("EnoNativeApp/") && !ua.to_ascii_lowercase().contains("android")
    })
}

/// An app that was built with the voice guide: only such a one says so.
#[must_use]
pub fn is_native_voice_user_agent(ua: Option<&str>) -> bool {
    let word = |ua: &str, word: &str, next: fn(Option<char>) -> bool| {
        ua.match_indices(word).any(|(at, _)| {
            let before = ua[..at].chars().next_back();
            let inside = before.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
            !inside && next(ua[at + word.len()..].chars().next())
        })
    };
    ua.is_some_and(|ua| {
        word(ua, "EnoNativeApp/", |_| true)
            && word(ua, "EnoVoice/", |c| c.is_some_and(|c| c.is_ascii_digit()))
    })
}

/// The name a sentence gives the site.
#[must_use]
pub fn brand_for_copy<'a>(g: &Gates, site: &'a str) -> &'a str {
    if g.on(Gate::SiteBrandCopy) {
        site
    } else {
        "eno.vn"
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde::Deserialize;
    use serde_json::Value;

    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Case {
        List {
            raw: String,
            on: Vec<String>,
            unknown: Vec<String>,
            brand: String,
        },
        Agent {
            ua: Option<String>,
            native: bool,
            ios: bool,
            voice: bool,
        },
    }

    /// Recorded by `w/shared-lib-5/oracle/pure.ts`.
    #[test]
    fn as_the_typescript_reads_lists_and_agents() {
        let (mut lists, mut agents) = (0, 0);
        for line in include_str!("../tests/fixtures/shared-lib-5-gates.jsonl").lines() {
            match serde_json::from_str::<Case>(line).unwrap() {
                Case::List {
                    raw,
                    on,
                    unknown,
                    brand,
                } => {
                    let gates = Gates::parse(&raw);
                    let ours: Vec<&str> = Gate::ALL
                        .into_iter()
                        .filter(|gate| gates.on(*gate))
                        .map(Gate::as_str)
                        .collect();
                    assert_eq!(ours, on, "{line}");
                    assert_eq!(unknown_gates(&raw), unknown, "{line}");
                    assert_eq!(brand_for_copy(&gates, "eno.forum"), brand, "{line}");
                    lists += 1;
                }
                Case::Agent {
                    ua,
                    native,
                    ios,
                    voice,
                } => {
                    let ua = ua.as_deref();
                    assert_eq!(is_native_app_ua(ua), native, "{line}");
                    assert_eq!(is_ios_app_user_agent(ua), ios, "{line}");
                    assert_eq!(is_native_voice_user_agent(ua), voice, "{line}");
                    agents += 1;
                }
            }
        }
        assert!(lists > 40 && agents > 60, "{lists} {agents}");
    }

    #[test]
    fn the_gates_are_the_contract_s() {
        let guard: Value =
            serde_json::from_str(include_str!("../../../contract/guard.json")).unwrap();
        let ours = Gate::ALL.map(Gate::as_str);
        assert_eq!(
            serde_json::to_value(ours).unwrap(),
            guard["iosGates"]["known"]
        );
    }
}
