//! `src/lib/classroom/soniox-voices.ts`; unit `shared:lib/classroom#6`, note `shared-lib_classroom-6.md`.
//!
//! Voices cloned at Soniox. Every one this app makes is named after its row (`eno-cv-<ClassroomVoice id>`); nothing else there is touched.

#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use eno_core::cx::Cx;
use eno_fetch::{Call, Fetch, Method, Part, Reply};
use js_compat::{date, text::utf16_truncate, url::encode_component};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::soniox::{SonioxConfig, SonioxError, ask};

const LIMIT: Duration = Duration::from_secs(10);
/// Soniox may hold the question open while it builds the voice.
const CREATE_LIMIT: Duration = Duration::from_secs(120);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VoiceModelStatus {
    NotComputed,
    Processing,
    Ready,
    Failed,
}

impl VoiceModelStatus {
    fn from_word(word: &str) -> Option<Self> {
        Some(match word {
            "not_computed" => Self::NotComputed,
            "processing" => Self::Processing,
            "ready" => Self::Ready,
            "failed" => Self::Failed,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SonioxVoice {
    pub id: String,
    pub name: String,
    pub created_at_ms: f64,
    /// For the model that speaks now; None when it is not one of the four words.
    pub status: Option<VoiceModelStatus>,
    pub error_type: Option<String>,
}

pub const VOICE_PREFIX: &str = "eno-cv-";

#[must_use]
pub fn voice_name(row_id: &str) -> String {
    format!("{VOICE_PREFIX}{row_id}")
}

/// Soniox's answer as a voice for `model`; None when it is not one.
fn voice_of(raw: &Value, model: &str) -> Option<SonioxVoice> {
    let text = |name| raw.get(name).and_then(Value::as_str);
    let id = text("id").filter(|id| !id.is_empty())?;
    let name = text("name")?;
    let created_at_ms = date::parse(text("created_at")?)
        .ok()
        .filter(|ms| !ms.is_nan())?;
    let entry = raw
        .get("models")
        .and_then(Value::as_array)
        .and_then(|models| {
            models
                .iter()
                .find(|entry| entry.get("model").and_then(Value::as_str) == Some(model))
        });
    Some(SonioxVoice {
        id: id.to_owned(),
        name: name.to_owned(),
        created_at_ms,
        status: entry
            .and_then(|entry| entry.get("status"))
            .and_then(Value::as_str)
            .and_then(VoiceModelStatus::from_word),
        error_type: entry
            .and_then(|entry| entry.get("error_type")?.as_str())
            .map(|kind| utf16_truncate(kind, 60)),
    })
}

/// The voice in an answer with a good status.
async fn voice_in(reply: Reply, cfg: &SonioxConfig) -> Result<SonioxVoice, SonioxError> {
    let raw = reply.json().await.unwrap_or(Value::Null);
    voice_of(&raw, &cfg.tts_model).ok_or(SonioxError::new(502))
}

fn good(reply: Reply) -> Result<Reply, SonioxError> {
    if reply.ok() {
        Ok(reply)
    } else {
        Err(SonioxError::new(reply.status()))
    }
}

fn at(cfg: &SonioxConfig, id: &str) -> String {
    format!("{}/v1/voices/{}", cfg.rest, encode_component(id))
}

/// Clones a voice from one WAV clip. Status 429: the organisation's voices are all used.
pub async fn create_voice(
    cx: &Cx,
    cfg: &SonioxConfig,
    name: &str,
    wav: Vec<u8>,
) -> Result<SonioxVoice, SonioxError> {
    create(&cx.fetch, cfg, name, wav).await
}

async fn create(
    http: &Fetch,
    cfg: &SonioxConfig,
    name: &str,
    wav: Vec<u8>,
) -> Result<SonioxVoice, SonioxError> {
    let mut boundary = [0; 16];
    getrandom::fill(&mut boundary).map_err(|_| SonioxError::new(502))?;
    let call = Call::post(format!("{}/v1/voices", cfg.rest)).multipart(
        &format!("{:032x}", u128::from_be_bytes(boundary)),
        &[
            Part::text("name", form_text(name)),
            Part::file("file", "voice.wav", "audio/wav", wav),
        ],
    );
    let reply = good(ask(http, cfg, call, CREATE_LIMIT).await?)?;
    voice_in(reply, cfg).await
}

/// A form writes every line break of a text as CR LF.
fn form_text(value: &str) -> String {
    value
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "\r\n")
}

/// None when Soniox has no voice by that id.
pub async fn get_voice(
    cx: &Cx,
    cfg: &SonioxConfig,
    id: &str,
) -> Result<Option<SonioxVoice>, SonioxError> {
    get(&cx.fetch, cfg, id).await
}

async fn get(
    http: &Fetch,
    cfg: &SonioxConfig,
    id: &str,
) -> Result<Option<SonioxVoice>, SonioxError> {
    let reply = ask(http, cfg, Call::get(at(cfg, id)), LIMIT).await?;
    if reply.status() == 404 {
        return Ok(None);
    }
    voice_in(good(reply)?, cfg).await.map(Some)
}

/// Every voice of the project whose name begins with `prefix`, from all pages. An entry that is no voice is left out.
pub async fn list_our_voices(
    cx: &Cx,
    cfg: &SonioxConfig,
    prefix: &str,
) -> Result<Vec<SonioxVoice>, SonioxError> {
    list(&cx.fetch, cfg, prefix).await
}

async fn list(
    http: &Fetch,
    cfg: &SonioxConfig,
    prefix: &str,
) -> Result<Vec<SonioxVoice>, SonioxError> {
    let mut found = Vec::new();
    let mut url = format!("{}/v1/voices?limit=1000", cfg.rest);
    for _ in 0..20 {
        let reply = good(ask(http, cfg, Call::get(url), LIMIT).await?)?;
        let body = reply.json().await.unwrap_or(Value::Null);
        let voices = body.get("voices").and_then(Value::as_array);
        let voices = voices.ok_or(SonioxError::new(502))?;
        found.extend(
            voices
                .iter()
                .filter_map(|raw| voice_of(raw, &cfg.tts_model))
                .filter(|voice| voice.name.starts_with(prefix)),
        );
        match body.get("next_page_cursor").and_then(Value::as_str) {
            Some(cursor) if !cursor.is_empty() => {
                url = format!(
                    "{}/v1/voices?limit=1000&cursor={}",
                    cfg.rest,
                    encode_component(cursor)
                );
            }
            _ => return Ok(found),
        }
    }
    // A list that never ends is not one to act on.
    Err(SonioxError::new(502))
}

/// Prepares a voice for a model it is not ready for yet.
pub async fn recompute_voice(cx: &Cx, cfg: &SonioxConfig, id: &str) -> Result<(), SonioxError> {
    recompute(&cx.fetch, cfg, id).await
}

async fn recompute(http: &Fetch, cfg: &SonioxConfig, id: &str) -> Result<(), SonioxError> {
    let call = Call::post(format!("{}/recompute", at(cfg, id)));
    let call = call.json(&json!({ "model": cfg.tts_model }));
    good(ask(http, cfg, call, LIMIT).await?).map(|_| ())
}

/// Deletes a voice and what was made of it. Fine when it was gone already.
pub async fn delete_voice(cx: &Cx, cfg: &SonioxConfig, id: &str) -> Result<(), SonioxError> {
    delete(&cx.fetch, cfg, id).await
}

async fn delete(http: &Fetch, cfg: &SonioxConfig, id: &str) -> Result<(), SonioxError> {
    let reply = ask(http, cfg, Call::new(Method::DELETE, at(cfg, id)), LIMIT).await?;
    if reply.status() == 404 {
        return Ok(());
    }
    good(reply).map(|_| ())
}

#[cfg(test)]
#[path = "soniox_voices_tests.rs"]
mod tests;
