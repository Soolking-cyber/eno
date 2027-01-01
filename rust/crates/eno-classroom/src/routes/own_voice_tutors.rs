//! `src/app/api/classroom/own-voice/tutors/route.ts`; unit `area:classroom#1`, note `area-classroom-1.md`.
//!
//! `POST { tutorIds, on }`: which of the teacher's tutors speak in the teacher's own voice. On only while that voice is ready, off always.

#![warn(unused, clippy::all, clippy::todo)]

use axum::{Router, http::StatusCode, response::Response};
use eno_core::cx::Cx;
use eno_db::{Db, DbError, DbTime, sqlx};
use eno_guard::{Limit, code, exports};
use eno_session::admin::Account;
use serde_json::{Value, json};

use super::me::{
    Asked, Door, HOUR, Refusal, bad_request, conflict, has_nul, no_store, plain, too_long,
};
use crate::{
    constants::LIMITS,
    guards::{Open, require_teacher},
    http::read_capped,
    own_voice::ready_voice_id,
};

const LIMIT: Limit = plain("classroom-own-voice-tutors", 120, HOUR);
const MAX_BODY: usize = 4_096;

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/classroom/own-voice/tutors");
    let post = door.account(Some(&LIMIT), switch);
    Router::new().route(door.path, exports().post(post).done())
}

/// The ids that can be one, doubles kept. None for no list, and for more than a teacher has tutors.
fn tutor_ids(value: Option<&Value>) -> Option<Vec<String>> {
    let ids = value?.as_array()?.iter().filter_map(Value::as_str);
    let ids: Vec<String> = ids
        .filter(|id| !id.is_empty() && !too_long(id))
        .map(str::to_owned)
        .collect();
    let most = usize::try_from(LIMITS.tutors_per_teacher).unwrap_or(0);
    (ids.len() <= most).then_some(ids)
}

async fn switch(asked: Asked<Account>) -> Result<Response, Refusal> {
    let teacher = require_teacher(&asked.cx, asked.me.id, Open::Any).await?;
    let body = read_capped(asked.request, MAX_BODY).await?;
    let ids = tutor_ids(body.get("tutorIds"));
    let on = body.get("on").and_then(Value::as_bool);
    let (Some(mut ids), Some(on)) = (ids, on) else {
        return Err(bad_request().into());
    };
    ids.retain(|id| !has_nul(id));
    let db = asked.cx.db;
    // ⛔ On names this ready voice by its id. Deleted at the same moment, it leaves the tutor its stock voice, and a voice made later is
    // never switched on by an old choice.
    let ready = ready_voice_id(&db, &teacher.id).await?;
    if on && ready.is_none() {
        return Err(conflict(code!("voice_invalid")).into());
    }
    let own = db.clone();
    let speaking = db.run_to_end(async move { save(&own, &teacher.id, ids, on, ready).await });
    let speaking = json!({ "ownVoiceTutorIds": speaking.await? });
    Ok(no_store(StatusCode::OK, speaking))
}

/// The tutors that speak in the ready voice after it.
async fn save(
    db: &Db,
    teacher: &str,
    ids: Vec<String>,
    on: bool,
    ready: Option<String>,
) -> Result<Vec<String>, DbError> {
    let voice = ready.as_deref().filter(|_| on);
    sqlx::query(
        r#"UPDATE "ClassroomAvatar" SET "ownVoiceId" = $3, "updatedAt" = $4
           WHERE id = ANY($1) AND "teacherProfileId" = $2 AND "archivedAt" IS NULL"#,
    )
    .bind(ids)
    .bind(teacher)
    .bind(voice)
    .bind(DbTime::now())
    .execute(db.one_write())
    .await?;
    let Some(ready) = ready else {
        return Ok(Vec::new());
    };
    let speaking = sqlx::query_scalar(
        r#"SELECT id FROM "ClassroomAvatar"
           WHERE "teacherProfileId" = $1 AND "archivedAt" IS NULL AND "ownVoiceId" = $2 ORDER BY id"#,
    );
    Ok(speaking.bind(teacher).bind(ready).fetch_all(db).await?)
}
