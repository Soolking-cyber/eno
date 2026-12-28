//! `src/lib/haga-sync.ts`; unit `area:cron-haga-sync#3`, note `area-cron-haga-sync-3.md`.
//!
//! HAGA SMARTECH, every night (`/api/cron/haga-sync`): new used devices are created, HAGA's dated price line follows its
//! list, a device HAGA dropped is sold on its own page's word, and the grouped repair tables are rebuilt. A night that cannot
//! trust its read writes nothing; the reasons for every rule are in the TypeScript file.
//!
//! Others also import `HAGA_PHOTO_FLOOR`.
//!
//! The run has three seams: [`HagaRules`] (the pure rules of other files; [`Live`] calls them), [`HagaDb`] ([`PgHagaDb`]) and
//! [`HagaEffects`] (what the route supplies). ⚠️ The route runs [`run_haga_sync`] inside [`Db::run_to_end`]: a client that
//! hangs up must not cut a write short or leave the lock.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use eno_base::guides_registry::Lang;
use eno_db::{Db, DbError, DbTime, TxOptions, cuid, sqlx};
use indexmap::{IndexMap, IndexSet};
use js_compat::number;
use js_compat::text::{trim, utf16_len};
use serde_json::{Map, Value, json};
use sha1::Sha1;
use sha2::{Digest, Sha256};
use url::Url;

use crate::haga_import_baseline::haga_import_table;
use crate::haga_partner::{
    HAGA_EXTERNAL_PREFIX, HAGA_HANDLE, HAGA_IMPORT_DAY_EN, HAGA_NAME, HAGA_SITE, HagaPlan,
    HagaRead, HagaRecord, HagaRow as PlanRow, HagaSeller, HagaServiceGroup, HagaServicePart,
    Refusal, ServiceItem,
};
use crate::haga_read::{
    HAGA_LIST_SERVICE, HAGA_LIST_USED, HagaFetch, HagaListItem, HagaPage, HagaPageKind,
    HagaPageRead, HagaResponse, parse_haga_page, walk_haga_list,
};

/// Between two requests to HAGA.
const PACE_MS: u64 = 1_200;
/// The optional reads (new devices, repair pages, photos) start only before this much of the night has gone.
const READ_BUDGET_MS: f64 = 540_000.0;
/// No create starts after this.
const CREATE_DEADLINE_MS: f64 = 720_000.0;
/// Listings created in one night.
const CREATE_CAP: usize = 25;
/// Repair pages read in one night.
const SERVICE_READ_CAP: usize = 120;
/// A repair page read longer ago than this is read again.
const ROTATE_AFTER_MS: f64 = 14.0 * 86_400_000.0;
/// `mayReconcile`'s floors.
const MIN_ROWS: usize = 20;
const MIN_FRACTION: f64 = 0.5;
/// A price that moves by more than this share is held for a person.
const PRICE_MOVE_MAX: f64 = 0.5;
/// A repair table that would lose more than this share of its lines in one night is held.
const GROUP_SHRINK_MAX: f64 = 0.5;
/// Failed nights before a repair page is set aside.
const SERVICE_FAIL_NIGHTS: f64 = 3.0;
/// Nights without progress before the night answers red.
const STALL_RED_NIGHTS: f64 = 3.0;

const KV_LOCK: &str = "haga-sync:v1:lock";
const KV_TABLES: &str = "haga-sync:v1:tables";
const KV_SERVICES: &str = "haga-sync:v1:services";
const KV_SOLD: &str = "haga-sync:v1:sold";
const LOCK_TTL_S: u64 = 1800;
const SERVICES_CACHE_V: f64 = 1.0;
const DESCRIPTION_MAX: usize = 5000;

/// The import's photo floor: `{ minShortEdge: 300 }`.
pub const HAGA_PHOTO_FLOOR: PhotoFloor = PhotoFloor {
    min_short_edge: 300,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhotoFloor {
    pub min_short_edge: u32,
}

/// The two numbers of `HAGA_SYNC` that a test changes.
#[derive(Clone, Copy, Debug)]
pub struct HagaCaps {
    pub pace_ms: u64,
    pub create_cap: usize,
}

impl Default for HagaCaps {
    fn default() -> Self {
        Self {
            pace_ms: PACE_MS,
            create_cap: CREATE_CAP,
        }
    }
}

// ─── the seams ──────────────────────────────────────────────────────────────────────────────────

/// What the TypeScript file imports from other files.
pub trait HagaRules: Send + Sync {
    fn service_groups(&self) -> &[HagaServiceGroup];
    fn import_table(&self, key: &str) -> Option<String>;
    fn seller_refusal(&self, seller: Option<&HagaSeller>) -> Option<String>;
    fn read_on(&self, at_ms: f64) -> HagaRead;
    fn used_price_block(&self, price: f64, read: &HagaRead, lang: Lang) -> String;
    fn map_used(&self, record: &HagaRecord, read: &HagaRead) -> Result<HagaPlan, Refusal>;
    /// Group key → items, and the refused `(slug, reason)`.
    #[allow(clippy::type_complexity)]
    fn group_services(
        &self,
        records: &[HagaRecord],
    ) -> (Vec<(String, Vec<ServiceItem>)>, Vec<(String, String)>);
    fn map_service_group(
        &self,
        group: &HagaServiceGroup,
        items: &[ServiceItem],
        read: &HagaRead,
    ) -> Result<HagaPlan, Refusal>;
    fn map_service_parts(
        &self,
        group: &HagaServiceGroup,
        items: &[ServiceItem],
        read: &HagaRead,
        min_parts: f64,
    ) -> Result<Vec<HagaServicePart>, Refusal>;
    fn may_reconcile(&self, matched: usize, active_held: usize) -> bool;
    fn source_url_ok(&self, handle: &str, url: &str) -> bool;
    fn infer_brand(
        &self,
        title: &str,
        title_vi: &str,
        subcategory: &str,
        known: &[String],
    ) -> Option<String>;
    /// Brand slug and model.
    fn title_model(&self, title: &str, subcategory: &str) -> Option<(String, String)>;
    fn starting_rank(&self, posted_at_ms: f64, seller_trust: f64, now_ms: f64) -> f64;
    /// `licenceClearedWhere(desk)` on the table alias given.
    fn push_licence_cleared(
        &self,
        query: &mut sqlx::QueryBuilder<sqlx::Postgres>,
        alias: &str,
        desk: &[String],
    );
}

/// The rules as the app has them.
#[derive(Clone, Copy, Debug, Default)]
pub struct Live;

impl HagaRules for Live {
    fn service_groups(&self) -> &[HagaServiceGroup] {
        crate::haga_partner::service_groups()
    }
    fn import_table(&self, key: &str) -> Option<String> {
        haga_import_table(key).map(str::to_owned)
    }
    fn seller_refusal(&self, seller: Option<&HagaSeller>) -> Option<String> {
        crate::haga_partner::haga_seller_refusal(seller)
    }
    fn read_on(&self, at_ms: f64) -> HagaRead {
        crate::haga_partner::haga_read_on(at_ms)
    }
    fn used_price_block(&self, price: f64, read: &HagaRead, lang: Lang) -> String {
        crate::haga_partner::haga_used_price_block(price, read, lang)
    }
    fn map_used(&self, record: &HagaRecord, read: &HagaRead) -> Result<HagaPlan, Refusal> {
        crate::haga_partner::map_haga_used(record, read)
    }
    fn group_services(
        &self,
        records: &[HagaRecord],
    ) -> (Vec<(String, Vec<ServiceItem>)>, Vec<(String, String)>) {
        let (groups, refused) = crate::haga_partner::group_haga_services(records);
        let groups = groups.into_iter().map(|(g, items)| (g.key.clone(), items));
        (groups.collect(), refused)
    }
    fn map_service_group(
        &self,
        group: &HagaServiceGroup,
        items: &[ServiceItem],
        read: &HagaRead,
    ) -> Result<HagaPlan, Refusal> {
        crate::haga_partner::map_haga_service_group(group, items, read)
    }
    fn map_service_parts(
        &self,
        group: &HagaServiceGroup,
        items: &[ServiceItem],
        read: &HagaRead,
        min_parts: f64,
    ) -> Result<Vec<HagaServicePart>, Refusal> {
        crate::haga_partner::map_haga_service_parts(group, items, read, min_parts)
    }
    fn may_reconcile(&self, matched: usize, active_held: usize) -> bool {
        use eno_listings::partner_fetch::{Floors, Reconcile, may_reconcile};
        may_reconcile(
            Reconcile {
                matched,
                active_held,
                complete: true,
            },
            Floors {
                min_rows: MIN_ROWS,
                min_fraction: MIN_FRACTION,
            },
        )
    }
    fn source_url_ok(&self, handle: &str, url: &str) -> bool {
        eno_base::partner_source_link::partner_source_url_ok(Some(handle), Some(url))
    }
    fn infer_brand(
        &self,
        title: &str,
        title_vi: &str,
        subcategory: &str,
        known: &[String],
    ) -> Option<String> {
        eno_base::brand_infer::infer_brand(title, Some(title_vi), Some(subcategory), known)
    }
    fn title_model(&self, title: &str, subcategory: &str) -> Option<(String, String)> {
        eno_base::title_model::title_model(title, Some(subcategory))
            .map(|t| (t.brand_slug.to_owned(), t.model))
    }
    fn starting_rank(&self, posted_at_ms: f64, seller_trust: f64, now_ms: f64) -> f64 {
        crate::nhatot_listing::nhatot_starting_rank(posted_at_ms, seller_trust, now_ms)
    }
    fn push_licence_cleared(
        &self,
        query: &mut sqlx::QueryBuilder<sqlx::Postgres>,
        alias: &str,
        desk: &[String],
    ) {
        eno_trust::licence_stamp::push_licence_cleared(query, alias, desk);
    }
}

/// A listing the night creates: every column it sets.
#[derive(Clone, Debug)]
pub struct NewListing {
    pub row: PlanRow,
    pub brand_slug: Option<String>,
    pub model: Option<String>,
    pub category_id: String,
    pub seller_id: String,
    /// JSON text of the photo URLs.
    pub images: String,
    /// `postedAt` and `availabilityConfirmedAt`.
    pub now_ms: f64,
    pub seller_trust_score: f64,
    pub rank_score: f64,
}

/// The reads and writes of the night (`db` in the TypeScript). An `Err` is the message the log shows.
pub trait HagaDb: Send + Sync {
    fn handle_seller_id(
        &self,
        handle: &str,
    ) -> impl Future<Output = Result<Option<String>, String>> + Send;
    fn seller(&self, id: &str) -> impl Future<Output = Result<Option<HagaSeller>, String>> + Send;
    fn rows(&self, seller_id: &str) -> impl Future<Output = Result<Vec<HagaRow>, String>> + Send;
    /// The writes answer the number of rows changed. Each is conditional on what the night read.
    fn mark_sold(&self, id: &str) -> impl Future<Output = Result<u64, String>> + Send;
    fn set_price(
        &self,
        row: &HagaRow,
        to: f64,
        text: &Texts,
    ) -> impl Future<Output = Result<u64, String>> + Send;
    fn revive(
        &self,
        row: &HagaRow,
        to: f64,
        text: Option<&Texts>,
        desk: &[String],
    ) -> impl Future<Output = Result<u64, String>> + Send;
    fn write_group(
        &self,
        row: &HagaRow,
        data: &GroupData,
    ) -> impl Future<Output = Result<u64, String>> + Send;
    /// The rows that may go back on, and what the answer adds (`restockReport`).
    fn screen_restock(
        &self,
        ids: &[String],
        merchant: &str,
    ) -> impl Future<Output = Result<(Vec<String>, Map<String, Value>), String>> + Send;
    /// `(id, slug)` of the categories `electronics` and `services`.
    fn categories(&self) -> impl Future<Output = Result<Vec<(String, String)>, String>> + Send;
    fn brand_slugs(&self) -> impl Future<Output = Result<Vec<String>, String>> + Send;
    fn create_listing(
        &self,
        listing: &NewListing,
    ) -> impl Future<Output = Result<String, String>> + Send;
    fn insert_purchase_link(
        &self,
        listing_id: &str,
        url: &str,
    ) -> impl Future<Output = Result<(), String>> + Send;
}

/// Everything else the route supplies. `fetch` (of [`HagaFetch`]) follows no redirect.
pub trait HagaEffects: HagaFetch {
    fn get_bytes(&self, url: &str) -> impl Future<Output = Result<Option<Vec<u8>>, String>> + Send;
    fn sleep(&self, ms: u64) -> impl Future<Output = ()> + Send;
    /// Milliseconds, the night's clock.
    fn now(&self) -> f64;
    fn kv_get(&self, key: &str) -> impl Future<Output = Result<Option<Value>, String>> + Send;
    fn kv_set(&self, key: &str, value: &Value) -> impl Future<Output = Result<(), String>> + Send;
    /// `set(key, value, { nx: true, ex })`: false when a live value is there.
    fn kv_lock(
        &self,
        key: &str,
        value: &str,
        ttl_s: u64,
    ) -> impl Future<Output = Result<bool, String>> + Send;
    fn kv_del(&self, key: &str) -> impl Future<Output = Result<(), String>> + Send;
    /// The seller identity gate: `None` = may publish, else the code of the refusal.
    fn publish_decision(
        &self,
        owner_id: &str,
    ) -> impl Future<Output = Result<Option<String>, String>> + Send;
    fn desk(&self) -> impl Future<Output = Result<Vec<String>, String>> + Send;
    /// `imageVerdict(measureImage(body), HAGA_PHOTO_FLOOR)`.
    fn photo_verdict(&self, body: &[u8]) -> impl Future<Output = Result<String, String>> + Send;
    fn upload(
        &self,
        body: &[u8],
        slug: &str,
    ) -> impl Future<Output = Result<Option<String>, String>> + Send;
    fn queue_photos(&self, ids: &[String]) -> impl Future<Output = Result<(), String>> + Send;
    fn revalidate(&self, ids: &[String]);
    fn log(&self, line: &str);
}

// ─── rows and HAGA's dated lines ─────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct HagaRow {
    pub id: String,
    pub external_id: String,
    pub status: String,
    pub price: f64,
    pub title: String,
    pub title_vi: Option<String>,
    pub description: String,
    pub description_vi: Option<String>,
    pub sold_channel: Option<String>,
    /// Only whether it is set is asked.
    pub sold_at: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Texts {
    pub description: String,
    pub description_vi: String,
}

/// A JavaScript number as JSON prints it.
fn num(n: f64) -> Value {
    #[allow(clippy::cast_possible_truncation)]
    if n.fract() == 0.0 && n.abs() < 9e15 {
        Value::from(n as i64)
    } else {
        Value::from(n)
    }
}

fn truthy(price: Option<f64>) -> Option<f64> {
    price.filter(|p| *p != 0.0 && !p.is_nan())
}

fn regex(pattern: &str, flags: &str) -> Option<regress::Regex> {
    regress::Regex::with_flags(pattern, flags).ok()
}

/// The first group of the first match.
fn capture<'a>(re: &Option<regress::Regex>, text: &'a str) -> Option<&'a str> {
    let found = re.as_ref()?.find(text)?;
    found.group(1).map(|range| &text[range])
}

