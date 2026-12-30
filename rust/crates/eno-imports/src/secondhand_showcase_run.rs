//! `src/lib/secondhand-showcase-run.ts`; unit `area:cron-secondhand-showcase#2`, note `area-cron-secondhand-showcase-2.md`.
//!
//! The weekly second-hand showcase run: every shop is read, then each category shelf is planned, then the writes are made, each
//! conditional on the row being as it was read. The classifiers belong to other units and are reached through [`Rules`].

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::task::Poll;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use eno_base::fold::fold;
use eno_base::partner_stores::{Adapter, Condition, ShowcaseSignals, StoreConfig};
use eno_core::cx::{Cx, Error};
use eno_db::sqlx::{self, AssertSqlSafe, Row as _, postgres::PgRow};
use eno_db::{BoxFuture, Db, DbError, LockKey};
use eno_fetch::{Bounds, Call, Fetch, Redirects};
use eno_listings::partner_fetch::{DELAY_MS, UA};
use eno_listings::restock_screen::RestockRow;
use eno_listings::secondhand_page::{OFF_SITE, PageRead, Verdict};
use eno_listings::secondhand_showcase as showcase;
pub use eno_listings::secondhand_showcase::{ApiRead, FeedFacts};
use eno_listings::secondhand_showcase::{
    CANDIDATE_BUDGET, CAP_POOL_TABLE, PriceDecision, RETIRING_REASONS, RULE_DEPENDENT, SHELF_CAPS,
    SHOWCASE_SHELVES,
};
use indexmap::IndexMap;
use js_compat::order::{Collation, LocaleOrder};
use js_compat::text::utf16_truncate;
use js_compat::value::{to_number, to_text, truthy};
use js_compat::{date, json, number, url::encode_component};
use regress::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json as object};

/// A title or a name is a product's; no body past this is read.
const BODY_LIMIT: usize = 8_000_000;
/// How long one shelf's pool walk may run.
const SHELF_WALK_MS: i64 = 6 * 60_000;
/// Pool rows a feed shop is asked about with its live rows.
const POOL_ASK: usize = 40;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub id: String,
    pub external_id: Option<String>,
    pub affiliate_url: Option<String>,
    pub price: f64,
    pub title: String,
    pub title_vi: Option<String>,
    pub upd: String,
    pub category: Option<String>,
    pub subcategory: Option<String>,
    pub created: String,
    pub condition: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PoolRow {
    #[serde(flatten)]
    pub row: Row,
    pub description: Option<String>,
    pub description_vi: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Retire,
    Reprice,
    Restore,
    Trim,
}

/// One write this run made (or, dry, would make): what a rollback replays backwards.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JournalEntry {
    pub action: Action,
    pub store: String,
    pub seller_id: String,
    pub listing_id: String,
    pub title: String,
    pub shelf: String,
    pub from_status: &'static str,
    pub to_status: &'static str,
    pub from_price: f64,
    pub to_price: f64,
    pub from_updated_at: String,
    pub stamp: String,
    pub reason: String,
    pub url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Reason {
    pub id: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Refused {
    pub id: String,
    pub why: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShopResult {
    pub store: String,
    pub live: usize,
    pub available: usize,
    pub unknown: Vec<Reason>,
    pub retire: Vec<Reason>,
    pub price_refused: Vec<Refused>,
    pub notes: Vec<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub pool_error: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skipped: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub held: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Reprice {
    pub id: String,
    pub from: f64,
    pub to: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Restore {
    pub id: String,
    pub price: f64,
    pub store: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShelfResult {
    pub shelf: String,
    pub target: usize,
    pub live: usize,
    pub keep: Vec<String>,
    pub retire: Vec<Reason>,
    pub trim: Vec<String>,
    pub reprice: Vec<Reprice>,
    pub restore: Vec<Restore>,
    pub candidates_tried: usize,
    pub candidate_skips: IndexMap<String, usize>,
    pub live_after: usize,
    pub short: usize,
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CapTrim {
    pub id: String,
    pub seller: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CapResult {
    pub shelf: String,
    pub live: usize,
    pub trim: Vec<CapTrim>,
    pub notes: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Totals {
    pub live: usize,
    pub shelves: usize,
    pub retire: usize,
    pub trim: usize,
    pub reprice: usize,
    pub restore: usize,
    pub unknown: usize,
    pub short: usize,
    pub cap_trim: usize,
}

/// The answer of a run, in the key order the route sends. Write it with `js_compat::json::stringify`.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunResult {
    pub ok: bool,
    pub apply: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refused: Option<String>,
    pub write_errors: Vec<String>,
    pub totals: Totals,
    pub not_reached: Vec<String>,
    pub unmatched_retire: Vec<String>,
    pub stamp: String,
    pub shelves: Vec<ShelfResult>,
    pub shops: Vec<ShopResult>,
    pub caps: Vec<CapResult>,
    pub journal: Vec<JournalEntry>,
}

#[derive(Clone, Debug)]
pub struct RunOptions {
    pub apply: bool,
    pub stores: Option<Vec<String>>,
    pub retire: Vec<(String, String)>,
    pub keep: Vec<String>,
    pub max_retire_share: f64,
    pub allow_mass: bool,
    pub budget: Duration,
    pub concurrency: usize,
    pub skip_shelf_caps: bool,
}

/// What the TypeScript takes for an option left out.
impl Default for RunOptions {
    fn default() -> Self {
        Self {
            apply: false,
            stores: None,
            retire: Vec::new(),
            keep: Vec::new(),
            max_retire_share: 0.5,
            allow_mass: false,
            budget: Duration::from_secs(12 * 60),
            concurrency: 4,
            skip_shelf_caps: false,
        }
    }
}

/// What other units decide. [`LiveRules`] asks them; a test hands in their recorded answers.
pub trait Rules: Send + Sync {
    fn shelf_key(&self, category: Option<&str>, sub: Option<&str>) -> String {
        showcase::shelf_key(category, sub)
    }
    fn shelf_target(&self, key: &str) -> usize {
        showcase::shelf_target(key)
    }
    fn classify_product_page(&self, read: &PageRead, domain: &str) -> Verdict {
        showcase::classify_product_page(read, domain)
    }
    fn classify_follow_up(&self, domain: &str, page: &PageRead, data: &PageRead) -> Verdict {
        showcase::classify_follow_up(domain, page, data)
    }
    /// `None` is `absent`.
    fn classify_feed_row(&self, feed: &FeedFacts, external_id: &str) -> Option<Verdict> {
        showcase::classify_feed_row(feed, external_id)
    }
    fn classify_api_row(&self, read: &ApiRead, signals: Option<&ShowcaseSignals>) -> Verdict {
        showcase::classify_api_row(read, signals)
    }
    fn same_item_score(&self, stored: &str, fresh: &str) -> f64 {
        showcase::same_item_score(Some(stored), Some(fresh))
    }
    fn same_item(&self, stored: &str, fresh: Option<&str>) -> bool {
        showcase::same_item(Some(stored), fresh)
    }
    fn price_decision(&self, stored: f64, fresh: Option<f64>) -> PriceDecision {
        showcase::price_decision(stored, fresh)
    }
    fn clean(&self, html: &str) -> String {
        eno_listings::partner_fetch::clean(html).unwrap_or_else(|_| html.to_owned())
    }
    /// The ids the restock screen passes without a doubt.
    fn screened_clean(&self, rows: &[RestockRow]) -> HashSet<String> {
        let ids: Vec<String> = rows.iter().map(|r| r.id.clone()).collect();
        let screen = eno_listings::restock_screen::partition_restock(&ids, rows, None);
        let doubtful: HashSet<&str> = screen.review.iter().map(|f| f.id.as_str()).collect();
        screen
            .restock
            .into_iter()
            .filter(|id| !doubtful.contains(id.as_str()))
            .collect()
    }
    /// `licenceClearedSql()`.
    fn licence_sql(&self) -> Result<String, String> {
        eno_trust::licence_stamp::licence_cleared_sql("").map_err(|error| error.to_string())
    }
}

pub struct LiveRules;

impl Rules for LiveRules {}

/// The world of a run. The route implements it with [`fetch_page_honest`], [`fetch_feed_facts`] and [`fetch_api_honest`].
pub trait ShowcaseDeps: Send + Sync {
    fn db(&self) -> &Db;
    fn fetch_page<'a>(&'a self, url: &'a str, shop: &'a str) -> BoxFuture<'a, PageRead>;
    fn fetch_feed<'a>(
        &'a self,
        cfg: &'a StoreConfig,
        ids: &'a [String],
    ) -> BoxFuture<'a, Result<FeedFacts, String>>;
    fn fetch_api<'a>(&'a self, cfg: &'a StoreConfig, row: &'a Row) -> BoxFuture<'a, ApiRead>;
    fn now_ms(&self) -> i64;
    fn sleep(&self, time: Duration) -> BoxFuture<'_, ()>;
    /// Each write just before it is made. An error stops the writes.
    fn on_journal(&self, _entry: &JournalEntry) -> Result<(), String> {
        Ok(())
    }
    /// Purge the touched listings' pages.
    fn on_touched<'a>(&'a self, ids: &'a [String]) -> BoxFuture<'a, Result<(), String>>;
    fn rules(&self) -> &dyn Rules {
        &LiveRules
    }
}

/// A model, not a unit: the title folded, without the bracketed serial a shop appends.
pub fn model_key(rules: &dyn Rules, title: &str) -> String {
    let folded = fold(&rules.clean(title));
    let mut rest = folded.as_str();
    let mut plain = String::new();
    while let Some((before, after)) = rest.split_once('(') {
        let Some((_, tail)) = after.split_once(')') else {
            break;
        };
        plain.push_str(before);
        plain.push(' ');
        rest = tail;
    }
    plain.push_str(rest);
    plain
        .split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit()))
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

static COMPUTER: LazyLock<Result<Regex, regress::Error>> = LazyLock::new(|| {
    Regex::new(
        r"\b(laptop|notebook|macbook|mac mini|imac|thinkpad|latitude|precision|elitebook|probook|zbook|vivobook|zenbook|ideapad|legion|omen|pavilion|inspiron|vostro|xps|surface pro|aspire|nitro|predator|chromebook|core i[3579]|core ultra|ryzen [3579])\b",
    )
});

/// A computer filed on another shelf never refills that shelf.
pub fn misfiled_computer(key: &str, title: &str) -> bool {
    key != "electronics/laptops-pcs"
        && COMPUTER
            .as_ref()
            .is_ok_and(|p| p.find(&fold(title)).is_some())
}

/// An unknown that is a passing failure: the row keeps its slot over a replacement.
fn transient(reason: &str) -> bool {
    const PREFIXES: [&str; 10] = [
        "fetch-error",
        "api-error",
        "data-fetch-error",
        "data-http-5",
        "feed-incomplete",
        "feed-failed",
        "feed-unreadable",
        "unconfirmed",
        "stale-build",
        "not-checked",
    ];
    let server_status = |rest: &str| {
        let b = rest.as_bytes();
        rest.starts_with("429")
            || (b.len() >= 3 && b[0] == b'5' && b[1].is_ascii_digit() && b[2].is_ascii_digit())
    };
    PREFIXES.iter().any(|p| reason.starts_with(p))
        || ["http-", "api-http-"]
            .iter()
            .any(|p| reason.strip_prefix(p).is_some_and(server_status))
}

/// Live second-hand shops, in an order that rotates weekly.
pub fn live_shops<'a>(
    shops: &'a [StoreConfig],
    now_ms: i64,
    only: Option<&[String]>,
) -> Vec<&'a StoreConfig> {
    let mut live: Vec<&StoreConfig> = shops
        .iter()
        .filter(|s| {
            s.retired.as_deref().is_none_or(str::is_empty)
                && s.condition != Some(Condition::New)
                && only.is_none_or(|o| o.is_empty() || o.contains(&s.domain))
        })
        .collect();
    if !live.is_empty() {
        let week = now_ms.div_euclid(7 * 86_400_000);
        let by = usize::try_from(week.rem_euclid(i64::try_from(live.len()).unwrap_or(i64::MAX)))
            .unwrap_or(0);
        live.rotate_left(by);
    }
    live
}

fn stamp_of(ms: i64) -> String {
    #[allow(clippy::cast_precision_loss)]
    let iso = date::to_iso_string(ms as f64).unwrap_or_default();
    iso.replacen('T', " ", 1).replacen('Z', "", 1)
}

fn is_feed_shop(cfg: &StoreConfig) -> bool {
    matches!(
        cfg.adapter,
        Adapter::Woocommerce | Adapter::Haravan | Adapter::Sapo
    )
}

fn stored_title(row: &Row) -> &str {
    row.title_vi.as_deref().unwrap_or(&row.title)
}

fn title_of(row: &Row) -> String {
    utf16_truncate(stored_title(row), 120)
}

fn unknown(reason: impl Into<String>) -> Verdict {
    Verdict::Unknown {
        reason: reason.into(),
        blocked: false,
        follow_up: None,
    }
}

fn unavailable(reason: impl Into<String>, name: Option<String>) -> Verdict {
    Verdict::Unavailable {
        reason: reason.into(),
        name,
    }
}

fn reason_of(v: &Verdict) -> &str {
    match v {
        Verdict::Available { reason, .. }
        | Verdict::Unavailable { reason, .. }
        | Verdict::Unknown { reason, .. } => reason,
    }
}

fn error_text(error: impl ToString, most: usize) -> String {
    utf16_truncate(&error.to_string(), most)
}

// ── The database ───────────────────────────────────────────────────────────────────────────────────────────────────

const ROW_COLUMNS: &str = r#"l.id, l."externalId", l."affiliateUrl", l.price, l.title, l."titleVi", l."updatedAt"::text AS upd,
       c.slug AS category, l."subcategorySlug" AS subcategory, l."createdAt"::text AS created, l.condition"#;

/// Still an ownerless storefront, in every write: a claim leaves the listing's `updatedAt` alone.
pub const OWNERLESS_SQL: &str = r#"EXISTS (SELECT 1 FROM "Seller" so WHERE so.id = "Listing"."sellerId" AND so."ownerId" IS NULL)"#;
/// Still fit to show, re-checked in every statement that publishes.
pub const STILL_PUBLISHABLE_SQL: &str = r#"verified AND "complianceStatus" = 'clear' AND NOT "identityHold" AND "verificationNotes" IS NULL
  AND NOT EXISTS (SELECT 1 FROM "Report" rp WHERE rp."listingId" = "Listing".id AND rp.status IN ('open', 'confirmed'))"#;

/// No compliance decision on the row since `since`, a naive-UTC timestamp expression of our own.
pub fn no_decision_since_sql(since: &str) -> String {
    format!(
        r#"NOT EXISTS (SELECT 1 FROM compliance_audit a WHERE a."subjectType" = 'listing' AND a."subjectId" = "Listing".id AND a."occurredAt" >= {since})"#
    )
}

fn live_sql() -> String {
    format!(
        r#"SELECT {ROW_COLUMNS}
  FROM "Listing" l LEFT JOIN "Category" c ON c.id = l."categoryId"
  WHERE l."sellerId" = $1 AND l.status = 'active' AND l."listingType" = 'sell'
  ORDER BY l."createdAt" DESC, l.id DESC"#
    )
}

/// The cap's pool, newest first: only rows still as the cap left them.
fn pool_sql() -> String {
    format!(
        r#"SELECT {ROW_COLUMNS}, l.description, l."descriptionVi"
  FROM "{CAP_POOL_TABLE}" h
  JOIN "Listing" l ON l.id = h.id
  LEFT JOIN "Category" c ON c.id = l."categoryId"
  WHERE l."sellerId" = $1 AND l.status = 'hidden' AND l."listingType" = 'sell'
    AND l.verified AND l."complianceStatus" = 'clear' AND l."verificationNotes" IS NULL AND NOT l."identityHold"
    AND l.condition = 'used' AND l."externalId" IS NOT NULL AND l."affiliateUrl" IS NOT NULL
    AND l."updatedAt" <= (h.hidden_at AT TIME ZONE 'UTC') + interval '1 second'
    AND NOT EXISTS (SELECT 1 FROM "Report" r WHERE r."listingId" = l.id AND r.status IN ('open', 'confirmed'))
    AND NOT EXISTS (SELECT 1 FROM compliance_audit a WHERE a."subjectType" = 'listing' AND a."subjectId" = l.id AND a."occurredAt" >= (h.hidden_at AT TIME ZONE 'UTC'))
  ORDER BY l."createdAt" DESC, l.id DESC
  LIMIT 400"#
    )
}

fn row_of(r: &PgRow) -> Result<Row, sqlx::Error> {
    Ok(Row {
        id: r.try_get("id")?,
        external_id: r.try_get("externalId")?,
        affiliate_url: r.try_get("affiliateUrl")?,
        price: r.try_get("price")?,
        title: r.try_get("title")?,
        title_vi: r.try_get("titleVi")?,
        upd: r.try_get("upd")?,
        category: r.try_get("category")?,
        subcategory: r.try_get("subcategory")?,
        created: r.try_get("created")?,
        condition: r.try_get("condition")?,
    })
}

fn pool_row_of(r: &PgRow) -> Result<PoolRow, sqlx::Error> {
    Ok(PoolRow {
        row: row_of(r)?,
        description: r.try_get("description")?,
        description_vi: r.try_get("descriptionVi")?,
    })
}

/// Ownerless only: a name is not unique, and anyone may open a storefront by a shop's name.
async fn seller_of(db: &Db, name: &str) -> Result<Result<String, &'static str>, DbError> {
    let rows: Vec<String> = sqlx::query_scalar(
        r#"SELECT id FROM "Seller" WHERE name = $1 AND "ownerId" IS NULL ORDER BY id"#,
    )
    .bind(name)
    .fetch_all(db)
    .await?;
    let mut rows = rows.into_iter();
    Ok(match (rows.next(), rows.next()) {
        (Some(id), None) => Ok(id),
        (None, _) => Err("no_storefront"),
        _ => Err("ambiguous_storefront"),
    })
}

