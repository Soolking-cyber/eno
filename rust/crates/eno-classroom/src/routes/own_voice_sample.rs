//! `src/app/api/classroom/own-voice/sample/route.ts`; unit `area:classroom#1`, note `area-classroom-1.md`.
//!
//! The sample line in the teacher's own voice, for its teacher alone. It is gone with the voice.

#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    http::header,
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_db::sqlx;
use eno_guard::{Limit, code, only_get};
use eno_session::admin::Account;

use super::me::{Asked, Door, HOUR, Refusal, never_kept, not_found, plain};
use crate::guards::{Open, require_teacher};

const LIMIT: Limit = plain("classroom-own-voice-sample", 120, HOUR);

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/classroom/own-voice/sample");
    let get = door.account(Some(&LIMIT), play);
    Router::new().route(door.path, only_get(get))
}

async fn play(asked: Asked<Account>) -> Result<Response, Refusal> {
    let teacher = require_teacher(&asked.cx, asked.me.id, Open::Any).await?;
    let sample: Option<Option<Vec<u8>>> = sqlx::query_scalar(
        r#"SELECT sample FROM "ClassroomVoice" WHERE "teacherProfileId" = $1 AND status = 'ready'"#,
    )
    .bind(&teacher.id)
    .fetch_optional(&asked.cx.db)
    .await?;
    let sample = sample.flatten().ok_or(not_found(code!("not_found")))?;
    let sound = ([(header::CONTENT_TYPE, "audio/mpeg")], sample);
    Ok(never_kept(sound.into_response()))
}
