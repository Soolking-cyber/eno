//! `src/lib/compliance/account-state.ts`; unit `shared:lib/compliance#1`, note `shared-lib_compliance-1.md`.
//!
//! Not ported, nothing on the server calls them: `canSelfRetry`, `canBrowse`, `shouldNudge` and its constants.
#![warn(unused, clippy::all, clippy::todo)]

/// `Profile.verificationStatus`
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VerificationStatus {
    Unverified,
    Pending,
    Verified,
    Rejected,
    Expired,
    Revoked,
}

impl VerificationStatus {
    pub const ALL: [Self; 6] = [
        Self::Unverified,
        Self::Pending,
        Self::Verified,
        Self::Rejected,
        Self::Expired,
        Self::Revoked,
    ];

    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.as_str() == value)
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unverified => "unverified",
            Self::Pending => "pending",
            Self::Verified => "verified",
            Self::Rejected => "rejected",
            Self::Expired => "expired",
            Self::Revoked => "revoked",
        }
    }

    /// `ACCOUNT_STATE`: what the account is told.
    #[must_use]
    pub const fn account_state(self) -> &'static str {
        match self {
            Self::Unverified => "PENDING_VERIFICATION",
            Self::Pending => "VERIFICATION_SUBMITTED",
            Self::Verified => "VERIFIED_SELLER",
            Self::Rejected => "VERIFICATION_REJECTED",
            Self::Expired => "VERIFICATION_EXPIRED",
            Self::Revoked => "ACCOUNT_SUSPENDED",
        }
    }

    #[must_use]
    pub const fn can_publish(self) -> bool {
        matches!(self, Self::Verified)
    }

    #[must_use]
    pub const fn can_message(self) -> bool {
        !matches!(self, Self::Revoked)
    }

    #[must_use]
    pub const fn can_transition(self, to: Self) -> bool {
        match self {
            Self::Unverified => matches!(to, Self::Pending),
            Self::Pending => matches!(to, Self::Verified | Self::Rejected | Self::Expired),
            Self::Rejected => matches!(to, Self::Pending | Self::Expired | Self::Revoked),
            Self::Verified => matches!(to, Self::Expired | Self::Revoked),
            Self::Expired => matches!(to, Self::Pending | Self::Verified | Self::Revoked),
            Self::Revoked => false,
        }
    }
}

/// The gate is on: `IDENTITY_GATE_ENFORCED` is `1`. The marketplace, the only edition there is, asks for an identity.
#[must_use]
pub fn identity_gate_enforced(switch: Option<&str>) -> bool {
    switch == Some("1")
}

/// # Errors
/// The text TypeScript throws, for a step that is not allowed.
pub fn assert_transition(from: VerificationStatus, to: VerificationStatus) -> Result<(), String> {
    if from.can_transition(to) {
        return Ok(());
    }
    Err(format!(
        "illegal verification transition: {} → {}",
        from.as_str(),
        to.as_str()
    ))
}

#[cfg(test)]
#[path = "compliance_account_state_tests.rs"]
mod state_tests;

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::compliance_legal_amendment as amendment;
    use crate::compliance_legal_amendment::LegalAmendment;
    use crate::compliance_legal_basis as basis;
    use serde_json::{Value, json};

    fn status(value: &Value) -> VerificationStatus {
        VerificationStatus::parse(value.as_str().unwrap()).unwrap()
    }

    /// The three files of dates and states, as TypeScript answers.
    #[test]
    fn as_typescript() {
        let mut n = 0;
        let kept = include_str!("../tests/fixtures/shared-lib-3-compliance.jsonl");
        for line in crate::affiliate_commission::tests::cases("compliance", kept) {
            let case: Value = serde_json::from_value(line.clone()).unwrap();
            let (a, b) = (&case["a"], &case["b"]);
            let text = |value: &Value| value.as_str().unwrap_or("").to_owned();
            let leaked = |value: &Value| -> &'static str { text(value).leak() };
            let or_error =
                |r: Result<String, amendment::NotIso>| r.unwrap_or_else(|e| e.to_string());
            let got = match case["f"].as_str().unwrap() {
                "status" => {
                    let a = status(a);
                    json!([a.account_state(), a.can_publish(), a.can_message()])
                }
                "step" => json!(assert_transition(status(a), status(b)).err()),
                "gate" => json!(identity_gate_enforced(a.as_str())),
                "date" => json!([
                    or_error(amendment::date_vi(&text(a))),
                    or_error(amendment::date_en(&text(a)))
                ]),
                "between" => match amendment::days_between(&text(a), &text(b)) {
                    Ok(days) => json!(days),
                    Err(error) => json!(error.to_string()),
                },
                "problem" => json!(amendment::amendment_dates_problem(&LegalAmendment {
                    published: leaked(a),
                    in_force: leaked(b),
                    immediate: case["now"] == true,
                })),
                "amended" => json!(
                    [
                        amendment::LEGAL_AMENDMENT,
                        amendment::REGULATIONS_AMENDMENT,
                        amendment::PROHIBITED_AMENDMENT
                    ]
                    .map(|a| amendment::amended_dates(&a).unwrap())
                ),
                "key" => json!(basis::is_legal_basis_key(&text(a))),
                "basis" => {
                    let all = basis::LegalBasisKey::ALL;
                    let mut out: Vec<Value> =
                        all.map(|k| json!([k.as_str(), k.instrument()])).into();
                    out.push(json!(basis::ADVERTISING_LAW));
                    json!(out)
                }
                "deadline" => json!(basis::vneid_link_deadline_for(a.as_i64().unwrap())),
                other => unreachable!("{other}"),
            };
            assert_eq!(got, case["out"], "{line}");
            n += 1;
        }
        assert!(n > 150, "{n}");
        assert_eq!(VerificationStatus::parse("nobody"), None);
    }
}
