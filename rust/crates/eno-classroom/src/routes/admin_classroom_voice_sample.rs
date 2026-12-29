//! `src/app/api/admin/classroom/voice-sample/route.ts`; unit `area:admin-classroom#1`, note `area-admin-classroom-1.md`.
//!
//! A teacher's own-voice sample, for an admin's review.

#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{Request, State},
    http::header,
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_db::{Db, sqlx};
use eno_guard::{ApiError, code, only_get};
use js_compat::{text::utf16_len, url::Query};

use super::admin_classroom::{AdminDoor, Fail};

const PATH: &str = "/api/admin/classroom/voice-sample";

pub fn routes() -> Router<Cx> {
    let door = AdminDoor::new(PATH);
    let get = async move |State(cx): State<Cx>, request: Request| {
        door.open(&cx, request, async |_, request| {
            sample(&cx.db, request.uri().query().unwrap_or_default()).await
        })
        .await
    };
    Router::new().route(PATH, only_get(get))
}

async fn sample(db: &Db, query: &str) -> Result<Response, Fail> {
    // The `&` keeps a second `?` as part of the first name, as `new URL` does; the parser would drop it.
    let query = Query::parse(&format!("&{query}"));
    let teacher = query.get("teacher").unwrap_or_default();
    if teacher.is_empty() || utf16_len(teacher) > 64 {
        return Err(ApiError::bad_request().into());
    }
    // No row holds a NUL.
    let sample: Option<Option<Vec<u8>>> = if teacher.contains('\0') {
        None
    } else {
        sqlx::query_scalar(
            r#"SELECT sample FROM "ClassroomVoice" WHERE "teacherProfileId" = $1 AND status = 'ready'"#,
        )
        .bind(teacher)
        .fetch_optional(db)
        .await?
    };
    let sample = sample.flatten().ok_or(ApiError::new(
        code!("not_found"),
        axum::http::StatusCode::NOT_FOUND,
    ))?;
    let headers = [
        (header::CONTENT_TYPE, "audio/mpeg"),
        (header::CACHE_CONTROL, "private, no-store"),
    ];
    Ok((headers, sample).into_response())
}
