//! `src/lib/listing-channels-export.ts`; unit `area:reach#1`, note `area-reach-1.md`.
//!
//! One page of the listing channels for Reach. Schema 1.0.0.
#![warn(unused, clippy::all, clippy::todo)]

use js_compat::base64::{decode_lenient, encode_url};
use js_compat::date::to_iso_string;
use js_compat::text::utf16_len;
use serde::Serialize;
use serde_json::{Value, json};

use crate::listing_channels::{ChannelRow, ListingChannels};

pub const LISTING_CHANNELS_SCHEMA: &str = "1.0.0";
pub const LISTING_CHANNELS_MAX_LIMIT: usize = 200;
const DEFAULT_LIMIT: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadCursor;

pub fn encode_cursor(t: i64, id: &str) -> String {
    // A number and a text always print.
    encode_url(
        js_compat::json::stringify(&json!([t, id]))
            .unwrap_or_default()
            .as_bytes(),
    )
}

pub fn decode_cursor(raw: Option<&str>) -> Result<Option<(f64, String)>, BadCursor> {
    let Some(raw) = raw.filter(|raw| !raw.is_empty()) else {
        return Ok(None);
    };
    let bytes = decode_lenient(raw);
    let value = js_compat::json::parse(&String::from_utf8_lossy(&bytes)).map_err(|_| BadCursor)?;
    let Value::Array(items) = value else {
        return Err(BadCursor);
    };
    let t = items
        .first()
        .and_then(Value::as_f64)
        .filter(|t| t.is_finite());
    let id = items.get(1).and_then(Value::as_str);
    match (t, id) {
        (Some(t), Some(id)) if utf16_len(id) <= 64 => Ok(Some((t, id.to_owned()))),
        _ => Err(BadCursor),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChannelQuery {
    pub cursor: Option<(f64, String)>,
    pub limit: usize,
    /// Milliseconds since 1970.
    pub since: Option<f64>,
}

/// The error is the code of the 400.
pub fn parse_query(
    limit: Option<&str>,
    cursor: Option<&str>,
    since: Option<&str>,
) -> Result<ChannelQuery, &'static str> {
    let cursor = decode_cursor(cursor).map_err(|BadCursor| "bad_cursor")?;
    let limit = match limit {
        None => DEFAULT_LIMIT,
        Some(text) => Some(text)
            .filter(|t| (1..=4).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|t| t.parse::<usize>().ok())
            .filter(|&n| n >= 1)
            .ok_or("bad_limit")?
            .min(LISTING_CHANNELS_MAX_LIMIT),
    };
    let since = match since.filter(|s| !s.is_empty()) {
        None => None,
        // A form `Date.parse` only guesses at is refused.
        Some(text) => Some(
            js_compat::date::parse(text)
                .ok()
                .filter(|ms| ms.is_finite())
                .ok_or("bad_since")?,
        ),
    };
    Ok(ChannelQuery {
        cursor,
        limit,
        since,
    })
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Definitions {
    pub eligible: &'static str,
    pub offered: &'static str,
    pub revision: &'static str,
    pub not_acceptance: &'static str,
}

const DEFINITIONS: Definitions = Definitions {
    eligible: "eno.vn would include the listing in that channel under its own rules, right now",
    offered: "the channel presents the unit as available right now; false for a sold or withdrawn unit",
    revision: "a digest of the title, price, currency, unit, condition, status, category, photo count and description",
    not_acceptance: "eligible never means a destination accepted the item or shows it, and a fetch never means it appears in an answer",
};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub limit: usize,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListingChannelsBody {
    pub schema_version: &'static str,
    pub generated_at: String,
    pub definitions: Definitions,
    pub listings: Vec<ListingChannels>,
    pub page: Page,
}

/// `rows`: up to `limit + 1` of them, so that the last one says whether there is more.
pub fn build_body(
    rows: &[ChannelRow],
    limit: usize,
    now_ms: i64,
    channels: impl Fn(&ChannelRow) -> ListingChannels,
) -> ListingChannelsBody {
    let page = rows.get(..limit).unwrap_or(rows);
    let next_cursor = page
        .last()
        .filter(|_| rows.len() > limit)
        .map(|last| encode_cursor(last.updated_at_ms, &last.id));
    ListingChannelsBody {
        schema_version: LISTING_CHANNELS_SCHEMA,
        generated_at: to_iso_string(now_ms as f64).unwrap_or_default(),
        definitions: DEFINITIONS,
        listings: page.iter().map(channels).collect(),
        page: Page { limit, next_cursor },
    }
}
