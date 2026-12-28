//! `src/app/api/conversations/unread/route.ts`; unit `area:conversations#2`, note `area-conversations-2.md`.
//!
//! The number on the chat icon. ⛔ What counts as unread is said in `eno_trust::unread` alone: the bell and this must never disagree.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::State,
    http::request::Parts,
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_guard::{Json, bare_500, only_get};
use eno_session::admin::{Caller, put_set_cookies};
use eno_trust::unread::conversation_unread;
use serde_json::json;
use uuid::Uuid;

use super::conversations_id_messages_mid::{Auth, caller, person, unhandled};

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let get = async move |State(cx): State<Cx>, request: Parts| unread(&cx, &auth, &request).await;
    Router::new().route("/api/conversations/unread", only_get(get))
}

fn number(unread: i64) -> Response {
    Json(json!({ "unread": unread })).into_response()
}

async fn unread(cx: &Cx, auth: &Auth, request: &Parts) -> Response {
    // A guest has none; this is no 401.
    let Some(caller) = caller(cx, auth, request).map(Caller::asking_each_time) else {
        return number(0);
    };
    let mut answer = match person(&caller).await.map(Uuid::try_parse) {
        None => number(0),
        // A `sub` that is no uuid is a failure, as in TypeScript.
        Some(Err(error)) => {
            unhandled(&error, request);
            bare_500()
        }
        Some(Ok(me)) => {
            // It changes a number and opens nothing, so the claim is enough.
            let desk = caller.admin_by_claims().await;
            match conversation_unread(cx, None, me, desk).await {
                Ok(unread) => number(unread),
                Err(error) => {
                    unhandled(&error, request);
                    bare_500()
                }
            }
        }
    };
    put_set_cookies(&caller, answer.headers_mut());
    answer
}
