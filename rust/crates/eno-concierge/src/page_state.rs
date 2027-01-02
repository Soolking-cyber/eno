//! `src/lib/concierge/page-state.ts`; unit `area:concierge#5`, note `area-concierge-5.md`.
//!
//! What the person is looking at when they speak, read from the parent page's own address. The count is the page's own: the
//! explorer's reader, the explorer's request, the feed's builder. Public card fields only; a teacher who is hidden from search, the
//! demo teacher and a shop the person blocked are never described.
//!
//! Listed differences: the key of a blocked set holds the sorted ids' JSON itself, not its SHA-256 (the key lives in this process
//! only); a read's failure is logged with its text and the name `Error`.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use eno_base::city_short::is_hcmc;
use eno_base::district_canonical::{canonical_district_slug, label, unaccent};
use eno_base::district_query::{districts, infer_district_from_query};
use eno_base::explorer_url::{
    ExplorerSort, ExplorerUrlState, apply_filter_params, read_explorer_url,
};
use eno_base::facet_tokens::facet_values;
use eno_base::feed_text::cut_text;
use eno_base::fold::fold;
use eno_base::hidden_sellers::{HIDDEN_SELLERS_PARAM, MAX_HIDDEN_IN_QUERY, is_seller_id};
use eno_base::lang_pinned::{VI_PILOT, pinned_variant, strip_vi_prefix};
use eno_base::listing_condition::condition_choice;
use eno_base::log::{ErrorInfo, log_error};
use eno_base::price_unit::price_unit_suffix;
use eno_base::rental_homes::{HOMES_ONLY_PARAM_KEY, HOMES_ONLY_PARAM_VALUE};
use eno_base::taxonomy::{attribute_bag, facets_for};
use eno_base::teachers_constants::{HOME_HIDDEN_TEACHER_LISTING_IDS, TEACHER_LISTING_TYPE};
use eno_base::types::SerializedListingCard;
use eno_base::vn_areas::{AreaGeo, province_by_code};
use eno_base::vnd::{MoneyLocale, format_money_full, vnd_words};
use eno_db::BoxFuture;
use indexmap::IndexMap;
use js_compat::text::{is_space, trim, trim_end, utf16_len};
use js_compat::url::{Query, stringify_query};
use serde::Deserialize;
use serde_json::{Map, Value};
use tokio::sync::watch;
use tokio::time::Instant;
use url::Url;

use crate::converse::Counts;
use crate::types::PageCard;
pub use crate::types::PageState;

mod live;
mod view_counts;

/// The read's whole budget.
const PAGE_BUDGET_MS: u64 = 800;
/// The cards the page shows first that the model may hear about.
const CARD_COUNT: usize = 5;
/// A find's read gives the brain this many cards to choose from.
pub const FIND_CARDS: usize = 10;
/// A find under an hourly budget reads this many teachers open to cover (the feed's page cap)…
const RATE_READ: i64 = 100;
/// …in up to three reads at once.
const RATE_READ_MAX: i64 = 300;
const FIND_SUMMARY_MAX: i64 = 5_200;
const HREF_MAX: usize = 2_000;
const SUMMARY_MAX: i64 = 2_600;
const TITLE_MAX: usize = 80;
const CACHE_TIME: Duration = Duration::from_millis(60_000);
const CACHE_MAX: usize = 200;
/// Only the shape of the base matters: an href must still be on it once parsed.
const BASE: &str = "https://page.invalid";
/// `DISTRICTS_PROVINCE_CODE`: the province whose districts the picker lists.
const DISTRICTS_PROVINCE_CODE: &str = "79";
/// Facts a card may carry, and values a multi-value facet may give.
const MAX_FACTS: usize = 7;
const MAX_MULTI: usize = 3;

#[derive(Clone, Debug)]
pub struct PageOpts<'a> {
    pub lang: &'a str,
    pub timeout_ms: Option<u64>,
    pub cards: Option<usize>,
    pub rate_max: Option<f64>,
    pub hidden: &'a [String],
}

/// What a read needs of the feed's answer.
#[derive(Clone, Debug)]
pub struct FeedView {
    pub total: i64,
    pub inferred_district: Option<String>,
    pub listings: Vec<SerializedListingCard>,
}

/// A listing's own row beyond its card.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RowExtra {
    pub attributes: Option<String>,
    pub facet_tokens: Option<String>,
    pub teacher: Option<TeacherExtra>,
}

/// A teacher's public figures beside the card's one price, and the search choice.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TeacherExtra {
    pub hide_from_search: bool,
    pub cover_open: bool,
    pub cover_rate_vnd: Option<i32>,
    pub expected_salary_m: Option<f64>,
    pub job_types: Vec<String>,
}

/// Where the reads go: the server's own, or a test's.
pub trait PageSource: Send + Sync + 'static {
    /// `buildFeedPayload(params)` with no options.
    fn feed(&self, params: Query) -> BoxFuture<'_, Result<FeedView, String>>;
    /// `correctQuery`.
    fn correct(&self, q: String) -> BoxFuture<'_, Option<String>>;
    /// The live, published listing of the id on this edition, teachers in.
    fn listing(
        &self,
        id: String,
    ) -> BoxFuture<'_, Result<Option<(SerializedListingCard, RowExtra)>, String>>;
    /// The rows of these ids on this edition, teachers in.
    fn rows(&self, ids: Vec<String>) -> BoxFuture<'_, Result<HashMap<String, RowExtra>, String>>;
    /// The facet counts of a feed request, and with `prices` its histogram. For [`PageReader::view_counts`].
    fn counts(&self, _params: Query, _prices: bool) -> BoxFuture<'_, Result<Counts, String>> {
        Box::pin(async { Err("this source counts nothing".to_owned()) })
    }
}

