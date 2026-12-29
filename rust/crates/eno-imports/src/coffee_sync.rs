//! `src/lib/coffee-sync.ts`; unit `area:cron-coffee-prices#1`, note `area-cron-coffee-prices-1.md`.
//!
//! The pure half of the daily green-coffee price sync: what the supplier's Notion sheet says and what one run would do with it. Each eno
//! lot is pinned to one sheet row by id, never matched by name, and a sheet that does not look like itself changes nothing.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

use js_compat::{number, text};
use serde_json::{Map, Value, json};

pub const NOTION_SITE: &str = "https://vietthienb2b.notion.site";
const NOTION_SPACE_ID: &str = "dfb6fcb7-1242-81fa-9b18-0003ed75c742";
const NOTION_COLLECTION_ID: &str = "3696fcb7-1242-81a6-81f7-000b8060aff8";
const NOTION_VIEW_ID: &str = "3696fcb7-1242-81f0-8378-000cb8989994";

/// The sheet's property ids (stable across renames of the column titles).
const PROP_TITLE: &str = "title";
const PROP_PRICE: &str = "M}Bk";
const PROP_EXPIRES: &str = "uRDf";
const PROP_EFFECTIVE: &str = "czDR";
const PROP_STOCK: &str = "Vnj|";

const MARKUP: f64 = 1.1;
/// A day's move larger than this, either way, is taken for a sheet error and left to a person.
const MAX_MOVE: f64 = 0.4;

/// eno Trading listing id and its sheet row id, in the order of the TypeScript object.
pub static COFFEE_ROWS: LazyLock<Vec<(String, String)>> = LazyLock::new(|| {
    // The tests read all sixteen; a file that cannot be read makes the route answer 500, never a quiet run over nothing.
    serde_json::from_str(include_str!("../../../contract/coffee-rows.json")).unwrap_or_default()
});

/// The `TypeError` of `'value' in outer` on a truthy value that is no object.
#[derive(Clone, Debug)]
pub struct SheetTypeError {}

impl std::fmt::Display for SheetTypeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TypeError: the sheet's block value is not an object")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SheetRow {
    pub id: String,
    pub title: String,
    pub price: Option<f64>,
    pub expires: Option<String>,
    pub effective: Option<String>,
    pub stock: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkipReason {
    NoRow,
    NoPrice,
    Expired,
    OutOfStock,
    Unchanged,
    ImplausibleMove,
    NoListing,
    NoCurrentPrice,
    NotLive,
    NotYetEffective,
}

