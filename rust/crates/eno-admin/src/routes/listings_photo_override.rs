//! `src/app/api/admin/listings/photo-override/route.ts`; unit `area:admin-listings#1`, note `area-admin-listings-1.md`.
//!
//! "Photo is fine": an admin's word against a refusal of a listing photo, only for a photo the check held or took out on this very
//! listing. The override and the restore, then the bytes cleared in the shared cache, then the photo pass again.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    collections::HashSet,
    net::IpAddr,
    sync::{Arc, OnceLock},
};

use axum::{
    Router,
    extract::{Request, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_base::listing_removed::LISTING_REMOVED;
use eno_core::{
    cx::{Cx, Error},
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::DbError;
use eno_guard::{ApiError, ClientIp, Json, code, exports, read_json_within};
use eno_session::admin::Caller;
use eno_trust::{
    ai_guard::PhotoCheckLane,
    listing_photo_check::Refused,
    listing_photo_hold::stripped_photos_of,
    listing_photo_pass::{PhotoPassOptions, PhotoPassResult},
};
use serde_json::{Value, json};

#[cfg(test)]
use tests::neighbours::*;
// The other units' functions, in one place: the tests put stand-ins for some of them in their place.
#[cfg(not(test))]
use eno_trust::{
    listing_photo_pass::{photo_pass_by_id, restore_stripped_photos},
    listing_photo_verdict::{clear_photo_content, photo_clearances},
};

/// TypeScript has no limit of its own; Next cuts a longer body off, which then is no JSON either.
const MAX_BODY: usize = 10 * 1024 * 1024;

pub fn routes() -> Router<Cx> {
    let auth: Arc<OnceLock<Result<Option<SupabaseHttp>, String>>> = Arc::default();
    let post = async move |State(cx): State<Cx>, request: Request| post(cx, &auth, request).await;
    Router::new().route(
        "/api/admin/listings/photo-override",
        exports().post(post).done(),
    )
}

async fn post(
    cx: Cx,
    auth: &OnceLock<Result<Option<SupabaseHttp>, String>>,
    request: Request,
) -> Response {
    let Ok(Some(http)) = auth.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
        tracing::error!(op = "route.unhandled", "no sign-in with these settings");
        return ApiError::internal().into_response();
    };
    let visitor = request.extensions().get::<ClientIp>();
    let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
    let caller = Caller::new(&cx, http, request.headers(), visitor);
    let mut answer = match caller.admin().await {
        None => ApiError::not_admin().into_response(),
        Some(admin) => {
            // A body that is no JSON is read as null here, not refused.
            let body = read_json_within(request, MAX_BODY)
                .await
                .unwrap_or(Value::Null);
            let (db, cx) = (cx.db.clone(), cx.clone());
            // A visitor who leaves has still asked for the override.
            db.run_to_end(async move { Ok::<_, Error>(override_photo(&cx, &admin, &body).await) })
                .await
                .unwrap_or_else(|error| {
                    tracing::error!(%error, op = "route.unhandled", "a request failed");
                    ApiError::internal().into_response()
                })
        }
    };
    for cookie in caller.take_set_cookies() {
        answer.headers_mut().append(header::SET_COOKIE, cookie);
    }
    answer
}

/// A cuid or a UUID: both kinds of listing id are live.
fn is_listing_id(id: &str) -> bool {
    let b = id.as_bytes();
    let cuid = (20..=40).contains(&b.len()) && b.iter().all(u8::is_ascii_alphanumeric);
    let uuid = b.len() == 36
        && b.iter().enumerate().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => *c == b'-',
            _ => c.is_ascii_hexdigit(),
        });
    cuid || uuid
}

fn is_object_key(key: &str) -> bool {
    let b = key.as_bytes();
    b.first().is_some_and(u8::is_ascii_alphanumeric)
        && b.len() <= 301
        && b.iter()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'/' | b'-'))
        && !key.contains("..")
}

/// The part of `POST` behind the gate.
async fn override_photo(cx: &Cx, admin: &str, body: &Value) -> Response {
    match overridden(cx, admin, body).await {
        Ok(Ok(body)) => Json(body).into_response(),
        Ok(Err(refusal)) => refusal.into_response(),
        Err(error) => {
            tracing::error!(%error, op = "route.unhandled", "a request failed");
            ApiError::internal().into_response()
        }
    }
}

