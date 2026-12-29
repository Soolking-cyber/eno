//! `src/app/api/admin/users/route.ts`; unit `area:admin-users#1`, note `area-admin-users-1.md`.
//!
//! The list of the Users console: `GET ?q=&filter=&cursor=`, for admins only.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    fmt::Display,
    net::IpAddr,
    sync::{Arc, OnceLock},
};

use axum::{
    Router,
    extract::{Request, State},
    response::{IntoResponse, Response},
};
use eno_account::admin_users::{AdminUserFilter, search_admin_users};
use eno_core::{cx::Cx, supabase_server_fetch::SupabaseHttp};
use eno_db::Db;
use eno_guard::{ApiError, ClientIp, Json, exports};
use eno_session::admin::{Caller, put_set_cookies};
use js_compat::url::Query;

const PATH: &str = "/api/admin/users";

/// The client of the auth server, made at the first request.
pub(super) type Auth = Arc<OnceLock<Result<Option<SupabaseHttp>, String>>>;

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let get = async move |State(cx): State<Cx>, request: Request| {
        let own = cx.clone();
        let list = async move |_, request: Request| {
            list(&own.db, request.uri().query().unwrap_or_default()).await
        };
        admins_only(&cx, &auth, PATH, request, list).await
    };
    Router::new().route(PATH, exports().get(get).done())
}

/// Asks who it is before anything of the request is read, and gives `answer` the admin's address. The cookies of a renewed or ended session
/// go on whatever is answered.
pub(super) async fn admins_only(
    cx: &Cx,
    auth: &Auth,
    path: &'static str,
    request: Request,
    answer: impl AsyncFnOnce(String, Request) -> Response,
) -> Response {
    let Ok(Some(http)) = auth.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
        return unhandled(path, &"no sign-in with these settings");
    };
    let visitor = request.extensions().get::<ClientIp>();
    let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
    let caller = Caller::new(cx, http, request.headers(), visitor);
    let mut answer = match caller.admin().await {
        None => ApiError::not_admin().into_response(),
        Some(admin) => answer(admin, request).await,
    };
    put_set_cookies(&caller, answer.headers_mut());
    answer
}

pub(super) fn unhandled(path: &'static str, error: &dyn Display) -> Response {
    tracing::error!(%error, op = "route.unhandled", path);
    ApiError::internal().into_response()
}

async fn list(db: &Db, query: &str) -> Response {
    let query = Query::parse(query);
    let filter = AdminUserFilter::parse(query.get("filter").unwrap_or_default());
    let q = query.get("q").unwrap_or_default();
    match search_admin_users(db, q, filter, query.get("cursor")).await {
        Ok(page) => Json(page).into_response(),
        Err(error) => unhandled(PATH, &error),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
#[path = "users_tests.rs"]
mod tests;