/// None until the read has ended; then what it found, None for a failed one.
type Landed = Option<Option<Arc<PageState>>>;

struct Entry {
    /// When the read started.
    at: Instant,
    serial: u64,
    state: watch::Receiver<Landed>,
}

struct Inner {
    source: Arc<dyn PageSource>,
    cache: Mutex<IndexMap<String, Entry>>,
    counts: Mutex<view_counts::Cache>,
    serial: AtomicU64,
}

impl Inner {
    /// Never held across an await.
    fn cache(&self) -> MutexGuard<'_, IndexMap<String, Entry>> {
        self.cache.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A read that can still answer and is young enough.
    fn fresh(&self, key: &str, now: Instant) -> Option<watch::Receiver<Landed>> {
        let mut cache = self.cache();
        let hit = cache.get(key)?;
        let dead = hit.state.has_changed().is_err() && hit.state.borrow().is_none();
        if now.duration_since(hit.at) < CACHE_TIME && !dead {
            return Some(hit.state.clone());
        }
        cache.shift_remove(key);
        None
    }

    fn remember(&self, key: String, state: watch::Receiver<Landed>, now: Instant) -> u64 {
        let serial = self.serial.fetch_add(1, Ordering::Relaxed);
        let mut cache = self.cache();
        // Re-inserted as the newest.
        cache.shift_remove(&key);
        cache.insert(
            key,
            Entry {
                at: now,
                serial,
                state,
            },
        );
        while cache.len() > CACHE_MAX {
            cache.shift_remove_index(0);
        }
        serial
    }

    /// Forgets the entry if it is still that read.
    fn forget(&self, key: &str, serial: u64) {
        let mut cache = self.cache();
        if cache.get(key).is_some_and(|e| e.serial == serial) {
            cache.shift_remove(key);
        }
    }
}

/// One per process: the reads, kept for a minute under what the page shows. Cheap to clone.
#[derive(Clone)]
pub struct PageReader(Arc<Inner>);

impl fmt::Debug for PageReader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PageReader")
    }
}

/// What an href needs.
enum Plan {
    /// A page with nothing to read, or no page at all.
    Answer(PageState),
    Read {
        key: String,
        read: Read,
        /// The answer while the read has not landed.
        meanwhile: PageState,
    },
}

enum Read {
    Explorer {
        href: String,
        explorer: Box<Explorer>,
        params: Query,
        lang: Lang,
        cards: usize,
        blocked: HashSet<String>,
        rate_max: Option<f64>,
    },
    Listing {
        href: String,
        id: String,
        path_only: String,
        lang: Lang,
        blocked: HashSet<String>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lang {
    En,
    Vi,
}

impl Lang {
    fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Vi => "vi",
        }
    }
}

impl PageReader {
    #[must_use]
    pub fn with_source(source: Arc<dyn PageSource>) -> Self {
        Self(Arc::new(Inner {
            source,
            cache: Mutex::default(),
            counts: Mutex::default(),
            serial: AtomicU64::new(0),
        }))
    }

    /// The PAGE state for the parent's `href` (its path and query). Never fails: a read that fails or misses the time is what the
    /// address alone says, and it carries on into the cache.
    pub async fn page_state_for(&self, href: &str, o: PageOpts<'_>) -> PageState {
        let cards = o.cards.unwrap_or(CARD_COUNT).clamp(1, FIND_CARDS);
        let (key, read, meanwhile) = match plan_for(href, o.lang, cards, o.rate_max, o.hidden) {
            Plan::Answer(state) => return state,
            Plan::Read {
                key,
                read,
                meanwhile,
            } => (key, read, meanwhile),
        };
        let now = Instant::now();
        let mut pending = match self.0.fresh(&key, now) {
            Some(pending) => pending,
            None => self.start(key, read, now),
        };
        let budget = Duration::from_millis(o.timeout_ms.unwrap_or(PAGE_BUDGET_MS));
        // The read is looked at before the timer: one that has landed beats a budget of nothing.
        let landed = tokio::time::timeout(budget, pending.wait_for(Option::is_some)).await;
        let state = match landed {
            Ok(Ok(value)) => value.clone().flatten(),
            _ => None,
        };
        match state {
            // A copy: the cached state is shared. The href is this turn's own spelling.
            Some(state) => PageState {
                href: href.to_owned(),
                ..(*state).clone()
            },
            None => meanwhile,
        }
    }

    /// Starts a read in a task of its own, so that a caller who stops waiting does not stop it.
    fn start(&self, key: String, read: Read, now: Instant) -> watch::Receiver<Landed> {
        let (tx, rx) = watch::channel(None);
        let serial = self.0.remember(key.clone(), rx.clone(), now);
        let inner = Arc::clone(&self.0);
        tokio::spawn(async move {
            let state = run(&*inner.source, read).await.map(Arc::new);
            // A read that failed is forgotten at once, so the next turn asks again.
            if state.is_none() {
                inner.forget(&key, serial);
            }
            tx.send_replace(Some(state));
        });
        rx
    }