/// A repair group's listing: part 1 is `service-<key>`, part k `service-<key>-<k>`.
#[must_use]
pub fn group_part_of(groups: &[HagaServiceGroup], external_id: &str) -> Option<(String, f64)> {
    let rest = external_id
        .strip_prefix(HAGA_EXTERNAL_PREFIX)?
        .strip_prefix("service-")?;
    // The keys in their order, as the alternation of the regex tries them.
    groups.iter().find_map(|g| {
        let tail = rest.strip_prefix(g.key.as_str())?;
        if tail.is_empty() {
            return Some((g.key.clone(), 1.0));
        }
        let digits = tail.strip_prefix('-')?;
        (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
            .then(|| (g.key.clone(), number::from_text(digits)))
    })
}

static PRODUCT_PATH: LazyLock<Option<regress::Regex>> =
    LazyLock::new(|| regex(r"^\/([A-Za-z0-9][A-Za-z0-9-]*)\.[Hh][Tt][Mm][Ll]$", ""));
static REPAIR_PATH: LazyLock<Option<regress::Regex>> =
    LazyLock::new(|| regex(r"^\/([A-Za-z0-9][A-Za-z0-9-]*)(?:\.[Hh][Tt][Mm][Ll])?$", ""));
static EN_PATH: LazyLock<Option<regress::Regex>> =
    LazyLock::new(|| regex(r"^\/en\/[^/]+\.html$", ""));

fn matches(re: &Option<regress::Regex>, text: &str) -> bool {
    re.as_ref().is_some_and(|re| re.find(text).is_some())
}

/// The URL of a path HAGA's own HTML printed, only ever on HAGA's own site.
#[must_use]
pub fn haga_url(path: &str) -> Option<String> {
    if !path.starts_with('/') {
        return None;
    }
    let site = Url::parse(HAGA_SITE).ok()?;
    let joined = site.join(path).ok()?;
    (joined.origin() == site.origin()).then(|| format!("{HAGA_SITE}{path}"))
}

/// A used device's externalId from its list path.
#[must_use]
pub fn used_external_id(groups: &[HagaServiceGroup], path: &str) -> Option<String> {
    let slug = capture(&PRODUCT_PATH, path)?;
    let id = format!("{HAGA_EXTERNAL_PREFIX}{slug}");
    group_part_of(groups, &id).is_none().then_some(id)
}

fn after_prefix(external_id: &str) -> &str {
    external_id.get(HAGA_EXTERNAL_PREFIX.len()..).unwrap_or("")
}

#[must_use]
pub fn used_path_of(external_id: &str) -> String {
    format!("/{}.html", after_prefix(external_id))
}

static READ_USED_EN: LazyLock<Option<regress::Regex>> = LazyLock::new(|| {
    regex(
        r"^# Price\n- .+, as HAGA publishes it \(read (.+)\)\.$",
        "m",
    )
});
static READ_USED_VI: LazyLock<Option<regress::Regex>> = LazyLock::new(|| {
    regex(
        r"^# Giá\n- .+, theo giá HAGA công bố \(cập nhật (.+)\)\.$",
        "m",
    )
});

/// The day a used device's prices were read, as its own text prints it (`readOf(row, 'used')`).
#[must_use]
pub fn read_of_used(description: &str, description_vi: Option<&str>) -> Option<HagaRead> {
    let en = capture(&READ_USED_EN, description)?;
    let vi = capture(&READ_USED_VI, description_vi.unwrap_or(""))?;
    Some(HagaRead {
        en: en.to_owned(),
        vi: vi.to_owned(),
    })
}

/// A used device's text at a new price: only HAGA's dated price line is swapped.
pub fn swap_used_price<R: HagaRules>(
    rules: &R,
    row: &HagaRow,
    to: f64,
    read: &HagaRead,
) -> Result<Texts, String> {
    let was = read_of_used(&row.description, row.description_vi.as_deref());
    let (Some(was), Some(description_vi)) = (was, row.description_vi.as_deref()) else {
        return Err("HAGA's dated price line is not in the text".to_owned());
    };
    let swap = |text: &str, lang: Lang, code: &str| {
        let parts: Vec<&str> = text
            .split(rules.used_price_block(row.price, &was, lang).as_str())
            .collect();
        if parts.len() != 2 {
            return Err(format!(
                "HAGA's dated price line ({code}) was changed, or is not there exactly once"
            ));
        }
        let out = parts.join(rules.used_price_block(to, read, lang).as_str());
        if utf16_len(&out) > DESCRIPTION_MAX {
            return Err("over 5,000 characters".to_owned());
        }
        Ok(out)
    };
    Ok(Texts {
        description: swap(&row.description, Lang::En, "en")?,
        description_vi: swap(description_vi, Lang::Vi, "vi")?,
    })
}

// ─── used devices: the diff and the floors ──────────────────────────────────────────────────────

#[derive(Clone, Debug, Default)]
pub struct UsedPlan {
    pub active_held: usize,
    pub matched: usize,
    pub price: Vec<(HagaRow, f64)>,
    pub price_held: Vec<(HagaRow, f64)>,
    pub gone: Vec<HagaRow>,
    pub relisted: Vec<(HagaRow, f64)>,
    pub fresh: Vec<HagaListItem>,
    pub unpriced: usize,
    pub unreadable: Vec<String>,
}

fn plausible(from: f64, to: f64) -> bool {
    to >= from * (1.0 - PRICE_MOVE_MAX) && to <= from * (1.0 + PRICE_MOVE_MAX)
}

/// HAGA's used list (a complete walk) against the rows.
#[must_use]
pub fn plan_used(
    groups: &[HagaServiceGroup],
    rows: &[HagaRow],
    items: &[HagaListItem],
) -> UsedPlan {
    let used: Vec<&HagaRow> = rows
        .iter()
        .filter(|r| group_part_of(groups, &r.external_id).is_none())
        .collect();
    // `new Map`: the last row of an id wins.
    let by_id: HashMap<&str, &HagaRow> =
        used.iter().map(|r| (r.external_id.as_str(), *r)).collect();
    let mut listed = HashSet::new();
    let mut plan = UsedPlan::default();
    for item in items {
        let Some(ext) = used_external_id(groups, &item.path) else {
            plan.unreadable.push(item.path.clone());
            continue;
        };
        let row = by_id.get(ext.as_str()).copied();
        listed.insert(ext);
        let price = truthy(item.price);
        let Some(row) = row else {
            if price.is_some() {
                plan.fresh.push(item.clone());
            } else {
                plan.unpriced += 1;
            }
            continue;
        };
        if row.status == "active" {
            plan.matched += 1;
            if let Some(to) = price.filter(|to| *to != row.price) {
                if plausible(row.price, to) {
                    plan.price.push((row.clone(), to));
                } else {
                    plan.price_held.push((row.clone(), to));
                }
            }
        } else if row.status == "sold"
            && row.sold_channel.is_none()
            && row.sold_at.is_none()
            && let Some(to) = price
        {
            plan.relisted.push((row.clone(), to));
        }
    }
    let active: Vec<&HagaRow> = used.into_iter().filter(|r| r.status == "active").collect();
    plan.active_held = active.len();
    plan.gone = active
        .into_iter()
        .filter(|r| !listed.contains(&r.external_id))
        .cloned()
        .collect();
    plan
}

/// At most a third of the live devices may go in one night, at least three.
#[must_use]
pub fn retire_cap(active: usize) -> usize {
    3.max(active / 3)
}

/// Why tonight's used list may not be acted on.
pub fn used_refusal<R: HagaRules>(rules: &R, plan: &UsedPlan) -> Option<String> {
    if plan.active_held != 0 && !rules.may_reconcile(plan.matched, plan.active_held) {
        return Some(format!(
            "the used list accounts for {} of {} live devices",
            plan.matched, plan.active_held
        ));
    }
    let cap = retire_cap(plan.active_held);
    (plan.gone.len() > cap).then(|| {
        format!(
            "{} of {} live devices are missing from the used list (at most {cap} a night)",
            plan.gone.len(),
            plan.active_held
        )
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GoneVerdict {
    Gone,
    Live,
    Unknown,
}

/// What a missing device's own page says. A redirect is nothing certain.
#[must_use]
pub fn gone_verdict(status: u16, page: Option<HagaPageKind>, moved_away: bool) -> GoneVerdict {
    if status == 404 || status == 410 {
        return GoneVerdict::Gone;
    }
    match page {
        Some(HagaPageKind::Discontinued) if status == 200 && !moved_away => GoneVerdict::Gone,
        Some(HagaPageKind::Used) if status == 200 && !moved_away => GoneVerdict::Live,
        _ => GoneVerdict::Unknown,
    }
}

// ─── repairs: the page cache and the groups ─────────────────────────────────────────────────────

/// The page cache, kept as the JSON it is stored as (`SvcCache`), so its key order and anything more in it survive.
pub type SvcCache = Map<String, Value>;

/// The cached one, or an empty one.
#[must_use]
pub fn svc_cache_of(raw: Option<Value>) -> SvcCache {
    if let Some(Value::Object(cache)) = raw
        && cache.get("v").and_then(Value::as_f64) == Some(SERVICES_CACHE_V)
        && cache.get("items").is_some_and(Value::is_object)
    {
        return cache;
    }
    let mut empty = Map::new();
    empty.insert("v".to_owned(), num(SERVICES_CACHE_V));
    empty.insert("listed".to_owned(), json!(0));
    empty.insert("items".to_owned(), json!({}));
    empty
}

/// `cache[key]` as an object, made when it is not there.
fn object_mut<'a>(cache: &'a mut SvcCache, key: &str) -> Option<&'a mut Map<String, Value>> {
    let slot = cache.entry(key.to_owned()).or_insert(Value::Null);
    if !slot.is_object() {
        *slot = json!({});
    }
    slot.as_object_mut()
}

fn entry<'a>(cache: &'a SvcCache, path: &str) -> Option<&'a Value> {
    cache.get("items").and_then(|items| items.get(path))
}

