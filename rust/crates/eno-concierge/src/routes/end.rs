//! `src/app/api/concierge/end/route.ts`; unit `area:concierge#1`, note `area-concierge-1.md`.
//!
//! `POST { session }`: the window closes or its page goes away. The session ends now, and the time it did not use goes back to the
//! account's day, once.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_core::cx::{Cx, Error};
use eno_guard::{ApiError, JSON_BODY_CAP, exports};

use super::config::{Auth, Visit, body_of, now_ms, text};
use crate::config::{end_session, live_session};

/// The most letters of a session's id in a body.
pub(super) const SESSION_MAX: usize = 40;

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let post = async move |State(cx): State<Cx>, request: Request| {
        let visit = Visit::new(&cx, &auth, &request);
        // Read before the sign-in is asked, which still decides first: once the page is gone there is no body to read.
        let id = body_of(request, JSON_BODY_CAP, |body| {
            text(body, "session", SESSION_MAX).map(str::to_owned)
        })
        .await;
        // The page sends this as it closes, so the rest runs to its end without it.
        let db = cx.db.clone();
        let answer = db.run_to_end(async move {
            let answer = post(&cx, &visit, id).await;
            Ok::<_, Error>(visit.answer(answer))
        });
        answer
            .await
            .unwrap_or_else(|error| ApiError::from(error).into_response())
    };
    Router::new().route("/api/concierge/end", exports().post(post).done())
}

async fn post(cx: &Cx, visit: &Visit, id: Result<String, ApiError>) -> Result<Response, ApiError> {
    let me = visit.member(None).await?.to_string();
    if let Some(session) = live_session(cx, Some(&id?), &me, now_ms()).await {
        end_session(cx, &session, now_ms()).await;
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}
