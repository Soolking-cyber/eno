//! `src/app/api/disputes/[id]/messages/route.ts`; unit `area:disputes#1`, note `area-disputes-1.md`.
//!
//! The one statement of a party, with the pictures it has uploaded before.
//!
//! ⚠️ The limit and the body come after the checks of the case: a stranger who sends too much or nonsense must still read `not_found`.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::{
    Router,
    extract::{Path, Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_guard::{
    ApiError, JSON_BODY_CAP, Json, Limit, RateLimiter, code, exports, read_json_within,
};
use eno_session::admin::Own;
use eno_trust::dispute::{BODY_MAX, IMAGES_MAX, Stated, add_own_statement, is_evidence_path};
use js_compat::{
    text::{trim, utf16_truncate},
    value::{to_text, truthy},
};
use serde_json::{Value, json};

use super::disputes::{Door, Stop, bad, conflict, may_write, not_found, party, too_often};

pub(super) const PER_PERSON: Limit = Limit {
    bucket: "dispute-message",
    max: 30,
    window_sec: 3600,
    strict: false,
};
/// `to_next` hands the request on.
pub fn routes(to_next: fn() -> Response) -> Router<Cx> {
    let door = Arc::new(Door::new(to_next));
    let post = async move |State(cx): State<Cx>, Path(id): Path<String>, request: Request| {
        let own = cx.clone();
        let work = async move |me, request| write(own, &id, me, request).await;
        door.person(&cx, request, work).await
    };
    let post = exports().post(post).done();
    Router::new().route("/api/disputes/{id}/messages", post)
}

async fn write(cx: Cx, id: &str, me: Own, request: Request) -> Result<Response, Stop> {
    let case = party(&cx, id, me).await?;
    may_write(&case)?;
    if !cx.db.check(&PER_PERSON, &me.id.to_string()).await.allowed {
        return Err(too_often(code!("rate_limited")).into());
    }
    let body = read_json_within(request, JSON_BODY_CAP).await;
    let body = body.map_err(|_| bad(code!("invalid_body")))?;
    let report = case.report.id;
    let (body, images) = statement(&body, &report)?;
    // To its end, also when the visitor leaves: the statement cannot be sent again.
    let db = cx.db.clone();
    db.run_to_end(async move {
        match add_own_statement(&cx, me, &report, &body, &images).await? {
            Stated::Made(id) => {
                let answer = json!({ "ok": true, "id": id });
                Ok((StatusCode::CREATED, Json(answer)).into_response())
            }
            Stated::Twice => Err(conflict(code!("already_submitted")).into()),
            Stated::Closed => Err(conflict(code!("window_closed")).into()),
            Stated::Missing => Err(not_found().into()),
        }
    })
    .await
}

/// The words, cut, and the pictures that lie in the folder of this case. The others are left out without a word.
fn statement(body: &Value, report: &str) -> Result<(String, Vec<String>), ApiError> {
    let text = body.get("body").filter(|text| truthy(Some(text)));
    let text = text.map_or_else(String::new, |text| to_text(Some(text)));
    let text = utf16_truncate(trim(&text), BODY_MAX);
    let images = body.get("images").and_then(Value::as_array);
    let images = images.into_iter().flatten().filter_map(Value::as_str);
    let images = images.filter(|path| is_evidence_path(path, report));
    let images: Vec<String> = images.take(IMAGES_MAX).map(str::to_owned).collect();
    if text.is_empty() && images.is_empty() {
        return Err(bad(code!("empty")));
    }
    // PostgreSQL does not store it.
    if text.contains('\0') {
        return Err(bad(code!("invalid_body")));
    }
    Ok((text, images))
}
