//! `src/lib/price-drop.ts` and `price-drop-rules.ts`; unit `shared:lib#40`, note `shared-lib-40.md`.
//!
//! A seller lowers a price; the struck-through price is the server's own, the lowest one offered in 30 days. A drop that
//! qualifies gets a badge for three days and at most one notification a day.

#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{HashMap, HashSet};
use std::future::Future;

use eno_base::vnd::{MoneyLocale, drop_percent, format_money_full};
use eno_core::cx::Cx;
use eno_core::edition_scope::EditionScope;
use eno_db::Db;
use eno_db::DbError;
use eno_db::DbTime;
use eno_db::{cuid, float15};
use eno_trust::push::{PushDelivery, PushInput, PushText, send_push_to_profile};
use uuid::Uuid;

use crate::price_alerts::price_alert_savers;
use crate::saved_search_alerts::is_quiet_hour;

const DAY_MS: i64 = 24 * 60 * 60 * 1000;
const HOUR_MS: i64 = 3_600_000;

/// The reference window: the lowest price offered in these 30 days.
pub const WINDOW_MS: i64 = 30 * DAY_MS;
/// How long the badge shows.
pub const BADGE_MS: i64 = 3 * DAY_MS;
/// In đồng: a listing under it earns no badge.
pub const MIN_PRICE: f64 = 50_000.0;
/// Under this part of the reference a price is a typing error.
pub const TYPO_FLOOR: f64 = 0.2;
/// In đồng: from this reference on, [`BAND_LARGE`] applies.
pub const BAND_SPLIT: f64 = 5_000_000.0;
pub const BAND_SMALL: f64 = 0.9;
pub const BAND_LARGE: f64 = 0.95;
/// A listing must be this old.
pub const MIN_AGE_MS: i64 = 72 * HOUR_MS;
/// The current price must have been held this long.
pub const MIN_HOLD_MS: i64 = 72 * HOUR_MS;
/// More raises than this in seven days: no reward.
pub const MAX_RAISES_7D: usize = 2;
/// A notification only this far below the lowest price ever notified.
pub const NOTIFY_RATCHET: f64 = 0.9;
/// One notification of a listing in this time.
pub const NOTIFY_COOLDOWN_MS: i64 = DAY_MS;
/// `price_drop` notifications one person gets in that time (best effort, not locked).
pub const RECIPIENT_DAILY_CAP: i64 = 5;
/// People told about one drop.
pub const AUDIENCE_CAP: usize = 100;

/// The words beside the switch of the price-drop alerts; an ON counts only under this version.
pub const PRICE_ALERT_NOTICE_VERSION: &str = "2026-11-18";

/// A `PriceChange` of the last 30 days, oldest first.
#[derive(Clone, Debug, sqlx::FromRow)]
pub struct PriceRow {
    pub old_price: f64,
    pub new_price: f64,
    pub created_at: DbTime,
}

/// The `PriceChange` row the caller writes in one transaction with the listing.
#[derive(Clone, Debug, PartialEq)]
pub struct PriceAudit {
    pub listing_id: String,
    pub old_price: f64,
    pub new_price: f64,
}

#[derive(Clone, Debug)]
pub struct DropCurrent {
    pub id: String,
    pub price: f64,
    pub created_at: DbTime,
    pub previous_price: Option<f64>,
    pub price_drop_at: Option<DbTime>,
    pub lowest_notified_price: Option<f64>,
    pub price_drop_notified_at: Option<DbTime>,
}

/// What the listing update does with `previousPrice` and `priceDropAt`: nothing, both NULL, or both set.
#[derive(Clone, Debug, PartialEq)]
pub enum Badge {
    Keep,
    Clear,
    Set { previous_price: f64, at: DbTime },
}

/// The fan-out the caller starts after its write. When it is there, the same update also sets `priceDropNotifiedAt` to the
/// badge's `at` and `lowestNotifiedPrice` to `to`.
#[derive(Clone, Debug, PartialEq)]
pub struct DropNotify {
    pub listing_id: String,
    pub from: f64,
    pub to: f64,
}

#[derive(Clone, Debug)]
pub struct DropEffects {
    pub badge: Badge,
    pub audit: PriceAudit,
    pub notify: Option<DropNotify>,
}

