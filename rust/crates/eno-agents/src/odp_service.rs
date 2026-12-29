//! `src/lib/odp/service.ts`; unit `area:odp#1`, note `area-odp-1.md`.
//!
//! Offering Discovery Protocol 1.0: the Service Document, and eno.vn's own ad offering and goods for sale read through the site's search
//! tools. Read only. The fixed texts are in `rust/contract/odp.json`.
#![warn(unused, clippy::all, clippy::todo)]

use std::future::Future;
use std::sync::LazyLock;

use axum::http::StatusCode;
use eno_ads::bank_periods::BankPeriod;
use eno_base::vnd::{MoneyLocale, format_money_full};
use eno_core::cx::Error;
use eno_listings::semantic_rank::Engine;
use js_compat::number;
use js_compat::text::trim;
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::mcp_search_tools::{
    DetailOut, ListingRow, SearchDeps, SearchError, SearchOut, Surface, get_listing_details,
    search_listings,
};

pub const ODP_VERSION: &str = "1.0";
pub const ODP_MEDIA: &str = "application/odp+json";
pub const ODP_BASE: &str = "/api/odp/";
pub const AD_OFFERING_ID: &str = "eno-ads";
const LIMIT_DEFAULT: usize = 20;
const LIMIT_MAX: usize = 100;
/// The search's own page cap.
const SEARCH_PAGE_MAX: usize = 20;
/// At most this many rows a page, whatever `limit` asks: two search reads a request at most.
const PAGE_ROWS_MAX: usize = 2 * SEARCH_PAGE_MAX;
const OFFSET_MAX: i64 = 200;

#[derive(Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Contract {
    service: Value,
    ad_name: String,
    ad_description: String,
}

/// The file is compiled in and the tests read it, so the empty one is never served.
static CONTRACT: LazyLock<Contract> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contract/odp.json")).unwrap_or_default()
});

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct InvalidParam {
    pub r#in: &'static str,
    pub name: &'static str,
    pub reason: &'static str,
}

#[derive(Debug)]
pub enum OdpFail {
    Problem {
        status: StatusCode,
        code: &'static str,
        title: String,
        invalid: Option<InvalidParam>,
    },
    Internal(Error),
}

fn invalid(title: impl Into<String>, name: &'static str, reason: &'static str) -> OdpFail {
    OdpFail::Problem {
        status: StatusCode::BAD_REQUEST,
        code: "INVALID_REQUEST",
        title: title.into(),
        invalid: Some(InvalidParam {
            r#in: "query",
            name,
            reason,
        }),
    }
}

/// A Problem Details body, its keys in order.
#[derive(Debug, Serialize)]
pub struct Problem<'a> {
    r#type: &'static str,
    title: &'a str,
    status: u16,
    code: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    invalid_params: Option<[InvalidParam; 1]>,
}

/// `problem`. No caller of the TypeScript passes `detail`.
#[must_use]
pub fn problem<'a>(
    status: u16,
    code: &'a str,
    title: &'a str,
    invalid: Option<&InvalidParam>,
) -> Problem<'a> {
    Problem {
        r#type: "about:blank",
        title,
        status,
        code,
        invalid_params: invalid.map(|param| [*param]),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadQuery {
    pub limit: usize,
    pub full: bool,
    pub cursor: Option<String>,
}

/// `readQuery`: the order of the checks decides which error wins.
///
/// # Errors
/// 400 for a repeated or unknown value.
pub fn read_query(raw: Option<&str>) -> Result<ReadQuery, OdpFail> {
    // `URLSearchParams` drops one leading `?`, and a query that itself begins with one keeps it.
    let pairs = js_compat::url::parse_query(&format!("?{}", raw.unwrap_or_default()));
    let one = |name: &'static str| {
        let mut all = pairs.iter().filter(|(key, _)| key == name);
        let first = all.next().map(|(_, value)| value.as_str());
        if all.next().is_some() {
            let title = format!("`{name}` is given more than once.");
            return Err(invalid(title, name, "repeated"));
        }
        Ok(first)
    };
    let full = match one("representation")? {
        None | Some("terse") => false,
        Some("full") => true,
        Some(_) => {
            let title = "`representation` is terse or full.";
            return Err(invalid(title, "representation", "unknown value"));
        }
    };
    let limit = match one("limit")? {
        None => Some(LIMIT_DEFAULT),
        Some(text) if (1..=3).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit()) => {
            text.parse().ok()
        }
        Some(_) => None,
    };
    let Some(limit) = limit.filter(|limit| (1..=LIMIT_MAX).contains(limit)) else {
        let title = "`limit` is a whole number from 1 to 100.";
        return Err(invalid(title, "limit", "out of range"));
    };
    let cursor = one("cursor")?.map(str::to_owned);
    Ok(ReadQuery {
        limit,
        full,
        cursor,
    })
}

