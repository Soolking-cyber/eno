//! `src/lib/webhooks.ts`; unit `shared:lib#67`, note `shared-lib-67.md`.
//!
//! A shop registers addresses that get its listing events, signed by the Standard Webhooks rules. Delivery is best effort: both
//! dispatchers run after the answer ([`eno_db::Db::spawn_tracked`]) and never fail, and an address that fails 15 times in a row is
//! switched off.
#![warn(unused, clippy::all, clippy::todo)]

use std::{sync::Arc, time::Duration};

use eno_base::log::{ErrorInfo, log_error};
use eno_core::cx::Cx;
use eno_db::{DbError, DbTime};
use eno_fetch::{Bounds, Call, Redirects};
use hmac::{Hmac, KeyInit, Mac};
use js_compat::{base64, json, text::is_space};
use serde_json::{Map, Value, json};
use sha2::Sha256;
use tokio::{sync::Semaphore, task::JoinSet};

/// Failures in a row until an address is switched off. Registering it again switches it on.
const MAX_FAILURES: i32 = 15;
/// The head of the answer is all that is read.
const DELIVERY: Bounds = Bounds::new(Duration::from_secs(8), 0);
/// Places in the database at once.
const PLACES: usize = 4;
/// Of a batch, told to every address at the same time. ⛔ Not fewer: 200 listings at an address that never answers would take longer than the work
/// after an answer may, and what is left then is never sent, to the shop's other addresses neither.
const LISTINGS_AT_ONCE: usize = 20;
/// Not the cause: a shop reads this, and could use it to look around our network.
const UNREACHABLE: &str = "delivery failed (unreachable or blocked)";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListingEvent {
    Created,
    Updated,
    StatusChanged,
    Deleted,
}

impl ListingEvent {
    /// The name partners subscribe to.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Created => "listing.created",
            Self::Updated => "listing.updated",
            Self::StatusChanged => "listing.status_changed",
            Self::Deleted => "listing.deleted",
        }
    }
}

/// From the system. Waits in the moments after a machine starts, before it has any: a guessable secret must never leave here.
fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    while getrandom::fill(&mut bytes).is_err() {}
    bytes
}

/// `whsec_` and 24 random bytes in base64.
#[must_use]
pub fn generate_webhook_secret() -> String {
    format!("whsec_{}", base64::encode(&random::<24>()))
}

/// The header `webhook-signature`. `None` cannot happen: HMAC takes a key of any length.
fn sign(secret: &str, id: &str, seconds: i64, body: &str) -> Option<String> {
    let key = base64::decode_lenient(secret.strip_prefix("whsec_").unwrap_or(secret));
    let mut mac = Hmac::<Sha256>::new_from_slice(&key).ok()?;
    mac.update(format!("{id}.{seconds}.{body}").as_bytes());
    let digest = mac.finalize().into_bytes();
    Some(format!("v1,{}", base64::encode(&digest)))
}

/// One event of one listing, with what the caller adds to its data.
struct Message {
    event: ListingEvent,
    listing_id: String,
    extra: Map<String, Value>,
}

impl Message {
    fn body(&self, id: &str, at: DbTime) -> serde_json::Result<String> {
        let mut data = Map::new();
        data.insert("listing_id".to_owned(), self.listing_id.as_str().into());
        data.extend(self.extra.clone());
        json::stringify(&json!({
            "id": id,
            "type": self.event.as_str(),
            "created_at": at,
            "data": data,
        }))
    }
}

/// An address a shop registered. ⛔ No `Debug`: it holds the secret.
#[derive(sqlx::FromRow)]
struct Hook {
    id: String,
    url: String,
    secret: String,
    /// `*`, or names with white space between them.
    events: String,
}

impl Hook {
    fn wants(&self, event: ListingEvent) -> bool {
        self.events == "*"
            || self
                .events
                .split(is_space)
                .any(|name| name == event.as_str())
    }
}

/// A shop whose hooks cannot be read gets nothing.
async fn load_hooks(cx: &Cx, seller_id: &str) -> Vec<Arc<Hook>> {
    let hooks: Result<Vec<Hook>, _> = sqlx::query_as(
        r#"SELECT id, url, secret, events FROM "WebhookEndpoint" WHERE "sellerId" = $1 AND enabled = true ORDER BY id"#,
    )
    .bind(seller_id)
    .fetch_all(&cx.db)
    .await;
    hooks
        .map(|hooks| hooks.into_iter().map(Arc::new).collect())
        .unwrap_or_default()
}

fn log(error: &DbError, op: &str) {
    let info = ErrorInfo {
        name: None,
        // Its text names no value of a row.
        message: error.to_string(),
        stack: None,
    };
    let mut context = Map::new();
    context.insert("op".to_owned(), op.into());
    log_error(info, context);
}

