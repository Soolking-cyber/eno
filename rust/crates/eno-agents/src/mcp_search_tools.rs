//! `src/app/api/mcp/search/tools.ts`; unit `shared:app/api/mcp/search#1`, note `shared-app_api_mcp_search-1.md`.
//!
//! What anyone can already see on the site, for an assistant to search on a person's behalf: no sign-in, read-only.
//! Visibility is inherited: search answers from the site's own feed, a detail read from the edition's scope and the
//! listing page's rule. Seller text leaves the site without contact details.
//!
//! Others also import `MCP_SEARCH_TOOLS_BY_NAME`, `SEARCH_TOOLS_BY_NAME`: here they are [`Surface::Organic`] and
//! [`Surface::Site`]. A caller keeps one [`SearchDeps`] for the process, asks [`parse_args`] where TypeScript asks
//! `tool.input.safeParse`, then calls [`search_listings`], [`get_listing_details`] or [`list_categories`]. An answer
//! is written with `js_compat::json::stringify` (a price of 9000000 has no `.0`).

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::fmt;
use std::sync::LazyLock;
use std::time::Duration;

use eno_base::affiliate_commission::is_commission_link;
use eno_base::eno_run_sellers::is_shop_link_seller;
use eno_base::listing_where::{Column, ListingWhere, Scalar, Test};
use eno_base::log::log_warn;
use eno_base::site_identity::{SiteCfg, site_origin};
use eno_base::strip_md::strip_markdown;
use eno_base::taxonomy::{TAXONOMY, is_postable_subcategory, migrate_legacy_category_params};
use eno_browse::listings_feed_payload::{FeedBody, FeedPayloads, PayloadOptions};
use eno_core::cx::{Cx, Error};
use eno_core::edition_scope::{EditionScope, RequestMemo};
use eno_db::{Db, DbError, DbTime, watch};
use eno_guard::Turns;
use eno_imports::vehicle_rental_listing::redact_contact;
use eno_listings::id_get_listing::listing_is_viewable;
use eno_listings::semantic_rank::{Engine, VertexEngine};
use js_compat::text::{to_lower_case, trim, utf16_len, utf16_truncate};
use js_compat::url::{Query, encode_component};
use js_compat::value::{to_number, to_text};
use serde::Serialize;
use serde_json::{Map, Value};
use sqlx::postgres::PgRow;
use sqlx::{Postgres, QueryBuilder, Row};
use tokio::time::timeout;

use crate::mcp_tool_types::{ToolError, ToolFailure};

const ROWS_MAX: f64 = 20.0;
const ROWS_DEFAULT: i64 = 10;
const OFFSET_MAX: i64 = 200;
const DESCRIPTION_MAX: usize = 2000;
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;
/// Over both MCP servers: a search asks the database several questions.
const SEARCHES_AT_ONCE: usize = 4;
/// Of one visitor. An agent sends several short ones at the same moment.
const SEARCHES_OF_ONE: usize = 2;
/// Long enough for the searches of an honest batch, one after the other.
const SEARCH_WAIT: Duration = Duration::from_secs(8);
/// For the whole search, which asks up to three questions one after the other. With [`SEARCH_WAIT`] below the 15 s that nginx waits.
const SEARCH_LIMIT: Duration = Duration::from_secs(6);
const NOT_FOUND: &str = "No live listing has that id.";
/// `LISTING_TYPE`: what a row of this server can offer.
const LISTING_TYPES: [&str; 6] = ["sell", "rent", "service", "job", "wanted", "free"];
/// `GOPLUS_SUBCAT`.
const GOPLUS_SUBCAT: &str = "apartment-rental";

/// `rust/contract/mcp-search.json`, from `searchToolDescriptors()` and `GOPLUS_TENANT_NOTE_EN`.
#[derive(Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Contract {
    tools: Value,
    tenant_note: String,
}

/// The file is compiled in and a test reads it, so the empty one is never served.
static CONTRACT: LazyLock<Contract> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contract/mcp-search.json")).unwrap_or_default()
});

