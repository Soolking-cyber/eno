//! `src/lib/teachers/export.ts`; unit `area:account#1`, note `area-account-1.md`.

use eno_db::Db;
use eno_db::DbError;
use eno_db::DbTime;
use serde::Serialize;
use uuid::Uuid;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct TeacherExport {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct IdentityExportRow {}

#[derive(Clone, Debug, Serialize)]
pub struct Words {
    pub vi: &'static str,
    pub en: &'static str,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeclarationExport {
    pub version: String,
    pub declared_at: Option<DbTime>,
    pub ip: Option<String>,
    pub hash: Option<String>,
    pub words: Option<Words>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IdentityVerificationExport {
    pub tier: String,
    pub method: String,
    pub status: String,
    pub submitted_at: DbTime,
    pub decided_at: Option<DbTime>,
    pub declaration: Option<DeclarationExport>,
}

pub fn identity_verification_export_rows(
    rows: Vec<IdentityExportRow>,
) -> Vec<IdentityVerificationExport> {
    todo!()
}

pub async fn identity_verification_export_of(
    db: &Db,
    profile: Uuid,
) -> Result<Vec<IdentityVerificationExport>, DbError> {
    todo!()
}

pub async fn teacher_export_of(db: &Db, profile: Uuid) -> Result<Option<TeacherExport>, DbError> {
    todo!()
}