async fn record_failure(cx: &Cx, hook: &Arc<Hook>, error: String) {
    let failed = hook.clone();
    // Counted by the database, so that failures at the same time all count.
    let failures = cx.db.transaction(move |tx| {
        Box::pin(async move {
            let failures: i32 = sqlx::query_scalar(
                r#"UPDATE "WebhookEndpoint" SET "failureCount" = "failureCount" + 1, "lastError" = $2 WHERE id = $1 RETURNING "failureCount""#,
            )
            .bind(&failed.id)
            .bind(error)
            .fetch_one(&mut **tx)
            .await?;
            Ok::<_, DbError>(failures)
        })
    });
    // An error is also a shop that has removed the address meanwhile.
    if !failures
        .await
        .is_ok_and(|failures| failures >= MAX_FAILURES)
    {
        return;
    }
    let hook = hook.clone();
    let switched = cx.db.transaction(move |tx| {
        Box::pin(async move {
            // The count is read again: a delivery that arrived meanwhile has set it back.
            sqlx::query(r#"UPDATE "WebhookEndpoint" SET enabled = false WHERE id = $1 AND "failureCount" >= $2"#)
                .bind(&hook.id)
                .bind(MAX_FAILURES)
                .execute(&mut **tx)
                .await?;
            Ok(())
        })
    });
    if let Err(error) = switched.await {
        log(&error, "webhook.disable");
    }
}

async fn record_success(cx: &Cx, hook: &Arc<Hook>, at: DbTime) {
    let hook = hook.clone();
    let healthy = cx.db.transaction(move |tx| {
        Box::pin(async move {
            sqlx::query(
                r#"UPDATE "WebhookEndpoint" SET "failureCount" = 0, "lastError" = NULL, "lastDeliveryAt" = $2 WHERE id = $1"#,
            )
            .bind(&hook.id)
            .bind(at)
            .execute(&mut **tx)
            .await?;
            Ok(())
        })
    });
    if let Err(error) = healthy.await {
        log(&error, "webhook.markHealthy");
    }
}

/// The status of the answer; `None` if there was none, or none that HTTP knows.
async fn post(cx: &Cx, hook: &Hook, message: &Message, at: DbTime) -> Option<u16> {
    let id = uuid::Builder::from_random_bytes(random()).into_uuid();
    let id = format!("msg_{id}");
    let seconds = at.millis().div_euclid(1000);
    let body = message.body(&id, at).ok()?;
    let signature = sign(&hook.secret, &id, seconds, &body)?;
    let call = Call::post(&hook.url)
        .body("application/json", body)
        .header("webhook-id", &id)
        .header("webhook-timestamp", &seconds.to_string())
        .header("webhook-signature", &signature)
        .agent("eno.vn-webhooks/1")
        // ⛔ A redirect is a failed delivery: following it would send the signed body to wherever it points.
        .redirects(Redirects::HandBack);
    let status = cx.fetch.send(call, DELIVERY).await.ok()?.status();
    (200..=599).contains(&status).then_some(status)
}

async fn deliver(cx: &Cx, hook: &Arc<Hook>, message: &Message, database: &Semaphore) {
    if !hook.wants(message.event) {
        return;
    }
    let at = DbTime::now();
    let status = post(cx, hook, message, at).await;
    // Never closed, so always a place.
    let _place = database.acquire().await;
    match status {
        Some(200..=299) => record_success(cx, hook, at).await,
        Some(status) => record_failure(cx, hook, format!("HTTP {status}")).await,
        None => record_failure(cx, hook, UNREACHABLE.to_owned()).await,
    }
}

/// Every message to every hook, all at the same time.
async fn deliver_all(cx: &Cx, hooks: &[Arc<Hook>], messages: Vec<Message>) {
    let database = Arc::new(Semaphore::new(PLACES));
    let mut deliveries = JoinSet::new();
    for message in messages.into_iter().map(Arc::new) {
        for hook in hooks {
            let (cx, hook) = (cx.clone(), hook.clone());
            let (message, database) = (message.clone(), database.clone());
            deliveries.spawn(async move { deliver(&cx, &hook, &message, &database).await });
        }
    }
    while deliveries.join_next().await.is_some() {}
}

async fn deliver_batch(cx: &Cx, hooks: &[Arc<Hook>], event: ListingEvent, listing_ids: &[String]) {
    for ids in listing_ids.chunks(LISTINGS_AT_ONCE) {
        let messages = ids.iter().map(|id| Message {
            event,
            listing_id: id.clone(),
            extra: Map::new(),
        });
        deliver_all(cx, hooks, messages.collect()).await;
    }
}

/// Tells every address of the listing's shop, all at the same time. `seller_id` when the listing may be gone already; else it is looked
/// up. `extra`: an object whose fields join the event's data.
pub async fn dispatch_listing_event(
    cx: &Cx,
    event: &ListingEvent,
    listing_id: &str,
    seller_id: Option<&str>,
    extra: Option<&Value>,
) {
    let seller = match seller_id.filter(|id| !id.is_empty()) {
        Some(id) => Some(id.to_owned()),
        // Nobody to tell where it cannot be read.
        None => sqlx::query_scalar(r#"SELECT "sellerId" FROM "Listing" WHERE id = $1"#)
            .bind(listing_id)
            .fetch_optional(&cx.db)
            .await
            .unwrap_or_default(),
    };
    let Some(seller) = seller else { return };
    let hooks = load_hooks(cx, &seller).await;
    let message = Message {
        event: *event,
        listing_id: listing_id.to_owned(),
        extra: extra
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default(),
    };
    deliver_all(cx, &hooks, vec![message]).await;
}

/// The same event for many listings of one shop, whose addresses are read once. Twenty listings at a time, each round as long as one delivery
/// may take: give [`eno_db::Db::spawn_tracked`] a limit that fits.
pub async fn dispatch_listing_events_batch(
    cx: &Cx,
    event: &ListingEvent,
    listing_ids: &[String],
    seller_id: &str,
) {
    if listing_ids.is_empty() {
        return;
    }
    let hooks = load_hooks(cx, seller_id).await;
    deliver_batch(cx, &hooks, *event, listing_ids).await;
}

#[cfg(test)]
#[path = "webhooks_tests.rs"]
pub(crate) mod tests;
