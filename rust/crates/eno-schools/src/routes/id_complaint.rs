//! `src/app/api/schools/[id]/complaint/route.ts`; unit `area:schools#1`, note `area-schools-1.md`.
//!
//! How a school answers a review, asks for a correction or for a removal. It waits in the admin's Schools queue, and staff answer by email.
//!
//! Nothing here hides or changes a review.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{Request, State},
    response::Response,
};
use eno_core::cx::Cx;
use eno_db::{Db, DbTime, cuid, sqlx};
use eno_guard::{Limit, exports};
use serde_json::{Value, json};
use uuid::Uuid;

use super::id_vote::{Auth, Door, Failure, Fields, RowId, body_of, finish, not_found};

pub(super) const LIMIT: Limit = Limit {
    bucket: "school-complaint",
    max: 5,
    window_sec: 3600,
    strict: true,
};
const REASONS: [&str; 4] = [
    "reply",
    "correction",
    "removal_request",
    "directory_details",
];

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let post = async move |State(cx): State<Cx>, RowId(id): RowId, request: Request| {
        let door = Door::new(&cx, &auth, &request);
        let answer = post(&cx, &door, id, request).await;
        door.answer(answer)
    };
    Router::new().route("/api/schools/{id}/complaint", exports().post(post).done())
}

pub(super) struct Complaint {
    /// Not trimmed; an empty one is none.
    review: Option<String>,
    reason: &'static str,
    detail: String,
    email: String,
}

impl Complaint {
    pub(super) fn parse(f: &Fields<'_>) -> Option<Self> {
        let review = f.optional("reviewId", |f| {
            let id = f.string("reviewId")?;
            (id.chars().count() <= 40).then(|| id.to_owned())
        })?;
        Some(Self {
            review: review.filter(|id| !id.is_empty()),
            reason: f.one_of("reason", &REASONS)?,
            detail: f.text("detail", 20, 3000)?,
            email: f
                .trimmed("contactEmail", 0, 200)
                .filter(|email| is_email(email))?,
        })
    }
}

/// zod's `email()`:
/// `/^(?:[A-Za-z0-9_'+\-]+\.)*[A-Za-z0-9_'+\-]*[A-Za-z0-9_+-]@(?:[A-Za-z0-9][A-Za-z0-9\-]*\.)+[A-Za-z]{2,}$/`.
fn is_email(text: &str) -> bool {
    let Some((local, domain)) = text.split_once('@') else {
        return false;
    };
    let word = |b: u8| b.is_ascii_alphanumeric() || b"_'+-".contains(&b);
    let local_ok = !local.ends_with('\'')
        && local
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(word));
    let Some((hosts, top)) = domain.rsplit_once('.') else {
        return false;
    };
    let host = |label: &str| {
        label.starts_with(|c: char| c.is_ascii_alphanumeric())
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    };
    local_ok
        && hosts.split('.').all(host)
        && top.len() >= 2
        && top.bytes().all(|b| b.is_ascii_alphabetic())
}

async fn post(cx: &Cx, door: &Door, id: String, request: Request) -> Result<Response, Failure> {
    let me = door.member(Some(&LIMIT)).await?.id;
    let sent = body_of(request, Complaint::parse).await?;
    let db = cx.db.clone();
    finish(&cx.db, async move { complain(&db, me, &id, sent).await }).await
}

async fn complain(db: &Db, me: Uuid, school: &str, sent: Complaint) -> Result<Value, Failure> {
    // Of any status: a hidden school may complain too.
    let known: bool = sqlx::query_scalar(r#"select exists (select 1 from "School" where id = $1)"#)
        .bind(school)
        .fetch_one(db)
        .await?;
    if !known {
        return Err(not_found());
    }
    if let Some(review) = &sent.review {
        // No row has a NUL in its key, and Postgres refuses the question.
        let known = !review.contains('\0')
            && sqlx::query_scalar(
                r#"select exists (select 1 from "SchoolReview" where id = $1 and "schoolId" = $2)"#,
            )
            .bind(review)
            .bind(school)
            .fetch_one(db)
            .await?;
        if !known {
            return Err(not_found());
        }
    }
    sqlx::query(
        r#"insert into "SchoolReport" (id, "schoolId", "reviewId", kind, "reporterProfileId", reason, detail, "contactEmail", status, "createdAt")
 values ($1, $2, $3, 'school_complaint', $4, $5, $6, $7, 'open', $8)"#,
    )
    .bind(cuid())
    .bind(school)
    .bind(sent.review)
    .bind(me)
    .bind(sent.reason)
    .bind(sent.detail)
    .bind(sent.email)
    .bind(DbTime::now())
    .execute(db.one_write())
    .await?;
    Ok(json!({ "ok": true }))
}
