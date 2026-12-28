//! `src/app/api/site-stats/route.ts`; unit `area:site-stats#1`, note `area-site-stats-1.md`.
//!
//! The footer's heartbeat. It writes, so it is a POST and same-origin only, and it answers 200 with the four numbers or four zeros.

use axum::{
    Extension, Router,
    extract::State,
    http::{HeaderMap, HeaderName, header},
    response::{IntoResponse, Response},
};
use eno_base::{analytics_exclude::is_production_host, bot_ua::is_bot_request};
use eno_core::{cx::Cx, edition_scope::EditionScope};
use eno_db::{Db, DbError, Window};
use eno_guard::{ClientIp, Json, exports};
use serde_json::json;

use crate::{
    signup_prompt_counter::same_origin,
    site_stats::{SHARED, Shared, record_with},
    site_stats_shared::{HEARTBEAT_MS, SiteStats},
};

/// A crowd behind one address: about 450 open tabs.
const PER_MINUTE: i32 = 600;
const HEARTBEAT_HEADER: HeaderName = HeaderName::from_static("x-heartbeat-ms");
const NO_STORE: (HeaderName, &str) = (header::CACHE_CONTROL, "no-store");

/// What the route asks of other units, beside what [`Shared`] holds.
#[derive(Clone, Copy)]
struct Gate {
    bot_request: fn(&HeaderMap) -> bool,
    production_host: fn(&str) -> bool,
    shared: Shared,
}

const GATE: Gate = Gate {
    bot_request: is_bot_request,
    production_host: is_production_host,
    shared: SHARED,
};

/// `scope` is the process's one [`EditionScope`]; [`Cx`] has no place for it.
pub fn routes(scope: EditionScope) -> Router<Cx> {
    Router::new()
        .route("/api/site-stats", exports().post(post_site_stats).done())
        .layer(Extension(scope))
}

async fn post_site_stats(
    State(cx): State<Cx>,
    Extension(scope): Extension<EditionScope>,
    Extension(ClientIp(ip)): Extension<ClientIp>,
    headers: HeaderMap,
) -> Response {
    serve(GATE, &cx.db, scope, &ip, &headers).await
}

/// A header as TypeScript reads it: a byte is a character. Of a repeated header `node:http` keeps the first line for `Host` and
/// `User-Agent` and joins the others.
fn read_header(headers: &HeaderMap, name: &str) -> Option<String> {
    let lines = if name == "host" || name == "user-agent" {
        1
    } else {
        usize::MAX
    };
    let mut all = headers
        .get_all(name)
        .iter()
        .take(lines)
        .map(|value| value.as_bytes().iter().copied().map(char::from).collect());
    let first: String = all.next()?;
    Some(all.fold(first, |joined, next: String| joined + ", " + &next))
}

/// Without an `Origin`, or with an empty one, the request passes; otherwise its host must be the `Host` header itself.
fn origin_allowed(headers: &HeaderMap) -> bool {
    let Some(origin) = read_header(headers, "origin").filter(|origin| !origin.is_empty()) else {
        return true;
    };
    read_header(headers, "host").is_some_and(|host| same_origin(Some(&origin), &host))
}

/// The numbers, in the order of TypeScript's keys. Without `x-heartbeat-ms`.
fn plain(stats: &SiteStats) -> Response {
    let body = json!({
        "visits": stats.visits,
        "now": stats.now,
        "members": stats.members,
        "sellers": stats.sellers,
    });
    ([NO_STORE], Json(body)).into_response()
}

fn refused() -> Response {
    plain(&SiteStats {
        visits: 0,
        now: 0,
        members: 0,
        sellers: 0,
    })
}

/// A staff browser says `0`, and a preview is not on the site's address: both read the numbers without being in them.
fn counted(gate: Gate, headers: &HeaderMap) -> bool {
    (gate.production_host)(&read_header(headers, "host").unwrap_or_default())
        && read_header(headers, "x-eno-count").as_deref() != Some("0")
}

async fn serve(
    gate: Gate,
    db: &Db,
    scope: EditionScope,
    ip: &str,
    headers: &HeaderMap,
) -> Response {
    // Before the limiter: a crawler costs no write.
    if !origin_allowed(headers) || (gate.bot_request)(headers) {
        return refused();
    }
    let count = counted(gate, headers);
    let ua = read_header(headers, "user-agent").unwrap_or_default();
    let (pool, ip) = (db.clone(), ip.to_owned());
    // The footer aborts when it leaves the page; the writes are made all the same.
    let work = async move {
        let limit = pool.rate_limit("site-stats", &ip, PER_MINUTE, Window::minutes(1));
        if !limit.await.success {
            return Ok::<_, DbError>(None);
        }
        let stats = record_with(gate.shared, &pool, &scope, &ip, &ua, count).await;
        Ok(Some(stats))
    };
    match db.run_to_end(work).await {
        Ok(Some(stats)) => {
            let beat = [(HEARTBEAT_HEADER, HEARTBEAT_MS.to_string())];
            (beat, plain(&stats)).into_response()
        }
        Ok(None) => refused(),
        Err(error) => {
            tracing::error!(%error, "site-stats: the count was lost");
            refused()
        }
    }
}

#[cfg(test)]
#[path = "site_stats_tests.rs"]
pub(crate) mod tests;
