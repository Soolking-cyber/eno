//! `src/lib/admin-users.ts`; unit `area:admin-users#1`, note `area-admin-users-1.md`.

use eno_base::compliance_account_state::VerificationStatus;
use eno_core::cx::Cx;
use eno_core::cx::Error;
use eno_db::Db;
use eno_db::DbError;
use eno_db::DbTime;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminUserDetail {
    pub profile: Value,
    pub seller: Option<Value>,
    pub identity: Vec<Value>,
    pub reports: Value,
    pub enforcement: Vec<Value>,
    pub audit: Vec<Value>,
}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct AdminUserPage {}

pub const ADMIN_USER_FILTERS: [&str; 5] =
    ["all", "pending_identity", "verified", "enforced", "sellers"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdminUserFilter {
    All,
    PendingIdentity,
    Verified,
    Enforced,
    Sellers,
}

pub async fn search_admin_users(
    db: &Db,
    q: &str,
    filter: AdminUserFilter,
    cursor: Option<&str>,
) -> Result<AdminUserPage, DbError> {
    todo!()
}

pub async fn get_admin_user_detail(db: &Db, id: &str) -> Result<Option<AdminUserDetail>, DbError> {
    todo!()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RevokeCode {
    NotFound,
    NothingToRevoke,
    IllegalTransition,
}

pub async fn revoke_identity(
    cx: &Cx,
    profile: Uuid,
    admin: &str,
    reason: &str,
    now: Option<DbTime>,
) -> Result<Result<VerificationStatus, RevokeCode>, Error> {
    todo!()
}