/// Bad input, or nothing to show: answered as a tool error with a sentence the agent can act on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchToolError {
    pub code: &'static str,
    pub message: String,
}

impl SearchToolError {
    fn new(code: &'static str, message: &str) -> Self {
        Self {
            code,
            message: message.to_owned(),
        }
    }

    fn invalid(message: &str) -> Self {
        Self::new("invalid_input", message)
    }

    fn not_found() -> Self {
        Self::new("not_found", NOT_FOUND)
    }
}

impl fmt::Display for SearchToolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for SearchToolError {}

/// What a handler throws: a [`SearchToolError`], or a failure of the feed or the database (the agent reads
/// `internal_error`).
#[derive(Debug)]
pub enum SearchError {
    Tool(SearchToolError),
    Internal(Error),
}

impl fmt::Display for SearchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Tool(error) => error.fmt(f),
            Self::Internal(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for SearchError {}

impl From<SearchToolError> for SearchError {
    fn from(error: SearchToolError) -> Self {
        Self::Tool(error)
    }
}

impl From<SearchError> for ToolFailure {
    fn from(error: SearchError) -> Self {
        match error {
            SearchError::Tool(e) => Self::Tool(ToolError::new(e.code, e.message)),
            SearchError::Internal(e) => Self::Internal(e),
        }
    }
}

/// Which list of tools is asked: `SEARCH_TOOLS` (the site's own doors: rows carry `sponsored`, commission rows stay)
/// or `MCP_SEARCH_TOOLS` (organic: neither).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Site,
    Organic,
}

/// What the handlers read. Cheap to clone; one for the process.
pub struct SearchDeps<E: Engine = VertexEngine> {
    db: Db,
    scope: EditionScope,
    feeds: FeedPayloads<E>,
    /// The MCP servers wait for one before a search.
    pub(crate) turns: Turns,
    /// `OAUTH_ISSUER`: the site's address, without a final slash.
    issuer: String,
}

impl<E: Engine> Clone for SearchDeps<E> {
    fn clone(&self) -> Self {
        Self {
            db: self.db.clone(),
            scope: self.scope.clone(),
            feeds: self.feeds.clone(),
            turns: self.turns.clone(),
            issuer: self.issuer.clone(),
        }
    }
}

impl<E: Engine> fmt::Debug for SearchDeps<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SearchDeps")
    }
}

impl<E: Engine> SearchDeps<E> {
    #[must_use]
    pub fn new(cx: &Cx, scope: EditionScope, feeds: FeedPayloads<E>) -> Self {
        let site = SiteCfg::new(cx.config.get("NEXT_PUBLIC_APP_URL"));
        Self {
            db: cx.db.clone(),
            scope,
            feeds,
            turns: Turns::new(SEARCHES_OF_ONE, SEARCH_WAIT).of_all(SEARCHES_AT_ONCE),
            issuer: site_origin(&site).trim_end_matches('/').to_owned(),
        }
    }
}

/// One row of `search_listings`, its keys in the order TypeScript writes them.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ListingRow {
    pub id: String,
    pub title: String,
    pub price: f64,
    pub price_unit: String,
    pub negotiable: bool,
    pub listing_type: String,
    pub condition: Option<String>,
    pub location: Option<String>,
    pub district: Option<String>,
    pub city: Option<String>,
    pub category: String,
    pub subcategory: Option<String>,
    pub image: Option<String>,
    pub posted_at: String,
    /// `None`, and not written, on [`Surface::Organic`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sponsored: Option<bool>,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SearchOut {
    pub total: i64,
    pub listings: Vec<ListingRow>,
    pub next_offset: Option<i64>,
    pub capped: bool,
}

