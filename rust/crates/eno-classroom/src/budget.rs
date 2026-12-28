//! `src/lib/classroom/budget.ts`; unit `shared:lib/classroom#1`, note `shared-lib_classroom-1.md`.

use eno_db::DbError;
use eno_db::Tx;
use serde::Deserialize;
use serde::Serialize;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Cap {}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BudgetCaps {
    pub day_minutes: f64,
    pub month_minutes: f64,
    pub teacher_month_minutes: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BudgetUse {
    pub day_minutes: f64,
    pub month_minutes: f64,
    pub teacher_month_minutes: f64,
}

pub async fn budget_use(tx: &mut Tx<'_>, teacher_profile_id: &str) -> Result<BudgetUse, DbError> {
    todo!()
}

pub fn budget_refusal(u: &BudgetUse, c: &BudgetCaps, minutes: i32) -> Option<Cap> {
    todo!()
}

pub const BUDGET_LOCK: &str = "eno-classroom-budget";
