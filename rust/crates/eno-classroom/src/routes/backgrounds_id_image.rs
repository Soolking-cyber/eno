//! `src/app/api/classroom/backgrounds/[id]/image/route.ts`; unit `area:classroom#1`, note `area-classroom-1.md`.
//!
//! The picture of an uploaded room, for its teacher, for a family with a seat in that teacher's class, and for the eno team. ⛔ Everybody
//! else gets 404, never "forbidden": an id says nothing. ⛔ Kept by the visitor's browser alone and shortly, so a picture that was taken
//! down is gone within minutes.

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
use eno_trust::user_blocks::is_staff_profile;
use uuid::Uuid;

use super::me::{Asked, Door, HOUR, Refusal, not_found, plain, too_long};

const LIMIT: Limit = plain("classroom-background-image", 600, HOUR);

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/classroom/backgrounds/{id}/image");
    let get = door.account(Some(&LIMIT), show);
    Router::new().route(door.path, only_get(get))
}

async fn show(mut asked: Asked<Account>) -> Result<Response, Refusal> {
    let unknown = not_found(code!("background_not_found"));
    let id = asked.param().await.filter(|id| !id.is_empty());
    let id = id.filter(|id| !too_long(id)).ok_or(unknown)?;
    let thumb = asked.query().get("size") == Some("thumb");
    let (cx, me) = (&asked.cx, asked.me.id);
    let room: Option<(String, String, Uuid)> = sqlx::query_as(
        r#"SELECT b."teacherProfileId", b.status, t."profileId"
             FROM "ClassroomBackground" b JOIN "TeacherProfile" t ON t.id = b."teacherProfileId"
            WHERE b.id = $1"#,
    )
    .bind(&id)
    .fetch_optional(&cx.db)
    .await?;
    let (teacher, status, owner) = room.ok_or(unknown)?;
    let staff = is_staff_profile(cx, me).await.unwrap_or(false);
    let allowed = staff || status == "ok" && (owner == me || has_seat(cx, me, &teacher).await?);
    if !allowed {
        return Err(unknown.into());
    }
    // Only the size asked for leaves the database.
    let picture = sqlx::query_scalar(if thumb {
        r#"SELECT thumb FROM "ClassroomBackground" WHERE id = $1"#
    } else {
        r#"SELECT image FROM "ClassroomBackground" WHERE id = $1"#
    });
    let picture: Option<Vec<u8>> = picture.bind(&id).fetch_optional(&cx.db).await?;
    let picture = picture.ok_or(unknown)?;
    let head = [
        (header::CONTENT_TYPE, "image/webp"),
        (header::CACHE_CONTROL, "private, max-age=300"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ];
    Ok((head, picture).into_response())
}

/// A learner of this account sits in a class of the teacher, with any tutor of theirs: a session that began before the teacher changed the
/// room keeps its picture.
async fn has_seat(cx: &Cx, me: Uuid, teacher: &str) -> Result<bool, Refusal> {
    let seat = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM "ClassroomEnrollment" e
                            JOIN "ClassroomLearner" l ON l.id = e."learnerId"
                            JOIN "ClassroomAvatar" a ON a.id = e."avatarId"
                           WHERE e.status IN ('active', 'paused') AND l."ownerId" = $1 AND a."teacherProfileId" = $2)"#,
    );
    Ok(seat.bind(me).bind(teacher).fetch_one(&cx.db).await?)
}