/// The rules, for a price that differs from the current one. `rows` are the changes of the window, oldest first. Stored
/// prices come as TypeScript reads them ([`float15`]).
#[must_use]
pub fn decide(cur: &DropCurrent, rows: &[PriceRow], new_price: f64, now_ms: i64) -> DropEffects {
    let old_price = cur.price;
    let audit = PriceAudit {
        listing_id: cur.id.clone(),
        old_price,
        new_price,
    };
    let effects = |badge, notify| DropEffects {
        badge,
        audit: audit.clone(),
        notify,
    };
    // A raise ends the badge at once; what was notified stays.
    if new_price > old_price {
        return effects(Badge::Clear, None);
    }
    let reference = rows
        .iter()
        .flat_map(|r| [r.old_price, r.new_price])
        // As `Math.min`: a NaN stays NaN.
        .fold(
            old_price,
            |low, p| if low.is_nan() || low < p { low } else { p },
        );
    let held_since = rows
        .last()
        .map_or(cur.created_at, |r| r.created_at)
        .millis();
    let raises = rows
        .iter()
        .filter(|r| r.new_price > r.old_price && r.created_at.millis() > now_ms - 7 * DAY_MS)
        .count();
    let band = if reference >= BAND_SPLIT {
        BAND_LARGE
    } else {
        BAND_SMALL
    };
    let qualifying = new_price >= MIN_PRICE
        && new_price >= reference * TYPO_FLOOR
        && new_price <= reference * band
        && now_ms - cur.created_at.millis() >= MIN_AGE_MS
        && now_ms - held_since >= MIN_HOLD_MS
        && raises <= MAX_RAISES_7D;
    if !qualifying {
        return effects(Badge::Keep, None);
    }
    // Another drop inside a running badge keeps its first price and starts the three days again.
    let running = cur
        .price_drop_at
        .filter(|at| now_ms - at.millis() < BADGE_MS)
        .and(cur.previous_price);
    let anchor = running.unwrap_or(reference);
    let cooled = cur
        .price_drop_notified_at
        .is_none_or(|at| now_ms - at.millis() >= NOTIFY_COOLDOWN_MS);
    let lower = cur
        .lowest_notified_price
        .is_none_or(|lowest| new_price <= lowest * NOTIFY_RATCHET);
    let notify = (cooled && lower).then(|| DropNotify {
        listing_id: cur.id.clone(),
        from: anchor,
        to: new_price,
    });
    // A clock outside the years a date can hold does not happen.
    let at = DbTime::from_millis(now_ms).unwrap_or_else(DbTime::now);
    effects(
        Badge::Set {
            previous_price: anchor,
            at,
        },
        notify,
    )
}

async fn effects_at(
    db: &Db,
    cur: &DropCurrent,
    new_price: f64,
    now_ms: i64,
) -> Result<DropEffects, DbError> {
    let since = DbTime::from_millis(now_ms - WINDOW_MS).unwrap_or_else(DbTime::now);
    let rows: Vec<PriceRow> = sqlx::query_as(
        r#"SELECT "oldPrice" AS old_price, "newPrice" AS new_price, "createdAt" AS created_at FROM "PriceChange"
           WHERE "listingId" = $1 AND "createdAt" > $2 ORDER BY "createdAt" ASC, id ASC"#,
    )
    .bind(&cur.id)
    .bind(since)
    .fetch_all(db)
    .await?;
    // TypeScript reads every stored float at 15 significant digits.
    let rows: Vec<PriceRow> = rows
        .into_iter()
        .map(|r| PriceRow {
            old_price: float15(r.old_price),
            new_price: float15(r.new_price),
            ..r
        })
        .collect();
    let cur = DropCurrent {
        price: float15(cur.price),
        previous_price: cur.previous_price.map(float15),
        lowest_notified_price: cur.lowest_notified_price.map(float15),
        ..cur.clone()
    };
    Ok(decide(&cur, &rows, new_price, now_ms))
}

/// Reads the history and answers what to write. The caller writes `audit` and the listing in one transaction, then starts
/// [`notify_price_drop`] for `notify`.
///
/// # Errors
/// When the history cannot be read.
pub async fn price_change_effects(
    db: &Db,
    cur: &DropCurrent,
    new_price: f64,
) -> Result<DropEffects, DbError> {
    effects_at(db, cur, new_price, DbTime::now().millis()).await
}

