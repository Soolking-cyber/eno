//! `src/app/api/classroom/sessions/[id]/route.ts`; unit `area:classroom#2`, note `area-classroom-2.md`.
//!
//! The report and the words of a session as this viewer may see them, and the teacher's private note. Reading a report that is ready takes
//! away the "new report" dot of that side.

#![warn(unused, clippy::all, clippy::todo)]

use axum::{Router, http::StatusCode, response::Response};
use eno_core::cx::Cx;
use eno_db::{Db, DbTime, sqlx};
use eno_guard::{ApiError, Limit, code, exports};
use serde::Serialize;
use serde_json::{Value, json};

use super::me::{
    Asked, Door, HOUR, Refusal, bad_request, has_nul, no_store, not_found, one_row, plain,
};
use crate::{
    http::read_capped,
    persona::clean_text,
    report::{
        Celebration, Report, Scores, ViewedSession, Viewer, celebration_for, previous_scores,
        report_for, session_for_viewer,
    },
};

const LIMIT: Limit = plain("classroom-note", 300, HOUR);
const MAX_BODY: usize = 6_000;
/// In UTF-16 units.
const NOTE_MAX: usize = 2_000;

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/classroom/sessions/{id}");
    let get = door.profile(None, read);
    let patch = door.profile(Some(&LIMIT), note);
    Router::new().route(door.path, exports().get(get).patch(patch).done())
}

fn unknown() -> ApiError {
    not_found(code!("session_not_found"))
}

/// A report opened for the first time by this side. A tester leaves no mark.
fn is_news(s: &ViewedSession, viewer: Viewer) -> bool {
    let Some(feedback) = s.feedback.as_ref().filter(|_| s.feedback_status == "ready") else {
        return false;
    };
    match viewer {
        Viewer::Teacher => feedback.teacher_seen_at.is_none(),
        Viewer::Learner => feedback.learner_seen_at.is_none(),
        Viewer::Tester => false,
    }
}

/// Two first reads at once both write.
async fn seen(db: &Db, session: &str, viewer: Viewer) -> Result<(), Refusal> {
    let mark = match viewer {
        Viewer::Teacher => {
            r#"UPDATE "ClassroomFeedback" SET "teacherSeenAt" = $2, "updatedAt" = $2 WHERE "sessionId" = $1"#
        }
        Viewer::Learner => {
            r#"UPDATE "ClassroomFeedback" SET "learnerSeenAt" = $2, "updatedAt" = $2 WHERE "sessionId" = $1"#
        }
        Viewer::Tester => return Ok(()),
    };
    let mark = sqlx::query(mark).bind(session).bind(DbTime::now());
    Ok(one_row(&mark.execute(db.one_write()).await?)?)
}

#[derive(Serialize)]
struct Answer {
    #[serde(flatten)]
    report: Report,
    /// "Since last time", for both sides.
    previous: Option<Scores>,
    /// Right after a lesson, for the family alone.
    celebrate: Option<Celebration>,
}

async fn read(mut asked: Asked) -> Result<Response, Refusal> {
    let id = asked.param().await.ok_or(unknown())?;
    let db = asked.cx.db;
    let (s, viewer) = session_for_viewer(&db, &id, asked.me.id).await?;
    if is_news(&s, viewer) {
        let (own, id) = (db.clone(), s.id.clone());
        db.run_to_end(async move { seen(&own, &id, viewer).await })
            .await?;
    }
    let report = report_for(&s, viewer)?;
    let (previous, celebrate) = tokio::try_join!(
        previous_scores(&db, &s),
        celebration_for(&db, &s, viewer, report.talk_seconds, DbTime::now()),
    )?;
    let report = Answer {
        report,
        previous,
        celebrate,
    };
    let answer = json!({ "viewer": viewer, "report": report });
    Ok(no_store(StatusCode::OK, answer))
}

/// ⛔ Never shown to the learner. What is no text clears it.
async fn note(mut asked: Asked) -> Result<Response, Refusal> {
    let id = asked.param().await.ok_or(unknown())?;
    let db = asked.cx.db;
    let (s, viewer) = session_for_viewer(&db, &id, asked.me.id).await?;
    if viewer != Viewer::Teacher || s.feedback.is_none() {
        return Err(unknown().into());
    }
    let body = read_capped(asked.request, MAX_BODY).await?;
    let note = clean_text(body.get("teacherNote").unwrap_or(&Value::Null), NOTE_MAX);
    if has_nul(&note) {
        return Err(bad_request().into());
    }
    let own = db.clone();
    db.run_to_end(async move { keep(&own, &s.id, &note).await })
        .await?;
    Ok(no_store(StatusCode::OK, json!({ "ok": true })))
}

async fn keep(db: &Db, session: &str, note: &str) -> Result<(), Refusal> {
    let kept = sqlx::query(
        r#"UPDATE "ClassroomFeedback" SET "teacherNote" = $2, "updatedAt" = $3 WHERE "sessionId" = $1"#,
    );
    let kept = kept.bind(session).bind(note).bind(DbTime::now());
    Ok(one_row(&kept.execute(db.one_write()).await?)?)
}

#[cfg(test)]
#[path = "classroom_2_tests.rs"]
mod tests;
