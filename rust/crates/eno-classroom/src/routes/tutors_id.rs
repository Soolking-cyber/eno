//! `src/app/api/classroom/tutors/[id]/route.ts`; unit `area:classroom#2`, note `area-classroom-2.md`.
//!
//! One of the caller's own tutors: read, saved, archived. ⛔ Always looked up through its teacher, and another teacher's is not found.

#![warn(unused, clippy::all, clippy::todo)]

use axum::{Router, http::StatusCode, response::Response};
use eno_core::cx::Cx;
use eno_db::{Db, DbError, sqlx};
use eno_guard::{ApiError, code, exports};
use eno_session::admin::Account;
use serde::Serialize;
use serde_json::{Value, json};

use super::{
    me::{Asked, Door, Refusal, no_store, not_found},
    tutors::{LIMIT, Shown, for_wizard, form_of},
};
use crate::{
    avatar::{AvatarRow, ClassroomTeacher},
    backgrounds_upload::{Room, ok_room_ids},
    config::classroom_open_for,
    guards::{Open, require_teacher},
    own_voice::ready_voice_id,
    tutors::{Tutor, archive_tutor, tutor_defaults, tutor_of_teacher, update_tutor},
};

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/classroom/tutors/{id}");
    let get = door.account(None, read);
    let put = door.account(Some(&LIMIT), save);
    let delete = door.account(None, archive);
    let methods = exports().get(get).put(put).delete(delete);
    Router::new().route(door.path, methods.done())
}

fn unknown() -> ApiError {
    not_found(code!("tutor_not_found"))
}

async fn own_tutor(
    db: &Db,
    id: Option<String>,
    teacher: &ClassroomTeacher,
) -> Result<Tutor, Refusal> {
    let id = Value::from(id.ok_or(unknown())?);
    let tutor = tutor_of_teacher(db, &id, &teacher.id).await?;
    Ok(tutor.ok_or(unknown())?)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Read {
    #[serde(flatten)]
    tutor: AvatarRow,
    #[serde(flatten)]
    room: Room,
    /// It speaks in the voice that is ready now.
    own_voice: bool,
    /// Its seats that are not removed.
    students: i64,
}

/// `AVATAR_SELECT` of one tutor.
async fn row_of(db: &Db, id: &str) -> Result<AvatarRow, DbError> {
    let row = sqlx::query_as(
        r#"SELECT id, name, "bestFor", "backgroundId", "ownVoiceId", persona, greeting, traits, voice, look, "libraryAvatarId",
                  "customStatus", "photoConsentAt", "createdAt", "updatedAt"
           FROM "ClassroomAvatar" WHERE id = $1"#,
    );
    Ok(row.bind(id).fetch_one(db).await?)
}

async fn students_of(db: &Db, id: &str) -> Result<i64, DbError> {
    let count = sqlx::query_scalar(
        r#"SELECT count(*) FROM "ClassroomEnrollment" WHERE "avatarId" = $1 AND status <> 'removed'"#,
    );
    Ok(count.bind(id).fetch_one(db).await?)
}

async fn read(mut asked: Asked<Account>) -> Result<Response, Refusal> {
    let id = asked.param().await;
    let (cx, me) = (asked.cx, asked.me.id);
    let db = &cx.db;
    let teacher = require_teacher(&cx, me, Open::Any).await?;
    let id = own_tutor(db, id, &teacher).await?.id;
    let (mut tutor, students, (open, _)) = tokio::try_join!(
        row_of(db, &id),
        students_of(db, &id),
        classroom_open_for(&cx, me, false),
    )?;
    let ok = ok_room_ids(db, [tutor.background_id.clone()]).await?;
    let own_voice = match tutor.own_voice_id.as_deref() {
        None | Some("") => false,
        named => ready_voice_id(db, &teacher.id).await?.as_deref() == named,
    };
    let room = for_wizard(&mut tutor, &teacher, &ok);
    let answer = json!({
        "teacher": Shown::new(&teacher, Some(open)),
        "tutor": Read { tutor, room, own_voice, students },
        "defaults": tutor_defaults(&teacher.full_name, &teacher.nationality),
    });
    Ok(no_store(StatusCode::OK, answer))
}

async fn save(mut asked: Asked<Account>) -> Result<Response, Refusal> {
    let id = asked.param().await;
    let teacher = require_teacher(&asked.cx, asked.me.id, Open::Checked).await?;
    let db = asked.cx.db;
    // Before the body: another teacher's tutor is not found, whatever was sent.
    let found = own_tutor(&db, id, &teacher).await?;
    let form = form_of(&db, asked.request, &teacher, &found.custom_status).await?;
    let own = db.clone();
    let saved = db.run_to_end(async move {
        let saved = update_tutor(&own, &teacher.id, &found.id, &form).await?;
        Ok::<_, Refusal>(saved)
    });
    let answer = json!({ "tutor": saved.await? });
    Ok(no_store(StatusCode::OK, answer))
}

/// ⛔ Whatever the switch of the classroom says: tidying up is always open.
async fn archive(mut asked: Asked<Account>) -> Result<Response, Refusal> {
    let id = asked.param().await;
    let teacher = require_teacher(&asked.cx, asked.me.id, Open::Any).await?;
    let id = id.ok_or(unknown())?;
    let db = asked.cx.db;
    let own = db.clone();
    let done = db.run_to_end(async move {
        archive_tutor(&own, &teacher.id, &id).await?;
        Ok::<_, Refusal>(())
    });
    done.await?;
    Ok(no_store(StatusCode::OK, json!({ "ok": true })))
}