/// Tonight's repair pages to read: never read first, then the stalest past the rotation; at most `cap`.
#[must_use]
pub fn services_to_read(listed: &[String], cache: &SvcCache, now: f64, cap: usize) -> Vec<String> {
    // A time this service cannot read is the oldest of all, so its page is read first and its record made good. (JavaScript's
    // sort takes NaN for equal, which orders nothing: Rust's may panic at that.)
    let at = |path: &str| {
        let text = entry(cache, path).and_then(|e| e.get("at"));
        text.and_then(Value::as_str)
            .and_then(|t| js_compat::date::parse(t).ok())
            .filter(|t| !t.is_nan())
            .unwrap_or(f64::NEG_INFINITY)
    };
    let mut stale: Vec<(f64, &String)> = listed
        .iter()
        .filter(|p| entry(cache, p).is_some())
        .map(|p| (at(p), p))
        .filter(|(t, _)| {
            let fresh = now - t <= ROTATE_AFTER_MS;
            !fresh
        })
        .collect();
    stale.sort_by(|a, b| a.0.total_cmp(&b.0));
    listed
        .iter()
        .filter(|p| entry(cache, p).is_none())
        .chain(stale.into_iter().map(|(_, p)| p))
        .take(cap)
        .cloned()
        .collect()
}

/// One repair's two pages → its cache entry, or why it cannot be placed.
#[must_use]
pub fn service_entry(vi: Option<&HagaPageRead>, en: Option<&HagaPageRead>, at: &str) -> Value {
    let Some(vi) = vi else {
        return json!({ "at": at, "refused": "no page" });
    };
    if vi.kind != HagaPageKind::Service {
        return json!({ "at": at, "refused": format!("filed as {}", vi.kind.as_str()) });
    }
    let Some(en) = en else {
        return json!({ "at": at, "refused": "no English page" });
    };
    json!({
        "at": at,
        "titleVi": vi.page.title,
        "titleEn": en.page.title,
        "introVi": vi.page.intro,
        "introEn": en.page.intro,
        "image": vi.page.image,
        "crumbsVi": vi.page.crumbs,
    })
}

fn same_day(a: Option<&str>, b: &str) -> bool {
    let Some(a) = a else { return false };
    let shape = |(i, c): (usize, u8)| match i {
        4 | 7 => c == b'-',
        10 => c == b'T',
        _ => c.is_ascii_digit(),
    };
    a.len() >= 11 && a.bytes().take(11).enumerate().all(shape) && a.get(..10) == b.get(..10)
}