/// `decodeCursor`: no cursor is offset 0.
///
/// # Errors
/// 400 for a cursor that is not `{"o": 0..=200}`.
pub fn decode_cursor(cursor: Option<&str>) -> Result<i64, OdpFail> {
    let Some(cursor) = cursor else { return Ok(0) };
    let bytes = js_compat::base64::decode_lenient(cursor);
    let offset = js_compat::json::parse(&String::from_utf8_lossy(&bytes))
        .ok()
        .and_then(|value| value.get("o").and_then(Value::as_f64))
        .filter(|o| o.fract() == 0.0 && *o >= 0.0 && *o <= OFFSET_MAX as f64);
    match offset {
        // Whole and within 0..=200.
        Some(offset) => Ok(offset as i64),
        None => Err(invalid(
            "The cursor is not one this Service issued.",
            "cursor",
            "unknown cursor",
        )),
    }
}

/// `encodeCursor`.
#[must_use]
pub fn encode_cursor(offset: i64) -> String {
    js_compat::base64::encode_url(format!("{{\"o\":{offset}}}").as_bytes())
}

/// What the offerings are read through: the site's handlers, `search_listings` and `get_listing_details`.
pub trait Source: Send + Sync + 'static {
    fn search(
        &self,
        args: &Map<String, Value>,
    ) -> impl Future<Output = Result<SearchOut, SearchError>> + Send;
    fn detail(
        &self,
        args: &Map<String, Value>,
    ) -> impl Future<Output = Result<DetailOut, SearchError>> + Send;
}

impl<E: Engine> Source for SearchDeps<E> {
    async fn search(&self, args: &Map<String, Value>) -> Result<SearchOut, SearchError> {
        search_listings(self, args, Surface::Site).await
    }

