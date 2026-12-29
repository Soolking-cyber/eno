//! `src/lib/teachers/identity-mark.ts`; unit `shared:lib/teachers#2`, note `shared-lib_teachers-2.md`.
//!
//! "Identity verified" on a teacher: whether the mark shows, and why not. Every surface asks here. It shows by itself while the identity
//! check is live and the profile's name is within the name on the document; the teacher can only hide it.
//!
//! ⛔ `shown` is all that leaves the server. The reason goes to the teacher alone. ⛔ Never decide from `Profile.verificationStatus`: that
//! cache can lag a lapse by hours.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::compliance_account_state::VerificationStatus;
use eno_base::teachers_constants::IDENTITY_MARK_NOTICE_VERSION;
use eno_db::{DbError, DbTime};
use js_compat::text::trim;
use serde::Serialize;
use sqlx::PgExecutor;
use uuid::Uuid;

use crate::kyc_identity::{
    IdentityMarkFacts, NameFact, identity_mark_facts, teacher_identity_facts,
};

/// Why the mark does not show, in the order the reasons are looked at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MarkReason {
    Revoked,
    /// A first check, or a renewal of an expired one.
    Pending,
    Expired,
    /// No check, or only a rejected one.
    Unverified,
    /// The verified record has no name to compare.
    NoName,
    NameMismatch,
    /// There is no teacher profile yet.
    NoProfile,
    /// By the teacher.
    Hidden,
}

/// Shown without a reason, or not shown with one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct MarkState {
    pub shown: bool,
    pub reason: Option<MarkReason>,
}

/// What the teacher's side says: the columns of `IDENTITY_MARK_TP_SELECT`. A query that forgets one of them fails.
#[derive(Clone, PartialEq, Eq, sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
pub struct MarkInput {
    pub profile_id: Uuid,
    /// `None`: there is no teacher profile.
    pub full_name: Option<String>,
    pub identity_mark_on: bool,
    pub identity_mark_withdrawn_at: Option<DbTime>,
}

/// It names a person: that may not reach a log.
impl std::fmt::Debug for MarkInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MarkInput").finish_non_exhaustive()
    }
}

/// The teacher's last act on the switch was to hide the mark. Never touched is not hidden.
#[must_use]
pub fn mark_hidden(m: &MarkInput) -> bool {
    !m.identity_mark_on && m.identity_mark_withdrawn_at.is_some()
}

/// The first reason that holds, else shown.
#[must_use]
pub fn mark_state_of(m: &MarkInput, facts: &IdentityMarkFacts) -> MarkState {
    use VerificationStatus as Status;
    let reason = match facts.status {
        Status::Revoked => Some(MarkReason::Revoked),
        Status::Pending => Some(MarkReason::Pending),
        Status::Expired if facts.resubmitted => Some(MarkReason::Pending),
        Status::Expired => Some(MarkReason::Expired),
        Status::Unverified | Status::Rejected => Some(MarkReason::Unverified),
        Status::Verified => match facts.name {
            _ if m.full_name.is_none() => Some(MarkReason::NoProfile),
            NameFact::None => Some(MarkReason::NoName),
            NameFact::Mismatch => Some(MarkReason::NameMismatch),
            NameFact::Match => mark_hidden(m).then_some(MarkReason::Hidden),
        },
    };
    MarkState {
        shown: reason.is_none(),
        reason,
    }
}

/// The state with the one read it needs, on the pool or inside a transaction.
pub async fn mark_state<'e>(
    ex: impl PgExecutor<'e>,
    m: &MarkInput,
    now: DbTime,
) -> Result<MarkState, DbError> {
    let name = m.full_name.as_deref().unwrap_or_default();
    let facts = identity_mark_facts(ex, &[(m.profile_id, name)], now).await?;
    let facts = facts.get(&m.profile_id).unwrap_or(&IdentityMarkFacts::NONE);
    Ok(mark_state_of(m, facts))
}

/// The state for the writer of the card, which the nightly job runs too: read through a function of the database. ⚠️ Only `shown` is that of
/// [`mark_state`]: of a mark that does not show, the function keeps the names back, so the reason may be another.
pub(crate) async fn mark_state_for_card<'e>(
    ex: impl PgExecutor<'e>,
    m: &MarkInput,
    now: DbTime,
) -> Result<MarkState, DbError> {
    let name = m.full_name.as_deref().unwrap_or_default();
    let facts = teacher_identity_facts(ex, m.profile_id, name, now).await?;
    Ok(mark_state_of(m, &facts))
}

/// A profile with a name whose teacher did not hide the mark. Otherwise nothing about the identity matters.
fn may_show(m: &MarkInput) -> bool {
    !mark_hidden(m) && !trim(m.full_name.as_deref().unwrap_or_default()).is_empty()
}

/// Shown or not, judged live: for a writer, and for a reader without the listing's cached value.
pub async fn mark_shown_for<'e>(
    ex: impl PgExecutor<'e>,
    m: &MarkInput,
    now: DbTime,
) -> Result<bool, DbError> {
    Ok(may_show(m) && mark_state(ex, m, now).await?.shown)
}

/// The same for a public page that has loaded the listing: `card` is its `identityMarkNotice`. The cached value only saves the read, it
/// never decides. ⛔ Not in a writer: the cache is written from this very answer.
pub async fn mark_shown_on_card<'e>(
    ex: impl PgExecutor<'e>,
    m: &MarkInput,
    card: Option<&str>,
    now: DbTime,
) -> Result<bool, DbError> {
    Ok(card == Some(IDENTITY_MARK_NOTICE_VERSION) && mark_shown_for(ex, m, now).await?)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn who_may_show_a_card_as_the_typescript_has_it() {
        let mut seen = 0;
        for line in include_str!("../tests/fixtures/shared-lib_teachers-2-mark.jsonl").lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let m = MarkInput {
                profile_id: Uuid::nil(),
                full_name: case[3].as_str().map(str::to_owned),
                identity_mark_on: case[4].as_bool().unwrap(),
                identity_mark_withdrawn_at: case[5].as_i64().and_then(DbTime::from_millis),
            };
            assert_eq!(may_show(&m), case[8].as_bool().unwrap(), "{line}");
            seen += 1;
        }
        assert_eq!(seen, 720);
    }
}
