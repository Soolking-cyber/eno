//! `src/lib/classroom/audit.ts`; unit `shared:lib/classroom#1`, note `shared-lib_classroom-1.md`.
//!
//! Every consent and withdrawal of the classroom is a row of the compliance log, written with the data it covers: when the record fails,
//! nothing is saved. The subject is always the adult who agreed; `detail` names a child only by the learner's id, and never holds a
//! word that anyone said or wrote.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::fmt::Write as _;
use std::time::Duration;

use eno_db::{Db, DbError, Tx, TxOptions};
use eno_trust::compliance_audit::{ActorType, AuditInput, SubjectType, append_audit};
use serde_json::Value;
use sha2::{Digest, Sha256};

/// What a consent record names of the notice: the first 16 hex digits of its SHA-256.
#[must_use]
pub fn notice_sha(body: &str) -> String {
    let hash = Sha256::digest(body.as_bytes());
    hash.iter().take(8).fold(String::new(), |mut hex, byte| {
        let _ = write!(hex, "{byte:02x}");
        hex
    })
}

/// In the caller's transaction. From here on nothing in it waits longer than a second for a lock: the log has one for all.
pub async fn classroom_audit(
    tx: &mut Tx<'_>,
    account_id: &str,
    action: &str,
    detail: Value,
) -> Result<(), DbError> {
    sqlx::query("SELECT set_config('lock_timeout', '1000ms', true)")
        .execute(&mut **tx)
        .await?;
    let row = AuditInput {
        actor_type: ActorType::User,
        actor_id: Some(account_id),
        actor_ip: None,
        action,
        subject_type: SubjectType::Profile,
        subject_id: account_id,
        detail: &detail,
        legal_basis: None,
    };
    append_audit(tx, row).await
}

/// The same record where nothing else is written with it.
pub async fn classroom_audit_alone(
    db: &Db,
    account_id: &str,
    action: &str,
    detail: Value,
) -> Result<(), DbError> {
    let options = TxOptions {
        wait: Duration::from_secs(1),
        ..TxOptions::default()
    };
    let (account_id, action) = (account_id.to_owned(), action.to_owned());
    db.transaction_with(options, move |tx| {
        Box::pin(async move { classroom_audit(tx, &account_id, &action, detail).await })
    })
    .await
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_notice_is_named_as_in_typescript() {
        let mut seen = 0;
        for line in include_str!("../tests/fixtures/shared-lib_classroom-1-small.jsonl").lines() {
            let case: Value = js_compat::json::parse(line).unwrap();
            if case[0] == "sha" {
                assert_eq!(case[2], notice_sha(case[1].as_str().unwrap()), "{line}");
                seen += 1;
            }
        }
        assert!(seen > 5, "{seen}");
    }
}