// ── The shops ──────────────────────────────────────────────────────────────────────────────────────────────────────

/// How a checked shop's rows are read.
struct Checker {
    feed: Option<FeedFacts>,
    /// Through the product pages rather than the feed.
    pages: bool,
}

/// One shop: its rows as the database holds them, and, once checked, their verdicts.
struct Shop<'s> {
    cfg: &'s StoreConfig,
    seller_id: String,
    result: ShopResult,
    live: Vec<Row>,
    pool: Vec<PoolRow>,
    verdicts: HashMap<String, Verdict>,
    /// A page of one of its live rows read as its own item. A pool page never counts.
    saw_available: bool,
    proven: bool,
    /// Every live row of this checked shop (two or more) read gone: a site change, so they are hidden and not sold.
    whole_shop_gone: bool,
    /// None: not checked this run.
    checker: Option<Checker>,
}

enum Loaded<'s> {
    Placed(Box<Shop<'s>>),
    Unplaced(ShopResult),
}

async fn load_shop<'s>(cfg: &'s StoreConfig, db: &Db) -> Result<Loaded<'s>, DbError> {
    let mut result = ShopResult {
        store: cfg.domain.clone(),
        ..ShopResult::default()
    };
    let seller_id = match seller_of(db, &cfg.name).await? {
        Ok(id) => id,
        Err(problem) => {
            result.skipped = Some(problem.to_owned());
            return Ok(Loaded::Unplaced(result));
        }
    };
    let rows = sqlx::query(AssertSqlSafe(live_sql()))
        .bind(&seller_id)
        .fetch_all(db)
        .await?;
    let live = rows.iter().map(row_of).collect::<Result<Vec<_>, _>>()?;
    result.live = live.len();
    // The pool table is the cap's own record; without it nothing may be published, checks still run.
    let pool = async {
        let rows = sqlx::query(AssertSqlSafe(pool_sql()))
            .bind(&seller_id)
            .fetch_all(db)
            .await?;
        rows.iter().map(pool_row_of).collect::<Result<Vec<_>, _>>()
    };
    let pool = pool.await.unwrap_or_else(|error| {
        let why = error_text(DbError::from(error), 80);
        result
            .notes
            .push(format!("pool unreadable ({why}) — no top-up"));
        result.pool_error = true;
        Vec::new()
    });
    Ok(Loaded::Placed(Box::new(Shop {
        cfg,
        seller_id,
        result,
        live,
        pool,
        verdicts: HashMap::new(),
        saw_available: false,
        proven: false,
        whole_shop_gone: false,
        checker: None,
    })))
}

