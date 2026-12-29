//! `src/app/api/classroom/seats/[id]/route.ts`; unit `area:classroom#1`, note `area-classroom-1.md`.
//!
//! The teacher changes a seat (settings, tutor, pause, a new invitation) or takes it away.

#![warn(unused, clippy::all, clippy::todo)]

use axum::{Router, http::StatusCode, response::Response};
use eno_core::cx::Cx;
use eno_db::{Db, DbError, DbTime, Tx, sqlx};
use eno_guard::{Limit, code, exports};
use serde_json::{Map, Value, json};

use super::{
    me::{Asked, Door, HOUR, Refusal, bad_request, conflict, no_store, not_found, plain},
    seats::{MAX_BODY, lock_teacher, named_tutor, roster, settled},
};
use crate::{
    guards::{Open, require_teacher},
    http::read_capped,
    seats::{
        EnrollmentRow, NewInvite, SeatSettings, new_invite, seat_of_teacher, settings_of,
        validate_seat_settings,
    },
};

const LIMIT: Limit = plain("classroom-seat-edit", 300, HOUR);

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/classroom/seats/{id}");
    let (patch, delete) = (
        door.profile(Some(&LIMIT), change),
        door.profile(None, remove),
    );
    Router::new().route(door.path, exports().patch(patch).delete(delete).done())
}

/// The seat of the path, if it is this teacher's and not taken away.
pub(super) async fn own_seat(
    db: &Db,
    id: Option<String>,
    teacher: &str,
) -> Result<EnrollmentRow, Refusal> {
    let seat = match id {
        Some(id) => seat_of_teacher(db, &id, teacher).await?,
        None => None,
    };
    let seat = seat.filter(|seat| seat.status != "removed");
    Ok(seat.ok_or(not_found(code!("seat_not_found")))?)
}

/// `active` and `paused` turn into each other. Naming the status the seat has changes nothing.
fn next_status(body: &Map<String, Value>, now: &str) -> Option<&'static str> {
    let asked = match body.get("status") {
        None => now,
        Some(asked) => asked.as_str()?,
    };
    match (now, asked) {
        ("active" | "paused", "paused") => Some("paused"),
        ("active" | "paused", "active") => Some("active"),
        ("invited", "invited") => Some("invited"),
        _ => None,
    }
}

struct Change {
    settings: SeatSettings,
    status: &'static str,
    invite: Option<NewInvite>,
    /// The key `tutorId` of the body, `null` too.
    tutor: Option<Value>,
}

impl Change {
    fn read(body: &Map<String, Value>, seat: &EnrollmentRow) -> Result<Self, Refusal> {
        let current = settings_of(seat);
        let settings = settled(validate_seat_settings(body, Some(&current)))?;
        let status = next_status(body, &seat.status).ok_or(bad_request())?;
        let again = body.get("reinvite") == Some(&Value::Bool(true));
        if again && seat.status != "invited" {
            return Err(bad_request().into());
        }
        Ok(Self {
            settings,
            status,
            invite: again.then(|| new_invite(DbTime::now())),
            tutor: body.get("tutorId").cloned(),
        })
    }
}

async fn change(mut asked: Asked) -> Result<Response, Refusal> {
    let teacher = require_teacher(&asked.cx, asked.me.id, Open::Checked).await?;
    let id = asked.param().await;
    let db = asked.cx.db;
    let seat = own_seat(&db, id, &teacher.id).await?;
    let body = read_capped(asked.request, MAX_BODY).await?;
    let (change, own) = (Change::read(&body, &seat)?, teacher.id.clone());
    let written = db.transaction(move |tx| Box::pin(write(tx, own, seat, change)));
    if !written.await? {
        return Err(conflict(code!("seat_inactive")).into());
    }
    let seats = roster(&db, &teacher.id).await?;
    Ok(no_store(StatusCode::OK, json!({ "seats": seats })))
}

/// ⛔ Only while the seat is still what was read: a learner who left meanwhile stays gone, and a seat claimed meanwhile is not invited to
/// again. ⛔ A new tutor is read under the lock of the teacher, so that it cannot be archived in between.
async fn write(
    tx: &mut Tx<'_>,
    teacher: String,
    seat: EnrollmentRow,
    change: Change,
) -> Result<bool, Refusal> {
    let tutor = match &change.tutor {
        Some(named) => {
            lock_teacher(tx, &teacher).await?;
            named_tutor(tx, named, &teacher).await?.id
        }
        None => seat.avatar_id.clone(),
    };
    let settings = change.settings;
    let (code, until) = change
        .invite
        .map(|invite| (invite.invite_code, invite.invite_expires_at))
        .unzip();
    let done = sqlx::query(
        r#"UPDATE "ClassroomEnrollment"
              SET "seatName" = $4, level = $5, "sessionMinutes" = $6, "sessionsPerWeek" = $7, strictness = $8, "focusNote" = $9,
                  "avatarId" = $10, status = $11, "updatedAt" = $12,
                  "inviteCode" = coalesce($13, "inviteCode"), "inviteExpiresAt" = coalesce($14, "inviteExpiresAt")
            WHERE id = $1 AND "avatarId" = $2 AND status = $3"#,
    )
    .bind(&seat.id)
    .bind(&seat.avatar_id)
    .bind(&seat.status)
    .bind(&settings.seat_name)
    .bind(settings.level.as_str())
    .bind(settings.session_minutes)
    .bind(settings.sessions_per_week)
    .bind(settings.strictness.as_str())
    .bind(&settings.focus_note)
    .bind(tutor)
    .bind(change.status)
    .bind(DbTime::now())
    .bind(code)
    .bind(until)
    .execute(&mut **tx)
    .await?;
    Ok(done.rows_affected() > 0)
}

async fn remove(mut asked: Asked) -> Result<Response, Refusal> {
    let teacher = require_teacher(&asked.cx, asked.me.id, Open::Any).await?;
    let id = asked.param().await;
    let db = asked.cx.db;
    let seat = own_seat(&db, id, &teacher.id).await?;
    let own = db.clone();
    db.run_to_end(async move { take_away(&own, &seat).await })
        .await?;
    let seats = roster(&db, &teacher.id).await?;
    Ok(no_store(StatusCode::OK, json!({ "seats": seats })))
}

/// An invitation nobody took holds no data of a learner and simply goes. ⛔ One that was taken since the seat was read is kept as a removed
/// seat, never deleted with the family's join.
async fn take_away(db: &Db, seat: &EnrollmentRow) -> Result<(), DbError> {
    if seat.status == "invited" {
        let gone = sqlx::query(
            r#"DELETE FROM "ClassroomEnrollment" WHERE id = $1 AND status = 'invited'"#,
        );
        let gone = gone.bind(&seat.id).execute(db.one_write()).await?;
        if gone.rows_affected() > 0 {
            return Ok(());
        }
    }
    sqlx::query(
        r#"UPDATE "ClassroomEnrollment" SET status = 'removed', "removedAt" = $2, "inviteCode" = NULL, "updatedAt" = $2
           WHERE id = $1 AND status IN ('active', 'paused')"#,
    )
    .bind(&seat.id)
    .bind(DbTime::now())
    .execute(db.one_write())
    .await?;
    Ok(())
}
