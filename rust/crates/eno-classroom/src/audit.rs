//! `src/lib/classroom/audit.ts`; unit `shared:lib/classroom#1`, note `shared-lib_classroom-1.md`.

use eno_db::Db;
use eno_db::DbError;
use eno_db::Tx;
use serde_json::Value;

pub fn notice_sha(body: &str) -> String {
    todo!()
}

pub async fn classroom_audit(
    tx: &mut Tx<'_>,
    account_id: &str,
    action: &str,
    detail: Value,
) -> Result<(), DbError> {
    todo!()
}

pub async fn classroom_audit_alone(
    db: &Db,
    account_id: &str,
    action: &str,
    detail: Value,
) -> Result<(), DbError> {
    todo!()
}