impl SkipReason {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NoRow => "no-row",
            Self::NoPrice => "no-price",
            Self::Expired => "expired",
            Self::OutOfStock => "out-of-stock",
            Self::Unchanged => "unchanged",
            Self::ImplausibleMove => "implausible-move",
            Self::NoListing => "no-listing",
            Self::NoCurrentPrice => "no-current-price",
            Self::NotLive => "not-live",
            Self::NotYetEffective => "not-yet-effective",
        }
    }

    /// `ALERT_SKIPS`: a sheet or mapping problem that a person should look at.
    #[must_use]
    pub const fn alerts(self) -> bool {
        matches!(
            self,
            Self::NoRow
                | Self::NoPrice
                | Self::ImplausibleMove
                | Self::NoListing
                | Self::NoCurrentPrice
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PlanItem {
    Update {
        listing_id: &'static str,
        from: f64,
        to: f64,
        sheet_price: f64,
        row_id: &'static str,
    },
    Skip {
        listing_id: &'static str,
        reason: SkipReason,
        detail: Option<String>,
    },
}

impl PlanItem {
    /// The object of the TypeScript, its keys in the same order.
    #[must_use]
    pub fn to_json(&self) -> Value {
        match self {
            Self::Update {
                listing_id,
                from,
                to,
                sheet_price,
                row_id,
            } => json!({
                "listingId": listing_id, "action": "update", "from": from, "to": to,
                "sheetPrice": sheet_price, "rowId": row_id,
            }),
            Self::Skip {
                listing_id,
                reason,
                detail,
            } => {
                let mut item = Map::new();
                item.insert("listingId".into(), (*listing_id).into());
                item.insert("action".into(), "skip".into());
                item.insert("reason".into(), reason.as_str().into());
                if let Some(detail) = detail {
                    item.insert("detail".into(), detail.as_str().into());
                }
                Value::Object(item)
            }
        }
    }
}

/// The listed price for a sheet price: × 1.10, to the nearest 1,000 đ.
#[must_use]
pub fn marked_up(p: f64) -> f64 {
    number::round((p * MARKUP) / 1000.0) * 1000.0
}

fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// "81000", "81.000", "81,000" are 81000: a thousands separator is never a decimal point here.
#[must_use]
pub fn sheet_number(raw: &str) -> Option<f64> {
    let s = text::trim(raw);
    let mut groups = s.split(['.', ',']);
    let first = groups.next().unwrap_or_default();
    let rest: Vec<&str> = groups.collect();
    let grouped = digits(first)
        && first.len() <= 3
        && !rest.is_empty()
        && rest.iter().all(|group| group.len() == 3 && digits(group));
    let plain = || match s.split_once('.') {
        Some((whole, part)) => digits(whole) && digits(part),
        None => digits(s),
    };
    let n: f64 = if grouped {
        s.replace(['.', ','], "").parse().ok()?
    } else if plain() {
        s.parse().ok()?
    } else {
        return None;
    };
    (n.is_finite() && n > 0.0).then_some(n)
}

/// `/hết hàng|out of stock|sold out/i`. An empty status is not out of stock.
#[must_use]
pub fn is_out_of_stock(stock: Option<&str>) -> bool {
    let Some(stock) = stock else { return false };
    // `/i` without `u` never folds a letter that is not ASCII onto one that is (`ſ`, the Kelvin sign).
    let folded: String = stock
        .chars()
        .map(|c| match c {
            'Ế' => 'ế',
            'À' => 'à',
            c => c.to_ascii_lowercase(),
        })
        .collect();
    ["hết hàng", "out of stock", "sold out"]
        .iter()
        .any(|words| folded.contains(words))
}

/// The text of a property: the first member of each segment, without the `‣` of a date or a mention.
fn plain_text(p: Option<&Value>) -> String {
    let segments = p.and_then(Value::as_array).into_iter().flatten();
    segments
        .filter_map(|segment| segment.as_array()?.first()?.as_str())
        .filter(|part| *part != "‣")
        .collect()
}

fn is_day(s: &str) -> bool {
    s.len() == 10
        && s.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        })
}

/// The first `start_date` of a date annotation.
fn date(p: Option<&Value>) -> Option<String> {
    let segments = p?.as_array()?;
    let annotations = segments
        .iter()
        .filter_map(|segment| segment.as_array()?.get(1)?.as_array())
        .flatten();
    annotations
        .filter_map(|a| {
            let a = a.as_array()?;
            if a.first()?.as_str()? != "d" {
                return None;
            }
            a.get(1)?.as_object()?.get("start_date")?.as_str()
        })
        .find(|day| is_day(day))
        .map(str::to_owned)
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// `blocks[id]`, where `blocks` is an object or an array.
fn member<'a>(blocks: &'a Value, id: &str) -> Option<&'a Value> {
    match blocks {
        Value::Object(map) => map.get(id),
        // Only the canonical decimal form names an element.
        Value::Array(list) => id
            .parse::<usize>()
            .ok()
            .filter(|index| index.to_string() == id)
            .and_then(|index| list.get(index)),
        _ => None,
    }
}

/// The rows of a `queryCollection` answer, or `None` when it does not look like the sheet: no row ids, or not one row with a title and a
/// price.
///
/// # Errors
/// Where the TypeScript throws a `TypeError`.
pub fn parse_sheet(json: &Value) -> Result<Option<Vec<SheetRow>>, SheetTypeError> {
    let ids = json
        .pointer("/result/reducerResults/collection_group_results/blockIds")
        .and_then(Value::as_array);
    // `pointer` walks into arrays by number; none of these names is one.
    let blocks = json.get("recordMap").and_then(|map| map.get("block"));
    let (Some(ids), Some(blocks)) = (ids, blocks) else {
        return Ok(None);
    };
    if ids.is_empty() || !matches!(blocks, Value::Object(_) | Value::Array(_)) {
        return Ok(None);
    }
    let mut rows = Vec::new();
    for id in ids.iter().filter_map(Value::as_str) {
        let Some(outer) = member(blocks, id).and_then(|block| block.get("value")) else {
            continue;
        };
        let v = match outer {
            Value::Object(map) => match map.get("value") {
                Some(inner @ (Value::Object(_) | Value::Array(_))) => inner,
                _ => outer,
            },
            Value::Array(_) => outer,
            other if truthy(other) => return Err(SheetTypeError {}),
            other => other,
        };
        let Some(p) = v.get("properties").filter(|p| truthy(p)) else {
            continue;
        };
        let stock = plain_text(p.get(PROP_STOCK));
        rows.push(SheetRow {
            id: id.to_owned(),
            title: plain_text(p.get(PROP_TITLE)),
            price: sheet_number(&plain_text(p.get(PROP_PRICE))),
            expires: date(p.get(PROP_EXPIRES)),
            effective: date(p.get(PROP_EFFECTIVE)),
            stock: (!stock.is_empty()).then_some(stock),
        });
    }
    let readable = rows
        .iter()
        .any(|row| !row.title.is_empty() && row.price.is_some());
    Ok(readable.then_some(rows))
}

