//! `src/app/api/listings/[id]/view/route.ts`; unit `area:listings#2`, note `area-listings-2.md`.
//!
//! The view counter. Public; every answer is `{"ok":true,"counted":bool}`, and a crawler, a repeat within six hours, a hidden
//! listing and the seller's own visit are not counted. The login has no right on the counter: `count_listing_view`
//! (scripts/rust-login-view-counter.sql) adds one, for a listing that is shown and a visitor who is not its seller.

#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::{
    Router,
    extract::{Path, Request, State},
    response::{IntoResponse, Response},
};
use eno_base::bot_ua::is_bot_request;
use eno_core::cx::Cx;
use eno_db::{DbError, Window, sqlx};
use eno_guard::{ClientIp, Json, bare_500, exports};
use eno_session::admin::{Caller, put_set_cookies};
use serde_json::json;
use uuid::Uuid;

use super::saved_listings::{Own, caller};

/// The recorded cases of this unit's five routes in this crate, on a database.
#[cfg(test)]
#[path = "area_listings_2_tests.rs"]
mod tests;

/// `to_next`: the answer that hands a request on to Next.
pub fn routes(to_next: fn() -> Response) -> Router<Cx> {
    let own = Arc::new(Own::default());
    let post = async move |State(cx): State<Cx>, Path(id): Path<String>, request: Request| {
        // ⛔ A crawler is told apart before the limiter, which writes a row for every call.
        if is_bot_request(request.headers()) {
            return answer(false);
        }
        let ip = request.extensions().get::<ClientIp>();
        let ip = ip.map_or_else(|| "anon".to_owned(), |ClientIp(ip)| ip.to_string());
        let caller = caller(&cx, &own, &request);
        // ⛔ Before the limiter: both servers use its row, and Next would find this visitor counted already.
        if caller.as_ref().is_some_and(Caller::needs_a_refresh) {
            return to_next();
        }
        let db = cx.db.clone();
        // The page sends this as it goes: without the count, the limiter's row would keep the next view out for six hours.
        let done = db.run_to_end(async move {
            let mut response = view(&cx, &ip, &id, caller.as_ref()).await;
            // The session was not near its end above, and may be now: what was refreshed must reach the browser.
            if let Some(caller) = &caller {
                put_set_cookies(caller, response.headers_mut());
            }
            Ok::<_, DbError>(response)
        });
        done.await.unwrap_or_else(|error| {
            tracing::error!(%error, "[listing-view] failed");
            bare_500()
        })
    };
    Router::new().route("/api/listings/{id}/view", exports().post(post).done())
}

fn answer(counted: bool) -> Response {
    Json(json!({ "ok": true, "counted": counted })).into_response()
}

async fn view(cx: &Cx, ip: &str, id: &str, caller: Option<&Caller>) -> Response {
    // Both are asked and both count, whatever the other says. Strict: a broken limiter counts no view.
    let pair = format!("{ip}:{id}");
    let (by_pair, by_ip) = tokio::join!(
        cx.db
            .rate_limit_strict("listing-view", &pair, 1, Window::hours(6)),
        cx.db
            .rate_limit_strict("listing-view-ip", ip, 200, Window::hours(1)),
    );
    if !by_pair.success || !by_ip.success {
        return answer(false);
    }
    // No row has such an id (decision 27).
    if id.contains('\0') {
        return answer(false);
    }
    match count(cx, id, caller).await {
        Ok(counted) => answer(counted),
        Err(error) => {
            tracing::error!(%error, "[listing-view] failed");
            bare_500()
        }
    }
}

async fn count(cx: &Cx, id: &str, caller: Option<&Caller>) -> Result<bool, DbError> {
    let listing: Option<(bool, String, Option<Uuid>)> = sqlx::query_as(
        r#"SELECT l.verified, l.status, s."ownerId" FROM "Listing" l JOIN "Seller" s ON s.id = l."sellerId" WHERE l.id = $1"#,
    )
    .bind(id)
    .fetch_optional(&cx.db)
    .await?;
    let Some((true, status, owner)) = listing else {
        return Ok(false);
    };
    if status != "active" {
        return Ok(false);
    }
    // Asked this late, and only to leave out the seller: most visitors are signed out.
    let viewer = match caller {
        Some(caller) => caller.profile_id().await.filter(|id| !id.is_empty()),
        None => None,
    };
    if let (Some(viewer), Some(owner)) = (viewer, owner)
        && owner.to_string() == viewer
    {
        return Ok(false);
    }
    let viewer = viewer.and_then(|viewer| Uuid::try_parse(viewer).ok());
    let counted = sqlx::query_scalar("SELECT public.count_listing_view($1, $2)");
    let counted = counted.bind(id).bind(viewer);
    Ok(counted.fetch_one(cx.db.one_write()).await?)
}
