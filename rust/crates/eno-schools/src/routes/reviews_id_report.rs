//! `src/app/api/schools/reviews/[id]/report/route.ts`; unit `area:schools#1`, note `area-schools-1.md`.
//!
//! A report on a review. ⛔ It hides nothing by itself: a moderator reads it.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::Response,
};
use eno_base::schools_constants::REPORT_REASONS;
use eno_core::cx::Cx;
use eno_db::Db;
use eno_guard::{Limit, code, exports};
use eno_session::admin::Own;
use serde_json::{Value, json};

use super::id_complaint::{About, Said, tell_moderators};
use super::id_vote::{Auth, Door, Failure, Fields, RowId, body_of, finish, not_found, refused};

pub(super) const LIMIT: Limit = Limit {
    bucket: "school-report",
    max: 20,
    window_sec: 3600,
    strict: true,
};

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let post = async move |State(cx): State<Cx>, RowId(id): RowId, request: Request| {
        let door = Door::new(&cx, &auth, &request);
        let answer = post(&cx, &door, id, request).await;
        door.answer(answer)
    };
    let route = exports().post(post).done();
    Router::new().route("/api/schools/reviews/{id}/report", route)
}

pub(super) struct Report {
    reason: &'static str,
    detail: Option<String>,
}

impl Report {
    pub(super) fn parse(f: &Fields<'_>) -> Option<Self> {
        let detail = f.optional("detail", |f| f.text("detail", 0, 1000))?;
        Some(Self {
            reason: f.one_of("reason", &REPORT_REASONS)?,
            detail: detail.filter(|detail| !detail.is_empty()),
        })
    }
}

async fn post(cx: &Cx, door: &Door, id: String, request: Request) -> Result<Response, Failure> {
    let me = door.member(Some(&LIMIT)).await?;
    let sent = body_of(request, Report::parse).await?;
    let db = cx.db.clone();
    finish(&cx.db, async move { report(&db, me, &id, sent).await }).await
}

async fn report(db: &Db, me: Own, review: &str, sent: Report) -> Result<Value, Failure> {
    let said = Said {
        reason: sent.reason,
        detail: sent.detail,
        email: None,
    };
    let told = tell_moderators(db, me, About::PublicReview(review), said).await?;
    match told.as_str() {
        "made" => Ok(json!({ "ok": true })),
        "open" => Ok(json!({ "ok": true, "duplicate": true })),
        "own" => Err(refused(
            code!("cannot_report_self"),
            StatusCode::BAD_REQUEST,
        )),
        _ => Err(not_found()),
    }
}
