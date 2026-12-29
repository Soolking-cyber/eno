//! `src/app/api/v1/webhooks/route.ts`; unit `area:v1#2`, note `area-v1-2.md`.
//!
//! The addresses to which a shop wants its listing events sent. The secret that signs them is shown once, when one is registered.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Extension, Router,
    extract::Request,
    http::{HeaderMap, StatusCode},
    response::Response,
};
use eno_core::cx::Cx;
use eno_db::{Db, DbError, DbTime, RateLimit, sqlx};
use eno_guard::{ClientIp, exports, read_json_within};
use eno_oauth::{
    auth::resolve_api_key,
    respond::{PartnerApi, PartnerReply, or_500},
};
use eno_send::webhooks::generate_webhook_secret;
use js_compat::text::trim;
use serde_json::{Value, json};

use super::v1_shop::{BODY_CAP, no_json};
use crate::webhook_endpoints::{
    BadEvents, MAX_HOOKS_PER_SHOP, WEBHOOK_EVENTS, create_webhook_endpoint, is_safe_url,
    shown_events, webhook_events,
};

pub fn routes() -> Router<Cx> {
    group(generate_webhook_secret)
}

/// [`routes`] for a login that may not change anything.
pub fn reads() -> Router<Cx> {
    Router::new().route("/api/v1/webhooks", exports().get(list).done())
}

/// Apart from [`routes`] so that a test can say what the secret is.
pub(super) fn group(new_secret: fn() -> String) -> Router<Cx> {
    let register = async move |api: PartnerApi, ip: Extension<ClientIp>, request: Request| {
        register(api, ip, request, new_secret).await
    };
    let webhooks = exports().get(list).post(register).done();
    Router::new().route("/api/v1/webhooks", webhooks)
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Hook {
    id: String,
    url: String,
    events: String,
    enabled: bool,
    failure_count: i32,
    last_error: Option<String>,
    last_delivery_at: Option<DbTime>,
    created_at: DbTime,
}

async fn list(
    PartnerApi { grants, reply }: PartnerApi,
    Extension(ip): Extension<ClientIp>,
    headers: HeaderMap,
) -> Response {
    let asked = resolve_api_key(&grants, &headers, &ip, Some("listings:read"), None).await;
    let (auth, rate) = match asked {
        Ok(caller) => caller,
        Err(refusal) => return reply.refused(&refusal),
    };
    let shown = |hook: &Hook| {
        json!({
            "id": hook.id,
            "url": hook.url,
            "events": shown_events(&hook.events),
            "enabled": hook.enabled,
            "failure_count": hook.failure_count,
            "last_error": hook.last_error,
            "last_delivery_at": hook.last_delivery_at,
            "created_at": hook.created_at,
        })
    };
    let answer = hooks(&grants.db, &auth.key_id).await.map(|hooks| {
        let hooks: Vec<Value> = hooks.iter().map(shown).collect();
        reply.ok(&json!({ "webhooks": hooks }), Some(&rate), StatusCode::OK)
    });
    or_500(answer, "v1.webhooks.get")
}

/// Newest first. The secret is never read.
async fn hooks(db: &Db, key: &str) -> Result<Vec<Hook>, DbError> {
    Ok(sqlx::query_as(
        r#"SELECT id, url, events, enabled, "failureCount", "lastError", "lastDeliveryAt", "createdAt" FROM webhooks_of_key($1)
           ORDER BY "createdAt" DESC, id DESC"#,
    )
    .bind(key)
    .fetch_all(db)
    .await?)
}

async fn register(
    PartnerApi { grants, reply }: PartnerApi,
    Extension(ip): Extension<ClientIp>,
    request: Request,
    new_secret: fn() -> String,
) -> Response {
    let headers = request.headers();
    let asked = resolve_api_key(&grants, headers, &ip, Some("listings:write"), None).await;
    let (auth, rate) = match asked {
        Ok(caller) => caller,
        Err(refusal) => return reply.refused(&refusal),
    };
    let body = read_json_within(request, BODY_CAP).await;
    let Some(body) = body.ok().filter(|body| !body.is_null()) else {
        return no_json(&reply, &rate);
    };
    let url = trim(body.get("url").and_then(Value::as_str).unwrap_or_default());
    if url.is_empty() {
        return invalid(&reply, &rate, "A `url` is required.");
    }
    if !is_safe_url(url).await {
        return invalid(&reply, &rate, "url must be a public HTTPS endpoint.");
    }
    let events = match webhook_events(body.get("events")) {
        Ok(events) => events,
        Err(BadEvents::NoList) => {
            let message = "events must be an array of event names or \"*\".";
            return invalid(&reply, &rate, message);
        }
        Err(BadEvents::Unknown(event)) => {
            let valid = WEBHOOK_EVENTS.join(", ");
            let message = format!("Unknown event \"{event}\". Valid: {valid}, or \"*\".");
            return invalid(&reply, &rate, &message);
        }
    };
    let made = create_webhook_endpoint(&grants.db, &auth.seller_id, url, events, new_secret());
    let answer = made.await.map(|hook| {
        let Some(hook) = hook else {
            let message = format!("A shop may register at most {MAX_HOOKS_PER_SHOP} webhooks.");
            let status = StatusCode::UNPROCESSABLE_ENTITY;
            return reply.error(status, "limit_reached", &message, Some(&rate));
        };
        let hook = json!({
            "id": hook.id,
            "url": hook.url,
            "events": shown_events(&hook.events),
            "enabled": hook.enabled,
            "created_at": hook.created_at,
            "secret": hook.secret,
        });
        reply.ok(
            &json!({ "webhook": hook }),
            Some(&rate),
            StatusCode::CREATED,
        )
    });
    or_500(answer, "v1.webhooks.post")
}

fn invalid(reply: &PartnerReply, rate: &RateLimit, message: &str) -> Response {
    let status = StatusCode::UNPROCESSABLE_ENTITY;
    reply.error(status, "invalid_input", message, Some(rate))
}
