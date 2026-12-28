//! `src/app/api/track/view/route.ts`; unit `area:track#1`, note `area-track-1.md`.
//!
//! The server's copy of the browser's `ViewContent`, sent to Meta after the answer. Every handled outcome is a bodyless 204.
#![warn(unused, clippy::all, clippy::todo)]

use std::{pin::Pin, time::Duration};

use axum::{
    Extension, Router,
    extract::{Request, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_core::{
    cx::Cx,
    meta_capi::{
        MetaIdentifiers, MetaUserData, meta_capi_configured, meta_user_data_from_headers,
        send_meta_capi_event,
    },
};
use eno_db::{Db, DbError, Window};
use eno_guard::{ClientIp, bare_500, exports};
use js_compat::text::utf16_truncate;
use serde_json::{Map, Value, json};

use crate::routes::track_outcome::{read_body, read_header};

/// The query and Meta's four seconds, with room.
const AFTER: Duration = Duration::from_secs(15);

/// One event on its way to Meta.
#[derive(Debug)]
pub(super) struct Sighting {
    pub(super) event_id: String,
    pub(super) source_url: Option<String>,
    pub(super) user: MetaUserData,
    pub(super) custom: Map<String, Value>,
}

/// The name, the event id, the page, the person and the listing, in the order of [`send_meta_capi_event`].
pub(super) type Arguments<'a> = (
    &'static str,
    Option<&'a str>,
    Option<&'a str>,
    Option<&'a MetaUserData>,
    Option<Map<String, Value>>,
);

impl Sighting {
    /// What Meta is sent; the tests record the same.
    pub(super) fn arguments(&self) -> Arguments<'_> {
        (
            "ViewContent",
            Some(&self.event_id),
            self.source_url.as_deref(),
            Some(&self.user),
            Some(self.custom.clone()),
        )
    }
}

pub(super) type Sender = fn(Cx, Sighting) -> Pin<Box<dyn Future<Output = ()> + Send>>;

fn to_meta(cx: Cx, seen: Sighting) -> Pin<Box<dyn Future<Output = ()> + Send>> {
    Box::pin(async move {
        let (name, event_id, source_url, user, custom) = seen.arguments();
        send_meta_capi_event(&cx, name, event_id, source_url, user, custom).await;
    })
}

pub fn routes() -> Router<Cx> {
    router(to_meta)
}

pub(super) fn router(send: Sender) -> Router<Cx> {
    let post = move |State(cx): State<Cx>,
                     Extension(ClientIp(ip)): Extension<ClientIp>,
                     request: Request| post_view(send, cx, ip.to_string(), request);
    Router::new().route("/api/track/view", exports().post(post).done())
}

async fn post_view(send: Sender, cx: Cx, ip: String, request: Request) -> Response {
    // First, so that a service without Meta's settings spends nothing.
    if !meta_capi_configured(&cx.config) {
        return StatusCode::NO_CONTENT.into_response();
    }
    let headers = request.headers().clone();
    let body = match read_body(request).await {
        Ok(body) => body,
        Err(status) => return status.into_response(),
    };
    // TypeScript reads `body.id` outside its `try`.
    if body.is_null() {
        return bare_500();
    }
    let text = |name: &str| body.get(name).and_then(Value::as_str).unwrap_or_default();
    let id = text("id").to_owned();
    let event_id = utf16_truncate(text("eventId"), 100);
    if id.is_empty() || event_id.is_empty() {
        return StatusCode::NO_CONTENT.into_response();
    }
    let db = cx.db.clone();
    let work = async move {
        let limit = cx
            .db
            .rate_limit("track-view", &ip, 240, Window::minutes(1))
            .await;
        if !limit.success {
            return Ok(StatusCode::NO_CONTENT.into_response());
        }
        let Ok(user) = meta_user_data_from_headers(&headers, &ip, MetaIdentifiers::default())
        else {
            tracing::error!("[track-view] a Meta cookie with a broken escape");
            return Ok(bare_500());
        };
        let source_url = read_header(&headers, header::REFERER).filter(|url| !url.is_empty());
        let db = cx.db.clone();
        db.spawn_tracked("track-view", AFTER, async move {
            let Some(custom) = custom_data(&cx.db, &id).await else {
                return;
            };
            let seen = Sighting {
                event_id,
                source_url,
                user,
                custom,
            };
            send(cx, seen).await;
        });
        Ok::<_, DbError>(StatusCode::NO_CONTENT.into_response())
    };
    db.run_to_end(work).await.unwrap_or_else(|error| {
        tracing::error!(%error, "track-view");
        StatusCode::NO_CONTENT.into_response()
    })
}

/// Only for a listing the public sees, with its price. A failed read counts as no listing, without a word.
async fn custom_data(db: &Db, id: &str) -> Option<Map<String, Value>> {
    let row: Option<(f64, String, bool, String)> =
        sqlx::query_as(r#"SELECT price, currency, verified, status FROM "Listing" WHERE id = $1"#)
            .bind(id)
            .fetch_optional(db)
            .await
            .ok()?;
    let (price, currency, verified, status) = row?;
    if !verified || status != "active" {
        return None;
    }
    let currency = if currency == "₫" { "VND" } else { "USD" };
    Some(Map::from_iter([
        ("content_ids".to_owned(), json!([id])),
        ("content_type".to_owned(), json!("product")),
        ("value".to_owned(), json!(price)),
        ("currency".to_owned(), json!(currency)),
    ]))
}
