//! `src/lib/ios-hide-visa.ts`; unit `shared:lib#23`, note `shared-lib-23.md`.
//!
//! `iosHideVisaClient` runs in the browser only and is not ported.

use crate::app_review_gates::{Gate, Gates, is_ios_app_user_agent};

/// The refusal code the backstop answers with.
pub const IOS_APP_UNAVAILABLE: &str = "ios_app_unavailable";

/// The gate is on and the request comes from the iOS app.
pub fn ios_hide_visa_for(gates: &Gates, ua: Option<&str>) -> bool {
    gates.on(Gate::IosHideVisa) && is_ios_app_user_agent(ua)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    /// `fixtures/shared-lib-23-ios.json`: the TypeScript's answer with each value of the gate list.
    #[test]
    fn the_same_answers_as_typescript() {
        #[derive(serde::Deserialize)]
        struct Case {
            gates: String,
            ua: Option<String>,
            answer: bool,
        }
        let cases: Vec<Case> =
            serde_json::from_str(include_str!("../tests/fixtures/shared-lib-23-ios.json")).unwrap();
        for case in cases {
            let gates = Gates::parse(&case.gates);
            assert_eq!(
                ios_hide_visa_for(&gates, case.ua.as_deref()),
                case.answer,
                "{:?} {:?}",
                case.gates,
                case.ua
            );
        }
    }
}
