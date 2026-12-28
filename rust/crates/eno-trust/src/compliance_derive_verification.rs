//! `src/lib/compliance/derive-verification.ts`; unit `shared:lib/compliance#1`, note `shared-lib_compliance-1.md`.
#![warn(unused, clippy::all, clippy::todo)]

use std::cmp::Reverse;

use eno_base::compliance_account_state::VerificationStatus;
use eno_db::DbTime;
use serde::Serialize;

use crate::compliance_declaration_text::VerificationFacts;

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VerificationRow {
    pub id: String,
    pub tier: String,
    pub method: String,
    pub status: String,
    pub decided_at: Option<DbTime>,
    pub document_expires_at: Option<DbTime>,
    pub assurance_level: Option<String>,
}

/// It names a person or holds a secret: neither may reach a log.
impl std::fmt::Debug for VerificationRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VerificationRow").finish_non_exhaustive()
    }
}

impl VerificationFacts for VerificationRow {
    fn status(&self) -> &str {
        &self.status
    }
    fn decided_at(&self) -> Option<DbTime> {
        self.decided_at
    }
    fn document_expires_at(&self) -> Option<DbTime> {
        self.document_expires_at
    }
}

/// What the rows of one person say today, and which row says it. A revocation wins over everything. Of several rows that say the same the
/// first wins, so the order they were read in counts.
pub fn derive_verification<R: VerificationFacts>(
    rows: &[R],
    now: DbTime,
) -> (VerificationStatus, Option<&R>) {
    use VerificationStatus as S;
    let today = day_start(now.millis());
    let lapsed = |row: &R| {
        row.document_expires_at()
            .is_some_and(|end| end.millis() < today)
    };
    if let Some(revoked) = rows.iter().find(|row| row.status() == "revoked") {
        return (S::Revoked, Some(revoked));
    }
    let mut decided: Vec<&R> = rows.iter().filter(|r| r.decided_at().is_some()).collect();
    decided.sort_by_key(|row| Reverse(row.decided_at().map(DbTime::millis)));
    let verified = |row: &&&R| row.status() == "verified";
    let latest = decided.first().copied();
    if let Some(latest) = latest {
        if latest.status() == "verified" {
            let status = if lapsed(latest) {
                S::Expired
            } else {
                S::Verified
            };
            return (status, Some(latest));
        }
        // A refused renewal does not take away a check that still holds.
        if let Some(standing) = decided.iter().filter(verified).find(|row| !lapsed(row)) {
            return (S::Verified, Some(standing));
        }
    }
    if let Some(pending) = rows.iter().find(|row| row.status() == "pending") {
        return (S::Pending, Some(pending));
    }
    let Some(latest) = latest else {
        return (S::Unverified, None);
    };
    if latest.status() == "rejected"
        && let Some(lapsed) = decided.iter().find(verified)
    {
        return (S::Expired, Some(lapsed));
    }
    as_status(latest.status()).map_or((S::Unverified, None), |status| (status, Some(latest)))
}

const HOUR: i64 = 3_600_000;
const DAY: i64 = 24 * HOUR;

fn day_start(now: i64) -> i64 {
    (now + 7 * HOUR).div_euclid(DAY) * DAY - 7 * HOUR
}

/// Midnight in Vietnam: a document is good to the end of its last day there.
#[must_use]
pub fn start_of_ict_day(now: DbTime) -> DbTime {
    DbTime::from_millis(day_start(now.millis())).unwrap_or(now)
}

#[must_use]
pub fn as_status(v: &str) -> Option<VerificationStatus> {
    VerificationStatus::parse(v)
}
