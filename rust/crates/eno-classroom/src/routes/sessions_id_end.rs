//! `src/app/api/classroom/sessions/[id]/end/route.ts`; unit `area:classroom#1`, note `area-classroom-1.md`.
//!
//! `POST { reason: 'learner' | 'time' }`: the session ends once, and its report follows. The page sends it while it closes, so it runs to
//! its end without a listener.

#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_db::DbError;
use eno_guard::{ApiError, code, exports};
use serde_json::{Value, json};

use super::me::{Asked, Door, Refusal, no_store, not_found};
use crate::{
    http::read_capped,
    session_end::{EndBy, end_session},
};

const MAX_BODY: usize = 200;

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/classroom/sessions/{id}/end");
    let work = door.profile(None, end);
    // The whole request, the look at the session cookie too: the page is often gone before that is over.
    let post = move |State(cx): State<Cx>, request: Request| {
        let db = cx.db.clone();
        let work = work(State(cx), request);
        async move {
            let done = db.run_to_end(async move { Ok::<_, DbError>(work.await) });
            done.await
                .unwrap_or_else(|_| ApiError::internal().into_response())
        }
    };
    Router::new().route(door.path, exports().post(post).done())
}

async fn end(mut asked: Asked) -> Result<Response, Refusal> {
    let id = asked.param().await;
    // Whatever cannot be read says nothing.
    let body = read_capped(asked.request, MAX_BODY).await.ok();
    let reason = body.as_ref().and_then(|body| body.get("reason"));
    let by = if reason.and_then(Value::as_str) == Some("time") {
        EndBy::Time
    } else {
        EndBy::Learner
    };
    let id = id.ok_or(not_found(code!("session_not_found")))?;
    let ended = end_session(&asked.cx, &id, asked.me.id, by).await?;
    Ok(no_store(StatusCode::OK, json!({ "ended": ended })))
}
