//! `src/app/api/classroom/own-voice/route.ts`; unit `area:classroom#1`, note `area-classroom-1.md`.
//!
//! The teacher's own voice: how it stands, new sentences to read, and its deletion, which is always open to its own teacher.

#![warn(unused, clippy::all, clippy::todo)]

use axum::{Router, http::StatusCode, response::Response};
use eno_core::cx::Cx;
use eno_db::DbTime;
use eno_guard::{ApiError, Limit, code, exports};
use serde::Serialize;

use super::me::{Asked, DAY, Door, Refusal, no_store, plain};
use crate::{
    guards::{Open, require_teacher},
    notices::VOICE_NOTICE_VERSION,
    own_voice::{DeletedBy, VoiceView, delete_own_voice, issue_script, voice_open_for, voice_view},
    session_voice::SessionVoice,
};

const SCRIPTS: Limit = plain("classroom-voice-script", 30, DAY);

/// `lines`: the voice lines the process keeps. A deleted voice leaves them too.
pub fn routes(lines: SessionVoice) -> Router<Cx> {
    let door = Door::new("/api/classroom/own-voice");
    let get = door.profile(None, show);
    let delete = door.profile(None, move |asked| forget(lines.clone(), asked));
    let post = door.profile(Some(&SCRIPTS), new_script);
    Router::new().route(
        door.path,
        exports().get(get).post(post).delete(delete).done(),
    )
}

/// `{ "voice": … }`
#[derive(Serialize)]
pub(super) struct Voice {
    pub voice: VoiceView,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Shown {
    voice: VoiceView,
    open: bool,
    notice_version: &'static str,
}

async fn show(asked: Asked) -> Result<Response, Refusal> {
    let teacher = require_teacher(&asked.cx, asked.me.id, Open::Any).await?;
    // ⛔ One after the other: the view may ask Soniox and write.
    let voice = voice_view(&asked.cx, &teacher.id, DbTime::now()).await?;
    let shown = Shown {
        voice,
        open: voice_open_for(&asked.cx, asked.me.id).await?,
        notice_version: VOICE_NOTICE_VERSION,
    };
    Ok(no_store(StatusCode::OK, shown))
}

async fn new_script(asked: Asked) -> Result<Response, Refusal> {
    let teacher = require_teacher(&asked.cx, asked.me.id, Open::Checked).await?;
    if !voice_open_for(&asked.cx, asked.me.id).await? {
        return Err(ApiError::new(code!("classroom_closed"), StatusCode::FORBIDDEN).into());
    }
    let voice = issue_script(&asked.cx, &teacher.id, DbTime::now()).await?;
    Ok(no_store(StatusCode::CREATED, Voice { voice }))
}

async fn forget(lines: SessionVoice, asked: Asked) -> Result<Response, Refusal> {
    let Asked { cx, me, .. } = asked;
    let teacher = require_teacher(&cx, me.id, Open::Any).await?;
    let account = me.id.to_string();
    delete_own_voice(&cx, &lines, &teacher.id, &account, DeletedBy::Teacher).await?;
    let voice = VoiceView::None;
    Ok(no_store(StatusCode::OK, Voice { voice }))
}
