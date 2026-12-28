//! `src/lib/site-stats.ts`; unit `area:site-stats#1`, note `area-site-stats-1.md`.
//!
//! The four numbers under the footer. A visitor is never stored, only `sha256(salt ip browser-shape)` with a salt that changes every
//! UTC day and is shared with the TypeScript through `kv_store`, so that one person is one visitor whichever server answers.

use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use eno_base::{
    bot_ua::is_bot_user_agent,
    log::{ErrorInfo, log_error},
};
use eno_core::edition_scope::EditionScope;
use eno_db::Db;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::site_stats_shared::{SiteStats, coarse_user_agent};

/// How recently someone must have been seen to count as here now.
const PRESENCE_WINDOW: &str = "5 minutes";
/// eno's own identities, left out of the public member count.
const ENO_STAFF_EMAILS: [&str; 2] = ["support@eno.vn", "support@eno.forum"];
/// Marketplace only: `services` is the other edition's key.
const SITE_KEY: &str = "marketplace";
const COMMUNITY_KEY: &str = "site-stats:community:marketplace";
const SALT_TTL: Duration = Duration::from_secs(60 * 60 * 36);
const COUNTS_TTL: Duration = Duration::from_secs(60);

/// The failure is said once in the life of the process.
static WARNED: AtomicBool = AtomicBool::new(false);

/// A read or a write that the numbers need did not happen. The cause is dropped, as TypeScript drops it.
#[derive(Clone, Copy, Debug)]
pub struct ReadFailed;

/// What is taken from units of `eno_base` and of `shared:lib#54`.
#[derive(Clone, Copy)]
pub(crate) struct Shared {
    pub(crate) bot: fn(&str) -> bool,
    pub(crate) coarse: fn(&str) -> String,
    pub(crate) log: fn(ErrorInfo, Map<String, Value>),
}

pub(crate) const SHARED: Shared = Shared {
    bot: is_bot_user_agent,
    coarse: coarse_user_agent,
    log: log_error,
};

fn zeros() -> SiteStats {
    SiteStats {
        visits: 0,
        now: 0,
        members: 0,
        sellers: 0,
    }
}

/// Records the caller (unless `count` is false) and reads the four numbers. Never fails: any failure is four zeros.
pub async fn record_and_read(
    db: &Db,
    scope: &EditionScope,
    ip: &str,
    ua: &str,
    count: bool,
) -> SiteStats {
    record_with(SHARED, db, scope, ip, ua, count).await
}

pub(crate) async fn record_with(
    shared: Shared,
    db: &Db,
    scope: &EditionScope,
    ip: &str,
    ua: &str,
    count: bool,
) -> SiteStats {
    // A crawler is not a visitor, and nobody reads the numbers it would get.
    if (shared.bot)(ua) {
        return zeros();
    }
    let live = async {
        if count {
            let digest = digest_with(shared, db, ip, ua).await?;
            touch(db, &digest).await
        } else {
            peek(db).await
        }
    };
    // Both run to their end: the visit is recorded even when the counts fail.
    match tokio::join!(live, community_counts(shared, db, scope)) {
        (Ok((visits, now)), Ok((members, sellers))) => SiteStats {
            visits,
            now,
            members,
            sellers,
        },
        _ => {
            if !WARNED.swap(true, Ordering::Relaxed) {
                tracing::error!(
                    "[site-stats] read failed — has scripts/site-stats-ddl.mjs been run on this database?"
                );
            }
            zeros()
        }
    }
}

/// Opaque, day-scoped, one-way.
///
/// # Errors
/// [`ReadFailed`] when the day's salt cannot be had.
pub async fn visitor_digest(db: &Db, ip: &str, ua: &str) -> Result<[u8; 32], ReadFailed> {
    digest_with(SHARED, db, ip, ua).await
}

async fn digest_with(shared: Shared, db: &Db, ip: &str, ua: &str) -> Result<[u8; 32], ReadFailed> {
    let salt = daily_salt(db).await?;
    Ok(Sha256::digest(format!("{salt} {ip} {}", (shared.coarse)(ua)).as_bytes()).into())
}

/// Only the first writer of a day wins; the others read its value back.
async fn daily_salt(db: &Db) -> Result<String, ReadFailed> {
    let key = format!("site-stats:salt:{}", time::OffsetDateTime::now_utc().date());
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| ReadFailed)?;
    let fresh = js_compat::base64::encode(&bytes);
    let kv = db.kv();
    let won = kv.set_if_absent(&key, &fresh, Some(SALT_TTL)).await;
    if won.map_err(|_| ReadFailed)? {
        return Ok(fresh);
    }
    let held = kv.get::<String>(&key).await.map_err(|_| ReadFailed)?;
    Ok(held.unwrap_or(fresh))
}

