//! `src/app/api/conversations/[id]/typing/route.ts`; unit `area:conversations#2`, note `area-conversations-2.md`.
//!
//! "Is typing", for the other person's open thread. Nothing is kept, and nobody reads the answer: 204, whatever became of it.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Once;

use axum::{
    Router,
    extract::{Path, State},
    http::{StatusCode, request::Parts},
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_db::{Db, DbError, Window, sqlx};
use eno_guard::exports;
use eno_session::admin::put_set_cookies;

use super::conversations_id_messages_mid::{Auth, caller, person};

/// Signals of one person in a minute, far above what the page sends.
const A_MINUTE: i32 = 30;

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let post = async move |State(cx): State<Cx>, Path(id): Path<String>, request: Parts| {
        typing(&cx, &auth, id, &request).await
    };
    let route = exports().post(post).done();
    Router::new().route("/api/conversations/{id}/typing", route)
}

async fn typing(cx: &Cx, auth: &Auth, id: String, request: &Parts) -> Response {
    // This 401 has no body.
    let Some(caller) = caller(cx, auth, request) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let mut answer = if let Some(me) = person(&caller).await {
        let (db, me) = (cx.db.clone(), me.to_owned());
        // It goes on if the visitor leaves.
        let sent = cx.db.run_to_end(async move { signal(&db, &id, &me).await });
        if let Err(error) = sent.await {
            // Once: the page asks at every few keys. A login without the right to the function shows here and nowhere else.
            static SAID: Once = Once::new();
            SAID.call_once(|| tracing::error!(%error, op = "conversation.typing"));
        }
        StatusCode::NO_CONTENT
    } else {
        StatusCode::UNAUTHORIZED
    }
    .into_response();
    put_set_cookies(&caller, answer.headers_mut());
    answer
}

/// The function looks itself whether `me` is in the thread, and sends nothing for a stranger.
async fn signal(db: &Db, id: &str, me: &str) -> Result<(), DbError> {
    let window = Window::minutes(1);
    if !db.rate_limit("typing", me, A_MINUTE, window).await.success {
        return Ok(());
    }
    sqlx::query("SELECT public.broadcast_typing($1::text, $2::text::uuid)")
        .bind(id)
        .bind(me)
        .execute(db)
        .await?;
    Ok(())
}
