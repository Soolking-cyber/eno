//! `src/lib/tiktok-consent.ts`; unit `area:teachers#3`, note `area-teachers-3.md`.

use serde_json::Value;

#[derive(Clone, Debug)]
pub struct ConsentRecordRow {
    pub detail: Value,
    pub recorded_at_s: Option<i64>,
}

pub fn records_name_tiktok(rows: &[ConsentRecordRow], answered_at: u64, current: &str) -> bool {
    todo!()
}