/// A repair page that did not answer tonight: `(set aside, nights)`.
pub fn service_failed(cache: &mut SvcCache, path: &str, why: &str, at: &str) -> (bool, f64) {
    if let Some(items) = object_mut(cache, "items")
        && let Some(cached) = items.get_mut(path)
    {
        if let Some(cached) = cached.as_object_mut()
            && cached.contains_key("refused")
        {
            cached.insert("at".to_owned(), json!(at));
        }
        return (false, 0.0);
    }
    let previous = object_mut(cache, "fails").and_then(|fails| fails.get(path).cloned());
    let before = previous
        .as_ref()
        .and_then(|p| p.get("nights"))
        .and_then(Value::as_f64);
    if let Some(p) = &previous
        && same_day(p.get("at").and_then(Value::as_str), at)
    {
        return (false, before.unwrap_or(0.0));
    }
    let nights = before.unwrap_or(0.0) + 1.0;
    if nights >= SERVICE_FAIL_NIGHTS {
        if let Some(items) = object_mut(cache, "items") {
            let refused = format!("{why}, {} nights running", number::to_string(nights));
            items.insert(path.to_owned(), json!({ "at": at, "refused": refused }));
        }
        if let Some(fails) = object_mut(cache, "fails") {
            fails.shift_remove(path);
        }
        return (true, nights);
    }
    if let Some(fails) = object_mut(cache, "fails") {
        fails.insert(
            path.to_owned(),
            json!({ "nights": num(nights), "why": why, "at": at }),
        );
    }
    (false, nights)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stall {
    pub nights: f64,
    pub waiting: f64,
    pub at: String,
}

impl Stall {
    fn to_json(&self) -> Value {
        json!({ "nights": num(self.nights), "waiting": num(self.waiting), "at": self.at })
    }
}

/// The tables' stall count.
#[must_use]
pub fn stall_of(previous: Option<&Value>, waiting: f64, at: &str) -> Stall {
    let field = |key: &str| previous.and_then(|p| p.get(key));
    let was = field("waiting").and_then(Value::as_f64).unwrap_or(f64::NAN);
    let nights = field("nights").and_then(Value::as_f64).unwrap_or(0.0);
    let stuck = waiting > 0.0 && was > 0.0 && waiting >= was;
    let nights = if !stuck {
        0.0
    } else if same_day(field("at").and_then(Value::as_str), at) {
        nights
    } else {
        nights + 1.0
    };
    Stall {
        nights,
        waiting,
        at: at.to_owned(),
    }
}

/// A listed repair as the import's `HagaRecord`: tonight's list price, the rest from its cached pages.
#[must_use]
pub fn service_record(item: &HagaListItem, cached: &Value) -> HagaRecord {
    let text = |key: &str| cached.get(key).and_then(Value::as_str).map(str::to_owned);
    let page = |title: &str, intro: &str, crumbs: Vec<String>| HagaPage {
        title: text(title),
        sku: None,
        price: item.price,
        stock: None,
        intro: text(intro),
        image: text("image"),
        gallery: Vec::new(),
        crumbs,
        description: None,
    };
    let crumbs = cached.get("crumbsVi").and_then(Value::as_array);
    let crumbs = crumbs
        .map(|c| c.iter().filter_map(Value::as_str).map(str::to_owned))
        .map(Iterator::collect)
        .unwrap_or_default();
    HagaRecord {
        slug: item.path.strip_prefix('/').unwrap_or(&item.path).to_owned(),
        url: format!("{HAGA_SITE}{}", item.path),
        kind: "service",
        list_name: item.name.clone(),
        list_prices: truthy(item.price).into_iter().collect(),
        vi: Some(page("titleVi", "introVi", crumbs)),
        en: Some(page("titleEn", "introEn", Vec::new())),
    }
}

// ─── a repair listing's dated lines: the sentence and the table ────────────────────────────────

const TABLE_HEAD_EN: &str = "# Prices by model\n";
const TABLE_HEAD_VI: &str = "# Giá theo từng đời máy\n";

static READ_LINE_EN: LazyLock<Option<regress::Regex>> = LazyLock::new(|| {
    regex(
        r"Prices as HAGA publishes them \(read ([^)]+)\)\. HAGA checks the device first, free, and confirms the price before any work\.",
        "",
    )
});
static READ_LINE_VI: LazyLock<Option<regress::Regex>> = LazyLock::new(|| {
    regex(
        r"Giá theo bảng giá HAGA công bố \(cập nhật ([^)]+)\)\. HAGA kiểm tra máy miễn phí và báo giá trước khi sửa\.",
        "",
    )
});

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupLines {
    pub read_line: String,
    pub read: String,
    pub table: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupSection {
    pub en: GroupLines,
    pub vi: GroupLines,
    pub read: HagaReadText,
}

/// [`HagaRead`] that can be compared.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HagaReadText {
    pub en: String,
    pub vi: String,
}

/// HAGA's dated sentence (once) and table (header once, and the `- ` lines after it) in one language.
#[must_use]
pub fn group_lines(text: &str, lang: Lang) -> Option<GroupLines> {
    let (re, head) = match lang {
        Lang::En => (&READ_LINE_EN, TABLE_HEAD_EN),
        Lang::Vi => (&READ_LINE_VI, TABLE_HEAD_VI),
    };
    let mut reads = re.as_ref()?.find_iter(text);
    let found = reads.next()?;
    if reads.next().is_some() {
        return None;
    }
    let at = text.find(head)?;
    // The header cannot overlap itself, so a second one starts after the first.
    if text[at + 1..].contains(head) {
        return None;
    }
    let lines: Vec<&str> = text[at + head.len()..]
        .split('\n')
        .take_while(|l| l.starts_with("- "))
        .collect();
    if lines.is_empty() {
        return None;
    }
    Some(GroupLines {
        read_line: text[found.range()].to_owned(),
        read: text[found.group(1)?].to_owned(),
        table: format!("{head}{}", lines.join("\n")),
    })
}

#[must_use]
pub fn group_section(description: &str, description_vi: Option<&str>) -> Option<GroupSection> {
    let en = group_lines(description, Lang::En)?;
    let vi = group_lines(description_vi?, Lang::Vi)?;
    let read = HagaReadText {
        en: en.read.clone(),
        vi: vi.read.clone(),
    };
    Some(GroupSection { en, vi, read })
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The record of a repair listing's dated lines.
#[must_use]
pub fn section_sha(s: &GroupSection) -> String {
    let joined = [&s.en.read_line, &s.en.table, &s.vi.read_line, &s.vi.table]
        .map(String::as_str)
        .join("\u{0}");
    let mut sha = hex(&Sha256::digest(joined.as_bytes()));
    sha.truncate(24);
    sha
}

/// A repair listing's texts with only its dated lines swapped, each found exactly once.
pub fn swap_section(
    description: &str,
    description_vi: Option<&str>,
    current: &GroupSection,
    next: &GroupSection,
) -> Result<Texts, String> {
    let swap = |text: &str, c: &GroupLines, n: &GroupLines, code: &str| {
        if text.matches(&c.read_line).count() != 1 || text.matches(&c.table).count() != 1 {
            return Err(format!(
                "HAGA's dated lines ({code}) are not in the text exactly once"
            ));
        }
        let out = text
            .replacen(&c.read_line, &n.read_line, 1)
            .replacen(&c.table, &n.table, 1);
        if utf16_len(&out) > DESCRIPTION_MAX {
            return Err("over 5,000 characters".to_owned());
        }
        Ok(out)
    };
    Ok(Texts {
        description: swap(description, &current.en, &next.en, "en")?,
        description_vi: swap(description_vi.unwrap_or(""), &current.vi, &next.vi, "vi")?,
    })
}

/// Lines in a group's English table.
#[must_use]
pub fn table_lines(description: &str) -> usize {
    let after = description.split(TABLE_HEAD_EN).nth(1).unwrap_or("");
    after.split('\n').filter(|l| l.starts_with("- ")).count()
}

/// `^part (\d+) of (\d+)$` and `^phần (\d+)/(\d+)$`.
fn numbered<'a>(text: &'a str, before: &str, between: &str) -> Option<(&'a str, &'a str)> {
    let (a, b) = text.strip_prefix(before)?.split_once(between)?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    (digits(a) && digits(b)).then_some((a, b))
}

/// The title is eno's, so a split may rename it.
#[must_use]
pub fn eno_title(
    title: &str,
    title_vi: Option<&str>,
    description: &str,
    group: &HagaServiceGroup,
) -> bool {
    let inner = |t: Option<&str>, lang: &str| {
        let base = group.title.get(lang).and_then(Value::as_str)?;
        let t = t?;
        if t == base {
            return Some(String::new());
        }
        let rest = t.strip_prefix(base)?.strip_prefix(" (")?;
        rest.strip_suffix(')').map(str::to_owned)
    };
    let (Some(en), Some(vi)) = (inner(Some(title), "en"), inner(title_vi, "vi")) else {
        return false;
    };
    if en.is_empty() || vi.is_empty() {
        return en == vi;
    }
    let part = numbered(&en, "part ", " of ");
    let phan = numbered(&vi, "phần ", "/");
    if part.is_some() || phan.is_some() {
        return part.is_some() && part == phan;
    }
    if en != vi {
        return false;
    }
    let table = group_lines(description, Lang::En).map(|l| l.table);
    let lines: Vec<&str> = table.iter().flat_map(|t| t.split('\n').skip(1)).collect();
    en.split(" – ").all(|model| {
        let start = format!("- {model} ");
        !trim(model).is_empty() && lines.iter().any(|l| l.starts_with(&start))
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct GroupData {
    pub description: String,
    pub description_vi: String,
    pub price: f64,
    pub title: Option<String>,
    pub title_vi: Option<String>,
    pub search_text: Option<String>,
}

#[derive(Clone, Debug)]
pub enum Act {
    Same {
        row: HagaRow,
        record: Option<String>,
    },
    Write {
        row: HagaRow,
        data: GroupData,
        record: String,
        lines: usize,
    },
    Hold {
        row: Option<HagaRow>,
        why: String,
    },
    Create {
        plan: HagaPlan,
        record: String,
        lines: usize,
    },
}

#[derive(Clone, Debug)]
pub struct GroupAction {
    pub key: String,
    pub part: f64,
    pub act: Act,
}

impl GroupAction {
    fn to_json(&self) -> Value {
        let mut out = Map::new();
        let mut put = |key: &str, value: Value| out.insert(key.to_owned(), value);
        put("key", json!(self.key));
        put("part", num(self.part));
        match &self.act {
            Act::Same { row, .. } => {
                put("act", json!("same"));
                put("externalId", json!(row.external_id));
            }
            Act::Write {
                row, data, lines, ..
            } => {
                put("act", json!("write"));
                put("externalId", json!(row.external_id));
                put("lines", json!(lines));
                put("price", num(data.price));
                if let Some(title) = data.title.as_deref().filter(|t| !t.is_empty()) {
                    put("title", json!(title));
                }
            }
            Act::Hold { row, why } => {
                put("act", json!("hold"));
                if let Some(row) = row {
                    put("externalId", json!(row.external_id));
                }
                put("why", json!(why));
            }
            Act::Create { plan, lines, .. } => {
                put("act", json!("create"));
                put("lines", json!(lines));
                put("externalId", json!(plan.row.external_id));
                put("price", num(plan.row.price));
                put("title", json!(plan.row.title));
            }
        }
        Value::Object(out)
    }
}

#[derive(Clone, Debug)]
pub enum Groups {
    Waiting(usize),
    Planned {
        actions: Vec<GroupAction>,
        /// `(slug, reason)`
        refused: Vec<(String, String)>,
        parts: Vec<(String, usize)>,
    },
}

/// Every repair group against HAGA's list and the page cache.
pub fn plan_groups<R: HagaRules>(
    rules: &R,
    rows: &[HagaRow],
    items: &[HagaListItem],
    cache: &SvcCache,
    read: &HagaRead,
    tables: &Map<String, Value>,
) -> Groups {
    let priced: Vec<&HagaListItem> = items.iter().filter(|i| i.price.is_some()).collect();
    let waiting = priced
        .iter()
        .filter(|i| entry(cache, &i.path).is_none())
        .count();
    if waiting != 0 {
        return Groups::Waiting(waiting);
    }
    let records: Vec<HagaRecord> = priced
        .iter()
        .filter_map(|i| {
            let cached = entry(cache, &i.path)?;
            cached
                .get("refused")
                .is_none()
                .then(|| service_record(i, cached))
        })
        .collect();
    let (groups, refused) = rules.group_services(&records);
    let mut actions: Vec<GroupAction> = Vec::new();
    let mut parts = Vec::new();
    let all = rules.service_groups();
    for group in all {
        let mut mine: Vec<(f64, &HagaRow)> = rows
            .iter()
            .filter_map(|r| {
                let (key, part) = group_part_of(all, &r.external_id)?;
                (key == group.key).then_some((part, r))
            })
            .collect();
        mine.sort_by(|a, b| a.0.total_cmp(&b.0));
        let hold = |actions: &mut Vec<GroupAction>, row: Option<&HagaRow>, why: String| {
            let part = row.and_then(|r| group_part_of(all, &r.external_id));
            actions.push(GroupAction {
                key: group.key.clone(),
                part: part.map_or(1.0, |(_, part)| part),
                act: Act::Hold {
                    row: row.cloned(),
                    why,
                },
            });
        };
        let its: &[ServiceItem] = groups
            .iter()
            .find(|(key, _)| *key == group.key)
            .map_or(&[], |(_, items)| items);
        // A repair group is never sold: one HAGA no longer offers is held for a person.
        if its.is_empty() {
            for (_, row) in &mine {
                hold(
                    &mut actions,
                    Some(row),
                    "HAGA lists no repair for it tonight".to_owned(),
                );
            }
            continue;
        }
        let min_parts = mine
            .iter()
            .fold(1.0, |most: f64, (part, _)| most.max(*part));
        let split = match rules.map_service_parts(group, its, read, min_parts) {
            Ok(split) => split,
            Err(refusal) => {
                let why = format!("{}: {}", refusal.reason, refusal.detail);
                if mine.is_empty() {
                    hold(&mut actions, None, why);
                } else {
                    for (_, row) in &mine {
                        hold(&mut actions, Some(row), why.clone());
                    }
                }
                continue;
            }
        };
        parts.push((group.key.clone(), split.len()));
        let from = actions.len();
        let before: usize = mine
            .iter()
            .filter(|(_, r)| r.status == "active")
            .map(|(_, r)| table_lines(&r.description))
            .sum();
        #[allow(clippy::cast_precision_loss)]
        if (its.len() as f64) < before as f64 * (1.0 - GROUP_SHRINK_MAX) {
            for (_, row) in &mine {
                let why = format!("its tables would fall from {before} to {} lines", its.len());
                hold(&mut actions, Some(row), why);
            }
            continue;
        }
        for p in &split {
            let ext = format!("{HAGA_EXTERNAL_PREFIX}service-{}", p.key);
            let row = mine.iter().map(|(_, r)| *r).find(|r| r.external_id == ext);
            let plan = &p.plan.row;
            // The builder's own text always carries its dated lines.
            let Some(next) = group_section(&plan.description, Some(&plan.description_vi)) else {
                let why = "tonight's text carries no dated price lines".to_owned();
                hold(&mut actions, row, why);
                continue;
            };
            let mut push = |act: Act| {
                actions.push(GroupAction {
                    key: group.key.clone(),
                    part: p.part,
                    act,
                });
            };
            let Some(row) = row else {
                push(Act::Create {
                    plan: p.plan.clone(),
                    record: section_sha(&next),
                    lines: p.items.len(),
                });
                continue;
            };
            if row.status != "active" {
                hold(
                    &mut actions,
                    Some(row),
                    format!("the listing is {}", row.status),
                );
                continue;
            }
            let Some(current) = group_section(&row.description, row.description_vi.as_deref())
            else {
                let why =
                    "HAGA's dated price lines are not in its text verbatim (changed by staff?)";
                hold(&mut actions, Some(row), why.to_owned());
                continue;
            };
            let sha = section_sha(&current);
            // The table HAGA's repairs rebuild on the row's own day.
            let on_its_day = HagaServiceGroup {
                key: p.key.clone(),
                title: p.title.clone(),
                ..group.clone()
            };
            let its_read = HagaRead {
                en: current.read.en.clone(),
                vi: current.read.vi.clone(),
            };
            let rebuilt = rules
                .map_service_group(&on_its_day, &p.items, &its_read)
                .ok()
                .and_then(|plan| {
                    group_section(&plan.row.description, Some(&plan.row.description_vi))
                })
                .is_some_and(|section| section_sha(&section) == sha);
            let titled = eno_title(&row.title, row.title_vi.as_deref(), &row.description, group);
            let retitle = titled
                && (row.title != plan.title || row.title_vi.as_deref() != Some(&plan.title_vi));
            let imported = rules.import_table(&ext[HAGA_EXTERNAL_PREFIX.len()..]);
            let kept = tables.get(&row.id);
            let recorded = match kept {
                Some(kept) => kept.as_str() == Some(&sha),
                None => imported.as_deref() == Some(&sha),
            };
            if rebuilt && row.price == plan.price && !retitle {
                let has = kept.and_then(Value::as_str) == Some(&sha);
                let mut push = |act: Act| {
                    actions.push(GroupAction {
                        key: group.key.clone(),
                        part: p.part,
                        act,
                    });
                };
                push(Act::Same {
                    row: row.clone(),
                    record: (!has).then_some(sha),
                });
                continue;
            }
            // Only HAGA's dated lines move, and only when they are exactly eno's.
            if !recorded && !rebuilt {
                let imported_day = imported.as_deref().is_some_and(|t| !t.is_empty())
                    && current.read.en == HAGA_IMPORT_DAY_EN;
                let why = if kept.is_some() {
                    "HAGA's price table in it was changed since eno wrote it: staff to check"
                } else if imported_day {
                    "HAGA's price table in it was changed since the import: staff to check"
                } else {
                    "eno has no record of its price table (restore tableRecords) and it no longer matches HAGA's: staff to check"
                };
                hold(&mut actions, Some(row), why.to_owned());
                continue;
            }
            let swapped = swap_section(
                &row.description,
                row.description_vi.as_deref(),
                &current,
                &next,
            );
            match swapped {
                Err(why) => hold(&mut actions, Some(row), why),
                Ok(texts) => actions.push(GroupAction {
                    key: group.key.clone(),
                    part: p.part,
                    act: Act::Write {
                        row: row.clone(),
                        record: section_sha(&next),
                        lines: p.items.len(),
                        data: GroupData {
                            description: texts.description,
                            description_vi: texts.description_vi,
                            price: plan.price,
                            title: retitle.then(|| plan.title.clone()),
                            title_vi: retitle.then(|| plan.title_vi.clone()),
                            search_text: titled.then(|| plan.search_text.clone()),
                        },
                    },
                }),
            }
        }
        // A part with no line left is held as it is: staff decide.
        for (_, row) in &mine {
            let in_split = split
                .iter()
                .any(|p| row.external_id == format!("{HAGA_EXTERNAL_PREFIX}service-{}", p.key));
            if !in_split {
                let why = format!(
                    "no line left for it: HAGA lists {} repair(s) for {} listing(s)",
                    its.len(),
                    split.len()
                );
                hold(&mut actions, Some(row), why);
            }
        }
        // The group moves as one: a part held for staff holds every write and create of it.
        let held = actions[from..].iter().find_map(|a| match &a.act {
            Act::Hold { why, .. } => Some((a.part, why.clone())),
            _ => None,
        });
        if let Some((part, why)) = held {
            let why = format!(
                "waits: part {} of this group is held ({why})",
                number::to_string(part)
            );
            for action in &mut actions[from..] {
                let row = match &action.act {
                    Act::Write { row, .. } => Some(row.clone()),
                    Act::Create { .. } => None,
                    Act::Same { .. } | Act::Hold { .. } => continue,
                };
                action.act = Act::Hold {
                    row,
                    why: why.clone(),
                };
            }
        }
    }
    Groups::Planned {
        actions,
        refused,
        parts,
    }
}

// ─── the night ──────────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq)]
pub struct HagaSyncResult {
    pub ok: bool,
    pub apply: bool,
    pub status: u16,
    /// The answer, keys in the order the TypeScript writes them.
    pub body: Value,
}

struct Counting<'a, E> {
    effects: &'a E,
    requests: AtomicU64,
}

impl<E: HagaEffects> HagaFetch for Counting<'_, E> {
    async fn fetch(&self, url: &str, post_body: Option<String>) -> Result<HagaResponse, String> {
        self.requests.fetch_add(1, Ordering::Relaxed);
        self.effects.fetch(url, post_body).await
    }
}

impl<E> Counting<'_, E> {
    fn requests(&self) -> u64 {
        self.requests.load(Ordering::Relaxed)
    }
}

struct PageAnswer {
    status: u16,
    page: Option<HagaPageRead>,
    moved_away: bool,
}

/// One page, a pause first. Any fault is "nothing answered".
async fn page<E: HagaEffects>(get: &Counting<'_, E>, url: &str, pace_ms: u64) -> PageAnswer {
    const NOTHING: PageAnswer = PageAnswer {
        status: 0,
        page: None,
        moved_away: false,
    };
    get.effects.sleep(pace_ms).await;
    let Ok(answer) = get.fetch(url, None).await else {
        return NOTHING;
    };
    let mut moved_away = false;
    if answer.status == 200 && !answer.url.is_empty() {
        let (Ok(to), Ok(from)) = (Url::parse(&answer.url), Url::parse(url)) else {
            return NOTHING;
        };
        moved_away = to.path() != from.path();
    }
    PageAnswer {
        status: answer.status,
        page: (answer.status == 200)
            .then(|| parse_haga_page(&answer.text))
            .flatten(),
        moved_away,
    }
}

/// The page's English twin; `definite` false when it did not answer.
async fn english<E: HagaEffects, R: HagaRules>(
    rules: &R,
    get: &Counting<'_, E>,
    vi: &HagaPageRead,
    pace_ms: u64,
) -> (Option<HagaPageRead>, bool) {
    let url = vi
        .en_url
        .as_deref()
        .filter(|u| !u.is_empty())
        .and_then(|u| Url::parse(u).ok());
    let Some(url) = url else {
        return (None, true);
    };
    if url.scheme() != "https" || !rules.source_url_ok(HAGA_HANDLE, url.as_str()) {
        return (None, true);
    }
    // A page HAGA has not translated yet points its English link at the English home page: no twin.
    if !matches(&EN_PATH, url.path()) {
        return (None, true);
    }
    let answer = page(get, url.as_str(), pace_ms).await;
    let definite = matches!(answer.status, 200 | 404 | 410);
    (answer.page.filter(|_| !answer.moved_away), definite)
}

struct Draft {
    plan: HagaPlan,
    photos: Vec<Vec<u8>>,
    record: Option<String>,
}

fn sha1(body: &[u8]) -> String {
    hex(&Sha1::digest(body))
}

fn photo_ok(verdict: &str) -> bool {
    !matches!(verdict, "undecodable" | "tooSmall" | "fetchFailed")
}

/// The verdict on a photo that was asked for.
async fn verdict_of<E: HagaEffects>(effects: &E, body: Option<&[u8]>) -> Result<String, String> {
    match body {
        Some(body) => effects.photo_verdict(body).await,
        None => Ok("fetchFailed".to_owned()),
    }
}

#[derive(Default)]
struct Journal(Vec<Map<String, Value>>);

impl Journal {
    /// Logged before the write is made.
    fn note<E: HagaEffects>(
        &mut self,
        effects: &E,
        op: &str,
        id: Option<&str>,
        external_id: &str,
        before: Option<Value>,
        after: Value,
    ) -> usize {
        let mut e = Map::new();
        e.insert("op".to_owned(), json!(op));
        if let Some(id) = id {
            e.insert("id".to_owned(), json!(id));
        }
        e.insert("externalId".to_owned(), json!(external_id));
        if let Some(before) = before {
            e.insert("before".to_owned(), before);
        }
        e.insert("after".to_owned(), after);
        let line = js_compat::json::stringify(&e).unwrap_or_default();
        effects.log(&format!("journal {line}"));
        self.0.push(e);
        self.0.len() - 1
    }

    fn settle<E: HagaEffects>(&mut self, effects: &E, at: usize, applied: bool) {
        let Some(e) = self.0.get_mut(at) else { return };
        e.insert("applied".to_owned(), json!(applied));
        let text = |key: &str| e.get(key).and_then(Value::as_str);
        let end = if applied {
            "applied"
        } else {
            "not applied — the row changed meanwhile"
        };
        effects.log(&format!(
            "journal {} {}: {end}",
            text("op").unwrap_or(""),
            text("id").or_else(|| text("externalId")).unwrap_or("")
        ));
    }
}

#[derive(Default)]
struct Tally {
    sold: u64,
    priced: u64,
    revived: u64,
    created: u64,
    groups_written: u64,
}

/// What one night's writes leave behind.
#[derive(Default)]
struct Written {
    journal: Journal,
    touched: Vec<String>,
    created_ext: HashSet<String>,
    write_errors: u64,
    tally: Tally,
}

impl Written {
    /// `attempt`: a failed write is counted and logged, and the night goes on.
    fn attempt<E: HagaEffects>(&mut self, effects: &E, what: &str, done: Result<(), String>) {
        if let Err(message) = done {
            self.write_errors += 1;
            effects.log(&format!("write failed ({what}): {message}"));
        }
    }

    fn lost<E: HagaEffects>(&mut self, effects: &E, what: &str, done: Result<(), String>) {
        if let Err(message) = done {
            self.write_errors += 1;
            effects.log(&format!("{what}: {message}"));
        }
    }
}

/// The night, with the numbers of `HAGA_SYNC`. An `Err` is a fault the TypeScript throws (the route answers 500).
pub async fn run_haga_sync<R: HagaRules, D: HagaDb, E: HagaEffects>(
    rules: &R,
    db: &D,
    effects: &E,
    apply: bool,
) -> Result<HagaSyncResult, String> {
    run_haga_sync_with(rules, db, effects, apply, HagaCaps::default()).await
}

/// [`run_haga_sync`] with other caps.
pub async fn run_haga_sync_with<R: HagaRules, D: HagaDb, E: HagaEffects>(
    rules: &R,
    db: &D,
    effects: &E,
    apply: bool,
    caps: HagaCaps,
) -> Result<HagaSyncResult, String> {
    let t0 = effects.now();
    let now_iso = js_compat::date::to_iso_string(t0).ok_or("Invalid time value")?;
    let read = rules.read_on(t0);
    if apply && !effects.kv_lock(KV_LOCK, &now_iso, LOCK_TTL_S).await? {
        let body = json!({ "ok": true, "apply": apply, "skipped": "another run holds the lock" });
        return Ok(HagaSyncResult {
            ok: true,
            apply,
            status: 200,
            body,
        });
    }
    let night = Night {
        rules,
        db,
        effects,
        get: Counting {
            effects,
            requests: AtomicU64::new(0),
        },
        apply,
        caps,
        t0,
        now_iso,
        read,
    };
    let result = night.run().await;
    // A lock that could not be released expires on its own.
    if apply && let Err(message) = effects.kv_del(KV_LOCK).await {
        effects.log(&format!("lock not released (expires in 30 min): {message}"));
    }
    result
}

struct Night<'a, R, D, E> {
    rules: &'a R,
    db: &'a D,
    effects: &'a E,
    get: Counting<'a, E>,
    apply: bool,
    caps: HagaCaps,
    t0: f64,
    now_iso: String,
    read: HagaRead,
}

