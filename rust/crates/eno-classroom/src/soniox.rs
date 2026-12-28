//! `src/lib/classroom/soniox.ts`; unit `shared:lib/classroom#6`, note `shared-lib_classroom-6.md`.
//!
//! The classroom's ears: the browser streams to Soniox itself, with a key for one connection made here. The account key never leaves the
//! server; the audio and the words are never logged.

#![warn(unused, clippy::all, clippy::todo)]

use std::{
    sync::{Mutex, PoisonError},
    time::Duration,
};

use eno_base::log::mask_string;
use eno_core::cx::{Config, Cx};
use eno_fetch::{Bounds, Call, Failure, Fetch, Redirects, Reply};
use js_compat::{
    number,
    text::{self, utf16_len, utf16_truncate},
};
use serde::Serialize;
use serde_json::Value;

use crate::limits::AgeBand;

/// `rest`, `ws`, `model`: the ears (live speech-to-text). `tts`, `tts_model`: the avatar's voice. One key, one region.
#[derive(Clone)]
pub struct SonioxConfig {
    pub key: String,
    pub rest: &'static str,
    pub ws: &'static str,
    pub model: String,
    pub tts: &'static str,
    pub tts_model: String,
}

/// Its secret must not reach a log.
impl std::fmt::Debug for SonioxConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SonioxConfig").finish_non_exhaustive()
    }
}

/// `detail`: why a call that never got an answer failed, never a word of content.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("soniox_{status}")]
pub struct SonioxError {
    pub status: u16,
    pub detail: Option<String>,
}

impl SonioxError {
    pub(crate) const fn new(status: u16) -> Self {
        Self {
            status,
            detail: None,
        }
    }

    pub(crate) fn no_answer(failure: Failure) -> Self {
        let detail = match failure {
            Failure::Timeout => "TimeoutError".to_owned(),
            other => format!("Error:{other:?}"),
        };
        Self {
            status: 502,
            detail: Some(utf16_truncate(&detail, 60)),
        }
    }
}

/// The region last warned about, so that a wrong one is one line in the log and not one a request.
static REFUSED_REGION: Mutex<String> = Mutex::new(String::new());

/// None without a usable `SONIOX_API_KEY`, or with a region nobody knows: then no session starts, as Soniox is the classroom's only ear.
#[must_use]
pub fn soniox_config(config: &Config) -> Option<SonioxConfig> {
    let set = |name| {
        config
            .get(name)
            .map(text::trim)
            .filter(|value| !value.is_empty())
    };
    let key = set("SONIOX_API_KEY")?;
    if utf16_len(key) < 20 || key.contains(text::is_space) {
        return None;
    }
    let region = text::to_lower_case(set("SONIOX_REGION").unwrap_or("us"));
    if region != "us" {
        let mut refused = REFUSED_REGION
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if *refused != region {
            tracing::warn!(
                region = utf16_truncate(&mask_string(&region), 20),
                "[classroom] SONIOX_REGION is not a known region — live listening is off"
            );
            *refused = region;
        }
        return None;
    }
    Some(SonioxConfig {
        key: key.to_owned(),
        rest: "https://api.soniox.com",
        ws: "wss://stt-rt.soniox.com/transcribe-websocket",
        model: set("CLASSROOM_STT_MODEL").unwrap_or("stt-rt-v6").to_owned(),
        tts: "wss://tts-rt.soniox.com/tts-websocket",
        tts_model: set("CLASSROOM_TTS_MODEL").unwrap_or("tts-rt-v2").to_owned(),
    })
}

/// The largest answer Soniox's REST service may give. TypeScript has no such bound.
const LARGEST_ANSWER: usize = 10 * 1024 * 1024;

/// One question to the REST service, with the account's key.
pub(crate) async fn ask(
    http: &Fetch,
    cfg: &SonioxConfig,
    call: Call,
    limit: Duration,
) -> Result<Reply, SonioxError> {
    let call = call.bearer(&cfg.key).redirects(Redirects::Fail);
    http.send(call, Bounds::new(limit, LARGEST_ANSWER))
        .await
        .map_err(SonioxError::no_answer)
}

/// A key for one WebSocket: valid to open it for `expires_s` (1 to 3600), and the stream it opens is cut after `max_session_s` (1 to
/// 18000).
pub async fn mint_stt_key(
    cx: &Cx,
    cfg: &SonioxConfig,
    expires_s: f64,
    max_session_s: f64,
) -> Result<String, SonioxError> {
    mint(&cx.fetch, cfg, expires_s, max_session_s).await
}

#[derive(Serialize)]
struct KeyWish {
    usage_type: &'static str,
    expires_in_seconds: f64,
    single_use: bool,
    max_session_duration_seconds: f64,
}

async fn mint(
    http: &Fetch,
    cfg: &SonioxConfig,
    expires_s: f64,
    max_session_s: f64,
) -> Result<String, SonioxError> {
    // Not a number stays one, and goes out as null.
    let clamp = |n: f64, most: f64| number::round(n).clamp(1.0, most);
    let call = Call::post(format!("{}/v1/auth/temporary-api-key", cfg.rest)).json(&KeyWish {
        usage_type: "transcribe_websocket",
        expires_in_seconds: clamp(expires_s, 3_600.0),
        single_use: true,
        max_session_duration_seconds: clamp(max_session_s, 18_000.0),
    });
    let reply = ask(http, cfg, call, Duration::from_secs(5))
        .await
        .map_err(|error| SonioxError::new(error.status))?;
    if !reply.ok() {
        return Err(SonioxError::new(reply.status()));
    }
    let body = reply.json().await.unwrap_or(Value::Null);
    body.get("api_key")
        .and_then(Value::as_str)
        .filter(|key| utf16_len(key) >= 10)
        .map(str::to_owned)
        .ok_or(SonioxError::new(502))
}

/// When a turn ends; the page sends these in the stream's first message, under these names.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct SttSettings {
    pub endpoint_sensitivity: f64,
    pub endpoint_latency_adjustment_level: u8,
    pub max_endpoint_delay_ms: u32,
}

/// A learner pauses to think, the young longest. A negative sensitivity goes only with level 0 (Soniox: the two fight).
#[must_use]
pub fn stt_settings_for(band: AgeBand) -> SttSettings {
    let (endpoint_sensitivity, max_endpoint_delay_ms) = match band {
        AgeBand::Adult | AgeBand::Teen => (-0.6, 2_000),
        AgeBand::Child => (-0.8, 3_000),
        AgeBand::ChildYoung => (-1.0, 3_000),
    };
    SttSettings {
        endpoint_sensitivity,
        endpoint_latency_adjustment_level: 0,
        max_endpoint_delay_ms,
    }
}

#[cfg(test)]
#[path = "soniox_tests.rs"]
pub(crate) mod tests;