/// A shop not checked this run still occupies its shelves, and lends nothing from its pool.
fn mark_unchecked(shop: &mut Shop<'_>, why: &str) {
    shop.result
        .notes
        .push(format!("not checked this run: {why}"));
    shop.verdicts = shop
        .live
        .iter()
        .map(|r| (r.id.clone(), unknown(format!("not-checked: {why}"))))
        .collect();
    shop.pool = Vec::new();
    shop.checker = None;
}

async fn read_page(deps: &dyn ShowcaseDeps, cfg: &StoreConfig, url: &str) -> Verdict {
    let page = deps.fetch_page(url, &cfg.domain).await;
    let v = deps.rules().classify_product_page(&page, &cfg.domain);
    match &v {
        Verdict::Unknown {
            follow_up: Some(next),
            ..
        } if !next.is_empty() => {
            let data = deps.fetch_page(next, &cfg.domain).await;
            deps.rules().classify_follow_up(&cfg.domain, &page, &data)
        }
        _ => v,
    }
}

async fn verdict(
    deps: &dyn ShowcaseDeps,
    cfg: &StoreConfig,
    checker: &mut Checker,
    row: &Row,
    confirm_absence: bool,
) -> Verdict {
    if !checker.pages
        && let Some(feed) = &mut checker.feed
    {
        let id = row.external_id.as_deref().unwrap_or_default();
        let mut v = deps.rules().classify_feed_row(feed, id);
        if v.is_none()
            && !confirm_absence
            && !id.is_empty()
            && cfg.adapter == Adapter::Woocommerce
            && !feed.seen.contains(id)
        {
            // A pool row past the prefetch: one `include` for it alone.
            let ids = [id.to_owned()];
            let Ok(more) = deps.fetch_feed(cfg, &ids).await else {
                return unknown("feed-failed");
            };
            let complete = more.complete;
            feed.by_id.extend(more.by_id);
            feed.seen.extend(more.seen);
            if let Some(sold) = more.sold_ids {
                feed.sold_ids.get_or_insert_default().extend(sold);
            }
            if let Some(unread) = more.sold_unknown {
                feed.sold_unknown.get_or_insert_default().extend(unread);
            }
            v = if complete {
                deps.rules().classify_feed_row(feed, id)
            } else {
                Some(unknown("feed-incomplete"))
            };
        }
        return match v {
            Some(v) => v,
            None if !confirm_absence => unknown("absent-from-feed"),
            None => {
                let read = deps.fetch_api(cfg, row).await;
                deps.rules().classify_api_row(&read, cfg.showcase.as_ref())
            }
        };
    }
    if !checker.pages {
        return unknown("feed-unreadable");
    }
    let Some(url) = row.affiliate_url.as_deref().filter(|u| !u.is_empty()) else {
        return unknown("no-url");
    };
    let v = read_page(deps, cfg, url).await;
    if !matches!(v, Verdict::Unavailable { .. }) || !confirm_absence {
        return v;
    }
    // Two reads must agree before a page retires anything.
    deps.sleep(Duration::from_millis(DELAY_MS.unsigned_abs() * 3))
        .await;
    let again = read_page(deps, cfg, url).await;
    if matches!(again, Verdict::Unavailable { .. }) {
        v
    } else {
        unknown(format!(
            "unconfirmed: {} then {}",
            reason_of(&v),
            reason_of(&again)
        ))
    }
}

async fn check_shop(shop: &mut Shop<'_>, deps: &dyn ShowcaseDeps, forced: &IndexMap<&str, &str>) {
    let cfg = shop.cfg;
    let mut feed = None;
    if is_feed_shop(cfg) {
        let ids: Vec<String> = shop
            .live
            .iter()
            .chain(shop.pool.iter().take(POOL_ASK).map(|p| &p.row))
            .filter_map(|r| r.external_id.clone())
            .filter(|x| !x.is_empty())
            .collect();
        match deps.fetch_feed(cfg, &ids).await {
            Ok(facts) => {
                if !facts.complete {
                    let read = facts.by_id.len();
                    shop.result
                        .notes
                        .push(format!("feed incomplete ({read} products read)"));
                }
                feed = Some(facts);
            }
            Err(error) => shop
                .result
                .notes
                .push(format!("feed failed: {}", error_text(error, 100))),
        }
    }
    // A feed shop whose feed is refused or empty is read through its pages only where that was measured to work.
    let pages = !is_feed_shop(cfg)
        || (cfg.showcase.as_ref().is_some_and(|s| s.page_fallback)
            && feed.as_ref().is_none_or(|f| f.by_id.is_empty()));
    if pages && is_feed_shop(cfg) {
        shop.result
            .notes
            .push("feed unreadable — product pages instead (pageFallback)".to_owned());
    }
    let mut checker = Checker { feed, pages };
    for row in &shop.live {
        if let Some(why) = forced.get(row.id.as_str()).filter(|why| !why.is_empty()) {
            shop.verdicts
                .insert(row.id.clone(), unavailable(format!("stated: {why}"), None));
            continue;
        }
        let mut v = verdict(deps, cfg, &mut checker, row, true).await;
        if let Verdict::Available {
            name: Some(name), ..
        } = &v
            && !name.is_empty()
        {
            // The same URL selling another unit is a different item; in between, unknown.
            let score = deps.rules().same_item_score(stored_title(row), name);
            if score < 0.3 {
                v = unavailable("different-item", Some(name.clone()));
            } else if score < 0.6 {
                v = unknown(format!(
                    "maybe a different item at the URL: \"{}\"",
                    utf16_truncate(name, 60)
                ));
            }
        }
        if matches!(v, Verdict::Available { .. }) {
            shop.saw_available = true;
            shop.result.available += 1;
        }
        shop.verdicts.insert(row.id.clone(), v);
    }
    shop.checker = Some(checker);
}

