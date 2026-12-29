//! `src/app/api/fb-import/worker/claim/route.ts`; unit `area:fb-import#1`, note `area-fb-import-1.md`.
//!
//! The reader on the box asks for work.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::State,
    http::{HeaderMap, Method, StatusCode},
    response::{IntoResponse, Response},
};
use eno_core::{cx::Cx, fb_import_jobs::claim_import_job};
use eno_db::DbTime;
use eno_guard::{ApiError, code, exports};
use serde_json::json;

use super::fb_import::{unhandled, unkept};
use crate::fb_import_worker_auth::worker_authorized;

const PATH: &str = "/api/fb-import/worker/claim";

pub fn routes() -> Router<Cx> {
    Router::new().route(PATH, exports().post(claim).done())
}

async fn claim(State(cx): State<Cx>, headers: HeaderMap) -> Response {
    if !worker_authorized(&cx.config, &headers) {
        return ApiError::new(code!("not_found"), StatusCode::NOT_FOUND).into_response();
    }
    let db = cx.db.clone();
    let work = async move { claim_import_job(&db, DbTime::now()).await };
    match cx.db.run_to_end(work).await {
        Ok(job) => unkept(StatusCode::OK, json!({ "job": job })),
        Err(error) => unhandled(&error, PATH, &Method::POST),
    }
}
