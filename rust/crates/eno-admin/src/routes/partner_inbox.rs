//! `src/app/api/admin/partner-inbox/route.ts`; unit `area:admin-partner-inbox#1`, note `area-admin-partner-inbox-1.md`.
//!
//! Admin › Partner inbox badge: `GET` is the number of unread chats of the partner shops, a number and nothing else. Admins only, never
//! cached. Not the shared `route()` wrapper in TypeScript: a failed database is a bare 500.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    fmt::Display,
    net::IpAddr,
    sync::{Arc, OnceLock},
};

use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_core::{cx::Cx, supabase_server_fetch::SupabaseHttp};
use eno_guard::{ClientIp, Json, bare_500, error_text, exports};
use eno_messages::partner_inbox::partner_inbox_counts;
use eno_session::admin::{Caller, put_set_cookies, refused_as_no_admin};
use serde::Serialize;
use serde_json::Value;

#[derive(Serialize)]
struct Unread {
    #[serde(rename = "unreadChats")]
    unread_chats: i64,
}

type Auth = Arc<OnceLock<Result<Option<SupabaseHttp>, String>>>;

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let get = async move |State(cx): State<Cx>, request: Request| get(cx, &auth, request).await;
    Router::new().route("/api/admin/partner-inbox", exports().get(get).done())
}

async fn get(cx: Cx, auth: &Auth, request: Request) -> Response {
    // Without these settings TypeScript throws.
    let Ok(Some(http)) = auth.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
        return failed(&"no sign-in with these settings");
    };
    let visitor = request.extensions().get::<ClientIp>();
    let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
    let caller = Caller::new(&cx, http, request.headers(), visitor);
    let mut response = match caller.admin_session_for_count().await {
        Some(admin) => match partner_inbox_counts(&cx, admin).await {
            Err(error) if refused_as_no_admin(&error) => {
                tracing::error!(
                    op = "admin.partner-inbox",
                    "the database knows no such admin"
                );
                forbidden()
            }
            counted => answer(counted),
        },
        None => forbidden(),
    };
    // A renewed or ended session goes on whatever is answered.
    put_set_cookies(&caller, response.headers_mut());
    response
}

fn no_store(mut answer: Response) -> Response {
    let value = HeaderValue::from_static("private, no-store");
    answer.headers_mut().insert(header::CACHE_CONTROL, value);
    answer
}

fn forbidden() -> Response {
    no_store(error_text(StatusCode::FORBIDDEN, "Forbidden"))
}

/// What Next does with a thrown error: a 500 with nothing in it.
fn failed(error: &dyn Display) -> Response {
    tracing::error!(%error, op = "admin.partner-inbox", "not counted");
    bare_500()
}

/// Of everything that was counted only `unreadChats` leaves.
fn answer<T: Serialize, E: Display>(counted: Result<T, E>) -> Response {
    let counted = match counted {
        Ok(counted) => serde_json::to_value(counted),
        Err(error) => return failed(&error),
    };
    let chats = counted.map(|all| all.get("unreadChats").and_then(Value::as_i64));
    match chats {
        Ok(Some(unread_chats)) => no_store(Json(Unread { unread_chats }).into_response()),
        Ok(None) => failed(&"the count has no unreadChats"),
        Err(error) => failed(&error),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "partner_inbox_tests.rs"]
mod tests;

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
#[path = "partner_inbox_route_tests.rs"]
mod route_tests;