impl<R: HagaRules, D: HagaDb, E: HagaEffects> Night<'_, R, D, E> {
    fn in_budget(&self) -> bool {
        self.effects.now() - self.t0 < READ_BUDGET_MS
    }

    fn elapsed(&self) -> Value {
        num(self.effects.now() - self.t0)
    }

    fn red(&self, why: &str, gone: Option<Vec<String>>) -> HagaSyncResult {
        self.effects.log(&format!("RED — nothing written: {why}"));
        let mut body = Map::new();
        let mut put = |key: &str, value: Value| body.insert(key.to_owned(), value);
        put("ok", json!(false));
        put("apply", json!(self.apply));
        put("red", json!(why));
        put("wrote", json!(0));
        put("requests", json!(self.get.requests()));
        put("elapsedMs", self.elapsed());
        if let Some(gone) = gone {
            put("gone", json!(gone));
        }
        HagaSyncResult {
            ok: false,
            apply: self.apply,
            status: 502,
            body: Value::Object(body),
        }
    }

    async fn run(&self) -> Result<HagaSyncResult, String> {
        let Self {
            rules,
            db,
            effects,
            apply,
            caps,
            t0,
            ref read,
            ref now_iso,
            ..
        } = *self;
        let pace = caps.pace_ms;

        // ── the storefront: HAGA's own, eno-held, official ──
        let seller_id = db.handle_seller_id(HAGA_HANDLE).await?;
        let seller = match seller_id.filter(|id| !id.is_empty()) {
            Some(id) => db.seller(&id).await?,
            None => None,
        };
        let refusal = rules.seller_refusal(seller.as_ref());
        let seller = match (refusal, seller) {
            (Some(why), _) if !why.is_empty() => return Ok(self.red(&why, None)),
            (_, Some(seller)) => seller,
            _ => return Ok(self.red("no storefront", None)),
        };
        let rows = db.rows(&seller.id).await?;

        // ── the two lists, whole, or nothing ──
        let walk_pace = Duration::from_millis(pace);
        let used_walk = walk_haga_list(HAGA_SITE, HAGA_LIST_USED, &self.get, walk_pace).await;
        if let Some(why) = &used_walk.why {
            return Ok(self.red(&format!("incomplete read: {why}"), None));
        }
        effects.sleep(pace).await;
        let svc_walk = walk_haga_list(HAGA_SITE, HAGA_LIST_SERVICE, &self.get, walk_pace).await;
        if let Some(why) = &svc_walk.why {
            return Ok(self.red(&format!("incomplete read: {why}"), None));
        }
        let groups_known = rules.service_groups();
        let used = plan_used(groups_known, &rows, &used_walk.items);
        if let Some(why) = used_refusal(rules, &used) {
            let gone = used.gone.iter().map(|r| r.external_id.clone()).collect();
            return Ok(self.red(&why, Some(gone)));
        }
        let mut cache = svc_cache_of(effects.kv_get(KV_SERVICES).await?);
        let svc_items: Vec<HagaListItem> = svc_walk
            .items
            .iter()
            .filter(|i| matches(&REPAIR_PATH, &i.path))
            .cloned()
            .collect();
        let svc_priced: Vec<String> = svc_items
            .iter()
            .filter(|i| i.price.is_some())
            .map(|i| i.path.clone())
            .collect();
        let listed = cache.get("listed").and_then(Value::as_f64);
        #[allow(clippy::cast_precision_loss)]
        if let Some(listed) = listed
            && listed >= MIN_ROWS as f64
            && (svc_priced.len() as f64) < listed * MIN_FRACTION
        {
            let why = format!(
                "the repair list shrank from {} to {} priced repairs",
                number::to_string(listed),
                svc_priced.len()
            );
            return Ok(self.red(&why, None));
        }
        let mut tables = match effects.kv_get(KV_TABLES).await? {
            Some(Value::Object(tables)) => tables,
            _ => Map::new(),
        };

        // ── a missing device is sold only on its own page's word ──
        let mut gone_sold: Vec<HagaRow> = Vec::new();
        let mut gone_unconfirmed: Vec<Value> = Vec::new();
        for row in &used.gone {
            let mut unconfirmed = |why: String| {
                gone_unconfirmed.push(json!({ "externalId": row.external_id, "why": why }));
            };
            if !self.in_budget() {
                unconfirmed("out of time".to_owned());
                continue;
            }
            let url = format!("{HAGA_SITE}{}", used_path_of(&row.external_id));
            let r = page(&self.get, &url, pace).await;
            let kind = r.page.as_ref().map(|p| p.kind);
            match gone_verdict(r.status, kind, r.moved_away) {
                GoneVerdict::Gone => gone_sold.push(row.clone()),
                GoneVerdict::Live => {
                    unconfirmed("its page is still filed as a used product".to_owned());
                }
                GoneVerdict::Unknown => unconfirmed(if r.status != 200 {
                    format!("its page answered {}", r.status)
                } else if let Some(kind) = kind {
                    format!("its page is filed as {}", kind.as_str())
                } else {
                    "its page did not read".to_owned()
                }),
            }
        }

        // ── new devices: their two pages and their photo, up to the night's cap ──
        let mut drafts: Vec<Draft> = Vec::new();
        let mut refused_new: Vec<Value> = Vec::new();
        let mut deferred: u64 = 0;
        for item in &used.fresh {
            if drafts.len() >= caps.create_cap || !self.in_budget() {
                deferred += 1;
                continue;
            }
            let mut refuse = |why: String| {
                refused_new.push(json!({ "path": item.path, "why": why }));
            };
            let url = format!("{HAGA_SITE}{}", item.path);
            let vi = page(&self.get, &url, pace).await;
            let usable = vi.page.as_ref().filter(|p| {
                !vi.moved_away
                    && !matches!(p.kind, HagaPageKind::Discontinued | HagaPageKind::Service)
            });
            let Some(vi_page) = usable else {
                refuse(match &vi.page {
                    Some(p) => format!("filed as {}", p.kind.as_str()),
                    None => format!("page answered {}", vi.status),
                });
                continue;
            };
            if vi_page.page.price != item.price {
                let show = |p: Option<f64>| p.map_or("null".to_owned(), number::to_string);
                refuse(format!(
                    "page price {} ≠ list price {}",
                    show(vi_page.page.price),
                    show(item.price)
                ));
                continue;
            }
            let en = english(rules, &self.get, vi_page, pace).await.0;
            let record = HagaRecord {
                slug: item.path.get(1..).unwrap_or("").to_owned(),
                url,
                kind: "used",
                list_name: item.name.clone(),
                list_prices: item.price.into_iter().collect(),
                vi: Some(vi_page.page.clone()),
                en: en.map(|p| p.page),
            };
            let plan = match rules.map_used(&record, read) {
                Ok(plan) => plan,
                Err(r) => {
                    refuse(format!("{}: {}", r.reason, r.detail));
                    continue;
                }
            };
            let Some(cover) = plan.images.first().and_then(|i| haga_url(i)) else {
                refuse("photo not on HAGA's site".to_owned());
                continue;
            };
            effects.sleep(pace).await;
            let body = effects.get_bytes(&cover).await.unwrap_or(None);
            self.get.requests.fetch_add(1, Ordering::Relaxed);
            let verdict = verdict_of(effects, body.as_deref()).await?;
            match body {
                Some(body) if photo_ok(&verdict) => drafts.push(Draft {
                    plan,
                    photos: vec![body],
                    record: None,
                }),
                _ => refuse(format!("photo {verdict}")),
            }
        }

        // ── repair pages into the cache, then the groups ──
        let (mut svc_read, mut svc_tried) = (0_u64, 0_u64);
        let mut set_aside: Vec<Value> = Vec::new();
        for path in services_to_read(&svc_priced, &cache, t0, SERVICE_READ_CAP) {
            if !self.in_budget() {
                break;
            }
            svc_tried += 1;
            // Every path here passed the repair regex, so it is on HAGA's site.
            let url = haga_url(&path).unwrap_or_else(|| format!("{HAGA_SITE}{path}"));
            let vi = page(&self.get, &url, pace).await;
            let service = vi
                .page
                .as_ref()
                .filter(|p| vi.status == 200 && !vi.moved_away && p.kind == HagaPageKind::Service);
            let (en, definite) = match service {
                Some(p) => english(rules, &self.get, p, pace).await,
                None => (None, true),
            };
            let failed = if !matches!(vi.status, 200 | 404 | 410) {
                Some(if vi.status == 0 {
                    "answered nothing".to_owned()
                } else {
                    format!("answered {}", vi.status)
                })
            } else {
                (!definite).then(|| "its English page did not answer".to_owned())
            };
            if let Some(why) = failed {
                if service_failed(&mut cache, &path, &why, now_iso).0 {
                    set_aside.push(json!({ "path": path, "why": why }));
                }
                continue;
            }
            let vi_page = vi.page.as_ref().filter(|_| !vi.moved_away);
            let made = service_entry(vi_page, en.as_ref(), now_iso);
            if let Some(items) = object_mut(&mut cache, "items") {
                items.insert(path.clone(), made);
            }
            if let Some(fails) = cache.get_mut("fails").and_then(Value::as_object_mut) {
                fails.shift_remove(&path);
            }
            svc_read += 1;
        }
        let listed_now: HashSet<&str> = svc_items.iter().map(|i| i.path.as_str()).collect();
        for key in ["items", "fails"] {
            if let Some(map) = cache.get_mut(key).and_then(Value::as_object_mut) {
                map.retain(|path, _| listed_now.contains(path.as_str()));
            }
        }
        cache.insert("listed".to_owned(), json!(svc_priced.len()));
        let groups = plan_groups(rules, &rows, &svc_items, &cache, read, &tables);
        let (group_actions, group_refused, group_parts, waiting) = match groups {
            Groups::Waiting(waiting) => (Vec::new(), Vec::new(), None, waiting),
            Groups::Planned {
                actions,
                refused,
                parts,
            } => (actions, refused, Some(parts), 0),
        };
        #[allow(clippy::cast_precision_loss)]
        let stall = stall_of(cache.get("stall"), waiting as f64, now_iso);
        cache.insert("stall".to_owned(), stall.to_json());
        let stalled = (stall.nights != 0.0).then(|| {
            format!(
                "the repair tables have waited {} night(s) with no progress ({} repair pages unread{})",
                number::to_string(stall.nights),
                number::to_string(stall.waiting),
                if svc_tried == 0 {
                    "; tonight ran out of time before any"
                } else {
                    ""
                }
            )
        });

        // A new group's photos: its own HAGA images, distinct, the cover first.
        let mut group_drafts: Vec<Draft> = Vec::new();
        let mut group_deferred: HashSet<String> = HashSet::new();
        for action in &group_actions {
            let Act::Create { plan, record, .. } = &action.act else {
                continue;
            };
            // First claim on the night's cap.
            if group_drafts.len() >= caps.create_cap || !self.in_budget() {
                deferred += 1;
                group_deferred.insert(plan.row.external_id.clone());
                continue;
            }
            let mut photos: Vec<Vec<u8>> = Vec::new();
            let mut shas: HashSet<String> = HashSet::new();
            for (i, image) in plan.images.iter().enumerate() {
                let url = haga_url(image);
                let body = match &url {
                    Some(url) => {
                        effects.sleep(pace).await;
                        let body = effects.get_bytes(url).await.unwrap_or(None);
                        self.get.requests.fetch_add(1, Ordering::Relaxed);
                        body
                    }
                    None => None,
                };
                let verdict = verdict_of(effects, body.as_deref()).await?;
                match body {
                    Some(body) if photo_ok(&verdict) => {
                        if shas.insert(sha1(&body)) {
                            photos.push(body);
                        }
                    }
                    _ if i == 0 => break,
                    _ => {}
                }
            }
            if photos.is_empty() {
                refused_new.push(
                    json!({ "path": plan.row.external_id, "why": "the cover photo did not pass" }),
                );
            } else {
                group_drafts.push(Draft {
                    plan: plan.clone(),
                    photos,
                    record: Some(record.clone()),
                });
            }
        }

        // One cap for every create a night: the repair listings' share comes out of the devices'.
        while !drafts.is_empty() && drafts.len() + group_drafts.len() > caps.create_cap {
            drafts.pop();
            deferred += 1;
        }

        // ── a device HAGA lists again: back only if this job sold it, at a plausible price ──
        let sold_record = effects.kv_get(KV_SOLD).await?;
        let mut sold_by_job: IndexSet<String> = sold_record
            .as_ref()
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect();
        let mut revivable: Vec<(HagaRow, f64, Option<Texts>)> = Vec::new();
        let mut relisted_held: Vec<Value> = Vec::new();
        let held = |row: &HagaRow, to: f64, why: &str| json!({ "externalId": row.external_id, "from": num(row.price), "to": num(to), "why": why });
        for (row, to) in &used.relisted {
            let swap = (*to != row.price).then(|| swap_used_price(rules, row, *to, read));
            let why = if !sold_by_job.contains(&row.id) {
                Some("not sold by this job".to_owned())
            } else if !plausible(row.price, *to) {
                Some("the price moved by more than half".to_owned())
            } else {
                swap.as_ref().and_then(|s| s.as_ref().err().cloned())
            };
            match why {
                Some(why) => relisted_held.push(held(row, *to, &why)),
                None => revivable.push((row.clone(), *to, swap.and_then(Result::ok))),
            }
        }
        // ── prices: HAGA's dated line, verbatim, or nothing ──
        let mut price_moves: Vec<(HagaRow, f64, Texts)> = Vec::new();
        let mut price_held: Vec<Value> = used
            .price_held
            .iter()
            .map(|(row, to)| held(row, *to, "the price moved by more than half"))
            .collect();
        for (row, to) in &used.price {
            match swap_used_price(rules, row, *to, read) {
                Err(why) => price_held.push(held(row, *to, &why)),
                Ok(texts) => price_moves.push((row.clone(), *to, texts)),
            }
        }

        // ── the gate: creates and revives publish, so the owner must be allowed to ──
        let needs_gate = drafts.len() + group_drafts.len() + revivable.len() > 0;
        let gate_code = match seller.owner_id.as_deref().filter(|id| !id.is_empty()) {
            Some(owner) if needs_gate => effects.publish_decision(owner).await?,
            _ => None,
        };

        let mut w = Written::default();
        let mut writes_waiting: Vec<(String, &str, bool)> = Vec::new();
        let mut restock: Map<String, Value> = Map::new();
        let read_json = json!({ "en": read.en, "vi": read.vi });

        if apply {
            for row in &gone_sold {
                let at = w.journal.note(
                    effects,
                    "sold",
                    Some(&row.id),
                    &row.external_id,
                    Some(json!({ "status": "active" })),
                    json!({ "status": "sold" }),
                );
                let done = db.mark_sold(&row.id).await.map(|count| {
                    w.journal.settle(effects, at, count > 0);
                    if count > 0 {
                        w.tally.sold += 1;
                        w.touched.push(row.id.clone());
                        sold_by_job.insert(row.id.clone());
                    }
                });
                w.attempt(effects, &format!("sold {}", row.external_id), done);
            }
            for (row, to, text) in &price_moves {
                let at = w.journal.note(
                    effects,
                    "price",
                    Some(&row.id),
                    &row.external_id,
                    Some(json!({
                        "price": num(row.price),
                        "description": row.description,
                        "descriptionVi": row.description_vi,
                    })),
                    json!({ "price": num(*to), "read": read_json }),
                );
                let done = db.set_price(row, *to, text).await.map(|count| {
                    w.journal.settle(effects, at, count > 0);
                    if count > 0 {
                        w.tally.priced += 1;
                        w.touched.push(row.id.clone());
                    }
                });
                w.attempt(effects, &format!("price {}", row.external_id), done);
            }
            // A revive publishes: the identity gate first, then the restock screen.
            if !revivable.is_empty() && gate_code.is_none() {
                let mut screened: Option<(Vec<String>, Vec<String>)> = None;
                let ids: Vec<String> = revivable.iter().map(|r| r.0.id.clone()).collect();
                let done = match db.screen_restock(&ids, HAGA_NAME).await {
                    Ok((back, report)) => {
                        restock = report;
                        effects
                            .desk()
                            .await
                            .map(|desk| screened = Some((desk, back)))
                    }
                    Err(message) => Err(message),
                };
                w.attempt(effects, "revive screen", done);
                if let Some((desk, back)) = &screened {
                    for (row, to, text) in revivable.iter().filter(|r| back.contains(&r.0.id)) {
                        let mut before = Map::new();
                        before.insert("status".to_owned(), json!("sold"));
                        before.insert("price".to_owned(), num(row.price));
                        if text.is_some() {
                            before.insert("description".to_owned(), json!(row.description));
                            before.insert("descriptionVi".to_owned(), json!(row.description_vi));
                        }
                        let at = w.journal.note(
                            effects,
                            "revive",
                            Some(&row.id),
                            &row.external_id,
                            Some(Value::Object(before)),
                            json!({ "status": "active", "price": num(*to) }),
                        );
                        let done = db.revive(row, *to, text.as_ref(), desk).await.map(|count| {
                            w.journal.settle(effects, at, count > 0);
                            if count > 0 {
                                w.tally.revived += 1;
                                w.touched.push(row.id.clone());
                                sold_by_job.shift_remove(&row.id);
                            }
                        });
                        w.attempt(effects, &format!("revive {}", row.external_id), done);
                    }
                }
            }
            // The job's own sales, kept as soon as they stand.
            let kept = json!(sold_by_job.iter().collect::<Vec<_>>());
            let done = effects.kv_set(KV_SOLD, &kept).await;
            w.lost(effects, "sold record not kept", done);
            // The creates: gated, capped, journaled before and after.
            if gate_code.is_none() && !(drafts.is_empty() && group_drafts.is_empty()) {
                let categories = db.categories().await?;
                let brands = db.brand_slugs().await?;
                let mut created: Vec<String> = Vec::new();
                // Repair listings first: a split's rewrite waits on its new parts.
                for d in group_drafts.iter().chain(&drafts) {
                    if effects.now() - t0 > CREATE_DEADLINE_MS {
                        deferred += 1;
                        group_deferred.insert(d.plan.row.external_id.clone());
                        continue;
                    }
                    let done = self
                        .create(
                            d,
                            &seller,
                            &categories,
                            &brands,
                            &mut w,
                            &mut created,
                            &mut tables,
                        )
                        .await;
                    let what = format!("create {}", d.plan.row.external_id);
                    w.attempt(effects, &what, done);
                }
                if !created.is_empty()
                    && let Err(message) = effects.queue_photos(&created).await
                {
                    w.write_errors += 1;
                    effects.log(&format!(
                        "photo check NOT queued for {}: {message}",
                        created.join(", ")
                    ));
                }
            }
            // A group's listed parts are rewritten only once every new part of it is listed.
            let mut parts_unlisted: IndexMap<&str, bool> = IndexMap::new();
            for a in &group_actions {
                if let Act::Create { plan, .. } = &a.act
                    && a.part > 1.0
                    && !w.created_ext.contains(&plan.row.external_id)
                {
                    let later = parts_unlisted.entry(a.key.as_str()).or_insert(true);
                    *later = *later && group_deferred.contains(&plan.row.external_id);
                }
            }
            for a in &group_actions {
                if let Act::Same {
                    row,
                    record: Some(record),
                } = &a.act
                {
                    tables.insert(row.id.clone(), json!(record));
                }
                let Act::Write {
                    row,
                    data,
                    record,
                    lines,
                } = &a.act
                else {
                    continue;
                };
                if let Some(later) = parts_unlisted.get(a.key.as_str()) {
                    let why = if *later {
                        "waits until its new part(s) are listed (deferred to the next night)"
                    } else {
                        "waits until its new part(s) are listed: one could not be listed"
                    };
                    writes_waiting.push((row.external_id.clone(), why, !later));
                    continue;
                }
                let before = json!({
                    "price": num(row.price),
                    "title": row.title,
                    "titleVi": row.title_vi,
                    "description": row.description,
                    "descriptionVi": row.description_vi,
                });
                let mut after = Map::new();
                after.insert("price".to_owned(), num(data.price));
                after.insert("lines".to_owned(), json!(lines));
                after.insert("read".to_owned(), read_json.clone());
                if let Some(title) = data.title.as_deref().filter(|t| !t.is_empty()) {
                    after.insert("title".to_owned(), json!(title));
                }
                let at = w.journal.note(
                    effects,
                    "group",
                    Some(&row.id),
                    &row.external_id,
                    Some(before),
                    Value::Object(after),
                );
                let done = db.write_group(row, data).await.map(|count| {
                    w.journal.settle(effects, at, count > 0);
                    if count > 0 {
                        w.tally.groups_written += 1;
                        w.touched.push(row.id.clone());
                        tables.insert(row.id.clone(), json!(record));
                    }
                });
                let what = format!("group {} part {}", a.key, number::to_string(a.part));
                w.attempt(effects, &what, done);
            }
            if !w.touched.is_empty() {
                effects.revalidate(&w.touched);
            }
            // The records the next night reads.
            let done = effects
                .kv_set(KV_TABLES, &Value::Object(tables.clone()))
                .await;
            w.lost(effects, "table record not kept", done);
            let done = effects
                .kv_set(KV_SERVICES, &Value::Object(cache.clone()))
                .await;
            w.lost(effects, "repair cache not kept", done);
        }

        let gate_blocked = gate_code.is_some() && needs_gate;
        let stall_red = stall.nights >= STALL_RED_NIGHTS;
        let split_red = writes_waiting.iter().any(|x| x.2);
        let ok = w.write_errors == 0 && !gate_blocked && !stall_red && !split_red;

        let mut body = Map::new();
        let mut put = |key: &str, value: Value| body.insert(key.to_owned(), value);
        put("ok", json!(ok));
        put("apply", json!(apply));
        if gate_blocked {
            put("gateRefused", json!(gate_code));
        }
        if stall_red {
            put("red", json!(stalled));
        } else if split_red {
            put(
                "red",
                json!("a split repair table waits: a new part of it could not be listed"),
            );
        }
        put("writeErrors", json!(w.write_errors));
        for (key, value) in restock {
            put(&key, value);
        }
        let count = |f: fn(&Act) -> bool| group_actions.iter().filter(|a| f(&a.act)).count();
        put(
            "totals",
            json!({
                "sold": w.tally.sold,
                "priced": w.tally.priced,
                "revived": w.tally.revived,
                "created": w.tally.created,
                "groupsWritten": w.tally.groups_written,
                "priceHeld": price_held.len(),
                "goneUnconfirmed": gone_unconfirmed.len(),
                "newPlanned": drafts.len() + group_drafts.len(),
                "newDeferred": deferred,
                "newRefused": refused_new.len(),
                "groupsPlanned": count(|a| matches!(a, Act::Write { .. } | Act::Create { .. })),
                "groupsHeld": count(|a| matches!(a, Act::Hold { .. })),
            }),
        );
        let failing: Vec<Value> = cache
            .get("fails")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .map(|(path, f)| {
                let mut out = Map::new();
                out.insert("path".to_owned(), json!(path));
                for key in ["nights", "why"] {
                    if let Some(v) = f.get(key) {
                        out.insert(key.to_owned(), v.clone());
                    }
                }
                Value::Object(out)
            })
            .collect();
        let mut repairs = Map::new();
        repairs.insert("read".to_owned(), json!(svc_read));
        repairs.insert("waiting".to_owned(), json!(waiting));
        repairs.insert("failing".to_owned(), Value::Array(failing));
        repairs.insert("setAside".to_owned(), Value::Array(set_aside));
        if waiting != 0 && svc_tried == 0 {
            repairs.insert(
                "notTried".to_owned(),
                json!("out of time before any repair page"),
            );
        }
        if let Some(stalled) = &stalled {
            repairs.insert("stalled".to_owned(), json!(stalled));
            repairs.insert("stalledNights".to_owned(), num(stall.nights));
        }
        put("repairs", Value::Object(repairs));
        let requests = self.get.requests();
        put(
            "read",
            json!({
                "usedListed": used_walk.items.len(),
                "usedPages": used_walk.pages,
                "repairsListed": svc_walk.items.len(),
                "repairsUnreadable": svc_walk.items.len() - svc_items.len(),
                "repairPages": svc_walk.pages,
                "requests": requests,
                "elapsedMs": self.elapsed(),
            }),
        );
        let mut out = Map::new();
        out.insert("activeHeld".to_owned(), json!(used.active_held));
        out.insert("matched".to_owned(), json!(used.matched));
        out.insert("unpriced".to_owned(), json!(used.unpriced));
        out.insert("unreadable".to_owned(), json!(used.unreadable));
        if !apply {
            let sell: Vec<&String> = gone_sold.iter().map(|r| &r.external_id).collect();
            out.insert("wouldSell".to_owned(), json!(sell));
            let prices = price_moves.iter().map(|(row, to, _)| {
                json!({ "externalId": row.external_id, "from": num(row.price), "to": num(*to) })
            });
            out.insert("wouldPrice".to_owned(), prices.collect());
            let revives = revivable
                .iter()
                .map(|(row, to, _)| json!({ "externalId": row.external_id, "to": num(*to) }));
            out.insert("wouldRevive".to_owned(), revives.collect());
            let creates = drafts.iter().chain(&group_drafts).map(|d| {
                let row = &d.plan.row;
                json!({ "externalId": row.external_id, "price": num(row.price), "title": row.title })
            });
            out.insert("wouldCreate".to_owned(), creates.collect());
        }
        out.insert("priceHeld".to_owned(), Value::Array(price_held));
        out.insert("goneUnconfirmed".to_owned(), Value::Array(gone_unconfirmed));
        out.insert("relistedHeld".to_owned(), Value::Array(relisted_held));
        out.insert("refusedNew".to_owned(), Value::Array(refused_new));
        put("used", Value::Object(out));
        let groups_json = match group_parts {
            None => json!({ "waiting": waiting }),
            Some(parts) => {
                let mut g = Map::new();
                let parts: Map<String, Value> =
                    parts.into_iter().map(|(k, n)| (k, json!(n))).collect();
                g.insert("parts".to_owned(), Value::Object(parts));
                let actions = group_actions.iter().map(GroupAction::to_json).collect();
                g.insert("actions".to_owned(), actions);
                if apply {
                    let waiting = writes_waiting.iter().map(|(external_id, why, red)| {
                        json!({ "externalId": external_id, "why": why, "red": red })
                    });
                    g.insert("writesWaiting".to_owned(), waiting.collect());
                }
                let mut by_reason: IndexMap<&str, u64> = IndexMap::new();
                for (_, reason) in &group_refused {
                    let first = reason.split(' ').next().unwrap_or("");
                    *by_reason.entry(first).or_default() += 1;
                }
                let by_reason: Map<String, Value> = by_reason
                    .into_iter()
                    .map(|(k, n)| (k.to_owned(), json!(n)))
                    .collect();
                g.insert("refused".to_owned(), Value::Object(by_reason));
                Value::Object(g)
            }
        };
        put("groups", groups_json);
        let journal = w.journal.0.into_iter().map(Value::Object).collect();
        put("journal", journal);
        if apply {
            put("tableRecords", Value::Object(tables));
        }
        if let Some(stalled) = &stalled {
            effects.log(stalled);
        }
        Ok(HagaSyncResult {
            ok,
            apply,
            status: if ok { 200 } else { 500 },
            body: Value::Object(body),
        })
    }

    /// One listing: its photos, its row, its staff link.
    #[allow(clippy::too_many_arguments)]
    async fn create(
        &self,
        d: &Draft,
        seller: &HagaSeller,
        categories: &[(String, String)],
        brands: &[String],
        w: &mut Written,
        created: &mut Vec<String>,
        tables: &mut Map<String, Value>,
    ) -> Result<(), String> {
        let (rules, effects) = (self.rules, self.effects);
        let row = &d.plan.row;
        let category_id = categories
            .iter()
            .find(|(_, slug)| *slug == row.category_slug)
            .map(|(id, _)| id.clone())
            .filter(|id| !id.is_empty())
            .ok_or_else(|| format!("no {} category", row.category_slug))?;
        let mut urls: IndexSet<String> = IndexSet::new();
        for (i, body) in d.photos.iter().enumerate() {
            let mut digest = sha1(body);
            digest.truncate(16);
            match effects
                .upload(body, &format!("{HAGA_HANDLE}-{digest}"))
                .await?
            {
                Some(url) if !url.is_empty() => {
                    urls.insert(url);
                }
                _ if i == 0 => break,
                _ => {}
            }
        }
        if urls.is_empty() {
            return Err("the cover did not upload".to_owned());
        }
        // Brand and model as the catalogue spells them.
        let electronics = row.category_slug == "electronics";
        let inferred = electronics
            .then(|| rules.infer_brand(&row.title, &row.title_vi, &row.subcategory_slug, brands))
            .flatten();
        let named = electronics
            .then(|| rules.title_model(&row.title, &row.subcategory_slug))
            .flatten();
        let brand_slug = inferred.or_else(|| {
            let (slug, _) = named.as_ref()?;
            brands.contains(slug).then(|| slug.clone())
        });
        let model = named
            .filter(|(slug, _)| brand_slug.as_ref() == Some(slug))
            .map(|(_, model)| model);
        let now = effects.now();
        let at = w.journal.note(
            effects,
            "create",
            None,
            &row.external_id,
            None,
            json!({ "price": num(row.price), "photos": urls.len(), "source": d.plan.source_url }),
        );
        let images = js_compat::json::stringify(&urls.iter().collect::<Vec<_>>())
            .map_err(|e| e.to_string())?;
        let id = self
            .db
            .create_listing(&NewListing {
                row: row.clone(),
                brand_slug,
                model,
                category_id,
                seller_id: seller.id.clone(),
                images,
                now_ms: now,
                seller_trust_score: seller.trust_score,
                rank_score: rules.starting_rank(now, seller.trust_score, now),
            })
            .await?;
        created.push(id.clone());
        w.touched.push(id.clone());
        w.created_ext.insert(row.external_id.clone());
        w.tally.created += 1;
        if let Some(record) = d.record.as_ref().filter(|r| !r.is_empty()) {
            tables.insert(id.clone(), json!(record));
        }
        if let Some(e) = w.journal.0.get_mut(at) {
            e.insert("id".to_owned(), json!(id));
        }
        w.journal.settle(effects, at, true);
        if rules.source_url_ok(HAGA_HANDLE, &d.plan.source_url) {
            self.db
                .insert_purchase_link(&id, &d.plan.source_url)
                .await?;
        }
        Ok(())
    }
}

