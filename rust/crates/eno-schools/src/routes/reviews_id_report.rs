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
use eno_db::{Db, DbTime, cuid, sqlx};
use eno_guard::{Limit, code, exports};
use serde_json::{Value, json};
use uuid::Uuid;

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
    let me = door.member(Some(&LIMIT)).await?.id;
    let sent = body_of(request, Report::parse).await?;
    let db = cx.db.clone();
    finish(&cx.db, async move { report(&db, me, &id, sent).await }).await
}

async fn report(db: &Db, me: Uuid, review: &str, sent: Report) -> Result<Value, Failure> {
    let found: Option<(String, Uuid)> = sqlx::query_as(
        r#"select r."schoolId", r."profileId" from "SchoolReview" r join "School" s on s.id = r."schoolId"
 where r.id = $1 and r.status = 'published' and s.status = 'active'"#,
    )
    .bind(review)
    .fetch_optional(db)
    .await?;
    let (school, writer) = found.ok_or_else(not_found)?;
    if writer == me {
        return Err(refused(
            code!("cannot_report_self"),
            StatusCode::BAD_REQUEST,
        ));
    }
    // One open report of a person on a review.
    let open: bool = sqlx::query_scalar(
        r#"select exists (select 1 from "SchoolReport" where "reviewId" = $1 and "reporterProfileId" = $2 and status = 'open')"#,
    )
    .bind(review)
    .bind(me)
    .fetch_one(db)
    .await?;
    if open {
        return Ok(json!({ "ok": true, "duplicate": true }));
    }
    sqlx::query(
        r#"insert into "SchoolReport" (id, "schoolId", "reviewId", kind, "reporterProfileId", reason, detail, status, "createdAt")
 values ($1, $2, $3, 'review_report', $4, $5, $6, 'open', $7)"#,
    )
    .bind(cuid())
    .bind(school)
    .bind(review)
    .bind(me)
    .bind(sent.reason)
    .bind(sent.detail)
    .bind(DbTime::now())
    .execute(db.one_write())
    .await?;
    Ok(json!({ "ok": true }))
}