    async fn detail(&self, args: &Map<String, Value>) -> Result<DetailOut, SearchError> {
        get_listing_details(self, args, Surface::Site).await
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Price {
    r#type: &'static str,
    amount: String,
    currency: &'static str,
}

impl Price {
    fn new(r#type: &'static str, amount: f64) -> Self {
        Self {
            r#type,
            amount: number::to_string(number::round(amount)),
            currency: "VND",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Image {
    src: String,
}

/// A row of the list, terse or full, and the ad offering in either.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Item {
    #[serde(skip_serializing_if = "Option::is_none")]
    odp_version: Option<&'static str>,
    id: String,
    name: String,
    price: Price,
    #[serde(skip_serializing_if = "Option::is_none")]
    images: Option<[Image; 1]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sponsored: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    web_url: Option<String>,
}

/// The full Offering of one listing: the price comes after the address.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Detail {
    odp_version: &'static str,
    id: String,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    images: Vec<Image>,
    web_url: String,
    price: Price,
    #[serde(skip_serializing_if = "Option::is_none")]
    sponsored: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Offering {
    Ad(Item),
    Listing(Detail),
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OfferingPage {
    odp_version: &'static str,
    items: Vec<Item>,
    #[serde(skip_serializing_if = "Option::is_none")]
    next: Option<String>,
}

fn priced(price: f64) -> bool {
    price.is_finite() && price > 0.0
}

/// JavaScript's truthiness of a text.
fn said(text: Option<&str>) -> Option<&str> {
    text.filter(|text| !text.is_empty())
}

/// `Condition: …` and the place, or nothing.
fn summary(condition: Option<&str>, place: [Option<&str>; 3]) -> Option<String> {
    let condition = said(condition).map(|condition| format!("Condition: {condition}"));
    let place: Vec<&str> = place.into_iter().filter_map(said).collect();
    let place = (!place.is_empty()).then(|| place.join(", "));
    let parts: Vec<String> = [condition, place].into_iter().flatten().collect();
    (!parts.is_empty()).then(|| parts.join(". "))
}

/// eno.vn's own offering, from the one table of bank prices.
fn ad_offering(origin: &str, full: bool) -> Item {
    let mut item = Item {
        odp_version: None,
        id: AD_OFFERING_ID.to_owned(),
        name: CONTRACT.ad_name.clone(),
        price: Price::new("starting_at", price_of(BankPeriod::Week)),
        images: None,
        sponsored: None,
        description: None,
        web_url: None,
    };
    if full {
        let mut description = CONTRACT.ad_description.clone();
        for period in BankPeriod::ALL {
            let price = format_money_full(price_of(period), "₫", MoneyLocale::En);
            let word = period.as_str();
            description = description
                .replace(&format!("{{{word}Price}}"), &price)
                .replace(&format!("{{{word}Days}}"), &period.days().to_string());
        }
        item.odp_version = Some(ODP_VERSION);
        item.description = Some(description);
        item.web_url = Some(format!("{origin}/advertising-policy"));
    }
    item
}

fn price_of(period: BankPeriod) -> f64 {
    // Far below 2^53.
    period.price_vnd() as f64
}

fn listing_item(row: &ListingRow, full: bool) -> Item {
    let summary = || {
        let place = [&row.location, &row.district, &row.city].map(|part| part.as_deref());
        summary(row.condition.as_deref(), place)
    };
    Item {
        odp_version: full.then_some(ODP_VERSION),
        id: row.id.clone(),
        name: row.title.clone(),
        price: Price::new("fixed", row.price),
        images: said(row.image.as_deref()).map(|src| {
            [Image {
                src: src.to_owned(),
            }]
        }),
        sponsored: row.sponsored.filter(|sponsored| *sponsored),
        description: if full { summary() } else { None },
        web_url: full.then(|| row.url.clone()),
    }
}

/// `listOfferings`: the ad offering first on page one, then goods for sale, newest first.
///
/// # Errors
/// 400 for the query or the cursor; a failure of the search that is not its own refusal.
pub async fn list_offerings(
    source: &impl Source,
    origin: &str,
    raw_query: Option<&str>,
) -> Result<OfferingPage, OdpFail> {
    let ReadQuery {
        limit,
        full,
        cursor,
    } = read_query(raw_query)?;
    let offset = decode_cursor(cursor.as_deref())?;
    let mut items = Vec::new();
    // The ad only where there is no cursor, never "offset 0": `?limit=1` would hand back the same page for ever.
    if cursor.is_none() {
        items.push(ad_offering(origin, full));
    }
    let mut next = offset;
    let mut more = true;
    let target = limit.min(PAGE_ROWS_MAX);
    let mut reads = 0;
    while items.len() < target && more && next <= OFFSET_MAX && reads < 2 {
        reads += 1;
        let take = SEARCH_PAGE_MAX.min(target - items.len());
        let args =
            json!({ "type": "sell", "price_min": 1, "limit": take, "offset": next, "lang": "en" });
        let Value::Object(args) = args else { break };
        let out = match source.search(&args).await {
            Ok(out) => out,
            // The search refusing a page ends the list.
            Err(SearchError::Tool(_)) => {
                more = false;
                break;
            }
            Err(SearchError::Internal(error)) => return Err(OdpFail::Internal(error)),
        };
        let rows = out.listings.iter().filter(|row| priced(row.price));
        items.extend(rows.map(|row| listing_item(row, full)));
        // Only forward.
        match out.next_offset {
            Some(offset) if offset > next => next = offset,
            _ => more = false,
        }
    }
    let next = (more && next <= OFFSET_MAX).then(|| {
        let cursor = encode_cursor(next);
        let full = if full { "&representation=full" } else { "" };
        format!("{ODP_BASE}offerings?cursor={cursor}&limit={limit}{full}")
    });
    Ok(OfferingPage {
        odp_version: ODP_VERSION,
        items,
        next,
    })
}

/// `ID_RE`, and not `.` or `..`.
fn is_id(id: &str) -> bool {
    (1..=128).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._~-".contains(&b))
        && id != "."
        && id != ".."
}

/// `getOffering`: `None` when no live listing for sale (or the ad) has that id.
///
/// # Errors
/// A failure of the read that is not the tool's own refusal.
pub async fn get_offering(
    source: &impl Source,
    origin: &str,
    id: &str,
) -> Result<Option<Offering>, OdpFail> {
    if !is_id(id) {
        return Ok(None);
    }
    if id == AD_OFFERING_ID {
        return Ok(Some(Offering::Ad(ad_offering(origin, true))));
    }
    let args = Map::from_iter([("id".to_owned(), Value::from(id))]);
    let listing = match source.detail(&args).await {
        Ok(out) => out.listing,
        Err(SearchError::Tool(_)) => return Ok(None),
        Err(SearchError::Internal(error)) => return Err(OdpFail::Internal(error)),
    };
    if listing.listing_type != "sell" || listing.status != "active" || !priced(listing.price) {
        return Ok(None);
    }
    let description = match trim(&listing.description) {
        "" => {
            let place = [&listing.location, &listing.district, &listing.city];
            let place = place.map(|part| part.as_deref());
            summary(listing.condition.as_deref(), place)
        }
        text => Some(text.to_owned()),
    };
    Ok(Some(Offering::Listing(Detail {
        odp_version: ODP_VERSION,
        id: listing.id,
        name: listing.title,
        description,
        images: listing
            .images
            .into_iter()
            .take(16)
            .map(|src| Image { src })
            .collect(),
        web_url: listing.url,
        price: Price::new("fixed", listing.price),
        sponsored: listing.sponsored.filter(|sponsored| *sponsored),
    })))
}

/// `serviceDocument`. `origin` is `OAUTH_ISSUER`.
#[must_use]
pub fn service_document(origin: &str) -> Value {
    fn fill(value: &Value, origin: &str) -> Value {
        match value {
            Value::String(text) => Value::String(text.replace("{origin}", origin)),
            Value::Array(items) => items.iter().map(|item| fill(item, origin)).collect(),
            Value::Object(map) => Value::Object(
                map.iter()
                    .map(|(key, item)| (key.clone(), fill(item, origin)))
                    .collect(),
            ),
            other => other.clone(),
        }
    }
    fill(&CONTRACT.service, origin)
}

#[cfg(test)]
#[path = "odp_tests.rs"]
pub(crate) mod tests;
