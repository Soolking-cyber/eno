//! `src/app/api/auth/signed-out/route.ts`; unit `area:auth#2`, note `area-auth-2.md`.
//!
//! The address a person signs out from, for the record the law asks for. The sign-out button calls this just before the session ends, with
//! the session's own token. It ends nothing itself, and only the token names the session: the body is never read.
//!
//! ⛔ Only after `scripts/rust-login-sign-in.sql` and its line in `grants.toml`: before that the service's login may not write the record
//! ([`eno_core::sign_in_record`]), and every sign-out would be lost with nothing but a line in the log.

#![warn(unused, clippy::all, clippy::todo)]

use std::{
    net::IpAddr,
    sync::{Arc, OnceLock},
};

use axum::{
    Router,
    extract::{Request, State},
    http::HeaderMap,
    response::{IntoResponse, Response},
};
use eno_core::{cx::Cx, sign_in_record::SignInRecord, supabase_server_fetch::SupabaseHttp};
use eno_guard::{ApiError, ClientIp, Json, exports};
use eno_session::admin::{Caller, put_set_cookies};
use serde_json::json;

use crate::native_auth::to_its_end;

/// For all requests of the service.
#[derive(Default)]
struct Kept {
    auth: OnceLock<Result<Option<SupabaseHttp>, String>>,
    record: OnceLock<Arc<SignInRecord>>,
}

pub fn routes() -> Router<Cx> {
    let kept = Arc::new(Kept::default());
    let post = async move |State(cx): State<Cx>, request: Request| {
        let visitor = request.extensions().get::<ClientIp>();
        let visitor = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
        let (kept, headers) = (Arc::clone(&kept), request.headers().clone());
        let db = cx.db.clone();
        // The page is on its way out: who has left by now has signed out all the same.
        let work = async move { signed_out(&cx, &kept, &headers, visitor).await };
        to_its_end(&db, work).await
    };
    Router::new().route("/api/auth/signed-out", exports().post(post).done())
}

async fn signed_out(
    cx: &Cx,
    kept: &Kept,
    headers: &HeaderMap,
    visitor: Option<IpAddr>,
) -> Response {
    let auth = kept.auth.get_or_init(|| SupabaseHttp::new(&cx.config));
    let Ok(Some(http)) = auth else {
        tracing::error!(
            path = "/api/auth/signed-out",
            "no sign-in with these settings"
        );
        return ApiError::auth_required().into_response();
    };
    let new_record = || Arc::new(SignInRecord::new(cx.db.clone(), &cx.config));
    let record = kept.record.get_or_init(new_record);
    let caller = Caller::new(cx, http, headers, visitor).with_record(Arc::clone(record));
    let person = caller.claims().await;
    let mut answer =
        match person.filter(|claims| claims.sub.as_ref().is_some_and(|id| !id.is_empty())) {
            Some(claims) => {
                // Written after the answer: nobody waits for it.
                record.note_sign_out(&claims.raw, visitor);
                Json(json!({ "ok": true })).into_response()
            }
            None => ApiError::auth_required().into_response(),
        };
    put_set_cookies(&caller, answer.headers_mut());
    answer
}

#[cfg(test)]
#[path = "signed_out_tests.rs"]
mod tests;