    /// Keeps a state the caller already holds. An explorer view without its count is refused, and so is one of no known language.
    pub fn remember_page_state(&self, state: &PageState, lang: Option<&str>, hidden: &[String]) {
        if state.kind == "explorer" && state.total.is_none() {
            return;
        }
        let lang = match lang {
            Some(lang) => Some(lang.to_owned()),
            None => page_url(&state.href)
                .and_then(|url| pinned_variant(url.path(), &VI_PILOT))
                .map(|variant| variant.as_str().to_owned()),
        };
        let Some(lang) = lang.filter(|l| !l.is_empty()) else {
            return;
        };
        if let Plan::Read { key, .. } = plan_for(&state.href, &lang, CARD_COUNT, None, hidden) {
            let (_, rx) = watch::channel(Some(Some(Arc::new(state.clone()))));
            self.0.remember(key, rx, Instant::now());
        }
    }
}

/// The viewer's blocked shops: every id as given (rows are dropped by these), the `xs` value, and the part of the key that keeps one
/// viewer's read from another's.
struct Blocked {
    all: HashSet<String>,
    param: String,
    key: String,
}

fn blocked_of(hidden: &[String]) -> Blocked {
    let mut all = HashSet::new();
    let mut given: Vec<&str> = Vec::new();
    for id in hidden {
        if all.insert(id.clone()) {
            given.push(id);
        }
    }
    let max = usize::try_from(MAX_HIDDEN_IN_QUERY).unwrap_or(0);
    let mut param: Vec<&str> = given
        .iter()
        .copied()
        .filter(|id| is_seller_id(id))
        .take(max)
        .collect();
    param.sort_unstable();
    let key = if all.is_empty() {
        String::new()
    } else {
        given.sort_unstable();
        // Unambiguous whatever an id holds. The TypeScript hashes this text; the key never leaves the process.
        js_compat::json::stringify(&given).unwrap_or_default()
    };
    Blocked {
        all,
        param: param.join(","),
        key,
    }
}

/// The page's address when `href` is a same-origin relative path.
fn page_url(href: &str) -> Option<Url> {
    let odd = |c: char| c == '\\' || is_space(c) || c <= '\u{1f}' || c == '\u{7f}';
    if utf16_len(href) > HREF_MAX
        || !href.starts_with('/')
        || href.starts_with("//")
        || href.chars().any(odd)
    {
        return None;
    }
    let base = Url::parse(BASE).ok()?;
    let url = base.join(href).ok()?;
    (url.origin() == base.origin()).then_some(url)
}

fn plan_for(
    href: &str,
    lang: &str,
    cards: usize,
    rate_max: Option<f64>,
    hidden: &[String],
) -> Plan {
    let Some(url) = page_url(href) else {
        return Plan::Answer(other("", "Page: unknown".to_owned()));
    };
    let blocked = blocked_of(hidden);
    let pathname = url.path();
    // The language the page is rendered in: `/` and `/vi` pin it, every other path follows the reader.
    let pinned = pinned_variant(pathname, &VI_PILOT).map(|v| v.as_str());
    let page_lang = if pinned.unwrap_or(lang) == "vi" {
        Lang::Vi
    } else {
        Lang::En
    };
    let path_only = format!("Page: {}", clip(pathname, 200));
    if strip_vi_prefix(pathname, &VI_PILOT) == "/" {
        let search = url.query().filter(|q| !q.is_empty());
        let e = settle(&search.map_or_else(String::new, |q| format!("?{q}")));
        // An hourly budget (a find's, on teachers): every teacher open to cover the view holds.
        let rate = rate_max.filter(|r| *r > 0.0 && e.url.category == "teachers");
        let (mut params, limit) = match rate {
            Some(_) => (
                feed_params(&e, page_lang, RATE_READ.unsigned_abs() as usize),
                true,
            ),
            None => (feed_params(&e, page_lang, cards), false),
        };
        if limit {
            params.set("attr_cover", "open");
        }
        if !blocked.param.is_empty() {
            params.set(HIDDEN_SELLERS_PARAM, &blocked.param);
        }
        // The request itself is the key: every address the explorer reads the same way is one entry.
        let pairs: Vec<(&str, &str)> = params.iter().collect();
        let mut key = format!("explorer {}", stringify_query(&pairs));
        if let Some(rate) = rate {
            let rate = js_compat::number::to_string(rate);
            key.push_str(&format!(" rateMax {rate} cards {cards}"));
        }
        if !blocked.key.is_empty() {
            key.push_str(&format!(" blocked {}", blocked.key));
        }
        let (summary_max, asked) = match rate {
            Some(max) => (FIND_SUMMARY_MAX, Some(Rate { max, checked: None })),
            None => (SUMMARY_MAX, None),
        };
        let meanwhile = explorer_state(href, &e, Told::none(), summary_max, asked);
        return Plan::Read {
            key,
            read: Read::Explorer {
                href: href.to_owned(),
                explorer: Box::new(e),
                params,
                lang: page_lang,
                cards,
                blocked: blocked.all,
                rate_max: rate,
            },
            meanwhile,
        };
    }
    // A listing page's public path; nothing longer or stranger than an id reaches the database.
    if let Some(id) = pathname
        .strip_prefix("/listings/")
        .filter(|id| is_seller_id(id))
    {
        let mut key = format!("listing {} {id}", page_lang.code());
        if !blocked.key.is_empty() {
            key.push_str(&format!(" xs {}", blocked.key));
        }
        return Plan::Read {
            key,
            meanwhile: other(href, path_only.clone()),
            read: Read::Listing {
                href: href.to_owned(),
                id: id.to_owned(),
                path_only,
                lang: page_lang,
                blocked: blocked.all,
            },
        };
    }
    Plan::Answer(other(href, path_only))
}

/// The explorer's state as it settles after mount.
struct Explorer {
    url: ExplorerUrlState,
    district: String,
    province: Option<&'static AreaGeo>,
    ward: Option<&'static Ward>,
}

/// A ward: code, name, English name.
type Ward = (String, String, String);

