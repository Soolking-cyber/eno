//! `src/app/api/classroom/seats/[id]/detail/route.ts`; unit `area:classroom#1`, note `area-classroom-1.md`.
//!
//! The teacher's page for one student: the settings, what is worked on, the plan of the next session and the sessions with their numbers.

#![warn(unused, clippy::all, clippy::todo)]

use axum::{Router, http::StatusCode, response::Response};
use eno_core::cx::Cx;
use eno_db::{Db, DbError, DbTime, sqlx};
use eno_guard::only_get;
use js_compat::number::round;
use serde::Serialize;
use serde_json::Value;
use tokio::try_join;

use super::{
    me::{Asked, Door, Refusal, no_store},
    plans::{PlanShown, WAITING, Waiting, plan_of},
    seats_id::own_seat,
};
use crate::{
    focus::{FocusItem, parse_focus_items},
    guards::{Open, require_teacher},
    limits::{AgeBand, Kind, age_band},
    plans::{PlanRow, pick_plan},
    seats::{SeatSettings, settings_of},
};

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/classroom/seats/{id}/detail");
    let get = door.profile(None, show);
    Router::new().route(door.path, only_get(get))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Detail {
    seat: Seat,
    next_plan: Option<PlanShown>,
    sessions: Vec<Session>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Seat {
    id: String,
    status: String,
    settings: SeatSettings,
    tutor_id: String,
    learner: Option<Learner>,
    working_on: Vec<FocusItem>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Learner {
    display_name: String,
    kind: String,
    band: AgeBand,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Session {
    id: String,
    started_at: DbTime,
    status: String,
    feedback_status: String,
    talk_seconds: f64,
    turns: i32,
    scores: Option<Value>,
    mistakes: i32,
    unseen: bool,
    flagged: bool,
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct SessionRow {
    id: String,
    started_at: DbTime,
    status: String,
    feedback_status: String,
    learner_speech_ms: i32,
    turn_count: i32,
    scores: Option<Value>,
    mistakes: i32,
    unseen: bool,
    flagged: bool,
}

impl From<SessionRow> for Session {
    fn from(row: SessionRow) -> Self {
        Self {
            id: row.id,
            started_at: row.started_at,
            status: row.status,
            feedback_status: row.feedback_status,
            talk_seconds: round(f64::from(row.learner_speech_ms) / 1000.0),
            turns: row.turn_count,
            scores: row.scores,
            mistakes: row.mistakes,
            unseen: row.unseen,
            flagged: row.flagged,
        }
    }
}

async fn show(mut asked: Asked) -> Result<Response, Refusal> {
    let teacher = require_teacher(&asked.cx, asked.me.id, Open::Any).await?;
    let id = asked.param().await;
    let db = &asked.cx.db;
    let seat = own_seat(db, id, &teacher.id).await?;
    let now = DbTime::now();
    let learner = seat.learner_id.as_deref();
    let (learner, plans, sessions) = try_join!(
        learner_of(db, learner, now),
        waiting(db, &seat.id),
        sessions_of(db, &seat.id, learner),
    )?;
    let detail = Detail {
        next_plan: pick_plan(&plans).map(PlanShown::from),
        sessions,
        seat: Seat {
            settings: settings_of(&seat),
            working_on: parse_focus_items(&seat.focus_items),
            id: seat.id,
            status: seat.status,
            tutor_id: seat.avatar_id,
            learner,
        },
    };
    Ok(no_store(StatusCode::OK, detail))
}

async fn learner_of(db: &Db, id: Option<&str>, now: DbTime) -> Result<Option<Learner>, DbError> {
    let Some(id) = id else {
        return Ok(None);
    };
    let row: Option<(String, String, Option<i32>)> = sqlx::query_as(
        r#"SELECT "displayName", kind, "birthYear" FROM "ClassroomLearner" WHERE id = $1"#,
    )
    .bind(id)
    .fetch_optional(db)
    .await?;
    Ok(row.map(|(display_name, kind, born)| {
        let of = if kind == "child" {
            Kind::Child
        } else {
            Kind::SelfLearner
        };
        Learner {
            band: age_band(of, born, now),
            display_name,
            kind,
        }
    }))
}

async fn waiting(db: &Db, seat: &str) -> Result<Vec<PlanRow>, DbError> {
    let plans = sqlx::query_as::<_, Waiting>(WAITING).bind(seat);
    let plans = plans.fetch_all(db).await?;
    Ok(plans.into_iter().map(plan_of).collect())
}

/// Those of the learner who has the seat now, never of one before.
async fn sessions_of(db: &Db, seat: &str, learner: Option<&str>) -> Result<Vec<Session>, DbError> {
    let rows: Vec<SessionRow> = sqlx::query_as(
        r#"SELECT s.id, s."startedAt", s.status, s."feedbackStatus", s."learnerSpeechMs", s."turnCount",
                  nullif(f.scores, 'null'::jsonb) AS scores,
                  CASE WHEN jsonb_typeof(f.mistakes) = 'array' THEN jsonb_array_length(f.mistakes) ELSE 0 END AS mistakes,
                  s."feedbackStatus" = 'ready' AND f."sessionId" IS NOT NULL AND f."teacherSeenAt" IS NULL AS unseen,
                  coalesce(f."safetyFlag", '') <> '' AS flagged
             FROM "ClassroomSession" s LEFT JOIN "ClassroomFeedback" f ON f."sessionId" = s.id
            WHERE s."enrollmentId" = $1 AND s."learnerId" IS NOT DISTINCT FROM $2
            ORDER BY s."startedAt" DESC, s.id LIMIT 30"#,
    )
    .bind(seat)
    .bind(learner)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(Session::from).collect())
}
