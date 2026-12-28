//! `src/lib/classroom/persona.ts`; unit `shared:lib/classroom#4`, note `shared-lib_classroom-4.md`.
//!
//! Others also import `PACE_LABEL`, `TONE_LABEL`, `TOPIC_LABEL`.

use serde_json::Value;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Topic {}

/// The note gives no type for `tone`, `pace`, `background`.
#[derive(Clone, Debug)]
pub struct Traits {
    pub tone: Vec<Topic>,
    pub pace: Vec<Topic>,
    pub topics: Vec<Topic>,
    pub background: String,
}

pub fn parse_traits(value: &Value) -> Traits {
    todo!()
}

pub fn clean_text(value: &Value, max: usize) -> String {
    todo!()
}

pub const AVATAR_NAME_MAX: i64 = 40;

pub const BEST_FOR_MAX: i64 = 80;

pub const PERSONA_MAX: i64 = 1200;
