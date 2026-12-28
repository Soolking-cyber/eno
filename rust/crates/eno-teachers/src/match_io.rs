//! `src/lib/teachers/match-io.ts`; unit `shared:lib/teachers#4`, note `shared-lib_teachers-4.md`.
//!
//! Others also import `PENDING_MATCH_SELECT`, `TEACHING_JOB_WHERE`.

use crate::job_dms_gates::MatchJob;
use crate::job_dms_gates::MatchTeacher;
use eno_db::DbError;
use indexmap::IndexMap;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct PurgeCounts {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct MatchImportPlan {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct ImportArgs {}

#[derive(Clone, Debug)]
pub struct MatchInput {
    pub version: f64,
    pub generated_at: String,
    pub consent: Value,
    pub teachers: Vec<MatchTeacher>,
    pub jobs: Vec<MatchJob>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportDeclaration {
    pub export: Value,
    pub by_consent: IndexMap<String, f64>,
    pub consent_version: String,
    pub consent_rule: Value,
}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct ExportArgs {}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchOutput {
    pub version: f64,
    pub generated_at: String,
    pub pairs: Vec<Value>,
}

pub fn email_consented(opt_in: bool, notice: Option<&str>) -> bool {
    todo!()
}

pub fn province_to_city_slug(province: Option<&str>) -> Option<&'static str> {
    todo!()
}

#[derive(Clone, Debug)]
pub struct EmailTeacherRow {
    pub id: String,
    pub full_name: String,
    pub profile_id: Uuid,
    pub private_email: Option<String>,
    pub profile_email: Option<String>,
}

pub fn strip_name_words(text: &str, full_name: Option<&str>) -> String {
    todo!()
}

pub fn parse_match_output(raw: &Value) -> Result<MatchOutput, &'static str> {
    todo!()
}

pub fn build_match_export(o: ExportArgs) -> (MatchInput, ExportDeclaration) {
    todo!()
}

pub fn plan_match_import(o: ImportArgs) -> MatchImportPlan {
    todo!()
}

pub fn check_failure(e: &DbError) -> (u8, String) {
    todo!()
}

pub fn csv_cell(v: &str) -> String {
    todo!()
}

pub const JUDGE_PROMPT_VERSION: &str = "teachers-judge-v2";
