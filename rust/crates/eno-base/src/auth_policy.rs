//! `src/lib/auth-policy.ts`; unit `shared:lib#6`, note `shared-lib-6.md`.
//!
//! What a new account must do before it is a full account.

#![warn(unused, clippy::all, clippy::todo)]

/// ⛔ Turning it on sends every account without a phone through the step at its next sign-in, old ones too.
pub const SIGNUP_REQUIRES_PHONE: bool = false;

/// ⛔ Phone sign-in is off, and the texts that would offer it ask this constant.
pub const PHONE_OTP_ENABLED: bool = false;

/// `PHONE_SIGNIN_OFF_SINCE`: 2026-08-18T00:00:00Z. Every phone confirmed before came through eno's own code.
const PHONE_SIGNIN_OFF_SINCE_MS: f64 = 1_787_011_200_000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnboardingStep {
    AccountType,
    Phone,
}

/// `OnboardingState`: what an account has answered. An empty text is no answer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OnboardingState {
    pub account_type: Option<String>,
    pub phone: Option<String>,
}

/// The step that is still open. None too for somebody unknown: a step is never asserted without knowing.
#[must_use]
pub fn pending_onboarding_step(p: Option<&OnboardingState>) -> Option<OnboardingStep> {
    let open = |answer: &Option<String>| answer.as_deref().unwrap_or_default().is_empty();
    let p = p?;
    if open(&p.account_type) {
        Some(OnboardingStep::AccountType)
    } else if SIGNUP_REQUIRES_PHONE && open(&p.phone) {
        Some(OnboardingStep::Phone)
    } else {
        None
    }
}

/// May the auth server's `phone_confirmed_at` be taken as proof that the account controls the number?
///
/// ⛔ Only while eno sends the codes itself, or for a time before that ended: a confirmed phone hands a guest's shop over for good. A
/// time that js-compat cannot read is no proof.
#[must_use]
pub fn phone_confirmation_trusted(confirmed_at: Option<&str>) -> bool {
    let Some(at) = confirmed_at.filter(|at| !at.is_empty()) else {
        return false;
    };
    PHONE_OTP_ENABLED || js_compat::date::parse(at).is_ok_and(|t| t < PHONE_SIGNIN_OFF_SINCE_MS)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn answers_as_typescript() {
        let name = "shared-lib-6-policy.jsonl";
        let n = crate::attr_match::tests::recorded(name, |name, given| {
            let text = |v: &Value| v.as_str().map(str::to_owned);
            if name == "trusted" {
                return json!(phone_confirmation_trusted(given.as_str()));
            }
            let state = given.as_object().map(|p| OnboardingState {
                account_type: text(&p["accountType"]),
                phone: text(&p["phone"]),
            });
            match pending_onboarding_step(state.as_ref()) {
                None => Value::Null,
                Some(OnboardingStep::AccountType) => json!("account-type"),
                Some(OnboardingStep::Phone) => json!("phone"),
            }
        });
        assert!(n >= 40, "{n}");
    }

    /// The one-way door of the switches: TypeScript and Rust turn them together.
    #[test]
    fn the_switches_are_typescripts() {
        let lists: Value =
            serde_json::from_str(include_str!("../../../contract/small-lists.json")).unwrap();
        let ours = json!({ "signupRequiresPhone": SIGNUP_REQUIRES_PHONE, "phoneOtpEnabled": PHONE_OTP_ENABLED });
        assert_eq!(lists["authPolicy"], ours);
    }
}
