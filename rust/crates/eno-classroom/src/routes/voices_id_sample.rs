//! `src/app/api/classroom/voices/[id]/sample/route.ts`; unit `area:classroom#2`, note `area-classroom-2.md`.
//!
//! What a voice sounds like, for the wizard's picker: always the same sentence, so nothing anyone typed reaches a speech service from here.
//! The page plays a file made from it; this is what it falls back to.

#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use axum::{
    Router,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_guard::{ApiError, Limit, code, only_get, without_head};
use eno_session::admin::Account;
use js_compat::base64;

use super::me::{Asked, Door, HOUR, Refusal, not_found, plain};
use crate::{
    guards::{Open, require_teacher},
    pace::NATURAL_VOICE,
    session_voice::{BoxOpts, LINE_MAKE_MS, SessionVoice, VoiceRef},
    voices::{VOICE_SAMPLE_LINE, voice_by_id},
};

const LIMIT: Limit = plain("classroom-voice-sample", 60, HOUR);

/// `lines`: the voice lines the process keeps.
///
/// A GET may make the line for half a minute, so its group says `once` in routes.toml. That asks for a HEAD that makes nothing.
pub fn routes(lines: SessionVoice) -> Router<Cx> {
    let door = Door::new("/api/classroom/voices/{id}/sample");
    let get = door.account(Some(&LIMIT), move |asked| play(lines.clone(), asked));
    without_head(Router::new().route(door.path, only_get(get)))
}

async fn play(lines: SessionVoice, mut asked: Asked<Account>) -> Result<Response, Refusal> {
    let id = asked.param().await;
    require_teacher(&asked.cx, asked.me.id, Open::Any).await?;
    let voice = id.as_deref().and_then(voice_by_id);
    let voice = VoiceRef::Id(voice.ok_or(not_found(code!("voice_invalid")))?.id);
    let wait = Duration::from_millis(LINE_MAKE_MS);
    let line = lines
        .speak_line(
            VOICE_SAMPLE_LINE,
            voice,
            &NATURAL_VOICE,
            wait,
            BoxOpts::default(),
        )
        .await;
    let silent = code!("speech_unavailable");
    let line = line.map_err(|_| ApiError::new(silent, StatusCode::SERVICE_UNAVAILABLE))?;
    // Not for a day: one the box made while Soniox rested would stand in for the real voice.
    let head = [
        (header::CONTENT_TYPE, "audio/mpeg"),
        (header::CACHE_CONTROL, "private, max-age=600"),
    ];
    Ok((head, base64::decode_lenient(&line)).into_response())
}
