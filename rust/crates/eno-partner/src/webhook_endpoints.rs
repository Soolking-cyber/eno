//! `src/lib/webhook-endpoints.ts`, with `assertSafeUrl` of `src/lib/ssrf.ts`; written with unit `area:v1#2`.
//!
//! Registering a webhook, for every door: the dashboard (`/api/webhooks`), the partner API (`/api/v1/webhooks`) and the MCP server.
#![warn(unused, clippy::all, clippy::todo)]

use std::{net::ToSocketAddrs, time::Duration};

use eno_db::{Db, DbError, DbTime, LockKey, cuid, sqlx};
use eno_fetch::is_public;
use indexmap::IndexSet;
use js_compat::{
    text::{is_space, trim},
    value::to_text,
};
use serde_json::Value;
use tokio::{task::spawn_blocking, time::timeout};
use url::{Host, Url};

pub const WEBHOOK_EVENTS: [&str; 4] = [
    "listing.created",
    "listing.updated",
    "listing.status_changed",
    "listing.deleted",
];
pub const MAX_HOOKS_PER_SHOP: i64 = 10;
const ALL: &str = "*";
/// Chosen here.
const LOOKUP: Duration = Duration::from_secs(10);

/// Why [`webhook_events`] took none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BadEvents {
    /// Neither a list nor a text.
    NoList,
    /// The first name that is none.
    Unknown(String),
}

/// `webhookEvents`: the events as they are stored, names with a space between them, or `*` for all. Nothing asked for, `"*"` and `["*"]`,
/// which is how the lists show "all", are all of them.
pub fn webhook_events(raw: Option<&Value>) -> Result<String, BadEvents> {
    let list: Vec<String> = match raw {
        None | Some(Value::Null) => return Ok(ALL.to_owned()),
        Some(Value::Array(list)) => list.iter().map(|event| to_text(Some(event))).collect(),
        Some(Value::String(text)) => {
            let names = text.split(|c| is_space(c) || c == ',');
            names.map(str::to_owned).collect()
        }
        Some(_) => return Err(BadEvents::NoList),
    };
    let names = list
        .iter()
        .map(|name| trim(name))
        .filter(|name| !name.is_empty());
    let names: IndexSet<&str> = names.collect();
    let known = |name: &str| name == ALL || WEBHOOK_EVENTS.contains(&name);
    if let Some(unknown) = names.iter().find(|name| !known(name)) {
        return Err(BadEvents::Unknown((*unknown).to_owned()));
    }
    if names.is_empty() || names.contains(ALL) {
        return Ok(ALL.to_owned());
    }
    Ok(names.into_iter().collect::<Vec<_>>().join(" "))
}

/// The stored events as the lists show them.
#[must_use]
pub fn shown_events(events: &str) -> Vec<&str> {
    let names = events.split(is_space);
    names.filter(|name| !name.is_empty()).collect()
}

/// `assertSafeUrl`: whether a webhook may go to this address. Only https, no login in it, and every address its name leads to is public.
///
/// ⛔ That is a look before it is stored, no more: the name can lead elsewhere tomorrow. What guards the delivery is
/// [`eno_fetch::Fetch::public`], at the moment it connects.
pub async fn is_safe_url(raw: &str) -> bool {
    // A NUL can stand in an address and not in the database.
    let Some(url) = Url::parse(raw).ok().filter(|_| !raw.contains('\0')) else {
        return false;
    };
    let login = !url.username().is_empty() || url.password().is_some_and(|word| !word.is_empty());
    if url.scheme() != "https" || login {
        return false;
    }
    let name = match url.host() {
        Some(Host::Domain(name)) if !name.is_empty() => name.to_owned(),
        Some(Host::Ipv4(ip)) => return is_public(ip.into()),
        Some(Host::Ipv6(ip)) => return is_public(ip.into()),
        _ => return false,
    };
    let lookup = spawn_blocking(move || {
        let found: Vec<_> = (name.as_str(), 443).to_socket_addrs().ok()?.collect();
        Some(!found.is_empty() && found.iter().all(|found| is_public(found.ip())))
    });
    matches!(timeout(LOOKUP, lookup).await, Ok(Ok(Some(true))))
}

/// A webhook just registered. ⛔ No `Debug`: the secret must not reach a log.
pub struct NewEndpoint {
    pub id: String,
    pub url: String,
    pub events: String,
    pub enabled: bool,
    pub failure_count: i32,
    pub last_error: Option<String>,
    pub last_delivery_at: Option<DbTime>,
    pub created_at: DbTime,
    /// Shown this once.
    pub secret: String,
}

/// `createWebhookEndpoint`: counted and written under the shop's lock. None when the shop has its [`MAX_HOOKS_PER_SHOP`]. `events` is from
/// [`webhook_events`], `url` passed [`is_safe_url`], `secret` is from `eno_send::webhooks::generate_webhook_secret`.
pub async fn create_webhook_endpoint(
    db: &Db,
    shop: &str,
    url: &str,
    events: String,
    secret: String,
) -> Result<Option<NewEndpoint>, DbError> {
    let hook = NewEndpoint {
        id: cuid(),
        url: url.to_owned(),
        events,
        enabled: true,
        failure_count: 0,
        last_error: None,
        last_delivery_at: None,
        created_at: DbTime::now(),
        secret,
    };
    let shop = shop.to_owned();
    db.transaction(move |tx| {
        Box::pin(async move {
            tx.lock(&LockKey::text(format!("webhooks:{shop}"))).await?;
            let count = r#"SELECT count(*) FROM "WebhookEndpoint" WHERE "sellerId" = $1"#;
            let count = sqlx::query_scalar::<_, i64>(count).bind(&shop);
            if count.fetch_one(&mut **tx).await? >= MAX_HOOKS_PER_SHOP {
                return Ok(None);
            }
            sqlx::query(
                r#"INSERT INTO "WebhookEndpoint" (id, "sellerId", url, events, secret, enabled, "failureCount", "createdAt")
                    VALUES ($1, $2, $3, $4, $5, $6, $7, $8)"#,
            )
            .bind(&hook.id)
            .bind(&shop)
            .bind(&hook.url)
            .bind(&hook.events)
            .bind(&hook.secret)
            .bind(hook.enabled)
            .bind(hook.failure_count)
            .bind(hook.created_at)
            .execute(&mut **tx)
            .await?;
            Ok(Some(hook))
        })
    })
    .await
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "webhook_endpoints_tests.rs"]
mod tests;
