//! `src/lib/business-verification.ts`: the "Business verified" badge. Two checks stand behind it, the tax register and a person who read
//! the documents.
//!
//! ⛔ The badge is worked out at every read and never stored. An approval stores the hash of the identity it approved, and the badge shows
//! only while the seller's present identity has that hash. So a new name or tax code takes it away without a write.
//!
//! Not ported, for want of a caller: `nameMatchesLegal`.

#![warn(unused, clippy::all, clippy::todo)]

use eno_db::DbTime;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    fold::fold,
    tax_lookup::{TaxFacts, TaxVerdict, tax_verdict},
    trust_math::DAY_MS,
};

/// How long an approval holds.
pub const VERIFICATION_VALIDITY_MS: i64 = 365 * DAY_MS;
/// How long the documents of a decided case are kept.
pub const VERIFICATION_DOC_RETENTION_MS: i64 = 30 * DAY_MS;
/// The version of the words a seller consents to.
pub const VERIFICATION_CONSENT_VERSION: &str = "1";

/// `SellerVerification.status`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaseStatus {
    Draft,
    Pending,
    Approved,
    Rejected,
}

impl CaseStatus {
    #[must_use]
    pub fn parse(status: &str) -> Option<Self> {
        match status {
            "draft" => Some(Self::Draft),
            "pending" => Some(Self::Pending),
            "approved" => Some(Self::Approved),
            "rejected" => Some(Self::Rejected),
            _ => None,
        }
    }
}

/// What must not change after an approval. The name is in it: a shop renamed after a brand loses the badge.
#[derive(Clone, PartialEq, Serialize, Deserialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct SellerIdentity {
    pub name: String,
    pub legal_name: Option<String>,
    pub legal_address: Option<String>,
    pub id_number: Option<String>,
    pub tax_code: Option<String>,
}

/// It names a person: that may not reach a log.
impl std::fmt::Debug for SellerIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SellerIdentity").finish_non_exhaustive()
    }
}

/// The columns of `Seller` the badge is made of (`VERIFICATION_FACTS_SELECT`). A query that forgets one of them fails; it never gives a
/// badge.
#[derive(Clone, PartialEq, sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
pub struct VerificationFacts {
    #[sqlx(flatten)]
    pub identity: SellerIdentity,
    pub tax_checked_at: Option<DbTime>,
    pub tax_registered_name: Option<String>,
    pub tax_active: Option<bool>,
    pub verified_identity_hash: Option<String>,
    pub verified_until: Option<DbTime>,
}

impl std::fmt::Debug for VerificationFacts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VerificationFacts").finish_non_exhaustive()
    }
}

impl VerificationFacts {
    #[allow(clippy::cast_precision_loss)]
    fn tax_verdict(&self, now: DbTime) -> TaxVerdict {
        let facts = TaxFacts {
            tax_code: self.identity.tax_code.as_deref(),
            checked_at_ms: self.tax_checked_at.map(|at| at.millis() as f64),
            registered_name: self.tax_registered_name.as_deref(),
            active: self.tax_active,
            legal_name: self.identity.legal_name.as_deref(),
            name: &self.identity.name,
        };
        tax_verdict(&facts, now.millis() as f64)
    }
}

/// What the seller is shown. An approval that ran out is `Expired` here, while the public page has just no badge.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerificationView {
    Unverified,
    Pending,
    Verified,
    /// The time is over, or the identity has changed.
    Expired,
    Rejected,
    /// The tax register does not confirm the seller yet.
    ChangesNeeded,
}