/// The `listing` of `get_listing_details`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ListingDetail {
    pub id: String,
    pub title: String,
    pub description: String,
    pub price: f64,
    pub price_unit: String,
    pub negotiable: bool,
    pub listing_type: String,
    pub condition: Option<String>,
    pub brand: Option<String>,
    pub model: Option<String>,
    pub location: Option<String>,
    pub district: Option<String>,
    pub city: Option<String>,
    pub category: String,
    pub subcategory: Option<String>,
    pub images: Vec<String>,
    pub posted_at: String,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sponsored: Option<bool>,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DetailOut {
    pub listing: ListingDetail,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct SubcategoryOut {
    pub slug: &'static str,
    pub name: &'static str,
    pub name_vi: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CategoryOut {
    pub slug: &'static str,
    pub name: &'static str,
    pub name_vi: &'static str,
    pub subcategories: Vec<SubcategoryOut>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CategoriesOut {
    pub categories: Vec<CategoryOut>,
}

/// Seller text as it may leave the site: no markdown, no contact lines, numbers, e-mails or links.
fn off_site(text: &str) -> String {
    let clean = redact_contact(&strip_markdown(text));
    let mut out = String::with_capacity(clean.len());
    // `/[ \t]+/g` to one space.
    let mut run = false;
    for c in clean.chars() {
        if c == ' ' || c == '\t' {
            if !run {
                out.push(' ');
            }
            run = true;
        } else {
            out.push(c);
            run = false;
        }
    }
    trim(&out).to_owned()
}

fn off_site_or_null(value: Option<&str>) -> Option<String> {
    value.map(off_site).filter(|text| !text.is_empty())
}

fn listing_url(issuer: &str, id: &str) -> String {
    format!("{issuer}/listings/{}", encode_component(id))
}

/// `firstImages`: the texts of a list, or of the list a text holds, however often it was written as text.
fn first_images(raw: Option<&Value>, n: usize) -> Vec<String> {
    match raw {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(Value::as_str)
            .take(n)
            .map(str::to_owned)
            .collect(),
        Some(Value::String(text)) if !text.is_empty() => js_compat::json::parse(text)
            .map_or_else(|_| Vec::new(), |parsed| first_images(Some(&parsed), n)),
        _ => Vec::new(),
    }
}

/// `str(v)`: a text that is not empty.
fn filled(value: Option<&Value>) -> Option<&str> {
    value
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
}

/// A listing in a subcategory this edition withholds is not served at all.
fn withheld(category: Option<&str>, sub: Option<&str>) -> bool {
    match (category, sub) {
        (Some(category), Some(sub)) if !category.is_empty() && !sub.is_empty() => {
            !is_postable_subcategory(category, Some(sub), true)
        }
        _ => false,
    }
}

/// `searchRow`: one card of the feed, as JSON, to the public row. `None` when the card lacks a value the row promises.
fn search_row(card: &Value, surface: Surface, issuer: &str) -> Option<ListingRow> {
    let category = filled(card.get("category").and_then(|c| c.get("slug")))?;
    let price = card
        .get("price")
        .and_then(Value::as_f64)
        .filter(|p| p.is_finite())?;
    // ⛔ An empty priceUnit is a one-off price, not a missing field.
    let price_unit = match card.get("priceUnit").and_then(Value::as_str)? {
        "" => "VND",
        unit => unit,
    };
    let listing_type = card
        .get("listingType")
        .and_then(Value::as_str)
        .filter(|kind| LISTING_TYPES.contains(kind))?;
    let negotiable = card.get("negotiable").and_then(Value::as_bool)?;
    let posted_at = filled(card.get("postedAt"))?;
    let id = to_text(card.get("id"));
    let title = match card.get("title") {
        None | Some(Value::Null) => String::new(),
        title => off_site(&to_text(title)),
    };
    let text = |name: &str| off_site_or_null(card.get(name).and_then(Value::as_str));
    Some(ListingRow {
        url: listing_url(issuer, &id),
        id,
        title,
        price,
        price_unit: price_unit.to_owned(),
        negotiable,
        listing_type: listing_type.to_owned(),
        condition: text("condition"),
        location: text("location"),
        district: text("district"),
        city: text("city"),
        category: category.to_owned(),
        subcategory: filled(card.get("subcategorySlug")).map(str::to_owned),
        image: first_images(card.get("images"), 1).into_iter().next(),
        posted_at: posted_at.to_owned(),
        sponsored: (surface == Surface::Site)
            .then(|| card.get("isSponsored") == Some(&Value::Bool(true))),
    })
}

/// What the feed is asked.
struct FeedRequest {
    params: Query,
    limit: i64,
    offset: i64,
}

/// `args.x`, with `null` kept: the callers of the site's doors do not all parse first.
fn page_size(limit: Option<&Value>) -> i64 {
    let n = match limit {
        None | Some(Value::Null) => return ROWS_DEFAULT,
        value => to_number(value).trunc(),
    };
    if n.is_finite() {
        // Within 1..=20, so the cast is exact.
        n.clamp(1.0, ROWS_MAX) as i64
    } else {
        ROWS_DEFAULT
    }
}

fn offset_arg(offset: Option<&Value>) -> Result<i64, SearchToolError> {
    if offset.is_none() {
        return Ok(0);
    }
    let n = to_number(offset).trunc();
    if !n.is_finite() || n < 0.0 {
        return Err(SearchToolError::invalid(
            "offset must be the next_offset of a previous page.",
        ));
    }
    if n > OFFSET_MAX as f64 {
        return Err(SearchToolError::invalid(&format!(
            "This search pages through the first {} results only: narrow it with words, a category or a price instead.",
            OFFSET_MAX + ROWS_MAX as i64
        )));
    }
    Ok(n as i64)
}

/// A price bound in VND: a whole number, 0 or more.
fn price_arg(value: Option<&Value>, name: &str) -> Result<Option<i64>, SearchToolError> {
    if value.is_none() {
        return Ok(None);
    }
    let n = to_number(value).floor();
    if !n.is_finite() || n < 0.0 {
        return Err(SearchToolError::invalid(&format!(
            "{name} must be a price in Vietnamese đồng, 0 or more."
        )));
    }
    // A whole number of at most 2^53, so the cast is exact.
    Ok(Some(n.min(MAX_SAFE_INTEGER) as i64))
}

/// A free-text argument, trimmed and cut to `max` characters.
fn text_arg(value: Option<&Value>, max: usize) -> Option<String> {
    value
        .and_then(Value::as_str)
        .map(|text| utf16_truncate(trim(text), max))
}

/// The handler up to the feed: the arguments that reach it, in their order. Nothing else does.
fn feed_request(args: &Map<String, Value>) -> Result<FeedRequest, SearchError> {
    let limit = page_size(args.get("limit"));
    let offset = offset_arg(args.get("offset"))?;
    let price_min = price_arg(args.get("price_min"), "price_min")?;
    let price_max = price_arg(args.get("price_max"), "price_max")?;

    let mut pairs: Vec<(String, String)> = Vec::new();
    let mut set = |name: &str, value: Option<String>| {
        if let Some(value) = value {
            let value = trim(&value);
            if !value.is_empty() {
                pairs.push((name.to_owned(), value.to_owned()));
            }
        }
    };
    // `set(k, v)` of a value as it came: `String(v)` of anything but undefined and null.
    let raw = |name: &str| match args.get(name) {
        None | Some(Value::Null) => None,
        value => Some(to_text(value)),
    };
    let condition = text_arg(args.get("condition"), 30);
    set("q", text_arg(args.get("q"), 120));
    set("category", text_arg(args.get("category"), 60));
    set("subcategory", text_arg(args.get("subcategory"), 60));
    set("province", text_arg(args.get("province"), 60));
    set("type", raw("type"));
    set(
        "condition",
        condition.map(|c| {
            if to_lower_case(&c) == "like_new" {
                "new".to_owned()
            } else {
                c
            }
        }),
    );
    set("priceMin", price_min.map(|n| n.to_string()));
    set("priceMax", price_max.map(|n| n.to_string()));
    let best = args.get("sort").and_then(Value::as_str) == Some("best");
    set("sort", if best { None } else { raw("sort") });
    set("lang", raw("lang").or_else(|| Some("en".to_owned())));
    pairs.push(("limit".to_owned(), limit.to_string()));
    pairs.push(("offset".to_owned(), offset.to_string()));
    pairs.push(("facets".to_owned(), "0".to_owned()));

    let mut params = migrate_legacy_category_params(&pairs);
    // ⛔ Judged on the category after the legacy rewrite and lower-cased, the value the feed will filter on.
    let category = params.get("category").map(|c| to_lower_case(trim(c)));
    let category = category.filter(|c| !c.is_empty());
    if category.as_deref() == Some("teachers") {
        return Err(SearchToolError::new(
            "not_available",
            "Teacher profiles are not searchable here; see the teachers directory on the site.",
        )
        .into());
    }
    if let Some(category) = &category {
        params.set("category", category);
    }
    let sub = params.get("subcategory").map(|s| to_lower_case(trim(s)));
    if let Some(sub) = sub.filter(|s| !s.is_empty()) {
        let refused = TAXONOMY.iter().any(|c| {
            category.as_deref().is_none_or(|chosen| c.slug == chosen)
                && !is_postable_subcategory(&c.slug, Some(&sub), true)
        });
        if refused {
            // Generic on purpose: the refusal must not name the aisle either.
            return Err(SearchToolError::new(
                "not_available",
                "That subcategory is not offered here; list_categories has the ones that are.",
            )
            .into());
        }
        params.set("subcategory", &sub);
    }
    Ok(FeedRequest {
        params,
        limit,
        offset,
    })
}

/// The handler after the feed, and how many shown cards lacked a promised field.
fn search_answer(
    cards: &[Value],
    total: i64,
    limit: i64,
    offset: i64,
    surface: Surface,
    issuer: &str,
) -> (SearchOut, usize) {
    // Paging follows the feed's own page, so dropping a withheld row never ends the paging early.
    let rows = i64::try_from(cards.len()).unwrap_or(i64::MAX);
    let next_offset = offset.saturating_add(rows);
    let shown: Vec<&Value> = cards
        .iter()
        .filter(|card| {
            let category = filled(card.get("category").and_then(|c| c.get("slug")));
            let sub = filled(card.get("subcategorySlug"));
            let ad = card.get("isSponsored") == Some(&Value::Bool(true));
            !withheld(category, sub) && !(surface == Surface::Organic && ad)
        })
        .collect();
    let more = rows == limit && next_offset < total;
    let listings: Vec<ListingRow> = shown
        .iter()
        .filter_map(|card| search_row(card, surface, issuer))
        .collect();
    let dropped = shown.len() - listings.len();
    let out = SearchOut {
        total,
        listings,
        next_offset: (more && next_offset <= OFFSET_MAX).then_some(next_offset),
        capped: more && next_offset > OFFSET_MAX,
    };
    (out, dropped)
}

fn internal(error: impl fmt::Display) -> SearchError {
    SearchError::Internal(Error::Other(error.to_string()))
}

/// A search with its limit. `None`: it took too long, or got no place in the pool. Whoever asked may come back later.
pub(crate) async fn in_time(
    search: impl Future<Output = Result<SearchOut, SearchError>>,
) -> Option<Result<SearchOut, SearchError>> {
    let (found, halt) = watch(timeout(SEARCH_LIMIT, search)).await;
    match found {
        Ok(Err(SearchError::Internal(error))) if halt.is_some() => {
            tracing::warn!(%error, ?halt, "a search was stopped");
        }
        Ok(found) => return Some(found),
        Err(_) => tracing::warn!(?halt, "a search took too long"),
    }
    None
}

/// `search_listings`.
///
/// # Errors
/// `invalid_input`, `not_available`, or a failure of the feed.
pub async fn search_listings<E: Engine>(
    deps: &SearchDeps<E>,
    args: &Map<String, Value>,
    surface: Surface,
) -> Result<SearchOut, SearchError> {
    let request = feed_request(args)?;
    // noAi: the keyword path, never the paid ranking — an anonymous caller does not get to spend it.
    let options = PayloadOptions {
        no_ai: true,
        ads: false,
        no_commission: surface == Surface::Organic,
    };
    let memo = RequestMemo::new();
    let payload = deps
        .feeds
        .build_feed_payload(&memo, &request.params, options)
        .await
        .map_err(|error| {
            error.note();
            internal(error)
        })?;
    // A histogram is never asked: `histogram` is not among the parameters.
    let (cards, total) = match payload.body {
        FeedBody::Feed(page) => {
            let cards = page.listings.iter().map(serde_json::to_value);
            let cards = cards.collect::<Result<Vec<_>, _>>().map_err(internal)?;
            (cards, page.total)
        }
        FeedBody::Histogram(prices) => (Vec::new(), prices.total),
    };
    let (out, dropped) = search_answer(
        &cards,
        total,
        request.limit,
        request.offset,
        surface,
        &deps.issuer,
    );
    if dropped > 0 {
        let mut ctx = Map::new();
        ctx.insert("op".to_owned(), "mcp.search.row_incomplete".into());
        ctx.insert("dropped".to_owned(), dropped.into());
        log_warn(
            "[mcp-search] rows dropped: card lacks a promised field",
            ctx,
        );
    }
    Ok(out)
}

const DETAIL_COLUMNS: &str = r#"l.id, l.title, l.description, l.price, l."priceUnit", l.negotiable, l."listingType", l.condition,
 l."brandSlug", l.model, l.location, l.district, l.city, l."subcategorySlug", l.images, l."postedAt", l.status, l.verified,
 l."affiliateUrl", l."sellerId", l."externalId", c.slug AS "category.slug", s."officialPartner""#;

/// The columns of the one read. No `Debug`: it holds the tracker link.
struct DetailRow {
    id: String,
    title: String,
    description: String,
    price: f64,
    price_unit: String,
    negotiable: bool,
    listing_type: String,
    condition: Option<String>,
    brand_slug: Option<String>,
    model: Option<String>,
    location: String,
    district: Option<String>,
    city: String,
    subcategory_slug: Option<String>,
    images: String,
    posted_at: DbTime,
    status: String,
    verified: bool,
    affiliate_url: Option<String>,
    seller_id: String,
    external_id: Option<String>,
    category_slug: String,
    official_partner: bool,
}

impl DetailRow {
    fn read(row: &PgRow) -> sqlx::Result<Self> {
        Ok(Self {
            id: row.try_get("id")?,
            title: row.try_get("title")?,
            description: row.try_get("description")?,
            price: row.try_get("price")?,
            price_unit: row.try_get("priceUnit")?,
            negotiable: row.try_get("negotiable")?,
            listing_type: row.try_get("listingType")?,
            condition: row.try_get("condition")?,
            brand_slug: row.try_get("brandSlug")?,
            model: row.try_get("model")?,
            location: row.try_get("location")?,
            district: row.try_get("district")?,
            city: row.try_get("city")?,
            subcategory_slug: row.try_get("subcategorySlug")?,
            images: row.try_get("images")?,
            posted_at: row.try_get("postedAt")?,
            status: row.try_get("status")?,
            verified: row.try_get("verified")?,
            affiliate_url: row.try_get("affiliateUrl")?,
            seller_id: row.try_get("sellerId")?,
            external_id: row.try_get("externalId")?,
            category_slug: row.try_get("category.slug")?,
            official_partner: row.try_get("officialPartner")?,
        })
    }

    /// `goplusTenantNoteApplies`: a GoPlus apartment of the official partner's shop.
    fn has_tenant_note(&self) -> bool {
        let room = self
            .external_id
            .as_deref()
            .and_then(|id| id.strip_prefix("goplus:"));
        self.official_partner
            && self.subcategory_slug.as_deref() == Some(GOPLUS_SUBCAT)
            && room.is_some_and(|id| {
                id.len() == 24 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            })
    }
}

/// `String(args.id ?? '').trim()`, refused when empty or longer than 64.
fn detail_id(args: &Map<String, Value>) -> Result<String, SearchToolError> {
    let id = match args.get("id") {
        None | Some(Value::Null) => String::new(),
        value => to_text(value),
    };
    let id = trim(&id);
    if id.is_empty() || utf16_len(id) > 64 {
        return Err(SearchToolError::not_found());
    }
    Ok(id.to_owned())
}

/// The handler after the read.
fn detail_answer(
    row: &DetailRow,
    surface: Surface,
    issuer: &str,
) -> Result<DetailOut, SearchToolError> {
    let sub = row.subcategory_slug.as_deref();
    if !listing_is_viewable(Some((row.verified, &row.status)))
        || withheld(Some(&row.category_slug), sub)
    {
        return Err(SearchToolError::not_found());
    }
    // A commission listing is not served by the MCP server: the answer is the one any unserved id gets.
    let sponsored = is_commission_link(row.affiliate_url.as_deref())
        || is_shop_link_seller(Some(&row.seller_id));
    if surface == Surface::Organic && sponsored {
        return Err(SearchToolError::not_found());
    }
    let mut text = redact_contact(&strip_markdown(&row.description));
    if row.has_tenant_note() {
        let note = &CONTRACT.tenant_note;
        text = if text.is_empty() {
            note.clone()
        } else {
            format!("{note}\n\n{text}")
        };
    }
    if utf16_len(&text) > DESCRIPTION_MAX {
        text = utf16_truncate(&text, DESCRIPTION_MAX);
        text.push('…');
    }
    let images = Value::String(row.images.clone());
    Ok(DetailOut {
        listing: ListingDetail {
            id: row.id.clone(),
            title: off_site(&row.title),
            description: text,
            price: row.price,
            price_unit: match row.price_unit.as_str() {
                "" => "VND".to_owned(),
                unit => unit.to_owned(),
            },
            negotiable: row.negotiable,
            listing_type: row.listing_type.clone(),
            condition: off_site_or_null(row.condition.as_deref()),
            brand: row.brand_slug.clone(),
            model: off_site_or_null(row.model.as_deref()),
            location: off_site_or_null(Some(&row.location)),
            district: off_site_or_null(row.district.as_deref()),
            city: off_site_or_null(Some(&row.city)),
            category: row.category_slug.clone(),
            subcategory: row.subcategory_slug.clone(),
            images: first_images(Some(&images), 8),
            posted_at: row.posted_at.to_string(),
            status: row.status.clone(),
            sponsored: (surface == Surface::Site).then_some(sponsored),
            url: listing_url(issuer, &row.id),
        },
    })
}

/// `get_listing_details`.
///
/// # Errors
/// `not_found`, or a failure of the database or of the edition's scope (without it nothing is served).
pub async fn get_listing_details<E: Engine>(
    deps: &SearchDeps<E>,
    args: &Map<String, Value>,
    surface: Surface,
) -> Result<DetailOut, SearchError> {
    let id = detail_id(args)?;
    // Teachers stay out: not asked for.
    let scope = deps
        .scope
        .scoped_listing(Some(&RequestMemo::new()), false)
        .await
        .map_err(internal)?;
    let filter = scope.and_onto(ListingWhere::Is(Column::Id, Test::Equals(Scalar::Text(id))));
    let mut sql: QueryBuilder<Postgres> = QueryBuilder::new(format!(
        r#"SELECT {DETAIL_COLUMNS} FROM "Listing" l JOIN "Category" c ON c.id = l."categoryId" JOIN "Seller" s ON s.id = l."sellerId" WHERE "#
    ));
    filter.push_sql(&mut sql, "l");
    sql.push(" LIMIT 1");
    let failed = |e: sqlx::Error| SearchError::Internal(DbError::from(e).into());
    let row = sql.build().fetch_optional(&deps.db).await.map_err(failed)?;
    let Some(row) = row else {
        return Err(SearchToolError::not_found().into());
    };
    let row = DetailRow::read(&row).map_err(failed)?;
    Ok(detail_answer(&row, surface, &deps.issuer)?)
}

/// `list_categories`: the taxonomy without teachers and without what this edition withholds.
#[must_use]
pub fn list_categories() -> CategoriesOut {
    let table: &'static [_] = *TAXONOMY;
    let categories = table
        .iter()
        .filter(|c| c.slug != "teachers")
        .map(|c| CategoryOut {
            slug: &c.slug,
            name: &c.name,
            name_vi: &c.name_vi,
            subcategories: c
                .subcategories
                .iter()
                .filter(|s| is_postable_subcategory(&c.slug, Some(&s.slug), true))
                .map(|s| SubcategoryOut {
                    slug: &s.slug,
                    name: &s.name,
                    name_vi: &s.name_vi,
                })
                .collect(),
        })
        .collect();
    CategoriesOut { categories }
}

#[derive(Clone, Copy)]
enum Kind {
    Text,
    Number,
    OneOf(&'static [&'static str]),
}

/// The input schema of a tool, its keys in their order; `true`: the key must be there.
fn input_schema(tool: &str) -> Option<&'static [(&'static str, Kind, bool)]> {
    use Kind::{Number, OneOf, Text};
    const SEARCH: &[(&str, Kind, bool)] = &[
        ("q", Text, false),
        ("category", Text, false),
        ("subcategory", Text, false),
        ("province", Text, false),
        ("type", OneOf(&["sell", "rent", "job", "wanted"]), false),
        ("condition", Text, false),
        ("price_min", Number, false),
        ("price_max", Number, false),
        (
            "sort",
            OneOf(&["best", "recent", "price-low", "price-high"]),
            false,
        ),
        ("lang", OneOf(&["en", "vi"]), false),
        ("limit", Number, false),
        ("offset", Number, false),
    ];
    match tool {
        "search_listings" => Some(SEARCH),
        "get_listing_details" => Some(&[("id", Text, true)]),
        "list_categories" => Some(&[]),
        _ => None,
    }
}