#[derive(Deserialize)]
struct Units {
    provinces: Vec<ProvinceWards>,
}

#[derive(Deserialize)]
struct ProvinceWards {
    code: String,
    wards: Vec<Ward>,
}

/// The dataset `/api/geo` serves (`data/vn-units.json`, exported as `contract/geo.json`).
static UNITS: LazyLock<Vec<ProvinceWards>> = LazyLock::new(|| {
    serde_json::from_str::<Units>(include_str!("../../../contract/geo.json"))
        .inspect_err(|error| tracing::error!(%error, "geo.json"))
        .map(|units| units.provinces)
        .unwrap_or_default()
});

fn ward_of(province: &str, ward: &str) -> Option<&'static Ward> {
    if ward.is_empty() {
        return None;
    }
    let province = UNITS.iter().find(|p| p.code == province)?;
    province.wards.iter().find(|w| w.0 == ward)
}

fn settle(search: &str) -> Explorer {
    let url = read_explorer_url(&Query::parse(search));
    let province = province_by_code(Some(&url.province));
    let ward = province.and_then(|p| ward_of(p.code, &url.ward));
    // An HCMC district does not survive under any other province.
    let elsewhere = province.is_some_and(|p| p.code != DISTRICTS_PROVINCE_CODE);
    let curated = districts().iter().any(|d| d.slug == url.district);
    let district = if elsewhere && url.district != "all" && curated {
        "all".to_owned()
    } else {
        url.district.clone()
    };
    Explorer {
        url,
        district,
        province,
        ward,
    }
}

/// `[min, max]` of `priceRange.split('-')`.
fn price_ends(range: &str) -> (&str, Option<&str>) {
    let mut ends = range.split('-');
    (ends.next().unwrap_or_default(), ends.next())
}

/// The request the explorer itself sends for that state. The order of the names is the key's.
fn feed_params(e: &Explorer, lang: Lang, cards: usize) -> Query {
    let s = &e.url;
    let mut p = Query::default();
    if s.subcategory != "all" {
        p.set("subcategory", &s.subcategory);
    }
    if s.brand != "all" {
        p.set("brand", &s.brand);
        if !s.line.is_empty() {
            p.set("line", &s.line);
        }
        if s.model != "all" {
            p.set("model", &s.model);
            if s.category != "all" {
                p.set("category", &s.category);
            }
        } else if s.category != "all" {
            let name = if s.subcategory != "all" {
                "category"
            } else {
                "priorityCategory"
            };
            p.set(name, &s.category);
        }
    } else if s.category != "all" {
        p.set("category", &s.category);
    }
    if e.district != "all" {
        p.set("district", &e.district);
    }
    if let Some(province) = e.province {
        p.set("province", province.name_en);
    }
    if let Some(ward) = e.ward {
        p.set("ward", &ward.2);
    }
    if s.condition != "all" {
        p.set("condition", &s.condition);
    }
    if s.good_price {
        p.set("deal", "good");
    }
    if s.homes_only {
        p.set(HOMES_ONLY_PARAM_KEY, HOMES_ONLY_PARAM_VALUE);
    }
    if s.listing_type != "all" {
        p.set("type", &s.listing_type);
    }
    let q = trim(&s.query);
    if !q.is_empty() {
        p.set("q", q);
    }
    if s.loose_match && !q.is_empty() {
        p.set("match", "any");
    }
    p.set("sort", s.sort.as_str());
    if s.price_range != "all" {
        let (min, max) = price_ends(&s.price_range);
        if !min.is_empty() {
            p.set("priceMin", min);
        }
        if let Some(max) = max.filter(|m| !m.is_empty()) {
            p.set("priceMax", max);
        }
    }
    apply_filter_params(&mut p, &s.custom_filters, &s.category, &s.subcategory);
    p.set("limit", &cards.to_string());
    p.set("offset", "0");
    p.set("facets", "0");
    p.set("lang", lang.code());
    p
}

/// The view's filters in the catalog's words.
fn catalog_filters(e: &Explorer) -> IndexMap<String, String> {
    let s = &e.url;
    let mut f = s.custom_filters.clone();
    let mut set = |key: &str, value: &str| {
        f.insert(key.to_owned(), value.to_owned());
    };
    if e.district != "all" {
        set("district", &e.district);
    }
    if let Some(province) = e.province {
        set("province", province.code);
    }
    if s.price_range != "all" {
        let digits = |v: &str| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit());
        let (min, max) = price_ends(&s.price_range);
        if digits(min) {
            set("priceMin", min);
        }
        if let Some(max) = max.filter(|m| digits(m)) {
            set("priceMax", max);
        }
    }
    if s.sort != ExplorerSort::Newest {
        set("sort", s.sort.as_str());
    }
    if s.condition != "all" {
        set("condition", &s.condition);
    }
    if s.listing_type != "all" {
        set("type", &s.listing_type);
    }
    f
}

fn failed(error: String) {
    let info = ErrorInfo {
        name: Some("Error".to_owned()),
        message: error,
        stack: None,
    };
    let op = Value::from("concierge.page-state");
    log_error(info, Map::from_iter([("op".to_owned(), op)]));
}

async fn run(source: &dyn PageSource, read: Read) -> Option<PageState> {
    let state = match read {
        Read::Explorer {
            href,
            explorer,
            params,
            lang,
            cards,
            blocked,
            rate_max,
        } => {
            let view = ExplorerRead {
                href: &href,
                e: &explorer,
                lang,
                cards,
                blocked: &blocked,
            };
            view.read(source, params, rate_max).await
        }
        Read::Listing {
            href,
            id,
            path_only,
            lang,
            blocked,
        } => read_listing(source, &href, id, path_only, lang, &blocked).await,
    };
    state.map_err(failed).ok().flatten()
}

