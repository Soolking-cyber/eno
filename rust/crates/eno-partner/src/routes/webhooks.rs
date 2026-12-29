//! `src/app/api/webhooks/route.ts`; unit `area:webhooks#1`, note `area-webhooks-1.md`.
//!
//! Dashboard › Developers: the webhooks of a shop, for its person when signed in with a business account. `/api/v1/webhooks` does the same for
//! an API key. A guest gets the 403 of everybody else who has no shop, not a 401.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_core::cx::{Cx, Error};
use eno_db::{Db, DbError, DbTime, sqlx};
use eno_guard::{Json, bare_500, error_text, exports, read_json_within};
use eno_send::webhooks::generate_webhook_secret;
use eno_session::admin::{Caller, put_set_cookies};
use js_compat::text::trim;
use serde::{Serialize, Serializer};
use serde_json::{Value, json};

use super::{
    keys::{Auth, business, business_only, caller, shop_of},
    v1_shop::BODY_CAP,
};
use crate::webhook_endpoints::{
    MAX_HOOKS_PER_SHOP, create_webhook_endpoint, is_safe_url, shown_events, webhook_events,
};

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let of_post = auth.clone();
    let get = async move |State(cx): State<Cx>, request: Request| {
        let caller = caller(&cx, &auth, &request);
        let answer = list(&cx.db, caller.as_ref()).await;
        finished(caller.as_ref(), answer)
    };
    let post = async move |State(cx): State<Cx>, request: Request| {
        let caller = caller(&cx, &of_post, &request);
        let answer = register(&cx.db, caller.as_ref(), request).await;
        finished(caller.as_ref(), answer)
    };
    Router::new().route("/api/webhooks", exports().get(get).post(post).done())
}

/// The answer with the caller's cookies. An error nobody expected is Next's empty 500: these routes do not use `route()`.
pub(super) fn finished(caller: Option<&Caller>, answer: Result<Response, Error>) -> Response {
    let mut answer = answer.unwrap_or_else(|error| {
        tracing::error!(%error, "a request about webhooks failed");
        bare_500()
    });
    if let Some(caller) = caller {
        put_set_cookies(caller, answer.headers_mut());
    }
    answer
}

/// None for a guest, for a personal account and for a business without a shop alike.
pub(super) async fn caller_shop(db: &Db, caller: Option<&Caller>) -> Result<Option<String>, Error> {
    match business(caller).await? {
        Some(profile) => Ok(shop_of(db, profile.id).await?),
        None => Ok(None),
    }
}

/// ⛔ Without the secret: that is for `/api/webhooks/{id}` alone.
#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
struct Hook {
    id: String,
    url: String,
    #[serde(serialize_with = "as_list")]
    events: String,
    enabled: bool,
    failure_count: i32,
    last_error: Option<String>,
    last_delivery_at: Option<DbTime>,
    created_at: DbTime,
}

fn as_list<S: Serializer>(events: &str, to: S) -> Result<S::Ok, S::Error> {
    shown_events(events).serialize(to)
}

#[derive(Serialize)]
struct Hooks {
    webhooks: Vec<Hook>,
}

async fn list(db: &Db, caller: Option<&Caller>) -> Result<Response, Error> {
    let Some(shop) = caller_shop(db, caller).await? else {
        let refusal = json!({ "error": "business_only", "webhooks": [] });
        return Ok((StatusCode::FORBIDDEN, Json(refusal)).into_response());
    };
    let webhooks = sqlx::query_as(
        r#"SELECT id, url, events, enabled, "failureCount", "lastError", "lastDeliveryAt", "createdAt" FROM "WebhookEndpoint"
        WHERE "sellerId" = $1 ORDER BY "createdAt" DESC, id DESC"#,
    )
    .bind(shop)
    .fetch_all(db)
    .await
    .map_err(DbError::from)?;
    Ok(Json(Hooks { webhooks }).into_response())
}

async fn register(db: &Db, caller: Option<&Caller>, request: Request) -> Result<Response, Error> {
    let Some(shop) = caller_shop(db, caller).await? else {
        return Ok(business_only());
    };
    let refused = |why: &str| Ok(error_text(StatusCode::BAD_REQUEST, why));
    // A body that is no JSON names no address.
    let body = read_json_within(request, BODY_CAP).await;
    let body = body.unwrap_or_default();
    let url = trim(body.get("url").and_then(Value::as_str).unwrap_or_default());
    if url.is_empty() {
        return refused("url_required");
    }
    if !is_safe_url(url).await {
        return refused("unsafe_url");
    }
    let Ok(events) = webhook_events(body.get("events")) else {
        return refused("invalid_events");
    };
    let secret = generate_webhook_secret();
    let Some(hook) = create_webhook_endpoint(db, &shop, url, events, secret).await? else {
        let refusal = json!({ "error": "too_many_webhooks", "max": MAX_HOOKS_PER_SHOP });
        return Ok((StatusCode::BAD_REQUEST, Json(refusal)).into_response());
    };
    // The secret, this once.
    let made = json!({
        "id": hook.id,
        "url": hook.url,
        "events": shown_events(&hook.events),
        "enabled": hook.enabled,
        "createdAt": hook.created_at,
        "secret": hook.secret,
    });
    let made = Json(json!({ "webhook": made }));
    Ok((StatusCode::CREATED, made).into_response())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "webhooks_tests.rs"]
mod tests;
