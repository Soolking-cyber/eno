//! `src/lib/classroom/azure-speech.ts`; unit `shared:lib/classroom#1`, note `shared-lib_classroom-1.md`.

use axum::body::Bytes;
use eno_fetch::Fetch;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PronResult {
    pub accuracy: Option<f64>,
    pub fluency: Option<f64>,
    pub completeness: Option<f64>,
    pub prosody: Option<f64>,
    pub words: Vec<Value>,
}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct AssessError {}

#[derive(Clone, PartialEq)]
pub struct SpeechConfig {
    pub key: String,
    pub region: String,
}

/// Its secret must not reach a log.
impl std::fmt::Debug for SpeechConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpeechConfig").finish_non_exhaustive()
    }
}

/// What a [`SpeechError`] was asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Stage {
    #[error("stt")]
    Stt,
    #[error("assess")]
    Assess,
    #[error("tts")]
    Tts,
}

/// Never holds a word of what was said.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("speech_{stage}_{status}")]
pub struct SpeechError {
    pub status: u16,
    pub stage: Stage,
}

pub fn speech_config(env: &dyn Fn(&str) -> Option<String>) -> Option<SpeechConfig> {
    todo!()
}

pub async fn assess(
    http: &Fetch,
    speech_config: &SpeechConfig,
    wav: Bytes,
    reference: &str,
    miscue: bool,
) -> Result<PronResult, AssessError> {
    todo!()
}

pub fn trim_pron(n: Option<&Value>) -> PronResult {
    todo!()
}