struct ExplorerRead<'a> {
    href: &'a str,
    e: &'a Explorer,
    lang: Lang,
    cards: usize,
    blocked: &'a HashSet<String>,
}

impl ExplorerRead<'_> {
    /// Ok(None): the rates could not be read, which is not "none fits".
    async fn read(
        &self,
        source: &dyn PageSource,
        params: Query,
        rate_max: Option<f64>,
    ) -> Result<Option<PageState>, String> {
        let mut body = source.feed(params.clone()).await?;
        // The explorer asks with the spelling retry whenever there is a search; so does this, so that the count is the screen's.
        let mut corrected = None;
        // The params the rows came from.
        let mut read = params;
        let q = read
            .get("q")
            .map(|q| trim(q).to_owned())
            .unwrap_or_default();
        if body.total == 0 && !q.is_empty() && infer_district_from_query(Some(&q)).is_none() {
            let fixed = source.correct(q.clone()).await;
            if let Some(fixed) = fixed.filter(|f| !f.is_empty() && *f != fold(&q)) {
                let mut retry = read.clone();
                retry.set("q", &fixed);
                let answer = source.feed(retry.clone()).await?;
                if answer.total > 0 {
                    body = answer;
                    corrected = Some(fixed);
                    read = retry;
                }
            }
        }
        let inferred = body.inferred_district.clone();
        let shown = |r: &SerializedListingCard| !self.blocked.contains(&r.seller_id);
        if let Some(max) = rate_max {
            let of = body.total;
            let mut rows = body.listings;
            rows.truncate(RATE_READ.unsigned_abs() as usize);
            // The rest of the view, past the feed's page cap: two more reads at most, at once, one failure failing all.
            let page = |offset: i64| {
                let mut page = read.clone();
                page.set("offset", &offset.to_string());
                async move {
                    let mut rows = source.feed(page).await?.listings;
                    rows.truncate(RATE_READ.unsigned_abs() as usize);
                    Ok::<_, String>(rows)
                }
            };
            let end = of.min(RATE_READ_MAX);
            if end > 2 * RATE_READ {
                let (second, third) = tokio::try_join!(page(RATE_READ), page(2 * RATE_READ))?;
                rows.extend(second);
                rows.extend(third);
            } else if end > RATE_READ {
                rows.extend(page(RATE_READ).await?);
            }
            let mut seen = HashSet::new();
            rows.retain(|r| shown(r) && seen.insert(r.id.clone()));
            let checked = rows.len();
            let Some((told, fitting)) =
                describe_by_rate(source, rows, self.lang, max, self.cards).await
            else {
                return Ok(None);
            };
            let told = Told {
                total: Some(fitting),
                cards: told.into_iter().map(Some).collect(),
                inferred,
                corrected,
            };
            let rate = Rate {
                max,
                checked: Some((checked, of)),
            };
            let state = explorer_state(self.href, self.e, told, FIND_SUMMARY_MAX, Some(rate));
            return Ok(Some(state));
        }
        let mut rows = body.listings;
        rows.retain(shown);
        rows.truncate(self.cards);
        let told = Told {
            total: Some(body.total),
            cards: describe(source, &rows, self.lang).await,
            inferred,
            corrected,
        };
        let max = if self.cards > CARD_COUNT {
            FIND_SUMMARY_MAX
        } else {
            SUMMARY_MAX
        };
        Ok(Some(explorer_state(self.href, self.e, told, max, None)))
    }
}

/// What a read told: the count, the first rows in order (None: counted, not described) and what the search words became.
struct Told {
    total: Option<i64>,
    cards: Vec<Option<PageCard>>,
    inferred: Option<String>,
    corrected: Option<String>,
}

impl Told {
    fn none() -> Self {
        Self {
            total: None,
            cards: Vec::new(),
            inferred: None,
            corrected: None,
        }
    }
}

struct Rate {
    max: f64,
    /// How many were checked, and how many the view holds open to cover.
    checked: Option<(usize, i64)>,
}

