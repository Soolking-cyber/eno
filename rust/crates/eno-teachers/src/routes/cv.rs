//! `src/app/api/teachers/cv/route.ts`; unit `area:teachers#1`, note `area-teachers-1.md`.
//!
//! `GET ?conversationId=`: a school opens the CV of a teacher who shares it, through a link of ten minutes. `&format=json` gives the link
//! as JSON, for the app, which must open it itself.

#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::Request,
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_core::cx::{Cx, Error};
use eno_db::{DbError, sqlx};
use eno_guard::{ApiError, Limit, code, exports};
use serde_json::json;
use url::Url;

use super::{
    contact::shared_thread,
    video::{Door, Me, Refusal, asked_for, not_stored},
};
use crate::cv_store::sign_teacher_cv;

const DOWNLOAD: Limit = Limit {
    bucket: "teacher-cv-download",
    max: 30,
    window_sec: 3600,
    strict: true,
};

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/teachers/cv");
    let get = door.profile(&DOWNLOAD, download);
    Router::new().route(door.path, exports().get(get).done())
}

async fn download(cx: Cx, me: Me, request: Request) -> Result<Response, Refusal> {
    let thread = shared_thread(&cx, &me, request.uri()).await?;
    let file: Option<(Option<String>, Option<String>)> =
        sqlx::query_as(r#"SELECT "cvPath", "cvFileName" FROM public.teacher_cv_file($1, $2, $3)"#)
            .bind(me.id)
            .bind(me.own().session)
            .bind(&thread.convo.id)
            .fetch_optional(&cx.db)
            .await
            .map_err(DbError::from)?;
    let (path, name) = file
        .and_then(|(path, name)| Some((path.filter(|path| !path.is_empty())?, name)))
        .ok_or(ApiError::new(code!("cv_missing"), StatusCode::NOT_FOUND))?;
    let storage = cx.storage.as_ref().ok_or_else(no_storage)?;
    let url = sign_teacher_cv(storage, &path, name.as_deref().unwrap_or("cv.pdf")).await;
    let url = url.filter(|url| !url.is_empty()).ok_or(ApiError::new(
        code!("cv_store_failed"),
        StatusCode::BAD_GATEWAY,
    ))?;
    if asked_for(request.uri(), "format") == "json" {
        return Ok(not_stored(StatusCode::OK, json!({ "url": url })));
    }
    // `NextResponse.redirect` writes the address as `URL` does, and throws for one that is none.
    let address = Url::parse(&url).map_err(|error| Error::Other(error.to_string()))?;
    let address = HeaderValue::from_str(address.as_str());
    let address = address.map_err(|error| Error::Other(error.to_string()))?;
    let rule = HeaderValue::from_static("private, no-store");
    let headers = [(header::LOCATION, address), (header::CACHE_CONTROL, rule)];
    Ok((StatusCode::FOUND, headers).into_response())
}

/// `getSupabaseAdmin()` throws.
pub(super) fn no_storage() -> Error {
    Error::Other("no storage with these settings".to_owned())
}