/// What the fan-out asks of other units, so that its tests need none of them.
trait Others: Sync {
    fn now_ms(&self) -> i64;
    fn savers(
        &self,
        db: &Db,
        listing: &str,
    ) -> impl Future<Output = Result<Vec<String>, DbError>> + Send;
    fn money(&self, price: f64, currency: &str) -> String;
    fn percent(&self, from: f64, to: f64) -> Option<String>;
    fn push(&self, to: Uuid, input: PushInput) -> impl Future<Output = ()> + Send;
}

struct Site<'a>(&'a Cx);

impl Others for Site<'_> {
    fn now_ms(&self) -> i64 {
        DbTime::now().millis()
    }

    async fn savers(&self, db: &Db, listing: &str) -> Result<Vec<String>, DbError> {
        price_alert_savers(db, listing, AUDIENCE_CAP as i64).await
    }

    fn money(&self, price: f64, currency: &str) -> String {
        format_money_full(price, currency, MoneyLocale::En)
    }

    fn percent(&self, from: f64, to: f64) -> Option<String> {
        drop_percent(from, to)
    }

    async fn push(&self, to: Uuid, input: PushInput) {
        // A push is optional: the row in the bell is written.
        let _ = send_push_to_profile(self.0, to, input, &PushDelivery::default()).await;
    }
}

type NotifyError = Box<dyn std::error::Error + Send + Sync>;

#[derive(sqlx::FromRow)]
struct Listed {
    title: String,
    currency: String,
    status: String,
    verified: bool,
    owner_id: Option<String>,
}

/// Tells the buyers who showed intent on this listing, and those who saved it with alerts on. Never fails: every error is
/// logged. Start it with `Db::spawn_tracked` after the listing is written.
pub async fn notify_price_drop(state: &Cx, scope: &EditionScope, n: DropNotify) {
    notify_with(&Site(state), &state.db, scope, &n).await;
}

async fn notify_with(others: &impl Others, db: &Db, scope: &EditionScope, n: &DropNotify) {
    if let Err(error) = fan_out(others, db, scope, n).await {
        tracing::error!(%error, "[price-drop] notify");
    }
}

