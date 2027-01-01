//! `src/app/api/classroom/face/route.ts`; unit `area:classroom#1`, note `area-classroom-1.md`.
//!
//! `GET ?seatId=` or `?test=1[&tutorId=]`: the 3D face a start would give, so that the page draws it while its intro is up. `null` is the
//! voice alone. ⛔ Ids only, never a token.

#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use axum::{Router, http::StatusCode, response::Response};
use eno_core::cx::Cx;
use eno_db::DbTime;
use eno_guard::{Limit, only_get};
use eno_session::admin::Account;
use js_compat::url::Query;
use serde::Serialize;

use super::me::{Asked, Door, HOUR, Refusal, bad_request, has_nul, no_store, plain, too_long};
use crate::{
    session_start::{FacePreview, StartTarget, face_preview, warm_opening},
    session_voice::SessionVoice,
};

const LIMIT: Limit = plain("classroom-face", 120, HOUR);
/// It reads a few rows and starts the voice; the line itself is made on.
const WARM: Duration = Duration::from_secs(15);

/// `lines`: the voice lines the process keeps, where the start then finds the opening.
pub fn routes(lines: SessionVoice) -> Router<Cx> {
    let door = Door::new("/api/classroom/face");
    let get = door.account(Some(&LIMIT), move |asked| look(lines.clone(), asked));
    Router::new().route(door.path, only_get(get))
}

#[derive(Serialize)]
struct Face {
    face: Option<FacePreview>,
}

/// None where TypeScript answers `bad_request`. A tutor's id is looked at even where nobody tries a tutor.
fn target(query: &Query) -> Option<StartTarget> {
    let test = query.get("test") == Some("1");
    let seat = query.get("seatId").filter(|id| !id.is_empty());
    let tutor = query.get("tutorId");
    if !test && seat.is_none() || tutor.is_some_and(|id| id.is_empty() || too_long(id)) {
        return None;
    }
    if test {
        let tutor_id = tutor.map(str::to_owned);
        return Some(StartTarget::Test { tutor_id });
    }
    Some(StartTarget::Seat(seat?.to_owned()))
}

async fn look(lines: SessionVoice, asked: Asked<Account>) -> Result<Response, Refusal> {
    let target = target(&asked.query()).ok_or(bad_request())?;
    let id = match &target {
        StartTarget::Seat(id) => Some(id),
        StartTarget::Test { tutor_id } => tutor_id.as_ref(),
    };
    if id.is_some_and(|id| has_nul(id)) {
        return Ok(no_store(StatusCode::OK, Face { face: None }));
    }
    let (cx, me, now) = (asked.cx, asked.me.id, DbTime::now());
    // Not waited for: the opening line takes seconds to make, and it is made while the intro is up.
    let warm = {
        let (cx, target) = (cx.clone(), target.clone());
        async move { warm_opening(&cx, &lines, me, &target, now).await }
    };
    cx.db.spawn_tracked("classroom.warmOpening", WARM, warm);
    let face = face_preview(&cx, me, &target, now).await?;
    Ok(no_store(StatusCode::OK, Face { face }))
}
