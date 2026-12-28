//! `src/lib/classroom/costs.ts`; unit `shared:lib/classroom#1`, note `shared-lib_classroom-1.md`.

#[derive(Clone, Debug)]
pub struct CostInput {
    pub mode: String,
    pub used_seconds: i64,
    pub assessed_ms: i64,
    pub ai_calls: i64,
    pub report_calls: i64,
    pub learner_speech_ms: i64,
    pub avatar_chars: i64,
}

pub fn estimate_cost_micro_usd(s: &CostInput) -> i64 {
    todo!()
}