/// What one run would do, one item for each pinned lot. `today` is the Ho Chi Minh City day. A lot in `not_live` is never repriced.
#[must_use]
pub fn plan_sync(
    rows: &[SheetRow],
    current: &HashMap<String, Option<f64>>,
    today: &str,
    not_live: &HashSet<String>,
) -> Vec<PlanItem> {
    // The last row of an id wins, as in `new Map`.
    let by_id: HashMap<&str, &SheetRow> = rows.iter().map(|row| (row.id.as_str(), row)).collect();
    COFFEE_ROWS
        .iter()
        .map(|(listing_id, row_id)| plan_one(listing_id, row_id, &by_id, current, today, not_live))
        .collect()
}

fn plan_one(
    listing_id: &'static str,
    row_id: &'static str,
    by_id: &HashMap<&str, &SheetRow>,
    current: &HashMap<String, Option<f64>>,
    today: &str,
    not_live: &HashSet<String>,
) -> PlanItem {
    let skip = |reason, detail| PlanItem::Skip {
        listing_id,
        reason,
        detail,
    };
    if not_live.contains(listing_id) {
        return skip(SkipReason::NotLive, None);
    }
    let Some(now) = current.get(listing_id) else {
        return skip(SkipReason::NoListing, None);
    };
    // No current price, nothing to hold the move against: never write blind.
    let Some(now) = now.filter(|now| *now > 0.0) else {
        return skip(SkipReason::NoCurrentPrice, None);
    };
    let Some(row) = by_id.get(row_id) else {
        return skip(SkipReason::NoRow, Some(row_id.to_owned()));
    };
    let title = &row.title;
    let Some(price) = row.price else {
        return skip(SkipReason::NoPrice, Some(title.clone()));
    };
    if let Some(expires) = row.expires.as_deref()
        && !expires.is_empty()
        && expires < today
    {
        let detail = format!("{title} expired {expires}");
        return skip(SkipReason::Expired, Some(detail));
    }
    // A price posted ahead of its day waits for that day.
    if let Some(effective) = row.effective.as_deref()
        && effective > today
    {
        let detail = format!("{title} from {effective}");
        return skip(SkipReason::NotYetEffective, Some(detail));
    }
    if let Some(stock) = row.stock.as_deref()
        && is_out_of_stock(Some(stock))
    {
        let detail = format!("{title}: {stock}");
        return skip(SkipReason::OutOfStock, Some(detail));
    }
    let to = marked_up(price);
    if to == now {
        return skip(SkipReason::Unchanged, None);
    }
    if to <= 0.0 || (to - now).abs() / now > MAX_MOVE {
        let detail = format!(
            "{title}: {} → {} (sheet {})",
            number::to_string(now),
            number::to_string(to),
            number::to_string(price),
        );
        return skip(SkipReason::ImplausibleMove, Some(detail));
    }
    PlanItem::Update {
        listing_id,
        from: now,
        to,
        sheet_price: price,
        row_id,
    }
}

/// The body of the `queryCollection` request for the sheet's "All Products" view.
#[must_use]
pub fn sheet_query() -> Value {
    json!({
        "source": { "type": "collection", "id": NOTION_COLLECTION_ID, "spaceId": NOTION_SPACE_ID },
        "collectionView": { "id": NOTION_VIEW_ID, "spaceId": NOTION_SPACE_ID },
        "loader": {
            "type": "reducer",
            "reducers": { "collection_group_results": { "type": "results", "limit": 200 } },
            "sort": [],
            "searchQuery": "",
            "userTimeZone": "Asia/Ho_Chi_Minh",
        },
    })
}

#[cfg(test)]
#[path = "coffee_sync_tests.rs"]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests;
