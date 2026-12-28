//! `src/lib/classroom/azure-speech.ts`; unit `shared:lib/classroom#1`, note `shared-lib_classroom-1.md`.
//!
//! Azure scores how a learner said a known sentence, and does nothing else here. The sound is sent from memory and never stored; it, the
//! words and the key are never logged.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use axum::body::Bytes;
use eno_fetch::{Bounds, Call, Failure, Fetch};
use js_compat::value::truthy;
use js_compat::{base64, json, number, text};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

const PATH: &str = "/speech/recognition/conversation/cognitiveservices/v1?language=en-US&format=detailed&profanity=masked";
const WAV: &str = "audio/wav; codecs=audio/pcm; samplerate=16000";
/// For the whole call.
const LIMIT: Duration = Duration::from_secs(15);
/// Chosen, TypeScript has none: the scores of one sentence are a few kilobytes.
const MOST_BYTES: usize = 8 << 20;
/// The most words that are kept.
const MOST_WORDS: usize = 120;

/// What is kept of a turn's score (`ClassroomTurn.pron`). A word is `{word, score, error, phonemes?}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PronResult {
    pub accuracy: Option<i64>,
    pub fluency: Option<i64>,
    pub completeness: Option<i64>,
    pub prosody: Option<i64>,
    pub words: Vec<Value>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AssessError {
    /// Azure said no, or (502) said nothing that is a score.
    #[error(transparent)]
    Speech(#[from] SpeechError),
    /// No answer came.
    #[error("speech_assess: {0}")]
    NoAnswer(Failure),
    /// JSON of a shape on which the TypeScript throws.
    #[error("speech_assess: an answer of another shape")]
    Shape,
}

impl AssessError {
    /// What the log names.
    #[must_use]
    pub fn status(&self) -> Option<u16> {
        match self {
            Self::Speech(error) => Some(error.status),
            Self::NoAnswer(_) | Self::Shape => None,
        }
    }
}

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

fn refused(status: u16) -> AssessError {
    let stage = Stage::Assess;
    AssessError::Speech(SpeechError { status, stage })
}

/// `AZURE_SPEECH_KEY` and `AZURE_SPEECH_REGION`; `None` means that nothing is scored.
#[must_use]
pub fn speech_config(env: &dyn Fn(&str) -> Option<String>) -> Option<SpeechConfig> {
    let read = |name: &str| {
        let value = text::trim(&env(name)?).to_owned();
        (!value.is_empty()).then_some(value)
    };
    let key = read("AZURE_SPEECH_KEY")?;
    let region = read("AZURE_SPEECH_REGION").unwrap_or_else(|| "southeastasia".to_owned());
    // It becomes a part of the address.
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    region
        .bytes()
        .all(plain)
        .then_some(SpeechConfig { key, region })
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct Params<'a> {
    reference_text: &'a str,
    grading_system: &'static str,
    granularity: &'static str,
    dimension: &'static str,
    enable_miscue: bool,
    enable_prosody_assessment: bool,
    #[serde(rename = "PhonemeAlphabet")]
    alphabet: &'static str,
}

/// How well `wav` says `reference`. `miscue` (words left out or put in) has a meaning only for a sentence the learner was asked to say.
///
/// `http`: the client for the internet.
pub async fn assess(
    http: &Fetch,
    speech_config: &SpeechConfig,
    wav: Bytes,
    reference: &str,
    miscue: bool,
) -> Result<PronResult, AssessError> {
    let server = format!("https://{}.stt.speech.microsoft.com", speech_config.region);
    assess_at(&server, http, speech_config, wav, reference, miscue).await
}

async fn assess_at(
    server: &str,
    http: &Fetch,
    speech_config: &SpeechConfig,
    wav: Bytes,
    reference: &str,
    miscue: bool,
) -> Result<PronResult, AssessError> {
    let params = Params {
        reference_text: reference,
        grading_system: "HundredMark",
        granularity: "Phoneme",
        dimension: "Comprehensive",
        enable_miscue: miscue,
        enable_prosody_assessment: true,
        alphabet: "IPA",
    };
    let params = json::stringify(&params).map_err(|_| AssessError::NoAnswer(Failure::BadCall))?;
    let call = Call::post(format!("{server}{PATH}"))
        .secret("Ocp-Apim-Subscription-Key", &speech_config.key)
        .header("Accept", "application/json")
        .header(
            "Pronunciation-Assessment",
            &base64::encode(params.as_bytes()),
        )
        .body(WAV, wav);
    let reply = http
        .send(call, Bounds::new(LIMIT, MOST_BYTES))
        .await
        .map_err(AssessError::NoAnswer)?;
    if !reply.ok() {
        return Err(refused(reply.status()));
    }
    // Also a body that breaks off, or is not here in time.
    let body = reply.json().await.map_err(|_| refused(502))?;
    if body.is_null() {
        return Err(AssessError::Shape);
    }
    if body.get("RecognitionStatus").and_then(Value::as_str) != Some("Success") {
        return Err(refused(502));
    }
    trim_pron(match body.get("NBest") {
        Some(Value::Array(best)) => best.first(),
        Some(best) => best.get("0"),
        None => None,
    })
}

/// The kept part of Azure's best reading. The sounds only of a word that went wrong: the report explains those.
///
/// # Errors
/// [`AssessError::Shape`].
pub fn trim_pron(n: Option<&Value>) -> Result<PronResult, AssessError> {
    let words = match n.and_then(|n| n.get("Words")) {
        None | Some(Value::Null) => &[][..],
        Some(Value::Array(words)) => words,
        Some(_) => return Err(AssessError::Shape),
    };
    let mut kept = Vec::new();
    for word in words.iter().take(MOST_WORDS) {
        kept.extend(trim_word(word)?);
    }
    let of = |name: &str| score(n, name);
    Ok(PronResult {
        accuracy: of("AccuracyScore"),
        fluency: of("FluencyScore"),
        completeness: of("CompletenessScore"),
        prosody: of("ProsodyScore"),
        words: kept,
    })
}

/// A number of `of.PronunciationAssessment`, rounded.
fn score(of: Option<&Value>, name: &str) -> Option<i64> {
    let n = of?.get("PronunciationAssessment")?.get(name)?.as_f64()?;
    n.is_finite().then(|| number::round(n) as i64)
}

fn trim_word(w: &Value) -> Result<Option<Value>, AssessError> {
    let word = match w.get("Word") {
        _ if w.is_null() => return Err(AssessError::Shape),
        None | Some(Value::Null) => "",
        Some(Value::String(word)) => text::trim(word),
        Some(_) => return Err(AssessError::Shape),
    };
    let accuracy = score(Some(w), "AccuracyScore");
    let Some(accuracy) = accuracy.filter(|_| !word.is_empty()) else {
        return Ok(None);
    };
    let error = w
        .get("PronunciationAssessment")
        .and_then(|a| a.get("ErrorType"))
        .filter(|e| truthy(Some(e)) && *e != "None");
    let mut kept = Map::new();
    kept.insert("word".to_owned(), word.into());
    kept.insert("score".to_owned(), accuracy.into());
    kept.insert("error".to_owned(), error.cloned().unwrap_or_default());
    if accuracy < 80 {
        let sounds = match w.get("Phonemes") {
            None | Some(Value::Null) => &[][..],
            Some(Value::Array(sounds)) => sounds,
            Some(_) => return Err(AssessError::Shape),
        };
        let mut phonemes = Vec::new();
        for sound in sounds {
            if sound.is_null() {
                return Err(AssessError::Shape);
            }
            let sign = sound.get("Phoneme").filter(|p| truthy(Some(p)));
            if let (Some(p), Some(score)) = (sign, score(Some(sound), "AccuracyScore")) {
                phonemes.push(serde_json::json!({ "p": p, "score": score }));
            }
        }
        if !phonemes.is_empty() {
            kept.insert("phonemes".to_owned(), phonemes.into());
        }
    }
    Ok(Some(Value::Object(kept)))
}

#[cfg(test)]
#[path = "azure_speech_tests.rs"]
mod tests;
