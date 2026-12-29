//! `src/app/api/admin/partners/route.ts`; unit `area:admin-partners#1`, note `area-admin-partners-1.md`.
//!
//! Admin › Partners, the shops that asked to join: `GET` is the number on the badge, `PATCH {id, status}` moves one lead along. Admins
//! only, never cached. Not the shared `route()` wrapper in TypeScript: the codes are its own.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    net::IpAddr,
    sync::{Arc, OnceLock},
};

use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_base::partner_leads::{Count, LeadStatus, Moved, count_new_leads, move_lead};
use eno_core::{cx::Cx, supabase_server_fetch::SupabaseHttp};
use eno_guard::{ClientIp, Json, bare_500, error_text, exports, only_get, read_json_within};
use eno_session::admin::{Caller, refused_as_no_admin};
use js_compat::text::utf16_len;
use serde_json::Value;

/// A longer body is read as no JSON.
const MAX_BODY: usize = 10 * 1024 * 1024;
/// In UTF-16 units, as `length` counts.
const MAX_ID: usize = 64;

type Auth = Arc<OnceLock<Result<Option<SupabaseHttp>, String>>>;

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let of_get = auth.clone();
    let get = async move |State(cx): State<Cx>, request: Request| get(cx, &of_get, request).await;
    let patch = async move |State(cx): State<Cx>, request: Request| patch(cx, &auth, request).await;
    Router::new().route(
        "/api/admin/partners",
        exports().get(get).patch(patch).done(),
    )
}

/// Only the badge: moving a lead stays with Next.
pub fn reads() -> Router<Cx> {
    let auth = Auth::default();
    let get = async move |State(cx): State<Cx>, request: Request| get(cx, &auth, request).await;
    Router::new().route("/api/admin/partners", only_get(get))
}

/// None: these settings give no client of the auth server, where TypeScript throws.
fn caller(cx: &Cx, auth: &Auth, request: &Request) -> Option<Caller> {
    match auth.get_or_init(|| SupabaseHttp::new(&cx.config)) {
        Ok(Some(http)) => {
            let visitor = request.extensions().get::<ClientIp>();
            let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
            Some(Caller::new(cx, http, request.headers(), visitor))
        }
        _ => {
            tracing::error!("no sign-in with these settings");
            None
        }
    }
}

/// The cookies of a renewed or ended session go on whatever is answered.
fn with_cookies(caller: &Caller, mut answer: Response) -> Response {
    for cookie in caller.take_set_cookies() {
        answer.headers_mut().append(header::SET_COOKIE, cookie);
    }
    answer
}

fn no_store(mut answer: Response) -> Response {
    let value = HeaderValue::from_static("private, no-store");
    answer.headers_mut().insert(header::CACHE_CONTROL, value);
    answer
}

fn refuse(status: StatusCode, code: &'static str) -> Response {
    no_store(error_text(status, code))
}

async fn get(cx: Cx, auth: &Auth, request: Request) -> Response {
    let Some(caller) = caller(&cx, auth, &request) else {
        return bare_500();
    };
    let answer = match caller.admin_session_for_count().await {
        None => refuse(StatusCode::FORBIDDEN, "Forbidden"),
        Some(admin) => match count_new_leads(&cx.db, admin.id, admin.session).await {
            Ok(new_leads) => no_store(Json(Count { new_leads }).into_response()),
            Err(error) if refused_as_no_admin(&error) => {
                tracing::error!(op = "admin.partners", "the database knows no such admin");
                refuse(StatusCode::FORBIDDEN, "Forbidden")
            }
            Err(error) => {
                tracing::error!(%error, op = "admin.partners", "the leads were not counted");
                bare_500()
            }
        },
    };
    with_cookies(&caller, answer)
}

async fn patch(cx: Cx, auth: &Auth, request: Request) -> Response {
    let Some(caller) = caller(&cx, auth, &request) else {
        return bare_500();
    };
    // Cookies only: a token in a header opens no change. Asked before the body is read.
    let answer = if caller.admin().await.is_none() {
        refuse(StatusCode::FORBIDDEN, "Forbidden")
    } else {
        change(&cx, request).await
    };
    with_cookies(&caller, answer)
}

/// The part of `PATCH` behind the gate.
async fn change(cx: &Cx, request: Request) -> Response {
    let Ok(body) = read_json_within(request, MAX_BODY).await else {
        return refuse(StatusCode::BAD_REQUEST, "bad_body");
    };
    let id = body.get("id").and_then(Value::as_str);
    let Some(id) = id.filter(|id| !id.is_empty() && utf16_len(id) <= MAX_ID) else {
        return refuse(StatusCode::BAD_REQUEST, "no_id");
    };
    let status = body.get("status").and_then(Value::as_str);
    let Some(status) = status.and_then(LeadStatus::parse) else {
        return refuse(StatusCode::BAD_REQUEST, "invalid_status");
    };
    // Postgres refuses the character, so no lead has such an id (decision 27).
    if id.contains('\0') {
        return refuse(StatusCode::NOT_FOUND, "not_found");
    }
    // A visitor who leaves now has still asked for the move.
    let (db, id) = (cx.db.clone(), id.to_owned());
    let moved = cx
        .db
        .run_to_end(async move { move_lead(&db, &id, status).await });
    match moved.await {
        Ok(true) => no_store(Json(Moved { ok: true, status }).into_response()),
        Ok(false) => refuse(StatusCode::NOT_FOUND, "not_found"),
        Err(error) => {
            tracing::error!(%error, op = "admin.partners", "a lead was not moved");
            bare_500()
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
#[path = "partners_tests.rs"]
mod tests;
