//! `src/app/api/availability/skip/route.ts`; unit `area:availability#1`, note `area-availability-1.md`.
//!
//! "Skip for now" on the daily availability review: one more on the caller's counter, and the new number. The body is never read.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    net::IpAddr,
    sync::{Arc, OnceLock},
};

use axum::{
    Router,
    extract::{Request, State},
    response::{IntoResponse, Response},
};
use eno_core::{cx::Cx, supabase_server_fetch::SupabaseHttp};
use eno_db::{Db, DbError, sqlx};
use eno_guard::{ApiError, ClientIp, Json, exports};
use eno_session::admin::{Caller, put_set_cookies};
use serde::Serialize;
use uuid::Uuid;

const PATH: &str = "/api/availability/skip";

type Auth = Arc<OnceLock<Result<Option<SupabaseHttp>, String>>>;

#[derive(Serialize)]
struct SkipAnswer {
    ok: bool,
    skips: i32,
}

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let post = async move |State(cx): State<Cx>, request: Request| skip(cx, &auth, request).await;
    Router::new().route(PATH, exports().post(post).done())
}

/// `POST /api/availability/skip`
async fn skip(cx: Cx, auth: &Auth, request: Request) -> Response {
    let Ok(Some(http)) = auth.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
        // `getCurrentProfileId()` never throws: without a sign-in service nobody is signed in.
        tracing::error!(path = PATH, "no sign-in with these settings");
        return ApiError::auth_required().into_response();
    };
    let visitor = request.extensions().get::<ClientIp>();
    let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
    // No sign-in record here: until sign-in moves, only Next writes it.
    let caller = Caller::new(&cx, http, request.headers(), visitor);
    let mut answer = match caller.profile_id().await {
        Some(id) if !id.is_empty() => {
            let skips = add_availability_skip(&cx.db, id, caller.session().await).await;
            Json(SkipAnswer { ok: true, skips }).into_response()
        }
        _ => ApiError::auth_required().into_response(),
    };
    put_set_cookies(&caller, answer.headers_mut());
    answer
}

/// The new counter, or 0 when it could not be written, whatever the reason: no such row, no uuid, a full counter, no database, a session that
/// has ended since its token was made. The login has no right on the counter (`scripts/rust-login-small-reads.sql`).
/// The write goes on if the visitor leaves.
async fn add_availability_skip(db: &Db, profile_id: &str, session: Option<Uuid>) -> i32 {
    let (own, id) = (db.clone(), profile_id.to_owned());
    let written: Result<Option<i32>, DbError> = db
        .run_to_end(async move {
            let skips = sqlx::query_scalar("SELECT public.own_review_skip($1::text::uuid, $2)")
                .bind(id)
                .bind(session)
                .fetch_one(own.one_write())
                .await?;
            Ok(skips)
        })
        .await;
    written
        .inspect_err(|error| tracing::error!(%error, path = PATH, "the skip was not counted"))
        .ok()
        .flatten()
        .unwrap_or(0)
}

#[cfg(test)]
#[path = "availability_skip_tests.rs"]
mod tests;
