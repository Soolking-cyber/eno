//! `src/app/api/classroom/tutors/route.ts`; unit `area:classroom#2`, note `area-classroom-2.md`.
//!
//! The teacher's tutors, also while the classroom is closed for them (the pages say so themselves), and a new one.

#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashSet;

use axum::{Router, http::StatusCode, response::Response};
use eno_core::cx::Cx;
use eno_db::Db;
use eno_guard::{Limit, code, exports};
use eno_session::admin::Account;
use serde::Serialize;
use serde_json::json;

use super::me::{Asked, Door, HOUR, Refusal, bad_request, has_nul, no_store, plain};
use crate::{
    avatar::{AvatarInput, AvatarRow, ClassroomTeacher, validate_avatar},
    backgrounds_upload::{Room, ok_room_ids, room_of, shown},
    constants::LIMITS,
    guards::{Open, require_teacher},
    http::read_capped,
    own_voice::ready_voice_id,
    tutors::{
        ListedTutor, background_of_teacher, create_tutor, list_tutors, tutor_defaults,
        with_listed_voice,
    },
};

/// Making and saving count together.
pub(super) const LIMIT: Limit = plain("classroom-avatar", 60, HOUR);
pub(super) const MAX_BODY: usize = 16_000;

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/classroom/tutors");
    let get = door.account(None, list);
    let post = door.account(Some(&LIMIT), make);
    Router::new().route(door.path, exports().get(get).post(post).done())
}

/// The teacher as the pages of the tutors show them.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Shown<'a> {
    full_name: &'a str,
    photo_url: Option<&'a str>,
    nationality: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    open: Option<bool>,
}

impl<'a> Shown<'a> {
    pub(super) fn new(teacher: &'a ClassroomTeacher, open: Option<bool>) -> Self {
        Self {
            full_name: &teacher.full_name,
            photo_url: teacher.photo_url.as_deref(),
            nationality: &teacher.nationality,
            open,
        }
    }
}

/// The saved row as the wizard may send it back: a voice of today's list, and only a room that is still ok.
pub(super) fn for_wizard(
    tutor: &mut AvatarRow,
    teacher: &ClassroomTeacher,
    ok: &HashSet<String>,
) -> Room {
    with_listed_voice(&mut tutor.voice, &teacher.nationality);
    let own = tutor.background_id.take();
    let room = room_of(&tutor.traits, own.as_deref(), ok);
    tutor.background_id = shown(own.as_deref(), ok).map(str::to_owned);
    room
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Listed {
    #[serde(flatten)]
    tutor: ListedTutor,
    #[serde(flatten)]
    room: Room,
    /// It speaks in the voice that is ready now; one it named that has since gone reads as off.
    own_voice: bool,
}

async fn list(asked: Asked<Account>) -> Result<Response, Refusal> {
    let db = &asked.cx.db;
    let teacher = require_teacher(&asked.cx, asked.me.id, Open::Any).await?;
    let tutors = list_tutors(db, &teacher.id).await?;
    let rooms = tutors.iter().map(|t| t.avatar.background_id.clone());
    let ok = ok_room_ids(db, rooms).await?;
    let ready = ready_voice_id(db, &teacher.id).await?;
    let tutors = tutors.into_iter().map(|mut tutor| Listed {
        room: for_wizard(&mut tutor.avatar, &teacher, &ok),
        own_voice: ready.is_some() && tutor.avatar.own_voice_id == ready,
        tutor,
    });
    let tutors: Vec<Listed> = tutors.collect();
    let answer = json!({
        "teacher": Shown::new(&teacher, None),
        "tutors": tutors,
        "defaults": tutor_defaults(&teacher.full_name, &teacher.nationality),
        "limit": LIMITS.tutors_per_teacher,
    });
    Ok(no_store(StatusCode::OK, answer))
}

/// The form that was sent, checked. A room has to be one of the teacher's own that is still ok, and "my own voice" names the voice that is
/// ready now by its id: one made later is never switched on by it.
pub(super) async fn form_of(
    db: &Db,
    request: axum::extract::Request,
    teacher: &ClassroomTeacher,
    custom_status: &str,
) -> Result<AvatarInput, Refusal> {
    let body = read_capped(request, MAX_BODY).await?;
    let mut form = validate_avatar(&body, custom_status).map_err(Refusal::Text)?;
    let texts = [&form.name, &form.best_for, &form.persona, &form.greeting];
    if texts.into_iter().any(|text| has_nul(text)) {
        return Err(bad_request().into());
    }
    if let Some(Some(room)) = &form.background_id
        && (has_nul(room)
            || background_of_teacher(db, room, &teacher.id)
                .await?
                .is_none())
    {
        return Err(refused(code!("background_not_found")));
    }
    form.own_voice_id = match form.own_voice {
        None => None,
        Some(false) => Some(None),
        Some(true) => match ready_voice_id(db, &teacher.id).await? {
            None => return Err(refused(code!("voice_invalid"))),
            ready => Some(ready),
        },
    };
    Ok(form)
}

fn refused(code: eno_guard::ErrorCode) -> Refusal {
    eno_guard::ApiError::new(code, StatusCode::BAD_REQUEST).into()
}

async fn make(asked: Asked<Account>) -> Result<Response, Refusal> {
    let teacher = require_teacher(&asked.cx, asked.me.id, Open::Checked).await?;
    let db = asked.cx.db;
    // A new tutor has no likeness, so it cannot start with that look.
    let form = form_of(&db, asked.request, &teacher, "none").await?;
    let own = db.clone();
    let made = db.run_to_end(async move {
        let made = create_tutor(&own, &teacher.id, &form).await?;
        Ok::<_, Refusal>(made)
    });
    let answer = json!({ "tutor": made.await? });
    Ok(no_store(StatusCode::CREATED, answer))
}