fn explorer_state(
    href: &str,
    e: &Explorer,
    told: Told,
    summary_max: i64,
    rate: Option<Rate>,
) -> PageState {
    let s = &e.url;
    let filters = catalog_filters(e);
    let mut parts = vec![
        "Explorer".to_owned(),
        if s.category == "all" {
            "all categories".to_owned()
        } else {
            format!("category {}", clip(&s.category, 40))
        },
    ];
    if s.subcategory != "all" {
        parts.push(format!("subcategory {}", clip(&s.subcategory, 40)));
    }
    let named: Vec<String> = filters
        .iter()
        .map(|(k, v)| {
            let name = e
                .province
                .filter(|_| k == "province")
                .map_or_else(String::new, |p| format!(" ({})", p.name_en));
            format!("{k}={}{name}", clip(v, 40))
        })
        .collect();
    if !named.is_empty() {
        parts.push(format!("filters {}", named.join(", ")));
    }
    if let Some(ward) = e.ward {
        parts.push(format!("ward {}", ward.2));
    }
    // The feed applied a district it read out of the search words; the screen shows it as a chip.
    if let Some(district) = told.inferred.as_deref().filter(|d| !d.is_empty()) {
        parts.push(format!(
            "district {} read from the search words",
            clip(district, 30)
        ));
    }
    if s.brand != "all" {
        let model = if s.model == "all" { "" } else { &s.model };
        let words: Vec<&str> = [s.brand.as_str(), model, s.line.as_str()]
            .into_iter()
            .filter(|w| !w.is_empty())
            .collect();
        parts.push(format!("brand {}", clip(&words.join(" "), 60)));
    }
    if s.good_price {
        parts.push("good prices only".to_owned());
    }
    let search = trim(&s.query);
    if !search.is_empty() {
        parts.push(format!("search \"{}\"", clip(search, 60)));
    }
    if let Some(corrected) = &told.corrected {
        parts.push(format!(
            "nothing found as typed — the screen shows the results for \"{}\"",
            clip(corrected, 60)
        ));
    }
    if let Some(rate) = &rate {
        parts.push(format!(
            "only teachers whose listed hourly rate for cover lessons is at most {}, lowest first",
            vnd_words(rate.max, "en")
        ));
        if let Some((checked, of)) = rate.checked
            && of > i64::try_from(checked).unwrap_or(i64::MAX)
        {
            parts.push(format!("the first {checked} of {of} open to cover checked"));
        }
    }
    parts.push(match told.total {
        None => "results not counted".to_owned(),
        Some(1) => "1 result".to_owned(),
        Some(total) => format!("{total} results"),
    });
    let mut keep = IndexMap::new();
    let mut hold = |key: &str, value: &str| {
        keep.insert(key.to_owned(), value.to_owned());
    };
    if s.brand != "all" {
        hold("brand", &s.brand);
        if s.model != "all" {
            hold("model", &s.model);
        }
        if !s.line.is_empty() {
            hold("line", &s.line);
        }
    }
    if s.good_price {
        hold("deal", "good");
    }
    if s.loose_match {
        hold("match", "any");
    }
    if e.ward.is_some() && !s.ward.is_empty() {
        hold("ward", &s.ward);
    }
    // Each card's share of the summary.
    let head = i64::try_from(utf16_len(&parts.join(" · "))).unwrap_or(i64::MAX);
    let count = i64::try_from(told.cards.len().max(1)).unwrap_or(1);
    let share = summary_max.saturating_sub(head).div_euclid(count) - 8;
    for (i, card) in told.cards.iter().enumerate() {
        let line = card
            .as_ref()
            .map_or_else(|| "(not described)".to_owned(), |c| card_line(c, share));
        parts.push(format!("{}) {line}", i + 1));
    }
    let some = |v: &str| (v != "all").then(|| v.to_owned());
    PageState {
        href: href.to_owned(),
        kind: "explorer".to_owned(),
        category: some(&s.category),
        subcategory: some(&s.subcategory),
        filters,
        search: search.to_owned(),
        keep: Some(keep),
        total: told.total,
        cards: told.cards.into_iter().flatten().collect(),
        summary: fit(&parts, summary_max),
        rate_max: rate.map(|r| r.max),
    }
}

async fn read_listing(
    source: &dyn PageSource,
    href: &str,
    id: String,
    path_only: String,
    lang: Lang,
    blocked: &HashSet<String>,
) -> Result<Option<PageState>, String> {
    let Some((card, row)) = source.listing(id).await? else {
        return Ok(Some(other(href, path_only)));
    };
    let head = format!("Listing page · {}", clip(&card.category.name, 40));
    let mut page = PageState {
        kind: "listing".to_owned(),
        ..other(href, String::new())
    };
    if blocked.contains(&card.seller_id) {
        // The page itself says the seller is blocked: the guide neither describes it nor may open it.
        page.summary = format!("{head} · (not described: a shop the person blocked)");
    } else if withheld(&card, Some(&row)) {
        page.summary = format!("{head} · (not described)");
    } else {
        let told = page_card(&card, Some(&row), lang);
        page.summary = fit(&[head, card_line(&told, i64::MAX)], SUMMARY_MAX);
        page.cards = vec![told];
    }
    Ok(Some(page))
}

/// Under an hourly budget: the teachers whose cover is public and whose listed rate fits, lowest first; the first `cards`
/// of them, and how many fit. None: the rates were not read.
async fn describe_by_rate(
    source: &dyn PageSource,
    rows: Vec<SerializedListingCard>,
    lang: Lang,
    rate_max: f64,
    cards: usize,
) -> Option<(Vec<PageCard>, i64)> {
    let extras = row_extras(source, &rows).await?;
    let mut fit: Vec<(i32, PageCard)> = rows
        .iter()
        .filter_map(|r| {
            let extra = extras.get(&r.id);
            let teacher = extra.and_then(|e| e.teacher.as_ref());
            let rate = teacher.filter(|t| t.cover_open)?.cover_rate_vnd?;
            let fits = rate > 0 && f64::from(rate) <= rate_max;
            (fits && !withheld(r, extra)).then(|| (rate, page_card(r, extra, lang)))
        })
        .collect();
    // Stable: equal rates keep the feed's order.
    fit.sort_by_key(|f| f.0);
    let fitting = i64::try_from(fit.len()).unwrap_or(i64::MAX);
    Some((fit.into_iter().take(cards).map(|f| f.1).collect(), fitting))
}

/// The rows' cards, in order, with None for a row that is counted but never described.
async fn describe(
    source: &dyn PageSource,
    rows: &[SerializedListingCard],
    lang: Lang,
) -> Vec<Option<PageCard>> {
    let extras = row_extras(source, rows).await;
    rows.iter()
        .map(|r| {
            let extra = extras.as_ref().and_then(|e| e.get(&r.id));
            (!withheld(r, extra)).then(|| page_card(r, extra, lang))
        })
        .collect()
}

