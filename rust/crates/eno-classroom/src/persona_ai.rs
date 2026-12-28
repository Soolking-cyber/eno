//! `src/lib/classroom/persona-ai.ts`; unit `area:classroom#3`, note `area-classroom-3.md`.

use crate::persona::Traits;
use eno_ai::claude_first::Ai;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Map;
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PersonaRejection {
    #[serde(rename = "empty")]
    Empty,
    #[serde(rename = "length")]
    Length,
    #[serde(rename = "contact")]
    Contact,
    #[serde(rename = "placeholder")]
    Placeholder,
}

#[derive(Clone, Debug)]
pub struct PersonaRequest {
    pub avatar_name: String,
    pub traits: Traits,
    pub facts: Vec<String>,
    pub own_text: String,
}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct PersonaDraft {}

pub async fn draft_persona(ai: &Ai, req: &PersonaRequest) -> PersonaDraft {
    todo!()
}

pub fn accept_persona(v: &Map<String, Value>) -> Result<(String, String), PersonaRejection> {
    todo!()
}
