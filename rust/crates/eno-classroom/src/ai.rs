//! `src/lib/classroom/ai.ts`; unit `shared:lib/classroom#1`, note `shared-lib_classroom-1.md`.
//!
//! Others also import `PRIMARY_MODEL`.

use eno_ai::claude_first::Ai;
use eno_ai::claude_first::AiError;
use serde_json::Map;
use serde_json::Value;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// `role` of a content: `user` or `model`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    User,
    Model,
}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct AnswerTooLong {}

/// `ThinkingLevel` of `@google/genai`; the classroom asks for no other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThinkingLevel {
    Low,
}

pub fn data_part(label: &str, body: &str) -> String {
    todo!()
}

#[derive(Clone, Debug)]
pub struct Content {
    pub role: Role,
    pub parts: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct JsonAsk {
    pub system: String,
    pub contents: Vec<Content>,
    pub schema: Value,
    pub max_output_tokens: u32,
    pub thinking: ThinkingLevel,
}

pub async fn ask_json_once(
    ai: &Ai,
    req: &JsonAsk,
    model: &str,
    timeout: Duration,
    cancel: Option<CancellationToken>,
) -> Result<Map<String, Value>, AiError> {
    todo!()
}

#[derive(Clone, Debug)]
pub struct Hedge {
    pub primary: Duration,
    pub hedge: Duration,
    pub backup: Duration,
    pub fallback: Duration,
}

#[derive(Clone, Debug)]
pub struct Answer {
    pub value: Map<String, Value>,
    pub model: &'static str,
    pub calls: u32,
}

pub async fn hedged_answer<F, Fut>(
    seat: F,
    h: Hedge,
    outer: Option<CancellationToken>,
) -> Result<Answer, AiError>
where
    F: Fn(&'static str, Duration, CancellationToken) -> Fut,
    Fut: Future<Output = Result<Map<String, Value>, AiError>>,
{
    todo!()
}

pub fn str_field(o: &Map<String, Value>, key: &str, max: usize) -> String {
    todo!()
}
