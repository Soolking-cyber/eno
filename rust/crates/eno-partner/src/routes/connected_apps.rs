//! `src/app/api/connected-apps/route.ts`; unit `area:connected-apps#1`, note `area-connected-apps-1.md`.
//!
//! Settings › Privacy › Connected apps: every app and AI agent connected to the caller's account by a sign-in, with or without a shop, so
//! that anyone can see and end what they allowed. API keys (`eno_live_`) are not here, they belong to the dashboard.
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
use eno_db::{Db, DbError, DbTime, sqlx};
use eno_guard::{ApiError, ClientIp, Json, only_get};
use eno_oauth::oauth_grant::{AGENT_GRANT_FAMILY, GRANT_MAX_AGE_SECONDS, GRANT_PREFIX};
use eno_session::admin::{Caller, put_set_cookies};
use indexmap::{IndexMap, IndexSet};
use js_compat::text::{is_space, utf16_len, utf16_slice};
use serde::Serialize;

pub(super) type Auth = Arc<OnceLock<Result<Option<SupabaseHttp>, String>>>;

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let get = async move |State(cx): State<Cx>, request: Request| list(cx, &auth, request).await;
    Router::new().route("/api/connected-apps", only_get(get))
}

/// `GET /api/connected-apps`
async fn list(cx: Cx, auth: &Auth, request: Request) -> Response {
    let Some(caller) = caller(&cx, auth, &request) else {
        return ApiError::auth_required().into_response();
    };
    let mut answer = match person(&caller).await {
        Some(id) => match grants(&cx.db, id).await {
            Ok(rows) => Json(Apps { apps: group(rows) }).into_response(),
            Err(error) => unhandled(&error, "GET").into_response(),
        },
        None => ApiError::auth_required().into_response(),
    };
    put_set_cookies(&caller, answer.headers_mut());
    answer
}

/// Who asks. None without a sign-in service: then nobody is signed in, as `getCurrentProfileId()` never throws.
pub(super) fn caller(cx: &Cx, auth: &Auth, request: &Request) -> Option<Caller> {
    let Ok(Some(http)) = auth.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
        tracing::error!(
            path = request.uri().path(),
            "no sign-in with these settings"
        );
        return None;
    };
    let visitor = request.extensions().get::<ClientIp>();
    let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
    // `Caller` shows Next a session this process has not seen: Next writes the sign-in record (decision 45).
    Some(Caller::new(cx, http, request.headers(), visitor))
}

/// Any text the token names. The database refuses one that is no uuid.
pub(super) async fn person(caller: &Caller) -> Option<&str> {
    caller.profile_id().await.filter(|id| !id.is_empty())
}

pub(super) fn unhandled(error: &DbError, method: &str) -> ApiError {
    tracing::error!(%error, op = "route.unhandled", path = "/api/connected-apps", method);
    ApiError::internal()
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Grant {
    prefix: String,
    name: String,
    scopes: String,
    seller_id: Option<String>,
    created_at: DbTime,
    last_used_at: Option<DbTime>,
}

/// The live grants, newest first: not revoked, not a pending sign-in (its `revokedAt` is the epoch), inside the 180 days.
async fn grants(db: &Db, profile: &str) -> Result<Vec<Grant>, DbError> {
    let oldest = DbTime::now().millis() - GRANT_MAX_AGE_SECONDS * 1000;
    Ok(sqlx::query_as(
        r#"SELECT "prefix", "name", "scopes", "sellerId", "createdAt", "lastUsedAt" FROM "ApiKey"
        WHERE "profileId" = $1::text::uuid AND "prefix" LIKE $2 AND "revokedAt" IS NULL AND "createdAt" > $3
        ORDER BY "createdAt" DESC, "id" DESC LIMIT 200"#,
    )
    .bind(profile)
    .bind(format!("{GRANT_PREFIX}%"))
    .bind(DbTime::from_millis(oldest))
    .fetch_all(db)
    .await?)
}

#[derive(Serialize)]
struct Apps {
    apps: Vec<App>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct App {
    id: String,
    name: String,
    scopes: IndexSet<String>,
    shop: bool,
    connected_at: DbTime,
    last_used_at: Option<DbTime>,
}

/// One row for each app: a person may hold several grants of one, a device each.
fn group(rows: Vec<Grant>) -> Vec<App> {
    let mut apps: IndexMap<String, App> = IndexMap::new();
    for row in rows {
        let id = app_id(&row.prefix);
        let app = apps.entry(id).or_insert_with_key(|id| App {
            id: id.clone(),
            name: without_day(&row.name).to_owned(),
            scopes: IndexSet::new(),
            shop: false,
            connected_at: row.created_at,
            last_used_at: None,
        });
        let scopes = row.scopes.split(is_space).filter(|scope| !scope.is_empty());
        app.scopes.extend(scopes.map(str::to_owned));
        app.shop |= row.seller_id.is_some_and(|id| !id.is_empty());
        app.connected_at = app.connected_at.min(row.created_at);
        app.last_used_at = app.last_used_at.max(row.last_used_at);
    }
    apps.into_values().collect()
}

/// The grants of an app share its client binding. Those of all AI agents share one too, so there each registration is a row of its own, by
/// its whole prefix: two agents never stand under one name and one Disconnect.
fn app_id(prefix: &str) -> String {
    let start = utf16_len(GRANT_PREFIX).cast_signed();
    let end = (!prefix.starts_with(AGENT_GRANT_FAMILY)).then_some(start + 10);
    utf16_slice(prefix, start, end)
}

/// Without the last ` (signed in …)` or ` (sign-in pending …)` at the end: `/ \((signed in|sign-in pending)[^)]*\)$/`.
fn without_day(name: &str) -> &str {
    let Some(open) = name.strip_suffix(')') else {
        return name;
    };
    let from = open.rfind(')').map_or(0, |at| at + 1);
    let note = [" (signed in", " (sign-in pending"];
    let note = note.iter().filter_map(|note| open[from..].find(note)).min();
    note.map_or(name, |at| &name[..from + at])
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "connected_apps_tests.rs"]
mod tests;