/// zod's name of what it got.
fn received(value: Option<&Value>) -> &'static str {
    match value {
        None => "undefined",
        Some(Value::Null) => "null",
        Some(Value::Bool(_)) => "boolean",
        Some(Value::Number(_)) => "number",
        Some(Value::String(_)) => "string",
        Some(Value::Array(_)) => "array",
        Some(Value::Object(_)) => "object",
    }
}

/// `tool.input.safeParse(raw)`: the arguments without the keys the tool does not know, or every issue as
/// `path: message`, joined by `; ` as the callers join them.
///
/// # Errors
/// The joined issues. A name that is no tool of these gets `Unknown tool.` (no caller asks).
pub fn parse_args(tool: &str, raw: &Value) -> Result<Map<String, Value>, String> {
    let schema = input_schema(tool).ok_or_else(|| "Unknown tool.".to_owned())?;
    let Value::Object(raw) = raw else {
        let got = received(Some(raw));
        return Err(format!(
            "(root): Invalid input: expected object, received {got}"
        ));
    };
    let mut parsed = Map::new();
    let mut issues = Vec::new();
    for &(name, kind, required) in schema {
        let value = raw.get(name);
        if value.is_none() && !required {
            continue;
        }
        let problem = match (kind, value) {
            (Kind::Text, Some(Value::String(_))) | (Kind::Number, Some(Value::Number(_))) => None,
            (Kind::OneOf(all), Some(Value::String(s))) if all.contains(&s.as_str()) => None,
            (Kind::Text, v) => Some(format!(
                "Invalid input: expected string, received {}",
                received(v)
            )),
            (Kind::Number, v) => Some(format!(
                "Invalid input: expected number, received {}",
                received(v)
            )),
            (Kind::OneOf(all), _) => {
                let options: Vec<String> = all.iter().map(|o| format!("\"{o}\"")).collect();
                Some(format!(
                    "Invalid option: expected one of {}",
                    options.join("|")
                ))
            }
        };
        match (problem, value) {
            (Some(message), _) => issues.push(format!("{name}: {message}")),
            (None, Some(value)) => {
                parsed.insert(name.to_owned(), value.clone());
            }
            (None, None) => {}
        }
    }
    if issues.is_empty() {
        Ok(parsed)
    } else {
        Err(issues.join("; "))
    }
}

/// `searchToolDescriptors()`: the rows of `tools/list`, the organic ones. Every caller of TypeScript serves these.
#[must_use]
pub fn search_tool_descriptors() -> &'static Value {
    &CONTRACT.tools
}

#[cfg(test)]
#[path = "mcp_search_tools_tests.rs"]
mod tests;