/// None when the read fails: every teacher card is then withheld and the rest keep their card facts.
async fn row_extras(
    source: &dyn PageSource,
    rows: &[SerializedListingCard],
) -> Option<HashMap<String, RowExtra>> {
    if rows.is_empty() {
        return Some(HashMap::new());
    }
    let ids = rows.iter().map(|r| r.id.clone()).collect();
    source.rows(ids).await.map_err(failed).ok()
}

/// Counted, never described: the demo teacher, a teacher who asked not to be listed by search engines, and a teacher
/// whose profile could not be read.
fn withheld(card: &SerializedListingCard, extra: Option<&RowExtra>) -> bool {
    if HOME_HIDDEN_TEACHER_LISTING_IDS.contains(&card.id.as_str()) {
        return true;
    }
    let shown = extra
        .and_then(|e| e.teacher.as_ref())
        .is_some_and(|t| !t.hide_from_search);
    card.listing_type == TEACHER_LISTING_TYPE && !shown
}

fn page_card(card: &SerializedListingCard, extra: Option<&RowExtra>, lang: Lang) -> PageCard {
    PageCard {
        id: card.id.clone(),
        title: card_title(card, lang),
        price: spoken_price(card, extra),
        place: card_place(card),
        facts: card_facts(card, extra),
    }
}

/// One card in the summary, within `max` units: its facts are trimmed to fit, never its title or its id.
fn card_line(c: &PageCard, max: i64) -> String {
    let units = |s: &str| i64::try_from(utf16_len(s)).unwrap_or(i64::MAX);
    let head: Vec<&str> = [&c.title, &c.price, &c.place]
        .into_iter()
        .map(String::as_str)
        .filter(|s| !s.is_empty())
        .collect();
    let head = head.join(" — ");
    let id = format!("id {}", c.id);
    let room = max
        .saturating_sub(units(&head))
        .saturating_sub(units(&id))
        .saturating_sub(6);
    let facts = c.facts.join(", ");
    let said = if facts.is_empty() {
        String::new()
    } else if room >= units(&facts) {
        facts
    } else if room > 12 {
        format!("{}…", trim_end(&cut_text(&facts, (room - 1) as f64)))
    } else {
        String::new()
    };
    let parts: Vec<&str> = [&head, &said, &id]
        .into_iter()
        .map(String::as_str)
        .filter(|s| !s.is_empty())
        .collect();
    parts.join(" — ")
}

/// A teacher's name as stored; anything else in the Vietnamese column on a Vietnamese page when it has one.
fn card_title(card: &SerializedListingCard, lang: Lang) -> String {
    let vi = card
        .title_vi
        .as_deref()
        .filter(|t| !t.is_empty())
        .filter(|_| card.listing_type != TEACHER_LISTING_TYPE && lang == Lang::Vi);
    clip(vi.unwrap_or(&card.title), TITLE_MAX)
}

/// The card's price as words the voice can say. A teacher's figures say what they are.
fn spoken_price(card: &SerializedListingCard, extra: Option<&RowExtra>) -> String {
    let unit = price_unit_suffix(Some(&card.price_unit)).filter(|u| !u.is_empty());
    if card.listing_type == TEACHER_LISTING_TYPE {
        if card.price > 0.0 && unit == Some("month") {
            return format!("expected salary {}/month", money(card));
        }
        // The cover rate, only while cover is public, and as the profile states it.
        let rate = extra
            .and_then(|e| e.teacher.as_ref())
            .filter(|t| t.cover_open)
            .and_then(|t| t.cover_rate_vnd)
            .filter(|r| *r > 0);
        return match rate {
            Some(rate) if card.price > 0.0 && unit == Some("hour") => {
                format!(
                    "hourly rate for cover lessons {}",
                    vnd_words(f64::from(rate), "en")
                )
            }
            _ => "teacher profile".to_owned(),
        };
    }
    if card.price <= 0.0 {
        let none = if card.listing_type == "job" {
            "salary not stated"
        } else {
            "free"
        };
        return none.to_owned();
    }
    let from = if card.is_partner_booking { "from " } else { "" };
    let per = unit.map_or_else(String::new, |u| format!("/{u}"));
    format!("{from}{}{per}", money(card))
}

fn money(card: &SerializedListingCard) -> String {
    if card.currency == "₫" {
        vnd_words(card.price, "en")
    } else {
        format_money_full(card.price, &card.currency, MoneyLocale::En)
    }
}

/// District and city in English; the place line itself when the row has neither. A teacher's place is where they live.
fn card_place(card: &SerializedListingCard) -> String {
    let district = card
        .district
        .as_deref()
        .filter(|d| !trim(d).is_empty())
        .map(|d| label(&canonical_district_slug(d), Some(trim(d))).en)
        .unwrap_or_default();
    let city = match trim(&card.city) {
        "" => String::new(),
        _ if is_hcmc(Some(&card.city)) => "HCMC".to_owned(),
        city => unaccent(city),
    };
    let parts: Vec<&str> = [district.as_str(), city.as_str()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect();
    let joined = parts.join(", ");
    let joined = if joined.is_empty() {
        unaccent(&card.location)
    } else {
        joined
    };
    let place = clip(&joined, 60);
    if !place.is_empty() && card.listing_type == TEACHER_LISTING_TYPE {
        format!("home: {place}")
    } else {
        place
    }
}

/// The facts a match depends on, per shelf, in the order they are said.
fn fact_facets(category: &str) -> &'static [&'static str] {
    match category {
        "teachers" => &[
            "native",
            "experience",
            "subject",
            "workIn",
            "ageGroup",
            "jobType",
            "degree",
            "cert",
        ],
        "rentals" => &[
            "bedrooms",
            "areaM2",
            "furnishing",
            "rentalPeriod",
            "aptType",
            "amenities",
        ],
        "jobs" => &["jobtype", "workMode", "experience", "english"],
        "electronics" => &["storage", "ram", "screenSize", "warranty"],
        "vehicles" => &["bikeType", "year", "mileage", "engineCc", "transmission"],
        "furniture-appliances" => &["material"],
        _ => &[],
    }
}

