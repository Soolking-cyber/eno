//! `src/app/api/support/thread/route.ts`; unit `area:support#1`, note `area-support-1.md`.
//!
//! "Message support": the thread of the person who is signed in, opened if there is none.
//!
//! ⛔ Nothing of the request but its session is read: a field would be a way to open a thread as somebody else, or with another desk.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    net::IpAddr,
    sync::{Arc, OnceLock},
};

use axum::{
    Router,
    extract::State,
    http::request::Parts,
    response::{IntoResponse, Response},
};
use eno_base::support_thread::{SupportThread, get_or_create_support_thread};
use eno_core::{
    cx::{Cx, Error},
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::{BoxFuture, Db};
use eno_guard::{ApiError, ClientIp, Json, Limit, enforce, exports};
use eno_session::admin::{Caller, PhoneCredit, put_set_cookies};
use eno_trust::trust::record_phone_verified;
use uuid::Uuid;

const PATH: &str = "/api/support/thread";

/// Far above what a person needs. It is there for a script that opens threads from many new accounts.
const LIMIT: Limit = Limit {
    bucket: "support-thread",
    max: 20,
    window_sec: 3600,
    strict: false,
};

type Auth = Arc<OnceLock<Result<Option<SupabaseHttp>, String>>>;

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let post = async move |State(cx): State<Cx>, request: Parts| open(&cx, &auth, &request).await;
    Router::new().route(PATH, exports().post(post).done())
}

async fn open(cx: &Cx, auth: &Auth, request: &Parts) -> Response {
    // `createSupabaseServer()` throws.
    let Ok(Some(http)) = auth.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
        tracing::error!(path = PATH, "no sign-in with these settings");
        return ApiError::internal().into_response();
    };
    let visitor = request.extensions.get::<ClientIp>();
    let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
    // No sign-in record here: until sign-in moves, only Next writes it.
    let caller = Caller::new(cx, http, &request.headers, visitor);
    let caller = caller.with_credit(Arc::new(Credit(cx.db.clone())));
    let mut answer = match thread(&cx.db, &caller).await {
        Ok(thread) => Json(thread).into_response(),
        Err(refusal) => refusal.into_response(),
    };
    put_set_cookies(&caller, answer.headers_mut());
    answer
}

async fn thread(db: &Db, caller: &Caller) -> Result<SupportThread, ApiError> {
    let profile = caller.profile().await.map_err(|error| unhandled(&error))?;
    let me = profile.ok_or(ApiError::auth_required())?.id;
    enforce(db, &LIMIT, &me.to_string()).await?;
    let thread = get_or_create_support_thread(db, me).await;
    thread.map_err(|error| unhandled(&error.into()))
}

/// Nobody expected it: it is logged, the visitor reads `internal_error`.
fn unhandled(error: &Error) -> ApiError {
    tracing::error!(op = "route.unhandled", %error, path = PATH, method = "POST");
    ApiError::internal()
}

/// What a phone confirmed after the account was made adds to its trust.
struct Credit(Db);

impl PhoneCredit for Credit {
    fn record_phone_verified(&self, profile: Uuid) -> BoxFuture<'_, Result<(), Error>> {
        Box::pin(async move { record_phone_verified(&self.0, profile).await.map(drop) })
    }
}

#[cfg(test)]
#[path = "support_thread_tests.rs"]
mod tests;
