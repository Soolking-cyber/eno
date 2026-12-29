//! `src/app/api/classroom/seats/route.ts`; unit `area:classroom#1`, note `area-classroom-1.md`.
//!
//! The teacher's roster, also while the classroom is closed, and "Add student": a seat with its settings, its tutor and an invitation that
//! works once.

#![warn(unused, clippy::all, clippy::todo)]

use axum::{Router, http::StatusCode, response::Response};
use eno_core::cx::Cx;
use eno_db::{Db, DbError, DbTime, LockKey, Tx, cuid, sqlx};
use eno_guard::{Limit, code, exports};
use serde_json::{Value, json};

use super::me::{
    Asked, DAY, Door, Refusal, bad_request, conflict, has_nul, no_store, not_found, plain,
};
use crate::{
    constants::LIMITS,
    guards::{Open, require_teacher},
    http::read_capped,
    seats::{
        RosterSeat, SeatRefusal, SeatSettings, list_seats, new_invite, validate_seat_settings,
    },
    tutors::{Tutor, default_tutor, teacher_lock, tutor_of_teacher},
};

const LIMIT: Limit = plain("classroom-seat-create", 60, DAY);
pub(super) const MAX_BODY: usize = 4_000;

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/classroom/seats");
    let get = door.profile(None, list);
    let post = door.profile(Some(&LIMIT), add);
    Router::new().route(door.path, exports().get(get).post(post).done())
}

pub(super) async fn roster(db: &Db, teacher: &str) -> Result<Vec<RosterSeat>, DbError> {
    list_seats(db, teacher, DbTime::now()).await
}

async fn list(asked: Asked) -> Result<Response, Refusal> {
    let teacher = require_teacher(&asked.cx, asked.me.id, Open::Any).await?;
    let seats = roster(&asked.cx.db, &teacher.id).await?;
    Ok(no_store(StatusCode::OK, json!({ "seats": seats })))
}

/// The settings of a seat, or the answer that refuses them.
pub(super) fn settled(checked: Result<SeatSettings, SeatRefusal>) -> Result<SeatSettings, Refusal> {
    let settings = checked.map_err(|refusal| match refusal {
        SeatRefusal::SeatNameRequired => Refusal::Text("seat_name_required"),
        SeatRefusal::BadRequest => bad_request().into(),
        SeatRefusal::Publish(code) => Refusal::Text(code.as_str()),
    })?;
    if has_nul(&settings.seat_name) || has_nul(&settings.focus_note) {
        return Err(bad_request().into());
    }
    Ok(settings)
}

/// ⛔ Under the lock of the teacher: two quick taps cannot both pass the count, and the tutor cannot be archived before the seat names it.
pub(super) async fn lock_teacher(tx: &mut Tx<'_>, teacher: &str) -> Result<(), DbError> {
    tx.lock(&LockKey::extended(teacher_lock(teacher))).await
}

/// The tutor a body names. ⛔ `null` names nobody: only a missing key leaves the choice open.
pub(super) async fn named_tutor(
    tx: &mut Tx<'_>,
    named: &Value,
    teacher: &str,
) -> Result<Tutor, Refusal> {
    let tutor = match named {
        Value::String(id) if has_nul(id) => None,
        named => tutor_of_teacher(&mut **tx, named, teacher).await?,
    };
    Ok(tutor.ok_or(not_found(code!("tutor_not_found")))?)
}

async fn add(asked: Asked) -> Result<Response, Refusal> {
    let (cx, me) = (asked.cx, asked.me.id);
    let teacher = require_teacher(&cx, me, Open::Checked).await?;
    let body = read_capped(asked.request, MAX_BODY).await?;
    let settings = settled(validate_seat_settings(&body, None))?;
    let (named, own) = (body.get("tutorId").cloned(), teacher.id.clone());
    let made = cx
        .db
        .transaction(move |tx| Box::pin(insert(tx, own, named, settings)));
    let id = made.await?;
    let seats = roster(&cx.db, &teacher.id).await?;
    let answer = json!({ "id": id, "seats": seats });
    Ok(no_store(StatusCode::CREATED, answer))
}

async fn insert(
    tx: &mut Tx<'_>,
    teacher: String,
    named: Option<Value>,
    settings: SeatSettings,
) -> Result<String, Refusal> {
    lock_teacher(tx, &teacher).await?;
    let tutor = match named {
        Some(named) => named_tutor(tx, &named, &teacher).await?,
        None => {
            let oldest = default_tutor(&mut **tx, &teacher).await?;
            oldest.ok_or(conflict(code!("avatar_required")))?
        }
    };
    let count: i64 = sqlx::query_scalar(
        r#"SELECT count(*) FROM "ClassroomEnrollment" e JOIN "ClassroomAvatar" a ON a.id = e."avatarId"
           WHERE a."teacherProfileId" = $1 AND e.status <> 'removed'"#,
    )
    .bind(&teacher)
    .fetch_one(&mut **tx)
    .await?;
    if count >= LIMITS.seats_per_teacher {
        return Err(conflict(code!("seat_limit")).into());
    }
    let (id, now) = (cuid(), DbTime::now());
    let invite = new_invite(now);
    sqlx::query(
        r#"INSERT INTO "ClassroomEnrollment"
             (id, "avatarId", "seatName", level, "sessionMinutes", "sessionsPerWeek", strictness, "focusNote",
              "inviteCode", "inviteExpiresAt", "createdAt", "updatedAt")
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $11)"#,
    )
    .bind(&id)
    .bind(&tutor.id)
    .bind(&settings.seat_name)
    .bind(settings.level.as_str())
    .bind(settings.session_minutes)
    .bind(settings.sessions_per_week)
    .bind(settings.strictness.as_str())
    .bind(&settings.focus_note)
    .bind(&invite.invite_code)
    .bind(invite.invite_expires_at)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(id)
}