static CANARY_LINK: LazyLock<Result<Regex, regress::Error>> =
    LazyLock::new(|| Regex::new(r#"(?:href=["']|<loc>\s*)([^"'<\s#?]+)"#));

/// Proof that the shop's rule spares live pages: a few products the shop links right now.
async fn canary(shop: &Shop<'_>, deps: &dyn ShowcaseDeps) -> bool {
    let cfg = shop.cfg;
    let source = cfg.collections.first().or_else(|| cfg.sitemaps.first());
    let (Some(source), Some(url_match)) = (
        source.filter(|s| !s.is_empty()),
        cfg.url_match.as_deref().filter(|m| !m.is_empty()),
    ) else {
        return false;
    };
    let index = deps.fetch_page(source, &cfg.domain).await;
    if index.status != 200 {
        return false;
    }
    let (Ok(matches), Ok(link)) = (Regex::new(url_match), CANARY_LINK.as_ref()) else {
        tracing::error!(shop = %cfg.domain, "secondhand-showcase: urlMatch is not a pattern");
        return false;
    };
    let known: HashSet<&str> = shop
        .live
        .iter()
        .map(|r| r.affiliate_url.as_deref().unwrap_or_default())
        .collect();
    let mut urls: Vec<String> = Vec::new();
    for found in link.find_iter(&index.html) {
        let Some(u) = found.group(1).and_then(|r| index.html.get(r)) else {
            continue;
        };
        let u = if u.starts_with('/') {
            format!("https://{}{u}", cfg.domain)
        } else {
            u.to_owned()
        };
        if matches.find(&u).is_some() && !known.contains(u.as_str()) && !urls.contains(&u) {
            urls.push(u);
        }
        if urls.len() >= 3 {
            break;
        }
    }
    for u in &urls {
        let page = deps.fetch_page(u, &cfg.domain).await;
        if matches!(
            deps.rules().classify_product_page(&page, &cfg.domain),
            Verdict::Available { .. }
        ) {
            return true;
        }
    }
    false
}

/// Awaits every future, polling them in their order: `Promise.all` for a few workers.
async fn all(mut work: Vec<Pin<Box<dyn Future<Output = ()> + Send + '_>>>) {
    std::future::poll_fn(move |cx| {
        work.retain_mut(|f| f.as_mut().poll(cx).is_pending());
        if work.is_empty() {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    })
    .await;
}

fn locked<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

// ── The plan ───────────────────────────────────────────────────────────────────────────────────────────────────────

/// A live row: the shop's place in the list, the row's place in the shop.
#[derive(Clone, Copy)]
struct Placed {
    shop: usize,
    row: usize,
}

struct Restoring {
    shop: usize,
    row: Row,
    price: f64,
    reason: String,
}

struct ShelfPlan {
    key: String,
    result: ShelfResult,
    retire: Vec<(Placed, String)>,
    trim: Vec<Placed>,
    reprice: Vec<(Placed, f64)>,
    restore: Vec<Restoring>,
    /// Would-be retirements of a shop that read gone as a whole: hidden instead, and counted by the mass guard.
    held: Vec<Placed>,
}

struct Planning<'a> {
    deps: &'a dyn ShowcaseDeps,
    order: &'a LocaleOrder,
    pins: HashSet<&'a str>,
    consumed: HashSet<String>,
    deadline: i64,
}

impl Planning<'_> {
    /// Retire on evidence, keep the best, trim the rest, top up if empty.
    async fn shelf(&mut self, key: &str, placed: &[Placed], shops: &mut [Shop<'_>]) -> ShelfPlan {
        let rules = self.deps.rules();
        let target = rules.shelf_target(key);
        let mut plan = ShelfPlan {
            key: key.to_owned(),
            result: ShelfResult {
                shelf: key.to_owned(),
                target,
                live: placed.len(),
                ..ShelfResult::default()
            },
            retire: Vec::new(),
            trim: Vec::new(),
            reprice: Vec::new(),
            restore: Vec::new(),
            held: Vec::new(),
        };
        let verdict_of = |shops: &[Shop<'_>], p: Placed| {
            let shop = &shops[p.shop];
            shop.verdicts
                .get(&shop.live[p.row].id)
                .cloned()
                .unwrap_or_else(|| unknown("not-checked"))
        };
        // A shelf not fully checked this run is only retired from: never trimmed, never refilled.
        let partial = placed
            .iter()
            .any(|&p| reason_of(&verdict_of(shops, p)).starts_with("not-checked"));
        let mut available: Vec<Placed> = Vec::new();
        let mut unknown_rows: Vec<Placed> = Vec::new();
        for &p in placed {
            let v = verdict_of(shops, p);
            let shop = &mut shops[p.shop];
            let id = shop.live[p.row].id.clone();
            let reason = reason_of(&v).to_owned();
            let stated = reason.starts_with("stated: ");
            if matches!(v, Verdict::Unavailable { .. })
                && (stated || RETIRING_REASONS.contains(&reason.as_str()))
            {
                if shop.whole_shop_gone && !stated {
                    plan.held.push(p);
                    shop.result.unknown.push(Reason {
                        id,
                        reason: format!(
                            "held: {reason} — every row of the shop read gone, none on sale"
                        ),
                    });
                    shop.result.held = Some(
                        "every live row of this shop read gone and none read on sale — a site change more likely than sales: hidden, not sold"
                            .to_owned(),
                    );
                    continue;
                }
                let proven = if reason == "different-item" {
                    shop.saw_available
                } else {
                    shop.proven
                };
                if RULE_DEPENDENT.contains(&reason.as_str()) && !proven {
                    unknown_rows.push(p);
                    shop.result.unknown.push(Reason {
                        id,
                        reason: format!("held: {reason}"),
                    });
                    shop.result.held = Some(
                        "a retirement on a shop rule held — no page of this shop read as its own item this run, so the rule may be misfiring"
                            .to_owned(),
                    );
                    continue;
                }
                plan.retire.push((p, reason));
            } else if matches!(v, Verdict::Available { .. }) {
                available.push(p);
            } else {
                unknown_rows.push(p);
                if matches!(v, Verdict::Unknown { .. }) {
                    shop.result.unknown.push(Reason { id, reason });
                }
            }
        }
        // The keepers: pinned first, then newest.
        let rank = |shops: &[Shop<'_>], pins: &HashSet<&str>, a: &Placed, b: &Placed| -> Ordering {
            let a = &shops[a.shop].live[a.row];
            let b = &shops[b.shop].live[b.row];
            pins.contains(b.id.as_str())
                .cmp(&pins.contains(a.id.as_str()))
                .then_with(|| self.order.compare(&b.created, &a.created))
        };
        let passing = |p: &Placed| matches!(verdict_of(shops, *p), Verdict::Unknown { reason, .. } if transient(&reason));
        let used = |p: &Placed| shops[p.shop].live[p.row].condition.as_deref() == Some("used");
        let mut steady: Vec<Placed> = unknown_rows.iter().copied().filter(passing).collect();
        steady.sort_by(|a, b| rank(shops, &self.pins, a, b));
        // A second-hand shelf shows second-hand goods: a row not labelled `used` is kept only when the pool has nothing.
        let mut unvouched: Vec<Placed> = available
            .iter()
            .copied()
            .filter(|p| !used(p))
            .chain(unknown_rows.iter().copied().filter(|p| !passing(p)))
            .collect();
        unvouched.sort_by(|a, b| rank(shops, &self.pins, a, b));
        let mut keep_avail: Vec<Placed> = available.iter().copied().filter(used).collect();
        keep_avail.sort_by(|a, b| rank(shops, &self.pins, a, b));
        keep_avail.truncate(target);
        let mut sure = keep_avail.clone();
        sure.extend(steady.into_iter().take(target - keep_avail.len()));
        for &k in &keep_avail {
            let Verdict::Available { price, .. } = verdict_of(shops, k) else {
                continue;
            };
            let shop = &mut shops[k.shop];
            let row = &shop.live[k.row];
            // On sale with no one price read: nothing written, and said.
            if price.is_none() {
                shop.result.price_refused.push(Refused {
                    id: row.id.clone(),
                    why: "on sale, but no one price read at the shop — none written".to_owned(),
                });
            }
            let d = rules.price_decision(row.price, price);
            if let Some(next) = d.next {
                plan.reprice.push((k, next));
            }
            if let Some(why) = d.refused.filter(|w| !w.is_empty()) {
                shop.result.price_refused.push(Refused {
                    id: row.id.clone(),
                    why,
                });
            }
        }
        let id_of = |shops: &[Shop<'_>], p: &Placed| shops[p.shop].live[p.row].id.clone();
        let everything: Vec<Placed> = available
            .iter()
            .chain(&unknown_rows)
            .chain(&plan.held)
            .copied()
            .collect();
        if partial {
            plan.result.notes.push(
                "a shop on this shelf was not checked this run — retirements only, no trim, no refill"
                    .to_owned(),
            );
            plan.result.keep = everything.iter().map(|p| id_of(shops, p)).collect();
            plan.result.live_after = plan.result.keep.len();
            plan.result.short = target.saturating_sub(plan.result.live_after);
            return plan;
        }
        // The walk: replacements from the cap's pool on this shelf, any shop, newest first.
        let need = target.saturating_sub(sure.len());
        if need > 0 {
            self.walk(&mut plan, need, &sure, shops).await;
        }
        let mut keepers = sure;
        keepers.extend(
            unvouched
                .into_iter()
                .take(need.saturating_sub(plan.restore.len())),
        );
        plan.result.keep = keepers.iter().map(|p| id_of(shops, p)).collect();
        let kept: HashSet<&String> = plan.result.keep.iter().collect();
        plan.trim = everything
            .into_iter()
            .filter(|p| !kept.contains(&shops[p.shop].live[p.row].id))
            .collect();
        plan.result.live_after = keepers.len() + plan.restore.len();
        plan.result.short = target.saturating_sub(plan.result.live_after);
        plan
    }

    async fn walk(
        &mut self,
        plan: &mut ShelfPlan,
        need: usize,
        sure: &[Placed],
        shops: &mut [Shop<'_>],
    ) {
        let rules = self.deps.rules();
        let mut on_show: HashSet<String> = sure
            .iter()
            .map(|k| model_key(rules, &title_of(&shops[k.shop].live[k.row])))
            .collect();
        let mut pool: Vec<(usize, PoolRow)> = Vec::new();
        for (i, shop) in shops.iter().enumerate() {
            for p in &shop.pool {
                let on_key = rules
                    .shelf_key(p.row.category.as_deref(), p.row.subcategory.as_deref())
                    == plan.key;
                if on_key && !self.consumed.contains(&p.row.id) {
                    pool.push((i, p.clone()));
                }
            }
        }
        pool.sort_by(|a, b| self.order.compare(&b.1.row.created, &a.1.row.created));
        let screened: Vec<RestockRow> = pool
            .iter()
            .map(|(_, p)| RestockRow {
                id: p.row.id.clone(),
                title: p.row.title.clone(),
                title_vi: p.row.title_vi.clone(),
                description: p.description.clone(),
                description_vi: p.description_vi.clone(),
                subcategory_slug: p.row.subcategory.clone(),
                category_slug: p.row.category.clone().filter(|c| !c.is_empty()),
            })
            .collect();
        let clean = rules.screened_clean(&screened);
        let result = &mut plan.result;
        let skip = |result: &mut ShelfResult, why: &str| {
            *result.candidate_skips.entry(why.to_owned()).or_insert(0) += 1;
        };
        let mut repeats: VecDeque<Restoring> = VecDeque::new();
        let until = (self.deps.now_ms() + SHELF_WALK_MS).min(self.deadline);
        let mut errors: HashMap<&str, u32> = HashMap::new();
        for (i, PoolRow { row, .. }) in pool {
            if plan.restore.len() >= need || result.candidates_tried >= CANDIDATE_BUDGET {
                break;
            }
            if self.deps.now_ms() > until {
                result
                    .notes
                    .push("pool walk stopped: out of time".to_owned());
                break;
            }
            let shop = &mut shops[i];
            let cfg = shop.cfg;
            if errors.get(cfg.domain.as_str()).copied().unwrap_or(0) >= 3 {
                skip(result, "shop-not-answering");
                continue;
            }
            if !clean.contains(&row.id) {
                skip(result, "screen");
                continue;
            }
            if misfiled_computer(&plan.key, &title_of(&row)) {
                skip(result, "misfiled-computer");
                continue;
            }
            result.candidates_tried += 1;
            let v = match &mut shop.checker {
                Some(checker) => verdict(self.deps, cfg, checker, &row, false).await,
                None => unknown("not-checked"),
            };
            let failed = matches!(&v, Verdict::Unknown { reason, .. }
                if ["fetch-error", "http-5", "blocked"].iter().any(|p| reason.starts_with(p)));
            let count = errors.entry(cfg.domain.as_str()).or_insert(0);
            *count = if failed { *count + 1 } else { 0 };
            let Verdict::Available {
                reason,
                price,
                name,
                ..
            } = v
            else {
                let why = reason_of(&v);
                if matches!(v, Verdict::Unknown { .. }) {
                    let head = why.split(':').next().unwrap_or_default();
                    skip(result, &format!("unknown:{head}"));
                } else {
                    skip(result, why);
                }
                continue;
            };
            if !rules.same_item(stored_title(&row), name.as_deref()) {
                skip(result, "different-item");
                continue;
            }
            let Some(fresh) = price else {
                skip(result, "no-fresh-price");
                continue;
            };
            let d = rules.price_decision(row.price, Some(fresh));
            if d.refused.is_some_and(|w| !w.is_empty()) {
                skip(result, "price-swing");
                continue;
            }
            let model = model_key(rules, &title_of(&row));
            let pick = Restoring {
                shop: i,
                price: d.next.unwrap_or_else(|| number::round(row.price)),
                reason,
                row,
            };
            // Variety: a model already on the shelf waits.
            if on_show.contains(&model) {
                repeats.push_back(pick);
                skip(result, "same-model-as-shown");
                continue;
            }
            on_show.insert(model);
            self.consumed.insert(pick.row.id.clone());
            plan.restore.push(pick);
        }
        while plan.restore.len() < need
            && let Some(pick) = repeats.pop_front()
        {
            self.consumed.insert(pick.row.id.clone());
            plan.restore.push(pick);
        }
    }
}

// ── The writes ─────────────────────────────────────────────────────────────────────────────────────────────────────

struct Writing<'a> {
    deps: &'a dyn ShowcaseDeps,
    stamp: String,
    /// Every placed storefront: a shelf's live count is taken over all of them.
    partner_ids: Vec<String>,
    journal: Vec<JournalEntry>,
    touched: Vec<String>,
    journal_error: Option<String>,
}

/// The one statement of a retirement or of a hide.
fn set_status_sql(status: &'static str) -> String {
    format!(
        r#"UPDATE "Listing" SET status = '{status}', "updatedAt" = $2::text::timestamp WHERE id = $1 AND status = 'active' AND "updatedAt"::text = $3 AND {OWNERLESS_SQL}"#
    )
}

async fn set_status(
    db: &Db,
    status: &'static str,
    id: &str,
    stamp: &str,
    upd: &str,
) -> Result<u64, DbError> {
    let done = sqlx::query(AssertSqlSafe(set_status_sql(status)))
        .bind(id)
        .bind(stamp)
        .bind(upd)
        .execute(db.one_write())
        .await?;
    Ok(done.rows_affected())
}

/// One too many on a capped shelf. The login of the service has no other way to change a listing in this job (scripts/rust-login-timers-3.sql): the
/// writes for a second-hand shop, above and below, are refused to it, and today no such shop is live.
async fn hide_extra(db: &Db, id: &str, stamp: &str, upd: &str) -> Result<u64, DbError> {
    let done: i64 =
        sqlx::query_scalar("SELECT public.shelf_extra_hidden($1, $2, $3::text::timestamp)")
            .bind(id)
            .bind(upd)
            .bind(stamp)
            .fetch_one(db.one_write())
            .await?;
    Ok(u64::try_from(done).unwrap_or(0))
}

/// Whether the database has the function of [`hide_extra`] and lets this login call it: asked for a listing that does not exist, it changes nothing.
pub(crate) async fn may_hide(db: &Db) -> Result<(), DbError> {
    hide_extra(db, "", "2000-01-01 00:00:00", "")
        .await
        .map(|_| ())
}

/// Hidden into the pool, in one transaction, so that a later week may bring it back.
async fn hide_into_pool(db: &Db, id: String, stamp: String, upd: String) -> Result<u64, DbError> {
    db.transaction(move |tx| {
        Box::pin(async move {
            let hid = sqlx::query(AssertSqlSafe(set_status_sql("hidden")))
                .bind(&id)
                .bind(&stamp)
                .bind(&upd)
                .execute(&mut **tx)
                .await?
                .rows_affected();
            // `hidden_at` from the same stamp as `updatedAt`: the pool's provenance test must not depend on two clocks.
            if hid > 0 {
                sqlx::query(AssertSqlSafe(format!(
                    r#"INSERT INTO "{CAP_POOL_TABLE}" (id, hidden_at) VALUES ($1, $2::text::timestamp AT TIME ZONE 'UTC') ON CONFLICT (id) DO UPDATE SET hidden_at = EXCLUDED.hidden_at"#
                )))
                .bind(&id)
                .bind(&stamp)
                .execute(&mut **tx)
                .await?;
            }
            Ok::<_, DbError>(hid)
        })
    })
    .await
}

fn restore_sql(licence: &str) -> String {
    let undecided = no_decision_since_sql("(h.hidden_at AT TIME ZONE 'UTC')");
    format!(
        r#"UPDATE "Listing" SET status = 'active', price = $2, "updatedAt" = $3::text::timestamp
            WHERE id = $1 AND status = 'hidden' AND "updatedAt"::text = $4 AND {licence}
              AND {STILL_PUBLISHABLE_SQL} AND condition = 'used' AND {OWNERLESS_SQL}
              AND EXISTS (SELECT 1 FROM "{CAP_POOL_TABLE}" h WHERE h.id = "Listing".id AND "Listing"."updatedAt" <= (h.hidden_at AT TIME ZONE 'UTC') + interval '1 second'
                            AND {undecided})
              AND (SELECT count(*) FROM "Listing" x WHERE x."sellerId" = ANY($5::text[]) AND x.status = 'active' AND x."listingType" = 'sell'
                     AND x."categoryId" IS NOT DISTINCT FROM "Listing"."categoryId" AND x."subcategorySlug" IS NOT DISTINCT FROM "Listing"."subcategorySlug") < $6"#
    )
}

impl Writing<'_> {
    fn entry(
        &self,
        action: Action,
        shelf: &str,
        shop: &Shop<'_>,
        row: &Row,
        to_price: f64,
        reason: &str,
    ) -> JournalEntry {
        let (from_status, to_status) = match action {
            Action::Retire => ("active", "sold"),
            Action::Trim => ("active", "hidden"),
            Action::Reprice => ("active", "active"),
            Action::Restore => ("hidden", "active"),
        };
        JournalEntry {
            action,
            store: shop.cfg.domain.clone(),
            seller_id: shop.seller_id.clone(),
            listing_id: row.id.clone(),
            title: title_of(row),
            shelf: shelf.to_owned(),
            from_status,
            to_status,
            from_price: row.price,
            to_price,
            from_updated_at: row.upd.clone(),
            stamp: self.stamp.clone(),
            reason: reason.to_owned(),
            url: row.affiliate_url.clone(),
        }
    }

    /// Write-ahead: a write is journaled before it is made, and is not made when that fails, nor is any later one.
    async fn journaled(
        &mut self,
        entry: JournalEntry,
        write: impl Future<Output = Result<u64, DbError>> + Send,
    ) -> Result<bool, DbError> {
        if self.journal_error.is_some() {
            return Ok(false);
        }
        if let Err(error) = self.deps.on_journal(&entry) {
            self.journal_error = Some(format!(
                "journal: {} — no further writes",
                error_text(error, 120)
            ));
            return Ok(false);
        }
        let landed = write.await? > 0;
        if landed {
            self.touched.push(entry.listing_id.clone());
            self.journal.push(entry);
        }
        Ok(landed)
    }

    fn skipped(&self, notes: &mut Vec<String>, what: &str, id: &str) {
        if self.journal_error.is_none() {
            notes.push(format!("{what}: {id}"));
        }
    }

    /// The shelf's result names the writes confirmed, also when one fails in the middle.
    async fn shelf(&mut self, plan: &mut ShelfPlan, shops: &[Shop<'_>]) -> Result<(), DbError> {
        let db = self.deps.db();
        let key = plan.key.as_str();
        let r = &mut plan.result;
        for (p, reason) in &plan.retire {
            if self.journal_error.is_some() {
                break;
            }
            let shop = &shops[p.shop];
            let row = &shop.live[p.row];
            let entry = self.entry(Action::Retire, key, shop, row, row.price, reason);
            let stamp = self.stamp.clone();
            let write = set_status(db, "sold", &row.id, &stamp, &row.upd);
            if self.journaled(entry, write).await? {
                r.retire.push(Reason {
                    id: row.id.clone(),
                    reason: reason.clone(),
                });
            } else {
                self.skipped(
                    &mut r.notes,
                    "retire skipped, row changed since the read",
                    &row.id,
                );
            }
        }
        for p in &plan.trim {
            if self.journal_error.is_some() {
                break;
            }
            let shop = &shops[p.shop];
            let row = &shop.live[p.row];
            let entry = self.entry(Action::Trim, key, shop, row, row.price, "one per category");
            let write = hide_into_pool(db, row.id.clone(), self.stamp.clone(), row.upd.clone());
            if self.journaled(entry, write).await? {
                r.trim.push(row.id.clone());
            } else {
                self.skipped(
                    &mut r.notes,
                    "trim skipped, row changed since the read",
                    &row.id,
                );
            }
        }
        for &(p, to) in &plan.reprice {
            if self.journal_error.is_some() {
                break;
            }
            let shop = &shops[p.shop];
            let row = &shop.live[p.row];
            let entry = self.entry(Action::Reprice, key, shop, row, to, "shop price");
            let stamp = self.stamp.clone();
            let write = async {
                let done = sqlx::query(AssertSqlSafe(format!(
                    r#"UPDATE "Listing" SET price = $2, "updatedAt" = $3::text::timestamp WHERE id = $1 AND status = 'active' AND "updatedAt"::text = $4 AND {OWNERLESS_SQL}"#
                )))
                .bind(&row.id)
                .bind(to)
                .bind(&stamp)
                .bind(&row.upd)
                .execute(db.one_write())
                .await?;
                Ok::<_, DbError>(done.rows_affected())
            };
            if self.journaled(entry, write).await? {
                r.reprice.push(Reprice {
                    id: row.id.clone(),
                    from: row.price,
                    to,
                });
            } else {
                self.skipped(
                    &mut r.notes,
                    "reprice skipped, row changed since the read",
                    &row.id,
                );
            }
        }
        for pick in &plan.restore {
            if self.journal_error.is_some() {
                break;
            }
            let shop = &shops[pick.shop];
            let row = &pick.row;
            let entry = self.entry(Action::Restore, key, shop, row, pick.price, &pick.reason);
            let lock = LockKey::text(format!("secondhand-showcase:{key}"));
            let licence = self.deps.rules().licence_sql();
            let (id, price, stamp, upd) = (
                row.id.clone(),
                pick.price,
                self.stamp.clone(),
                row.upd.clone(),
            );
            let partners = self.partner_ids.clone();
            let target = i64::try_from(r.target).unwrap_or(i64::MAX);
            // One writer per shelf, and the shelf's live rows counted in the statement that publishes.
            let write = async {
                let sql = restore_sql(&licence.map_err(|error| {
                    tracing::error!(%error, "secondhand-showcase: licence rule");
                    DbError::from(sqlx::Error::Protocol(error))
                })?);
                db.transaction(move |tx| {
                    Box::pin(async move {
                        tx.lock(&lock).await?;
                        let done = sqlx::query(AssertSqlSafe(sql))
                            .bind(id)
                            .bind(price)
                            .bind(stamp)
                            .bind(upd)
                            .bind(partners)
                            .bind(target)
                            .execute(&mut **tx)
                            .await?;
                        Ok::<_, DbError>(done.rows_affected())
                    })
                })
                .await
            };
            if self.journaled(entry, write).await? {
                r.restore.push(Restore {
                    id: row.id.clone(),
                    price: pick.price,
                    store: shop.cfg.domain.clone(),
                });
            } else {
                self.skipped(
                    &mut r.notes,
                    "restore skipped (row changed, or the shelf is already full)",
                    &row.id,
                );
            }
        }
        Ok(())
    }

    /// The dry run's journal: what an apply would write, in the same shape.
    fn plan_only(&mut self, plan: &mut ShelfPlan, shops: &[Shop<'_>]) {
        let key = plan.key.as_str();
        let r = &mut plan.result;
        for (p, reason) in &plan.retire {
            let row = &shops[p.shop].live[p.row];
            let e = self.entry(Action::Retire, key, &shops[p.shop], row, row.price, reason);
            self.journal.push(e);
            r.retire.push(Reason {
                id: row.id.clone(),
                reason: reason.clone(),
            });
        }
        for p in &plan.trim {
            let row = &shops[p.shop].live[p.row];
            let e = self.entry(
                Action::Trim,
                key,
                &shops[p.shop],
                row,
                row.price,
                "one per category",
            );
            self.journal.push(e);
            r.trim.push(row.id.clone());
        }
        for &(p, to) in &plan.reprice {
            let row = &shops[p.shop].live[p.row];
            let e = self.entry(Action::Reprice, key, &shops[p.shop], row, to, "shop price");
            self.journal.push(e);
            r.reprice.push(Reprice {
                id: row.id.clone(),
                from: row.price,
                to,
            });
        }
        for pick in &plan.restore {
            let shop = &shops[pick.shop];
            let e = self.entry(
                Action::Restore,
                key,
                shop,
                &pick.row,
                pick.price,
                &pick.reason,
            );
            self.journal.push(e);
            r.restore.push(Restore {
                id: pick.row.id.clone(),
                price: pick.price,
                store: shop.cfg.domain.clone(),
            });
        }
    }

    /// The eSIM and car shelves' regrowth trim: the newest extras go hidden. Never a top-up, never a check.
    async fn cap_shelves(&mut self, apply: bool) -> Result<Vec<CapResult>, DbError> {
        let db = self.deps.db();
        let mut out = Vec::new();
        for cap in SHELF_CAPS {
            let mut res = CapResult {
                shelf: cap.shelf.to_owned(),
                live: 0,
                trim: Vec::new(),
                notes: Vec::new(),
            };
            let mut sellers: Vec<(String, &str)> = Vec::new();
            for name in cap.sellers {
                match seller_of(db, name).await? {
                    Ok(id) => sellers.push((id, name)),
                    Err(problem) => res.notes.push(format!("{name}: {problem}")),
                }
            }
            let mut rows: Vec<(String, String, String, String)> = Vec::new();
            if !sellers.is_empty() {
                let ids: Vec<&str> = sellers.iter().map(|(id, _)| id.as_str()).collect();
                rows = sqlx::query_as(
                    r#"SELECT l.id, l."sellerId", coalesce(l."titleVi", l.title) AS title, l."updatedAt"::text AS upd
         FROM "Listing" l WHERE l."sellerId" = ANY($1::text[]) AND l.status = 'active' AND l."subcategorySlug" = $2
        ORDER BY l."createdAt" ASC, l.id ASC"#,
                )
                .bind(ids)
                .bind(cap.subcategory)
                .fetch_all(db)
                .await?;
            }
            res.live = rows.len();
            let mut per_seller: HashMap<&str, usize> = HashMap::new();
            let mut total = 0;
            let mut extra = Vec::new();
            for r in &rows {
                let n = per_seller.entry(r.1.as_str()).or_insert(0);
                if *n >= cap.per_seller || total >= cap.total {
                    extra.push(r);
                    continue;
                }
                *n += 1;
                total += 1;
            }
            for (id, seller_id, title, upd) in extra {
                let seller = sellers
                    .iter()
                    .find(|(s, _)| s == seller_id)
                    .map_or("", |(_, name)| name);
                let entry = JournalEntry {
                    action: Action::Trim,
                    store: seller.to_owned(),
                    seller_id: seller_id.clone(),
                    listing_id: id.clone(),
                    title: utf16_truncate(title, 120),
                    shelf: cap.shelf.to_owned(),
                    from_status: "active",
                    to_status: "hidden",
                    from_price: 0.0,
                    to_price: 0.0,
                    from_updated_at: upd.clone(),
                    stamp: self.stamp.clone(),
                    reason: format!(
                        "{} cap ({} per seller, {} in all)",
                        cap.shelf, cap.per_seller, cap.total
                    ),
                    url: None,
                };
                if apply {
                    if self.journal_error.is_some() {
                        break;
                    }
                    let stamp = self.stamp.clone();
                    let write = hide_extra(db, id, &stamp, upd);
                    if !self.journaled(entry, write).await? {
                        self.skipped(&mut res.notes, "skipped, changed since the read", id);
                        continue;
                    }
                } else {
                    self.journal.push(entry);
                }
                res.trim.push(CapTrim {
                    id: id.clone(),
                    seller: seller.to_owned(),
                    title: utf16_truncate(title, 100),
                });
            }
            out.push(res);
        }
        Ok(out)
    }

    /// Pages are revalidated as each shelf lands: a run that dies later leaves no earlier row rendering.
    async fn flush(&self, flushed: &mut usize, errors: &mut Vec<String>) {
        let ids = &self.touched[*flushed..];
        *flushed = self.touched.len();
        if !ids.is_empty()
            && let Err(error) = self.deps.on_touched(ids).await
        {
            errors.push(format!("revalidate: {}", error_text(error, 120)));
        }
    }
}

// ── The run ────────────────────────────────────────────────────────────────────────────────────────────────────────

/// The run. It goes on until it has answered: a caller who may hang up spawns it.
pub async fn run_showcase(
    deps: Arc<dyn ShowcaseDeps>,
    shops: &'static [StoreConfig],
    opts: RunOptions,
) -> Result<RunResult, Error> {
    let deps: &dyn ShowcaseDeps = deps.as_ref();
    let started = deps.now_ms();
    let forced: IndexMap<&str, &str> = opts
        .retire
        .iter()
        .map(|(id, reason)| (id.as_str(), reason.as_str()))
        .collect();
    let budget = i64::try_from(opts.budget.as_millis()).unwrap_or(i64::MAX);
    let deadline = started.saturating_add(budget.saturating_mul(2));
    let stores = opts.stores.as_deref().unwrap_or_default();
    // A store the run does not know is refused, not run as "nothing selected".
    let live = live_shops(shops, started, None);
    let strangers: Vec<&str> = stores
        .iter()
        .filter(|d| !live.iter().any(|s| &s.domain == *d))
        .map(String::as_str)
        .collect();
    if !strangers.is_empty() {
        return Ok(RunResult {
            ok: false,
            apply: false,
            refused: Some(format!(
                "unknown_store: {} is not a live second-hand shop",
                strangers.join(", ")
            )),
            write_errors: Vec::new(),
            totals: Totals::default(),
            not_reached: Vec::new(),
            unmatched_retire: Vec::new(),
            stamp: stamp_of(started),
            shelves: Vec::new(),
            shops: Vec::new(),
            caps: Vec::new(),
            journal: Vec::new(),
        });
    }
    let Some(order) = LocaleOrder::new(Collation::Default) else {
        return Err(Error::Other("no collation tables".to_owned()));
    };
    // LOAD: every live shop's rows from the database, checked this run or not.
    let mut unplaced: Vec<ShopResult> = Vec::new();
    let mut bases: Vec<Shop<'static>> = Vec::new();
    for cfg in live_shops(shops, started, None) {
        match load_shop(cfg, deps.db()).await? {
            Loaded::Placed(shop) => bases.push(*shop),
            Loaded::Unplaced(result) => unplaced.push(result),
        }
    }
    let ambiguous: Vec<String> = unplaced
        .iter()
        .filter(|x| x.skipped.as_deref() == Some("ambiguous_storefront"))
        .map(|x| x.store.clone())
        .collect();

    // CHECK: the selected shops at their shops, a few at a time, within the budget.
    let count = bases.len();
    let mut done: Vec<(usize, Shop<'static>, bool)> = Vec::new();
    let mut selected = VecDeque::new();
    for (i, mut shop) in bases.into_iter().enumerate() {
        if stores.is_empty() || stores.contains(&shop.cfg.domain) {
            selected.push_back((i, shop));
        } else {
            mark_unchecked(&mut shop, "not in this run");
            done.push((i, shop, false));
        }
    }
    let queue = Mutex::new(selected);
    let done = Mutex::new(done);
    let not_reached = Mutex::new(Vec::new());
    let worker = || async {
        loop {
            let next = locked(&queue).pop_front();
            let Some((i, mut shop)) = next else { break };
            let checked = if deps.now_ms() - started > budget {
                locked(&not_reached).push(shop.cfg.domain.clone());
                mark_unchecked(&mut shop, "time budget");
                false
            } else {
                check_shop(&mut shop, deps, &forced).await;
                true
            };
            locked(&done).push((i, shop, checked));
        }
    };
    let workers = opts.concurrency.clamp(1, count.max(1));
    all((0..workers)
        .map(|_| Box::pin(worker()) as Pin<Box<dyn Future<Output = ()> + Send + '_>>)
        .collect())
    .await;
    let not_reached = std::mem::take(&mut *locked(&not_reached));
    let mut done = std::mem::take(&mut *locked(&done));
    done.sort_by_key(|(i, _, _)| *i);
    let checked: Vec<bool> = done.iter().map(|(_, _, c)| *c).collect();
    let mut placed_shops: Vec<Shop<'static>> = done.into_iter().map(|(_, s, _)| s).collect();

    // A rule-dependent retirement needs a live page of its shop read right; a canary is asked only where one waits.
    for shop in &mut placed_shops {
        let waits = shop
            .verdicts
            .values()
            .any(|v| matches!(v, Verdict::Unavailable { reason, .. } if reason == "zero-stock"));
        shop.proven = shop.saw_available || (waits && canary(shop, deps).await);
    }
    for (shop, &was_checked) in placed_shops.iter_mut().zip(&checked) {
        if !was_checked || shop.saw_available {
            continue;
        }
        // Two rows at least: one row read gone cannot tell a sale from a site change.
        let read: Vec<&Verdict> = shop
            .live
            .iter()
            .filter_map(|r| shop.verdicts.get(&r.id))
            .filter(|v| !reason_of(v).starts_with("stated: "))
            .collect();
        shop.whole_shop_gone = read.len() >= 2
            && read
                .iter()
                .all(|v| matches!(v, Verdict::Unavailable { .. }));
    }

    // PLAN: per shelf, across every shop: the shelves the curation left, plus any shelf a live row sits on.
    let mut by_shelf: IndexMap<String, Vec<Placed>> = SHOWCASE_SHELVES
        .iter()
        .map(|k| ((*k).to_owned(), Vec::new()))
        .collect();
    for (i, shop) in placed_shops.iter().enumerate() {
        for (j, row) in shop.live.iter().enumerate() {
            let key = deps
                .rules()
                .shelf_key(row.category.as_deref(), row.subcategory.as_deref());
            by_shelf
                .entry(key)
                .or_default()
                .push(Placed { shop: i, row: j });
        }
    }
    let mut sorted: Vec<(&String, &Vec<Placed>)> = by_shelf.iter().collect();
    sorted.sort_by(|a, b| order.compare(a.0, b.0));
    let mut planning = Planning {
        deps,
        order: &order,
        pins: opts.keep.iter().map(String::as_str).collect(),
        consumed: HashSet::new(),
        deadline,
    };
    let mut plans = Vec::new();
    for (key, placed) in sorted {
        plans.push(planning.shelf(key, placed, &mut placed_shops).await);
    }

    // The stamp is taken as the writing starts: one stamp for the run, which a rollback matches.
    let mut ctx = Writing {
        deps,
        stamp: stamp_of(deps.now_ms()),
        partner_ids: placed_shops.iter().map(|s| s.seller_id.clone()).collect(),
        journal: Vec::new(),
        touched: Vec::new(),
        journal_error: None,
    };
    let live_total: usize = placed_shops.iter().map(|s| s.live.len()).sum();
    // A whole shop's held rows count as the retirements they would have been.
    let retire_total: usize = plans.iter().map(|p| p.retire.len() + p.held.len()).sum();
    let checked_live: usize = placed_shops
        .iter()
        .zip(&checked)
        .filter(|(_, c)| **c)
        .map(|(s, _)| s.live.len())
        .sum();
    let trim_total: usize = plans.iter().map(|p| p.trim.len()).sum();
    #[allow(clippy::cast_precision_loss)]
    let share = |part: usize, whole: usize| part as f64 / whole.max(1) as f64;
    let guarded = opts.apply && !opts.allow_mass;
    // Bug guards: that much at once is a broken rule or a broken read far more often than a week of sales.
    let refused = if guarded
        && retire_total > 5
        && share(retire_total, checked_live) > opts.max_retire_share
    {
        Some(format!(
            "mass_retire: {retire_total} of {checked_live} live rows checked would be retired — read the plan (dry run), then re-run with allowMass"
        ))
    } else if guarded && trim_total > 10 && share(trim_total, live_total) > 0.5 {
        Some(format!(
            "mass_trim: {trim_total} of {live_total} live rows would be hidden — read the plan (dry run), then re-run with allowMass"
        ))
    } else if opts.apply && !ambiguous.is_empty() {
        Some(format!(
            "ambiguous_storefront: {} — two ownerless storefronts by one name; nothing written",
            ambiguous.join(", ")
        ))
    } else {
        None
    };
    let writing = opts.apply && refused.is_none();
    let mut write_errors = Vec::new();
    let mut flushed = 0;
    for plan in &mut plans {
        if !writing {
            ctx.plan_only(plan, &placed_shops);
            continue;
        }
        if ctx.journal_error.is_some() {
            plan.result
                .notes
                .push("not written: the journal stopped taking writes".to_owned());
            continue;
        }
        // One shelf's failure never costs the journal of what already landed.
        if let Err(error) = ctx.shelf(plan, &placed_shops).await {
            let why = error_text(error, 120);
            write_errors.push(format!("{}: {why}", plan.key));
            plan.result.notes.push(format!("write failed: {why}"));
        }
        ctx.flush(&mut flushed, &mut write_errors).await;
    }
    let mut caps = Vec::new();
    // The capped shelves belong to a full run.
    if !opts.skip_shelf_caps && stores.is_empty() && ctx.journal_error.is_none() {
        match ctx.cap_shelves(writing).await {
            Ok(done) => caps = done,
            Err(error) => write_errors.push(format!("caps: {}", error_text(error, 120))),
        }
        if writing {
            ctx.flush(&mut flushed, &mut write_errors).await;
        }
    }
    write_errors.extend(ctx.journal_error.clone());

    let retired: Vec<Reason> = plans.iter().flat_map(|p| p.result.retire.clone()).collect();
    for r in retired {
        let shop = placed_shops
            .iter_mut()
            .find(|s| s.live.iter().any(|l| l.id == r.id));
        if let Some(shop) = shop {
            shop.result.retire.push(r);
        }
    }
    // A stated retirement that matched no live row did nothing, and is said.
    let matched: HashSet<&str> = plans
        .iter()
        .flat_map(|p| {
            p.retire
                .iter()
                .map(|(at, _)| placed_shops[at.shop].live[at.row].id.as_str())
        })
        .collect();
    let unmatched_retire = forced
        .keys()
        .filter(|id| !matched.contains(*id))
        .map(|id| (*id).to_owned())
        .collect();
    let mut shop_results = unplaced;
    shop_results.extend(placed_shops.into_iter().map(|s| s.result));
    let shelves: Vec<ShelfResult> = plans.into_iter().map(|p| p.result).collect();
    let counted = |a: Action| {
        ctx.journal
            .iter()
            .filter(|j| j.action == a && by_shelf.contains_key(&j.shelf))
            .count()
    };
    let totals = Totals {
        live: live_total,
        shelves: shelves.len(),
        retire: counted(Action::Retire),
        trim: counted(Action::Trim),
        reprice: counted(Action::Reprice),
        restore: counted(Action::Restore),
        unknown: shop_results.iter().map(|s| s.unknown.len()).sum(),
        short: shelves.iter().map(|s| s.short).sum(),
        cap_trim: caps.iter().map(|c: &CapResult| c.trim.len()).sum(),
    };
    // A pool that cannot be read drains every shelf week after week: a failed run, not a note.
    let failed = shop_results
        .iter()
        .any(|s| s.pool_error || s.skipped.as_ref().is_some_and(|w| w.starts_with("error")))
        || !write_errors.is_empty();
    Ok(RunResult {
        ok: refused.is_none() && !failed,
        apply: writing,
        refused,
        write_errors,
        totals,
        not_reached,
        unmatched_retire,
        stamp: ctx.stamp,
        shelves,
        shops: shop_results,
        caps,
        journal: ctx.journal,
    })
}

// ── The network side ───────────────────────────────────────────────────────────────────────────────────────────────

/// One answer of a server, redirects not followed.
pub struct Hop {
    pub status: u16,
    pub location: Option<String>,
    /// Empty for a redirect.
    pub body: Vec<u8>,
}

/// One GET. [`Fetch`] is the live one.
pub trait Web: Send + Sync {
    fn get<'a>(
        &'a self,
        url: &'a str,
        accept: &'a str,
        time: Duration,
    ) -> BoxFuture<'a, Result<Hop, String>>;
}

impl Web for Fetch {
    fn get<'a>(
        &'a self,
        url: &'a str,
        accept: &'a str,
        time: Duration,
    ) -> BoxFuture<'a, Result<Hop, String>> {
        Box::pin(async move {
            let call = Call::get(url)
                .agent(UA)
                .header("accept", accept)
                .redirects(Redirects::HandBack);
            let reply = self
                .send(call, Bounds::new(time, BODY_LIMIT))
                .await
                .map_err(|error| error.to_string())?;
            let status = reply.status();
            let location = reply
                .headers()
                .get("location")
                // `fetch` hands a header's bytes over as Latin-1, a raw UTF-8 address too.
                .map(|v| {
                    v.as_bytes()
                        .iter()
                        .map(|&b| char::from(b))
                        .collect::<String>()
                })
                .filter(|to| !to.is_empty() && (300..400).contains(&status));
            let body = match location {
                Some(_) => Vec::new(),
                None => reply
                    .first_bytes()
                    .await
                    .map_err(|error| error.to_string())?,
            };
            Ok(Hop {
                status,
                location,
                body,
            })
        })
    }
}

/// `sleep(ms)`.
pub trait Nap: Send + Sync {
    fn nap(&self, time: Duration) -> BoxFuture<'_, ()>;
}

/// The clock of the process.
pub struct TokioNap;

impl Nap for TokioNap {
    fn nap(&self, time: Duration) -> BoxFuture<'_, ()> {
        Box::pin(tokio::time::sleep(time))
    }
}

static LAST_HIT: LazyLock<Mutex<HashMap<String, i64>>> = LazyLock::new(Mutex::default);

fn wall_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

/// At most one request per host per `DELAY_MS`: each caller reserves its slot before it sleeps.
async fn polite(url: &url::Url, nap: &dyn Nap) {
    let host = url.port().map_or_else(
        || url.host_str().unwrap_or_default().to_owned(),
        |port| format!("{}:{port}", url.host_str().unwrap_or_default()),
    );
    let slot = {
        let mut last = locked(&LAST_HIT);
        let slot = wall_ms().max(last.get(&host).copied().unwrap_or(0) + DELAY_MS);
        last.insert(host, slot);
        slot
    };
    let wait = slot - wall_ms();
    if wait > 0 {
        nap.nap(Duration::from_millis(wait.unsigned_abs())).await;
    }
}

/// The address, if it is the shop's own: its domain or a subdomain, over http(s), without credentials or a port.
fn shop_url(raw: &str, shop: &str) -> Option<url::Url> {
    let u = url::Url::parse(raw).ok()?;
    let host = u.host_str().unwrap_or_default();
    let own = host == shop
        || host
            .strip_suffix(shop)
            .is_some_and(|rest| rest.ends_with('.'));
    (matches!(u.scheme(), "http" | "https")
        && u.username().is_empty()
        && u.password().is_none_or(str::is_empty)
        && u.port().is_none()
        && own)
        .then_some(u)
}

/// All a read for a shop may reach.
pub fn shop_address(raw: &str, shop: &str) -> bool {
    shop_url(raw, shop).is_some()
}

fn page(url: &str, status: u16, final_url: &str, html: String, error: Option<String>) -> PageRead {
    PageRead {
        url: url.to_owned(),
        status,
        final_url: final_url.to_owned(),
        html,
        error,
    }
}

/// Every request goes to the shop being checked: redirects are followed by hand, five at most, each hop checked.
/// `Err` is what `fetch` throws.
async fn read_within_shop(
    web: &dyn Web,
    url: &str,
    shop: &str,
    accept: &str,
    time: Duration,
    nap: &dyn Nap,
) -> Result<PageRead, String> {
    let mut current = url.to_owned();
    for _hop in 0..=5 {
        let Some(at) = shop_url(&current, shop) else {
            return Ok(page(
                url,
                0,
                &current,
                String::new(),
                Some(OFF_SITE.to_owned()),
            ));
        };
        polite(&at, nap).await;
        let answer = web.get(&current, accept, time).await?;
        let Some(to) = answer.location else {
            let body = answer
                .body
                .strip_prefix(b"\xef\xbb\xbf".as_slice())
                .unwrap_or(&answer.body);
            let text = String::from_utf8_lossy(body).into_owned();
            return Ok(page(url, answer.status, &current, text, None));
        };
        current = at
            .join(&to)
            .map_err(|error| format!("Invalid URL: {error}"))?
            .to_string();
    }
    Ok(page(
        url,
        0,
        &current,
        String::new(),
        Some("too many redirects".to_owned()),
    ))
}

const HTML_TIME: Duration = Duration::from_secs(30);
const API_TIME: Duration = Duration::from_secs(60);

/// GET a product page of `shop`; one retry on a network error or a 5xx.
pub async fn fetch_page_honest(web: &dyn Web, url: &str, shop: &str, nap: &dyn Nap) -> PageRead {
    let mut retried = false;
    loop {
        match read_within_shop(web, url, shop, "text/html", HTML_TIME, nap).await {
            Ok(read) if read.status < 500 || retried => return read,
            Err(error) if retried => return page(url, 0, url, String::new(), Some(error)),
            _ => {}
        }
        retried = true;
        nap.nap(Duration::from_secs(5)).await;
    }
}

/// A whole catalogue as the importers' adapter reads it.
pub struct StoreRead {
    pub products: Vec<StoreProduct>,
    pub complete: bool,
    pub seen: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoreProduct {
    pub external_id: String,
    pub in_stock: bool,
    pub price: f64,
    pub name: String,
}

/// `fetchStore(cfg)` of the importers, for a feed shop without `include` queries.
pub trait StoreFeed: Send + Sync {
    fn read<'a>(&'a self, cfg: &'a StoreConfig) -> BoxFuture<'a, Result<StoreRead, String>>;
}

/// The live one.
impl StoreFeed for Cx {
    fn read<'a>(&'a self, cfg: &'a StoreConfig) -> BoxFuture<'a, Result<StoreRead, String>> {
        Box::pin(async move {
            let a = eno_listings::partner_fetch::fetch_store(self, cfg, 0)
                .await
                .map_err(|error| error.to_string())?;
            Ok(StoreRead {
                products: a
                    .products
                    .into_iter()
                    .map(|p| StoreProduct {
                        external_id: p.external_id,
                        in_stock: p.in_stock,
                        price: p.price,
                        name: p.name,
                    })
                    .collect(),
                complete: a.complete,
                seen: a.seen_external_ids.into_iter().collect(),
            })
        })
    }
}

fn empty_facts() -> FeedFacts {
    FeedFacts {
        complete: true,
        by_id: IndexMap::new(),
        seen: HashSet::new(),
        sold_ids: None,
        sold_unknown: None,
    }
}

/// The `include` query of one chunk: the rows, or `None` after two failures.
async fn ask(
    web: &dyn Web,
    endpoint: &str,
    shop: &str,
    chunk: &[&str],
    nap: &dyn Nap,
) -> Option<Vec<Value>> {
    let first = [endpoint.find("?page={page}"), endpoint.find("&page={page}")]
        .into_iter()
        .flatten()
        .min();
    let mut url = endpoint.to_owned();
    if let Some(at) = first {
        url.replace_range(at + 1..at + "?page={page}".len(), "page=1");
    }
    let ids: Vec<String> = chunk.iter().map(|id| encode_component(id)).collect();
    url.push_str("&include=");
    url.push_str(&ids.join(","));
    for _attempt in 0..2 {
        if let Ok(res) = read_within_shop(web, &url, shop, "application/json", API_TIME, nap).await
            && (200..300).contains(&res.status)
            && let Ok(Value::Array(rows)) = json::parse(&res.html)
        {
            return Some(rows);
        }
        nap.nap(Duration::from_secs(5)).await;
    }
    None
}

/// `String(row.id ?? '')`; a `null` row is the `TypeError` JavaScript throws.
fn id_of_row(row: &Value) -> Result<String, String> {
    if row.is_null() {
        return Err("null is not an object (evaluating 'r.id')".to_owned());
    }
    Ok(match row.get("id") {
        None | Some(Value::Null) => String::new(),
        id => to_text(id),
    })
}

/// The endpoint asking for the sold category instead.
fn sold_endpoint(endpoint: &str, sold: u64) -> String {
    let at = [endpoint.find("?category="), endpoint.find("&category=")]
        .into_iter()
        .flatten()
        .min();
    let Some(at) = at else {
        return format!("{endpoint}&category={sold}");
    };
    let from = at + "?category=".len();
    let to = endpoint[from..]
        .find('&')
        .map_or(endpoint.len(), |n| from + n);
    let mut out = endpoint.to_owned();
    out.replace_range(from..to, &sold.to_string());
    out
}

/// The facts a feed shop gives about exactly these products.
pub async fn fetch_feed_facts(
    web: &dyn Web,
    store: &dyn StoreFeed,
    rules: &dyn Rules,
    cfg: &StoreConfig,
    ids: &[String],
    nap: &dyn Nap,
) -> Result<FeedFacts, String> {
    if cfg.adapter != Adapter::Woocommerce {
        let mut last = None;
        for attempt in 0..2 {
            match store.read(cfg).await {
                Ok(f) => {
                    if f.complete || attempt == 1 {
                        let mut facts = empty_facts();
                        facts.complete = f.complete;
                        for p in f.products {
                            facts.by_id.insert(
                                p.external_id,
                                object!({ "inStock": p.in_stock, "price": p.price, "name": p.name }),
                            );
                        }
                        facts.seen = f.seen.into_iter().collect();
                        return Ok(facts);
                    }
                }
                Err(error) => last = Some(error),
            }
            nap.nap(Duration::from_secs(10)).await;
        }
        return Err(last.unwrap_or_else(|| "feed read failed".to_owned()));
    }
    let mut once = HashSet::new();
    let unique: Vec<&str> = ids
        .iter()
        .map(String::as_str)
        .filter(|id| once.insert(*id))
        .collect();
    let mut facts = empty_facts();
    let sold = cfg
        .showcase
        .as_ref()
        .and_then(|s| s.sold_category_id)
        .map(|sold| sold_endpoint(&cfg.endpoint, sold));
    for chunk in unique.chunks(100) {
        let Some(rows) = ask(web, &cfg.endpoint, &cfg.domain, chunk, nap).await else {
            facts.complete = false;
            continue;
        };
        for r in &rows {
            let id = id_of_row(r)?;
            if id.is_empty() {
                continue;
            }
            facts.seen.insert(id.clone());
            let prices = r.get("prices");
            let field = |name: &str| prices.and_then(|p| p.get(name)).filter(|v| !v.is_null());
            let amount = field("price").map_or(f64::NAN, |v| to_number(Some(v)));
            let minor = field("currency_minor_unit").map_or(0.0, |v| to_number(Some(v)));
            let price = amount / 10_f64.powf(if minor.is_nan() { 0.0 } else { minor });
            if price.partial_cmp(&0.0) != Some(Ordering::Greater) {
                continue; // listed, nothing to publish or reprice
            }
            // A variable product's price is its cheapest variation: written only when the range is one price.
            let range = prices.and_then(|p| p.get("price_range"));
            let one = !truthy(range)
                || match (
                    range.and_then(|r| r.get("min_amount")),
                    range.and_then(|r| r.get("max_amount")),
                ) {
                    (Some(min), Some(max)) if !min.is_null() && !max.is_null() => {
                        to_text(Some(min)) == to_text(Some(max))
                    }
                    _ => false,
                };
            let name = match r.get("name") {
                None | Some(Value::Null) => String::new(),
                name => to_text(name),
            };
            let mut fact = object!({
                "inStock": r.get("is_in_stock") != Some(&Value::Bool(false)),
                "backorder": r.get("is_on_backorder") == Some(&Value::Bool(true)),
                "name": rules.clean(&name),
            });
            if one && let Some(map) = fact.as_object_mut() {
                map.insert("price".to_owned(), object!(number::round(price)));
            }
            facts.by_id.insert(id, fact);
        }
        if let Some(sold) = &sold {
            let Some(rows) = ask(web, sold, &cfg.domain, chunk, nap).await else {
                // The sold list unread: these products' feed rows prove nothing.
                facts.complete = false;
                facts
                    .sold_unknown
                    .get_or_insert_default()
                    .extend(chunk.iter().map(|id| (*id).to_owned()));
                continue;
            };
            let ids = facts.sold_ids.get_or_insert_default();
            for r in &rows {
                ids.insert(id_of_row(r)?);
            }
        }
    }
    Ok(facts)
}

/// The per-product address of the shop's API.
fn api_url(cfg: &StoreConfig, row: &Row) -> String {
    if cfg.adapter == Adapter::Woocommerce {
        let id = encode_component(row.external_id.as_deref().unwrap_or_default());
        return match cfg.endpoint.find("/products?") {
            Some(at) => format!("{}/products/{id}", &cfg.endpoint[..at]),
            None => cfg.endpoint.clone(),
        };
    }
    let url = row.affiliate_url.as_deref().unwrap_or_default();
    // `[?#].*$`: the dot takes no line break, so the cut is after the last one.
    let line = url.rfind(['\n', '\r', '\u{2028}', '\u{2029}']).unwrap_or(0);
    let end = url[line..].find(['?', '#']).map_or(url.len(), |n| line + n);
    let handle = url[..end]
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default();
    format!(
        "https://{}/products/{}.json",
        cfg.domain,
        encode_component(handle)
    )
}

fn api_failed(error: String) -> ApiRead {
    ApiRead {
        status: 0.0,
        json: None,
        error: Some(error),
    }
}

/// The per-product API answer for a row the complete feed did not list.
pub async fn fetch_api_honest(
    web: &dyn Web,
    cfg: &StoreConfig,
    row: &Row,
    nap: &dyn Nap,
) -> ApiRead {
    let url = api_url(cfg, row);
    match read_within_shop(web, &url, &cfg.domain, "application/json", API_TIME, nap).await {
        Err(error) => api_failed(error),
        Ok(res) => match res.error {
            Some(error) => api_failed(error),
            None => {
                // Only truth and the object's own keys are read, so another truthy value is an empty object.
                let json = match json::parse(&res.html) {
                    Ok(Value::Object(map)) => Some(map.into_iter().collect()),
                    Ok(other) if truthy(Some(&other)) => Some(IndexMap::new()),
                    _ => None,
                };
                ApiRead {
                    status: f64::from(res.status),
                    json,
                    error: None,
                }
            }
        },
    }
}

#[cfg(test)]
#[path = "secondhand_showcase_run_tests.rs"]
mod tests;
