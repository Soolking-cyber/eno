//! `src/app/api/mt/rows/route.ts`; unit `area:mt#1`, note `area-mt-1.md`. The token and the job are [`super::mt_todo`]'s.
//!
//! Where it differs from TypeScript: a body that JavaScript reads and the shared reader does not (a number beyond a double, more than
//! 128 levels) is a 400, and half of an emoji written as an escape becomes U+FFFD.

#![warn(unused, clippy::all, clippy::todo)]

use std::sync::OnceLock;

use axum::Router;
use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use eno_core::cx::Cx;
use eno_guard::{BodyFault, exports, read_json_within};
use js_compat::text::utf16_truncate;
use serde_json::{Value, json};

use super::mt_todo::{KEPT, Kept, answer, error, job, refused};
use crate::mt_job::{MAX_ROWS_PER_POST, MT_POST_BODY_CAP, MtJob};

pub fn routes() -> Router<Cx> {
    router(KEPT.clone())
}

pub(super) fn router(kept: Kept) -> Router<Cx> {
    let post = move |State(cx): State<Cx>, request: Request| {
        let kept = kept.clone();
        async move { mt_rows_route(&cx, &kept, request).await }
    };
    Router::new().route("/api/mt/rows", exports().post(post).done())
}

async fn mt_rows_route(cx: &Cx, kept: &OnceLock<MtJob>, request: Request) -> Response {
    if let Some(refusal) = refused(cx, request.headers()) {
        return refusal;
    }
    let mut body = match read_json_within(request, MT_POST_BODY_CAP).await {
        Ok(body) => body,
        Err(BodyFault::TooLarge) => {
            return error(StatusCode::PAYLOAD_TOO_LARGE, "payload_too_large");
        }
        Err(_) => return error(StatusCode::BAD_REQUEST, "bad_request"),
    };
    let rows = body.get_mut("rows").map(Value::take);
    let rows = match rows {
        Some(Value::Array(rows)) if rows.len() <= MAX_ROWS_PER_POST => rows,
        _ => {
            let body = json!({ "error": "bad_request", "max": MAX_ROWS_PER_POST });
            return answer(StatusCode::BAD_REQUEST, body);
        }
    };
    let written = match job(cx, kept) {
        Ok(job) => job.write(&rows).await.map_err(|e| e.to_string()),
        Err(e) => Err(e),
    };
    match written {
        Ok(done) => answer(
            StatusCode::OK,
            json!({ "written": done.written, "rejected": done.rejected }),
        ),
        Err(message) => {
            tracing::warn!(message = %utf16_truncate(&message, 200), "[mt] write failed");
            error(StatusCode::INTERNAL_SERVER_ERROR, "write_failed")
        }
    }
}