/// The card's public facts, labelled as the filter chips label them. A teacher's figures and the identity mark come first.
fn card_facts(card: &SerializedListingCard, extra: Option<&RowExtra>) -> Vec<String> {
    let facets = facets_for(&card.category.slug, card.subcategory_slug.as_deref());
    let attributes = extra.and_then(|e| e.attributes.clone());
    let bag = attributes.and_then(|a| attribute_bag(&Value::String(a)));
    let mut out = Vec::new();
    let teacher = extra
        .and_then(|e| e.teacher.as_ref())
        .filter(|_| card.listing_type == TEACHER_LISTING_TYPE);
    if let Some(t) = teacher {
        if let Some(rate) = t.cover_rate_vnd.filter(|r| t.cover_open && *r > 0) {
            let rate = vnd_words(f64::from(rate), "en");
            out.push(format!("Hourly rate for cover lessons: {rate}"));
        }
        // Only as the profile shows it: for a teacher who wants a position.
        let position = t
            .job_types
            .iter()
            .any(|j| j == "fulltime" || j == "parttime");
        if let Some(m) = t
            .expected_salary_m
            .filter(|m| position && *m > 0.0 && *m <= 1_000.0)
        {
            let salary = vnd_words(m * 1_000_000.0, "en");
            out.push(format!("Expected salary: {salary}/month"));
        }
    }
    if card.identity_mark == Some(true) {
        out.push("Identity verified".to_owned());
    }
    for key in fact_facets(&card.category.slug) {
        let Some(facet) = facets.iter().find(|f| f.key == *key) else {
            continue;
        };
        let stored = match bag.as_ref().and_then(|b| b.get(*key)) {
            Some(Value::String(s)) => Some(s.clone()),
            Some(Value::Number(n)) => n.as_f64().map(js_compat::number::to_string),
            _ => None,
        };
        let tokens = extra.and_then(|e| e.facet_tokens.as_deref());
        let values: Vec<String> = match stored {
            Some(v) => vec![v],
            None => facet_values(tokens, key)
                .into_iter()
                .map(str::to_owned)
                .collect(),
        };
        if values.is_empty() {
            continue;
        }
        let unit = facet.range.as_ref().and_then(|r| r.unit.as_deref());
        let named: Vec<String> = values
            .iter()
            .take(MAX_MULTI)
            .map(|v| {
                let option = facet.options.iter().find(|o| o.value == *v);
                match (option, unit.filter(|u| !u.is_empty())) {
                    (Some(o), _) => o.label.clone(),
                    (None, Some(unit)) => format!("{v} {unit}"),
                    (None, None) => v.clone(),
                }
            })
            .collect();
        let more = if values.len() > MAX_MULTI {
            " and more"
        } else {
            ""
        };
        out.push(format!("{}: {}{more}", facet.label, named.join(", ")));
    }
    if let Some(condition) = card.condition.as_deref().filter(|c| !c.is_empty()) {
        let said = condition_choice(Some(condition)).map_or(condition, |c| c.label);
        out.push(format!("Condition: {said}"));
    }
    let brand: Vec<&str> = [card.brand_slug.as_deref(), card.model.as_deref()]
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .collect();
    if !brand.is_empty() {
        out.push(format!("Brand: {}", brand.join(" ")));
    }
    if card.good_price {
        out.push("Good price".to_owned());
    }
    out.truncate(MAX_FACTS);
    out.iter().map(|f| clip(f, 90)).collect()
}

fn other(href: &str, summary: String) -> PageState {
    PageState {
        href: href.to_owned(),
        kind: "other".to_owned(),
        category: None,
        subcategory: None,
        filters: IndexMap::new(),
        search: String::new(),
        keep: None,
        total: None,
        cards: Vec::new(),
        summary,
        rate_max: None,
    }
}

/// Text from a poster, an importer or an address as one line of at most `max` units.
fn clip(text: &str, max: usize) -> String {
    let gap = |c: char| is_space(c) || c <= '\u{1f}' || c == '\u{7f}';
    let mut flat = String::with_capacity(text.len());
    let mut in_gap = false;
    for c in text.chars() {
        if !gap(c) {
            flat.push(c);
        } else if !in_gap {
            flat.push(' ');
        }
        in_gap = gap(c);
    }
    let flat = trim(&flat);
    if utf16_len(flat) > max {
        format!(
            "{}…",
            trim_end(&cut_text(flat, max.saturating_sub(1) as f64))
        )
    } else {
        flat.to_owned()
    }
}

/// The parts joined with " · ", as many whole parts as fit; "…" says the rest was left out.
fn fit(parts: &[String], max: i64) -> String {
    let mut out = String::new();
    for part in parts {
        let next = if out.is_empty() {
            part.clone()
        } else {
            format!("{out} · {part}")
        };
        if i64::try_from(utf16_len(&next)).unwrap_or(i64::MAX) > max - 4 {
            return if out.is_empty() {
                format!("{}…", cut_text(part, (max - 1) as f64))
            } else {
                format!("{out} · …")
            };
        }
        out = next;
    }
    out
}

#[cfg(test)]
#[path = "page_state_tests.rs"]
mod tests;