/// The fingerprint of an identity, stored in `Seller.verifiedIdentityHash`. Other accents and capitals are no change.
#[must_use]
pub fn seller_identity_hash(s: &SellerIdentity) -> String {
    let text = |value: &Option<String>| fold(value.as_deref().unwrap_or_default());
    let only = |value: &Option<String>, keep: fn(&char) -> bool| {
        let value = value.as_deref().unwrap_or_default();
        value.chars().filter(keep).collect::<String>()
    };
    let parts = [
        fold(&s.name),
        text(&s.legal_name),
        text(&s.legal_address),
        only(&s.id_number, char::is_ascii_digit),
        only(&s.tax_code, |c| c.is_ascii_digit() || *c == '-'),
    ];
    Sha256::digest(parts.join("␟"))
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Whether the badge shows now: the approved identity is still the present one, the approval has not run out, and the tax register
/// confirms the seller.
#[must_use]
pub fn is_business_verified(f: &VerificationFacts, now: DbTime) -> bool {
    f.verified_until.is_some_and(|until| until > now)
        && f.verified_identity_hash
            .as_ref()
            .is_some_and(|hash| *hash == seller_identity_hash(&f.identity))
        && f.tax_verdict(now) == TaxVerdict::Verified
}

#[must_use]
pub fn verification_view(
    f: &VerificationFacts,
    latest: Option<CaseStatus>,
    now: DbTime,
) -> VerificationView {
    let some = |value: &Option<String>| value.as_ref().is_some_and(|value| !value.is_empty());
    if is_business_verified(f, now) {
        VerificationView::Verified
    } else if latest == Some(CaseStatus::Pending) {
        VerificationView::Pending
    } else if some(&f.verified_identity_hash) {
        VerificationView::Expired
    } else if latest == Some(CaseStatus::Rejected) {
        VerificationView::Rejected
    } else if some(&f.identity.tax_code) && f.tax_verdict(now) != TaxVerdict::Verified {
        VerificationView::ChangesNeeded
    } else {
        VerificationView::Unverified
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::Value;

    use super::*;
    use crate::category_pages::tests::recorded;

    const BADGE: &str = include_str!("../tests/fixtures/shared-lib-7-badge.jsonl");

    struct Case {
        facts: VerificationFacts,
        latest: Option<CaseStatus>,
        hash: String,
        badge: bool,
        view: VerificationView,
    }

    fn cases() -> (DbTime, Vec<Case>) {
        let mut lines: Vec<Value> = recorded("badge", BADGE);
        let now = DbTime::from_millis(lines.remove(0).as_i64().unwrap()).unwrap();
        let read = |line: Value| {
            let f = &line[0];
            let time = |name: &str| {
                let ms = js_compat::date::parse(f[name].as_str()?).unwrap();
                #[allow(clippy::cast_possible_truncation)]
                DbTime::from_millis(ms as i64)
            };
            let text = |name: &str| f[name].as_str().map(str::to_owned);
            Case {
                facts: VerificationFacts {
                    identity: serde_json::from_value(f.clone()).unwrap(),
                    tax_checked_at: time("taxCheckedAt"),
                    tax_registered_name: text("taxRegisteredName"),
                    tax_active: f["taxActive"].as_bool(),
                    verified_identity_hash: text("verifiedIdentityHash"),
                    verified_until: time("verifiedUntil"),
                },
                latest: line[1].as_str().map(|s| CaseStatus::parse(s).unwrap()),
                hash: line[2].as_str().unwrap().to_owned(),
                badge: line[3].as_bool().unwrap(),
                view: serde_json::from_value(line[4].clone()).unwrap(),
            }
        };
        (now, lines.into_iter().map(read).collect())
    }

    #[test]
    fn hashes_as_in_typescript() {
        let (_, cases) = cases();
        assert!(cases.len() > 100);
        for case in &cases {
            let identity = &case.facts.identity;
            assert_eq!(seller_identity_hash(identity), case.hash);
        }
    }

    #[test]
    fn badges_and_views_as_in_typescript() {
        let (now, cases) = cases();
        let mut seen = BTreeMap::new();
        for (at, case) in cases.iter().enumerate() {
            assert_eq!(is_business_verified(&case.facts, now), case.badge, "{at}");
            let view = verification_view(&case.facts, case.latest, now);
            assert_eq!(view, case.view, "{at}");
            *seen.entry(format!("{view:?}")).or_insert(0) += 1;
        }
        assert_eq!(seen.len(), 6, "{seen:?}");
    }
}