async fn fan_out(
    others: &impl Others,
    db: &Db,
    scope: &EditionScope,
    n: &DropNotify,
) -> Result<(), NotifyError> {
    let id = n.listing_id.as_str();
    // A listing this edition does not carry is told to nobody.
    let scope = scope.scoped_listing(None, false).await?;
    let seller = scope.seller.as_ref();
    let listing: Option<Listed> = sqlx::query_as(
        r#"SELECT l.title, l.currency, l.status, l.verified, s."ownerId"::text AS owner_id
           FROM "Listing" l
           JOIN "Seller" s ON s.id = l."sellerId"
           WHERE l.id = $1
             AND ($2::text[] IS NULL OR l."sellerId" = ANY($2))
             AND ($3::text[] IS NULL OR l."sellerId" <> ALL($3))
             AND ($4::text IS NULL OR l."categoryId" <> $4)"#,
    )
    .bind(id)
    .bind(seller.and_then(|s| s.r#in.as_deref()))
    .bind(seller.and_then(|s| s.not_in.as_deref()))
    .bind(scope.category_not.as_deref())
    .fetch_optional(db)
    .await?;
    let Some(listing) = listing.filter(|l| l.status == "active" && l.verified) else {
        return Ok(());
    };

    let buyers = sqlx::query_scalar::<_, String>(
        r#"SELECT "buyerProfileId"::text FROM "Conversation" WHERE "listingId" = $1
           ORDER BY "createdAt" DESC, id ASC LIMIT 200"#,
    )
    .bind(id)
    .fetch_all(db);
    let revealers = sqlx::query_scalar::<_, String>(
        r#"SELECT "viewerId" FROM "ContactReveal" WHERE "listingId" = $1
           ORDER BY "createdAt" DESC, id ASC LIMIT 200"#,
    )
    .bind(id)
    .fetch_all(db);
    let (buyers, revealers, savers) = tokio::join!(buyers, revealers, others.savers(db, id));
    let (mut intent_ids, revealers) = (buyers?, revealers?);
    intent_ids.extend(revealers);
    // A failed read of the consents: no saver is told.
    let savers = savers.unwrap_or_default();

    // The night rule is for people who are here only because they saved the listing.
    let intent: HashSet<&str> = intent_ids
        .iter()
        .map(String::as_str)
        .filter(|id| !id.is_empty())
        .collect();
    let saver_only: HashSet<&str> = savers
        .iter()
        .map(String::as_str)
        .filter(|id| !intent.contains(id))
        .collect();
    let mut seen = HashSet::new();
    let candidates: Vec<&str> = intent_ids
        .iter()
        .chain(&savers)
        .map(String::as_str)
        .filter(|id| seen.insert(*id))
        .filter(|id| !id.is_empty() && Some(*id) != listing.owner_id.as_deref())
        .take(AUDIENCE_CAP)
        .collect();
    if candidates.is_empty() {
        return Ok(());
    }

    // A reveal can name a deleted account, and one such row would fail the whole insert. An id that is no uuid fails
    // this read and nobody is told, as with Prisma.
    let live: HashSet<String> = sqlx::query_scalar::<_, String>(
        r#"SELECT id::text FROM "Profile" WHERE id = ANY($1::text[]::uuid[])"#,
    )
    .bind(&candidates)
    .fetch_all(db)
    .await?
    .into_iter()
    .collect();
    let ids: Vec<&str> = candidates
        .into_iter()
        .filter(|id| live.contains(*id))
        .collect();
    if ids.is_empty() {
        return Ok(());
    }

    let since =
        DbTime::from_millis(others.now_ms() - NOTIFY_COOLDOWN_MS).unwrap_or_else(DbTime::now);
    let counts: HashMap<String, i64> = sqlx::query_as::<_, (String, i64)>(
        r#"SELECT "recipientId"::text, count(*) FROM "Notification"
           WHERE "recipientId" = ANY($1::text[]::uuid[]) AND type = 'price_drop' AND "createdAt" > $2
           GROUP BY "recipientId""#,
    )
    .bind(&ids)
    .bind(since)
    .fetch_all(db)
    .await?
    .into_iter()
    .collect();
    let recipients: Vec<&str> = ids
        .into_iter()
        .filter(|id| {
            counts
                .get(*id)
                .is_none_or(|count| *count < RECIPIENT_DAILY_CAP)
        })
        .collect();
    if recipients.is_empty() {
        return Ok(());
    }

    // The same figure as the badge's.
    let percent = others.percent(n.from, n.to).filter(|p| !p.is_empty());
    let percent = percent.map(|p| format!(" ({p})")).unwrap_or_default();
    let body = format!(
        "\"{}\" {} → {}{percent}",
        listing.title,
        others.money(n.from, &listing.currency),
        others.money(n.to, &listing.currency),
    );
    let url = format!("/listings/{id}");
    let row_ids: Vec<String> = recipients.iter().map(|_| cuid()).collect();
    sqlx::query(
        r#"INSERT INTO "Notification" (id, "recipientId", type, title, body, "listingId", url, "createdAt")
           SELECT u.id, u.recipient::uuid, 'price_drop', 'Price drop', $3, $4, $5, $6
           FROM unnest($1::text[], $2::text[]) AS u(id, recipient)"#,
    )
    .bind(&row_ids)
    .bind(&recipients)
    .bind(&body)
    .bind(id)
    .bind(&url)
    .bind(DbTime::now())
    .execute(db.one_write())
    .await?;

    // Asked after the insert. A saver's row is written at night and only the buzz is left out.
    let quiet = is_quiet_hour(others.now_ms());
    for recipient in recipients {
        if quiet && saver_only.contains(recipient) {
            continue;
        }
        // Every one of them came back from the uuid column.
        let Ok(to) = Uuid::parse_str(recipient) else {
            continue;
        };
        let input = PushInput {
            title: PushText::Pair {
                vi: "Giảm giá".to_owned(),
                en: "Price drop".to_owned(),
            },
            body: Some(PushText::Plain(body.clone())),
            url: Some(url.clone()),
            tag: Some(format!("price-drop-{id}")),
            badge: None,
            silent: None,
            ring: None,
        };
        others.push(to, input).await;
    }
    Ok(())
}

#[cfg(test)]
#[path = "price_drop_tests.rs"]
mod tests;