// ─── Postgres ───────────────────────────────────────────────────────────────────────────────────

/// Decision 17: a `Listing` write of this job may wait for the rank sweep.
const LOCK_WAIT: &str = "SET LOCAL lock_timeout = '60s'";
const WRITE_LIMIT: Duration = Duration::from_secs(70);

/// The night's database. `rules` gives the licence clause.
#[derive(Clone)]
pub struct PgHagaDb<R> {
    pub db: Db,
    pub rules: std::sync::Arc<R>,
}

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

type Query = sqlx::QueryBuilder<sqlx::Postgres>;

impl<R> PgHagaDb<R> {
    /// One `Listing` write in its own small transaction. The number is of the rows changed.
    async fn write(&self, mut query: Query) -> Result<u64, String> {
        let done: Result<u64, DbError> = self
            .db
            .transaction_with(TxOptions::limit(WRITE_LIMIT), move |tx| {
                Box::pin(async move {
                    sqlx::query(LOCK_WAIT).execute(&mut **tx).await?;
                    Ok(query.build().execute(&mut **tx).await?.rows_affected())
                })
            })
            .await;
        done.map_err(text)
    }
}

/// `UPDATE "Listing" AS l SET "updatedAt" = now`, as every write of Prisma does.
fn update() -> Query {
    let mut query = Query::new(r#"UPDATE "Listing" AS l SET "updatedAt" = "#);
    query.push_bind(DbTime::now());
    query
}

fn and_texts(query: &mut Query, row: &HagaRow) {
    query.push(r#" AND l.price = "#).push_bind(row.price);
    query
        .push(" AND l.description = ")
        .push_bind(row.description.clone());
    query
        .push(r#" AND l."descriptionVi" IS NOT DISTINCT FROM "#)
        .push_bind(row.description_vi.clone());
}

impl<R: HagaRules> HagaDb for PgHagaDb<R> {
    async fn handle_seller_id(&self, handle: &str) -> Result<Option<String>, String> {
        let found: Option<Option<String>> =
            sqlx::query_scalar(r#"SELECT "sellerId" FROM "Handle" WHERE handle = $1"#)
                .bind(handle)
                .fetch_optional(&self.db)
                .await
                .map_err(text)?;
        Ok(found.flatten())
    }

    async fn seller(&self, id: &str) -> Result<Option<HagaSeller>, String> {
        #[allow(clippy::type_complexity)]
        let found: Option<(String, Option<String>, Option<String>, bool, i32)> = sqlx::query_as(
            r#"SELECT s.id, s."ownerId"::text, p.email, s."officialPartner", s."trustScore"
                 FROM "Seller" s LEFT JOIN "Profile" p ON p.id = s."ownerId"
                WHERE s.id = $1"#,
        )
        .bind(id)
        .fetch_optional(&self.db)
        .await
        .map_err(text)?;
        Ok(found.map(
            |(id, owner_id, owner_email, official_partner, trust)| HagaSeller {
                id,
                owner_id,
                owner_email,
                official_partner,
                trust_score: f64::from(trust),
            },
        ))
    }

    async fn rows(&self, seller_id: &str) -> Result<Vec<HagaRow>, String> {
        sqlx::query_as::<_, HagaRow>(
            r#"SELECT id, "externalId" AS external_id, status, price, title, "titleVi" AS title_vi, description,
                      "descriptionVi" AS description_vi, "soldChannel" AS sold_channel, "soldAt"::text AS sold_at
                 FROM "Listing"
                WHERE "sellerId" = $1 AND "externalId" LIKE $2
                ORDER BY id"#,
        )
        .bind(seller_id)
        .bind(format!("{HAGA_EXTERNAL_PREFIX}%"))
        .fetch_all(&self.db)
        .await
        .map_err(text)
    }

    async fn mark_sold(&self, id: &str) -> Result<u64, String> {
        let mut query = update();
        query.push(", status = 'sold' WHERE l.id = ");
        query.push_bind(id.to_owned());
        query.push(" AND l.status = 'active'");
        self.write(query).await
    }

    async fn set_price(&self, row: &HagaRow, to: f64, text: &Texts) -> Result<u64, String> {
        let mut query = update();
        query.push(", price = ").push_bind(to);
        query
            .push(", description = ")
            .push_bind(text.description.clone());
        query
            .push(r#", "descriptionVi" = "#)
            .push_bind(text.description_vi.clone());
        query.push(" WHERE l.id = ").push_bind(row.id.clone());
        query.push(" AND l.status = 'active'");
        and_texts(&mut query, row);
        self.write(query).await
    }

    async fn revive(
        &self,
        row: &HagaRow,
        to: f64,
        text: Option<&Texts>,
        desk: &[String],
    ) -> Result<u64, String> {
        let mut query = update();
        query.push(", status = 'active', price = ").push_bind(to);
        if let Some(text) = text {
            query
                .push(", description = ")
                .push_bind(text.description.clone());
            query
                .push(r#", "descriptionVi" = "#)
                .push_bind(text.description_vi.clone());
        }
        query.push(" WHERE l.id = ").push_bind(row.id.clone());
        query.push(r#" AND l.status = 'sold' AND l."soldChannel" IS NULL AND l."soldAt" IS NULL"#);
        and_texts(&mut query, row);
        query.push(" AND (");
        self.rules.push_licence_cleared(&mut query, "l", desk);
        query.push(")");
        self.write(query).await
    }

    async fn write_group(&self, row: &HagaRow, data: &GroupData) -> Result<u64, String> {
        let mut query = update();
        query.push(", price = ").push_bind(data.price);
        query
            .push(", description = ")
            .push_bind(data.description.clone());
        query
            .push(r#", "descriptionVi" = "#)
            .push_bind(data.description_vi.clone());
        for (column, value) in [
            ("title", &data.title),
            (r#""titleVi""#, &data.title_vi),
            (r#""searchText""#, &data.search_text),
        ] {
            if let Some(value) = value {
                query
                    .push(format!(", {column} = "))
                    .push_bind(value.clone());
            }
        }
        query.push(" WHERE l.id = ").push_bind(row.id.clone());
        query.push(" AND l.status = 'active' AND l.title = ");
        query.push_bind(row.title.clone());
        query
            .push(r#" AND l."titleVi" IS NOT DISTINCT FROM "#)
            .push_bind(row.title_vi.clone());
        and_texts(&mut query, row);
        self.write(query).await
    }

    async fn screen_restock(
        &self,
        ids: &[String],
        merchant: &str,
    ) -> Result<(Vec<String>, Map<String, Value>), String> {
        let (decision, hidden) =
            eno_listings::restock_screen::screen_restock(&self.db, ids, Some(merchant))
                .await
                .map_err(text)?;
        let report = eno_listings::restock_screen::restock_report(&decision, hidden);
        Ok((decision.restock, report))
    }

    async fn categories(&self) -> Result<Vec<(String, String)>, String> {
        sqlx::query_as(
            r#"SELECT id, slug FROM "Category" WHERE slug IN ('electronics', 'services') ORDER BY id"#,
        )
        .fetch_all(&self.db)
        .await
        .map_err(text)
    }

    async fn brand_slugs(&self) -> Result<Vec<String>, String> {
        sqlx::query_scalar(r#"SELECT slug FROM "Brand" ORDER BY id"#)
            .fetch_all(&self.db)
            .await
            .map_err(text)
    }

    async fn create_listing(&self, listing: &NewListing) -> Result<String, String> {
        let id = cuid();
        #[allow(clippy::cast_possible_truncation)]
        let at = DbTime::from_millis(listing.now_ms as i64).ok_or("Invalid time value")?;
        let stamp = DbTime::now();
        let row = &listing.row;
        #[allow(clippy::cast_possible_truncation)]
        let trust = listing.seller_trust_score as i32;
        let mut query = Query::new(
            r#"INSERT INTO "Listing" (id, "externalId", title, "titleVi", description, "descriptionVi", price, "priceUnit",
                   currency, negotiable, "listingType", condition, "subcategorySlug", city, district, location, "searchText",
                   "brandSlug", model, "categoryId", "sellerId", status, verified, images, "postedAt",
                   "availabilityConfirmedAt", "sellerTrustScore", "rankScore", "createdAt", "updatedAt") VALUES ("#,
        );
        let mut values = query.separated(", ");
        values
            .push_bind(id.clone())
            .push_bind(row.external_id.clone())
            .push_bind(row.title.clone())
            .push_bind(row.title_vi.clone())
            .push_bind(row.description.clone())
            .push_bind(row.description_vi.clone())
            .push_bind(row.price)
            .push_bind(row.price_unit.clone())
            .push_bind(row.currency.clone())
            .push_bind(row.negotiable)
            .push_bind(row.listing_type.clone())
            .push_bind(row.condition.clone())
            .push_bind(row.subcategory_slug.clone())
            .push_bind(row.city.clone())
            .push_bind(row.district.clone())
            .push_bind(row.location.clone())
            .push_bind(row.search_text.clone())
            .push_bind(listing.brand_slug.clone())
            .push_bind(listing.model.clone())
            .push_bind(listing.category_id.clone())
            .push_bind(listing.seller_id.clone())
            .push("'active'")
            .push("true")
            .push_bind(listing.images.clone())
            .push_bind(at)
            .push_bind(at)
            .push_bind(trust)
            .push_bind(listing.rank_score)
            .push_bind(stamp)
            .push_bind(stamp);
        query.push(")");
        self.write(query).await?;
        Ok(id)
    }

    async fn insert_purchase_link(&self, listing_id: &str, url: &str) -> Result<(), String> {
        sqlx::query(
            r#"INSERT INTO "PartnerPurchaseLink" ("listingId", url, "updatedAt")
               VALUES ($1, $2, (now() AT TIME ZONE 'UTC'))
               ON CONFLICT ("listingId") DO NOTHING"#,
        )
        .bind(listing_id)
        .bind(url)
        .execute(self.db.one_write())
        .await
        .map(|_| ())
        .map_err(text)
    }
}

#[cfg(test)]
#[path = "haga_sync_tests.rs"]
mod tests;
