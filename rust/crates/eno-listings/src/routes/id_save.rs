//! `src/app/api/listings/[id]/save/route.ts`; unit `area:listings#1`, note `area-listings-1.md`.
//!
//! The public number of hearts. Anybody may move it, a guest too, by one for each listing, direction and address in six hours; who saved
//! what is not known here.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_db::Window;
use eno_guard::{
    ApiError, BodyFault, ClientIp, JSON_BODY_CAP, Json, bare_500, exports, read_json_within,
};
use serde_json::{Value, json};

use super::id_status::{Asked, Door, Failure, one_listing};
use crate::listing_counters::{ListingCounter, bump_listing_counter, drop_listing_save};

pub fn routes() -> Router<Cx> {
    let door = Arc::new(Door::default());
    let post = async move |State(cx): State<Cx>, request: Request| {
        let door = door.clone();
        one_listing(cx, door, request, bare_500, |asked, request| async move {
            save(&asked, request).await
        })
        .await
    };
    Router::new().route("/api/listings/{id}/save", exports().post(post).done())
}

/// The visitor's address, or the word that stands for one nobody knows.
pub(super) fn address(request: &Request) -> String {
    let known = request.extensions().get::<ClientIp>();
    known.map_or_else(|| "anon".to_owned(), |ClientIp(ip)| ip.to_string())
}

fn counted(counted: bool) -> Response {
    Json(json!({ "ok": true, "counted": counted })).into_response()
}

async fn save(asked: &Asked, request: Request) -> Result<Response, Failure> {
    let (db, id, ip) = (&asked.cx.db, &asked.id, address(&request));
    let body = match read_json_within(request, JSON_BODY_CAP).await {
        Err(BodyFault::TooLarge) => return Err(ApiError::too_large().into()),
        body => body.unwrap_or_default(),
    };
    let Some(saved) = body.get("saved").and_then(Value::as_bool) else {
        let refusal = Json(json!({ "ok": false, "error": "bad_request" }));
        return Ok((StatusCode::BAD_REQUEST, refusal).into_response());
    };
    let pair = format!("{ip}:{id}:{saved}");
    let (by_pair, by_ip) = tokio::join!(
        db.rate_limit("listing-save", &pair, 1, Window::hours(6)),
        db.rate_limit("listing-save-ip", &ip, 300, Window::hours(1)),
    );
    if !by_pair.success || !by_ip.success {
        return Ok(counted(false));
    }
    let live: Option<bool> =
        sqlx::query_scalar(r#"SELECT verified AND status = 'active' FROM "Listing" WHERE id = $1"#)
            .bind(id)
            .fetch_optional(db)
            .await?;
    if live != Some(true) {
        return Ok(counted(false));
    }
    let moved = if saved {
        bump_listing_counter(db.one_write(), id, ListingCounter::SavedCount).await?
    } else {
        drop_listing_save(db.one_write(), id).await?
    };
    Ok(counted(moved > 0))
}
