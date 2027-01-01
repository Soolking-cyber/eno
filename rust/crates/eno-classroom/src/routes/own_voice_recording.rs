//! `src/app/api/classroom/own-voice/recording/route.ts`; unit `area:classroom#1`, note `area-classroom-1.md`.
//!
//! `POST ?id=<script>&consent=<notice version>&own=1`: the teacher reads their script, the body is the WAV. ⛔ It is kept in the memory of
//! this request alone.

#![warn(unused, clippy::all, clippy::todo)]

use axum::{Router, http::StatusCode, response::Response};
use eno_core::cx::Cx;
use eno_db::DbTime;
use eno_guard::{Limit, exports};
use eno_session::admin::Account;

use super::{
    me::{Asked, DAY, Door, Refusal, bad_request, bytes_of, has_nul, no_store, plain, too_long},
    own_voice::Voice,
};
use crate::{
    guards::{Open, require_teacher},
    own_voice::{MAX_RECORDING_BYTES, READY_WAIT, submit_recording},
};

const LIMIT: Limit = plain("classroom-voice-recording", 10, DAY);

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/classroom/own-voice/recording");
    let post = door.account(Some(&LIMIT), take);
    Router::new().route(door.path, exports().post(post).done())
}

async fn take(asked: Asked<Account>) -> Result<Response, Refusal> {
    let teacher = require_teacher(&asked.cx, asked.me.id, Open::Checked).await?;
    let query = asked.query();
    let id = query.get("id").unwrap_or_default();
    if id.is_empty() || too_long(id) || has_nul(id) {
        return Err(bad_request().into());
    }
    let wav = bytes_of(asked.request, MAX_RECORDING_BYTES).await?;
    let voice = submit_recording(
        &asked.cx,
        &teacher.id,
        teacher.profile_id,
        id,
        wav,
        query.get("consent").unwrap_or_default(),
        query.get("own") == Some("1"),
        DbTime::now(),
        READY_WAIT,
    );
    let voice = voice.await?;
    Ok(no_store(StatusCode::OK, Voice { voice }))
}
