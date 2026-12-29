//! `src/app/api/classroom/sessions/[id]/token/route.ts`; unit `area:classroom#2`, note `area-classroom-2.md`.
//!
//! The Spatius token of a live session: the page's key to the 3D face. ⛔ One for a session and a few more for a reload, counted before it is
//! made. When it cannot be had, the session goes on as voice alone, and its row says so, so that the costs stay honest.

#![warn(unused, clippy::all, clippy::todo)]

use axum::{Router, http::StatusCode, response::Response};
use eno_base::log::log_warn;
use eno_core::cx::Cx;
use eno_db::{Db, DbError, DbTime, sqlx};
use eno_guard::{ApiError, ErrorCode, Limit, code, exports};
use serde_json::{Map, json};
use uuid::Uuid;

use super::me::{
    Asked, Door, HOUR, Refusal, conflict, log_failure, no_store, not_found, one_row, plain,
};
use crate::{
    config::{classroom_open_for, read_classroom_config_fresh},
    constants::LIMITS,
    limits::{Kind, under13},
    spatius::{SpatiusConfig, mint_session_token, spatius_config, token_expire_at},
};

const LIMIT: Limit = plain("classroom-token", 30, HOUR);

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/classroom/sessions/{id}/token");
    let post = door.profile(Some(&LIMIT), give);
    Router::new().route(door.path, exports().post(post).done())
}

fn unknown() -> ApiError {
    not_found(code!("session_not_found"))
}

async fn give(mut asked: Asked) -> Result<Response, Refusal> {
    let id = asked.param().await.ok_or(unknown())?;
    let (cx, me) = (asked.cx, asked.me.id);
    let db = cx.db.clone();
    // ⛔ To its end: a mint that was counted is made, and one that fails switches the session to voice.
    db.run_to_end(async move {
        let spatius = spatius_config(&cx.config);
        token(&cx, spatius, &id, me).await
    })
    .await
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Session {
    status: String,
    mode: String,
    ends_at: DbTime,
    tester_id: Option<Uuid>,
    learner_id: Option<String>,
    owner_id: Option<Uuid>,
    kind: Option<String>,
    birth_year: Option<i32>,
    withdrawn_at: Option<DbTime>,
    /// None: a teacher tries a tutor.
    seat_status: Option<String>,
    seat_learner_id: Option<String>,
    teacher_profile_id: Uuid,
}

async fn session_of(db: &Db, id: &str) -> Result<Option<Session>, DbError> {
    let session = sqlx::query_as(
        r#"SELECT s.status, s.mode, s."endsAt", s."testerId", s."learnerId",
                  l."ownerId", l.kind, l."birthYear", l."withdrawnAt",
                  e.status AS "seatStatus", e."learnerId" AS "seatLearnerId",
                  t."profileId" AS "teacherProfileId"
           FROM "ClassroomSession" s
           JOIN "ClassroomAvatar" a ON a.id = s."avatarId"
           JOIN "TeacherProfile" t ON t.id = a."teacherProfileId"
           LEFT JOIN "ClassroomLearner" l ON l.id = s."learnerId"
           LEFT JOIN "ClassroomEnrollment" e ON e.id = s."enrollmentId"
           WHERE s.id = $1"#,
    );
    Ok(session.bind(id).fetch_optional(db).await?)
}

impl Session {
    /// The one who practises, not the teacher whose tutor it is.
    fn is_of(&self, me: Uuid) -> bool {
        self.tester_id == Some(me) || self.owner_id == Some(me)
    }

    /// Why the row itself allows no face. No seconds of grace here, unlike a turn.
    fn refusal(&self, now: DbTime) -> Option<ErrorCode> {
        if self.status != "live" || self.ends_at <= now {
            return Some(code!("session_over"));
        }
        let seat = self.seat_status.as_deref()?;
        let gone = seat != "active"
            || self.seat_learner_id != self.learner_id
            || self.withdrawn_at.is_some();
        gone.then_some(code!("seat_inactive"))
    }

    fn is_of_a_young_child(&self, now: DbTime) -> bool {
        let kind = self.kind.as_deref().map(Kind::from_db);
        kind.is_some_and(|kind| under13(kind, self.birth_year, now))
    }
}

/// ⛔ Counted first and in one statement: two tabs cannot both take the last one.
async fn count_mint(db: &Db, id: &str) -> Result<bool, DbError> {
    let counted = sqlx::query(
        r#"UPDATE "ClassroomSession" SET "tokenMints" = "tokenMints" + 1, "updatedAt" = $2
           WHERE id = $1 AND status = 'live' AND "tokenMints" < $3"#,
    );
    let counted = counted.bind(id).bind(DbTime::now());
    let counted = counted.bind(LIMITS.token_mints_per_session);
    Ok(counted.execute(db.one_write()).await?.rows_affected() > 0)
}

async fn voice_alone(db: &Db, id: &str) -> Result<(), DbError> {
    let switched = sqlx::query(
        r#"UPDATE "ClassroomSession" SET mode = 'voice', "updatedAt" = $2 WHERE id = $1"#,
    );
    let switched = switched.bind(id).bind(DbTime::now());
    one_row(&switched.execute(db.one_write()).await?)
}

/// `spatius`: None where no account is set up.
pub(super) async fn token(
    cx: &Cx,
    spatius: Option<SpatiusConfig>,
    id: &str,
    me: Uuid,
) -> Result<Response, Refusal> {
    let db = &cx.db;
    let session = session_of(db, id).await?;
    let session = session.filter(|s| s.is_of(me)).ok_or(unknown())?;
    let now = DbTime::now();
    if let Some(code) = session.refusal(now) {
        return Err(conflict(code).into());
    }
    let no_face = conflict(code!("avatar_unavailable"));
    let spatius = spatius.filter(|_| session.mode == "avatar");
    let spatius = spatius.ok_or(no_face)?;
    // Read again at every mint: "off" stops the next reload's face, not only the next session's.
    if !classroom_open_for(cx, session.teacher_profile_id, true)
        .await?
        .0
    {
        let closed = ApiError::new(code!("classroom_closed"), StatusCode::FORBIDDEN);
        return Err(closed.into());
    }
    // ⛔ Under 13 no animated avatar until Spatius agrees in writing (its terms, section 11).
    if session.is_of_a_young_child(now)
        && !read_classroom_config_fresh(db).await.spatius_children_ok
    {
        return Err(no_face.into());
    }
    if !count_mint(db, id).await? {
        return Err(conflict(code!("token_limit")).into());
    }
    let expires = token_expire_at(session.ends_at, now);
    match mint_session_token(cx, &spatius, expires).await {
        Ok(token) => {
            let face = json!({ "token": token, "appId": spatius.app_id, "region": spatius.region });
            Ok(no_store(StatusCode::OK, face))
        }
        Err(error) => {
            let detail = [("status".to_owned(), json!(error.status))];
            let message = "[classroom] spatius token failed — session goes voice-only";
            log_warn(message, Map::from_iter(detail));
            if let Err(error) = voice_alone(db, id).await {
                log_failure("classroom.token.voice", error.to_string(), &[]);
            }
            let code = code!("avatar_unavailable");
            Err(ApiError::new(code, StatusCode::SERVICE_UNAVAILABLE).into())
        }
    }
}