/// The photos an audit row says were refused, as `[...].filter(p => p?.key === key)` reads them.
fn refused_in(action: &str, detail: &Value, key: &str) -> Vec<Option<Value>> {
    let same = |photo: &Value| photo.get("key").and_then(Value::as_str) == Some(key);
    if action == "listing.photo.held" {
        // flatMap: a list is spread, anything else stands for itself.
        match detail.get("photos") {
            Some(Value::Array(photos)) => photos
                .iter()
                .filter(|p| same(p))
                .map(|p| p.get("rule").cloned())
                .collect(),
            Some(photo) if same(photo) => vec![photo.get("rule").cloned()],
            _ => Vec::new(),
        }
    } else {
        stripped_photos_of(detail)
            .map(|stripped| {
                stripped
                    .removed
                    .into_iter()
                    .filter(|photo| photo.key == key)
                    .map(|photo| photo.rule)
                    .collect()
            })
            .unwrap_or_default()
    }
}

async fn overridden(cx: &Cx, admin: &str, body: &Value) -> Result<Result<Value, ApiError>, Error> {
    let text = |name: &str| body.get(name).and_then(Value::as_str).unwrap_or("");
    let (listing, key) = (text("listingId"), text("key"));
    if !is_listing_id(listing) || !is_object_key(key) {
        return Ok(Err(ApiError::bad_request()));
    }
    let not_found = || ApiError::new(code!("not_found"), StatusCode::NOT_FOUND);
    let found: Option<String> =
        sqlx::query_scalar(r#"SELECT id FROM "Listing" WHERE id = $1 AND status <> $2"#)
            .bind(listing)
            .bind(LISTING_REMOVED)
            .fetch_optional(&cx.db)
            .await
            .map_err(DbError::from)?;
    if found.is_none() {
        return Ok(Err(not_found()));
    }
    let audits: Vec<(String, sqlx::types::Json<Value>)> = sqlx::query_as(
        r#"SELECT action, detail FROM compliance_audit
            WHERE action IN ('listing.photo.held', 'listing.photo.stripped') AND "subjectType" = 'listing' AND "subjectId" = $1
            ORDER BY id"#,
    )
    .bind(listing)
    .fetch_all(&cx.db)
    .await
    .map_err(DbError::from)?;
    let refusals: Vec<Option<Value>> = audits
        .iter()
        .flat_map(|(action, detail)| refused_in(action, &detail.0, key))
        .collect();
    if refusals.is_empty() {
        return Ok(Err(not_found()));
    }
    let rules: Vec<Refused> = refusals
        .iter()
        .filter_map(|rule| match rule.as_ref().and_then(Value::as_str) {
            Some("flyer") => Some(Refused::Flyer),
            Some("contact") => Some(Refused::Contact),
            _ => None,
        })
        .collect();
    let clearances = photo_clearances(&cx.db, key, &rules).await;
    let keys = [key.to_owned()];
    // A compare-and-set: an edit that lands under it is read again once; then the admin taps again.
    let mut restored = restore_stripped_photos(cx, listing, &keys, admin, &clearances).await?;
    if restored.is_none() {
        restored = restore_stripped_photos(cx, listing, &keys, admin, &clearances).await?;
    }
    let Some(restored) = restored else {
        return Ok(Err(ApiError::new(code!("retry"), StatusCode::CONFLICT)));
    };
    clear_photo_content(&cx.db, &clearances, admin).await;
    let options = PhotoPassOptions {
        dry_run: None,
        allow: HashSet::new(),
        may_write: None,
    };
    let pass = match photo_pass_by_id(cx, listing, PhotoCheckLane::Pass, &options).await {
        PhotoPassResult::Skipped { skip } => json!({ "skip": skip }),
        PhotoPassResult::Done { dry_run, wrote, .. } => {
            json!({ "dryRun": dry_run, "wrote": wrote })
        }
    };
    Ok(Ok(
        json!({ "ok": true, "restored": restored.len(), "pass": pass }),
    ))
}

#[cfg(test)]
#[path = "listings_photo_override_tests.rs"]
pub(super) mod tests;