/// One statement: the heartbeat, today's visit once, and both numbers back.
async fn touch(db: &Db, digest: &[u8]) -> Result<(i64, i64), ReadFailed> {
    let row = sqlx::query_as::<_, (i64, i32)>(
        "SELECT visitors, now_count FROM site_touch($1, $2, $3::interval)",
    )
    .bind(SITE_KEY)
    .bind(digest)
    .bind(PRESENCE_WINDOW)
    .fetch_optional(db)
    .await
    .map_err(|_| ReadFailed)?;
    Ok(row.map_or((0, 0), |(visits, now)| (visits, i64::from(now))))
}

/// The two live numbers read, nothing written.
async fn peek(db: &Db) -> Result<(i64, i64), ReadFailed> {
    let row = sqlx::query_as::<_, (i64, i32)>(
        "SELECT coalesce((SELECT t.visitors FROM site_visit_total t WHERE t.site = $1), 0)::bigint, \
                (SELECT count(*) FROM site_presence p WHERE p.site = $1 AND p.seen_at > now() - $2::interval)::integer",
    )
    .bind(SITE_KEY)
    .bind(PRESENCE_WINDOW)
    .fetch_optional(db)
    .await
    .map_err(|_| ReadFailed)?;
    Ok(row.map_or((0, 0), |(visits, now)| (visits, i64::from(now))))
}

fn cache_error(shared: Shared, message: String, op: &str) {
    let error = ErrorInfo {
        name: None,
        message,
        stack: None,
    };
    let context = Map::from_iter([("op".to_owned(), Value::from(op))]);
    (shared.log)(error, context);
}

/// `(members, sellers)` as cached. A value JavaScript calls false is a miss.
async fn cached_counts(shared: Shared, db: &Db) -> Option<(i64, i64)> {
    let value = match db.kv().get::<Value>(COMMUNITY_KEY).await {
        Ok(value) => value?,
        Err(error) => {
            cache_error(shared, error.to_string(), "site-stats.cache-read");
            return None;
        }
    };
    let falsy = value == Value::Bool(false) || value == "" || value.as_f64() == Some(0.0);
    if falsy {
        return None;
    }
    let number = |name: &str| value.get(name).and_then(Value::as_i64);
    let counts = number("members").zip(number("sellers"));
    if counts.is_none() {
        let message = "the cached counts are not two numbers".to_owned();
        cache_error(shared, message, "site-stats.cache-read");
    }
    counts
}

/// Members without eno's own accounts, and storefronts with something to see here; cached for a minute.
async fn community_counts(
    shared: Shared,
    db: &Db,
    scope: &EditionScope,
) -> Result<(i64, i64), ReadFailed> {
    if let Some(cached) = cached_counts(shared, db).await {
        return Ok(cached);
    }
    let (members, sellers) = tokio::join!(member_count(db), seller_count(db, scope));
    let (members, sellers) = (members?, sellers?);
    let value = json!({"members": members, "sellers": sellers});
    if let Err(error) = db.kv().set(COMMUNITY_KEY, &value, Some(COUNTS_TTL)).await {
        cache_error(shared, error.to_string(), "site-stats.cache-write");
    }
    Ok((members, sellers))
}

async fn member_count(db: &Db) -> Result<i64, ReadFailed> {
    // A NULL address is a member: `NOT IN` alone would drop it.
    sqlx::query_scalar::<_, i64>(
        r#"SELECT count(*) FROM "Profile" WHERE email IS NULL OR email <> ALL($1)"#,
    )
    .bind(&ENO_STAFF_EMAILS[..])
    .fetch_one(db)
    .await
    .map_err(|_| ReadFailed)
}

/// `seller.count` where some listing passes `scopedListingWhere({ verified: true, status: 'active' })`.
async fn seller_count(db: &Db, scope: &EditionScope) -> Result<i64, ReadFailed> {
    let scope = scope
        .scoped_listing(None, false)
        .await
        .map_err(|_| ReadFailed)?;
    let (only, hidden) = scope
        .seller
        .map_or((None, None), |seller| (seller.r#in, seller.not_in));
    sqlx::query_scalar::<_, i64>(
        r#"SELECT count(*) FROM "Seller" s WHERE EXISTS (
             SELECT 1 FROM "Listing" l
              WHERE l."sellerId" = s.id AND l.verified = true AND l.status = 'active'
                AND ($1::text[] IS NULL OR l."sellerId" = ANY($1))
                AND ($2::text[] IS NULL OR l."sellerId" <> ALL($2))
                AND ($3::text IS NULL OR l."categoryId" <> $3))"#,
    )
    .bind(only)
    .bind(hidden)
    .bind(scope.category_not)
    .fetch_one(db)
    .await
    .map_err(|_| ReadFailed)
}

#[cfg(test)]
#[path = "site_stats_tests.rs"]
pub(crate) mod tests;
