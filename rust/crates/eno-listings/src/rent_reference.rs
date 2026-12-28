//! `src/lib/rent-reference.ts`; unit `shared:lib#46`, note `shared-lib-46.md`.
//!
//! The dated district × bedroom comparison of asking rents: built from rows, stored frozen, checked and exported. Pure, except that
//! [`monitor_reference`] reads `RENT_REFERENCE_STALE_DAYS` when it is given no limit, as the TypeScript does.

use crate::apartment_freshness::{FRESH_DAYS, window_days_by_seller, window_days_for};
use crate::rent_index::{
    APARTMENT_BANDS, MIN_CELL_N, RENT_INDEX_RULES_VERSION, RentRow, RentSource, Stats,
    compute_rent_index,
};
use js_compat::{date, json as js_json, number, order::compare_utf16};
use serde::Deserialize;
use serde::Serialize;
use serde_json::Map;
use serde_json::Value;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};

pub const REFERENCE_SCHEMA: i64 = 1;
pub const REFERENCE_ASSET_SLUG: &str = "hcmc-rent-reference";
/// The bedroom bands, then the apartments that name no bedroom count.
pub const REF_BANDS: [&str; 5] = ["studio", "br1", "br2", "br3plus", "nobed"];
pub const EXCLUDED_ORDER: [&str; 9] = [
    "notResidential",
    "notForRent",
    "currency",
    "unit",
    "commercial",
    "belowBand",
    "aboveBand",
    "crossPosted",
    "importPastWindow",
];
pub const REF_CSV_COLUMNS: [&str; 14] = [
    "revision",
    "as_of",
    "rules_version",
    "floor",
    "record",
    "district_slug",
    "district_name",
    "part_of",
    "band",
    "status",
    "n",
    "median_vnd_month",
    "p25_vnd_month",
    "p75_vnd_month",
];
pub const DEFAULT_STALE_DAYS: u32 = 45;

const DAY_MS: i64 = 86_400_000;
const HCMC_OFFSET_MS: i64 = 7 * 3_600_000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefChange {
    pub cells_changed: f64,
    pub cells_total: f64,
    pub read_before: f64,
    pub read_after: f64,
    pub used_before: f64,
    pub used_after: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReferenceMonitor {
    pub level: String,
    pub messages: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Freshness {
    pub state: String,
    /// Infinite for an `asOf` that is no date; it serializes as `null`, as in JavaScript.
    pub age_days: f64,
    pub as_of: String,
    pub limit_days: f64,
}

/// A cell's difference from the city median of its band, in whole percent.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DerivedFigure {
    pub district: String,
    pub band: String,
    pub vs_city_pct: Option<f64>,
}

/// The index's own row and what the freshness rule needs.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefInputRow {
    #[serde(flatten)]
    pub row: RentRow,
    pub affiliate_url: Option<String>,
    /// Milliseconds since the epoch.
    pub posted_at: Option<i64>,
    pub status: String,
    pub verified: bool,
}

/// The fields are in the order the TypeScript writes them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefAggregate {
    pub schema: Value,
    pub rules_version: f64,
    pub floor: f64,
    /// `{asOf, defaultWindowDays, longestWindowDays}`.
    pub period: Value,
    /// `{read, used, excluded}`.
    pub supply: Value,
    pub city: RefRow,
    pub districts: Vec<RefRow>,
    pub sources: Vec<RentSource>,
    pub revision: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefRow {
    pub slug: String,
    pub name: String,
    pub name_en: String,
    pub part_of: Option<String>,
    /// `{status, n}`.
    pub total: Value,
    /// `{band, status, n, median, p25, p75}` in the order of [`REF_BANDS`].
    pub cells: Vec<Value>,
}

impl RefAggregate {
    /// The aggregate as the JSON value that is stored, verified and digested.
    #[must_use]
    pub fn to_value(&self) -> Value {
        // Only strings, numbers and JSON values inside: serializing cannot fail.
        js_json::as_javascript(serde_json::to_value(self).unwrap_or_default())
    }
}

/// An imported listing posted outside its source's window is not current supply.
#[must_use]
pub fn is_import_past_window(
    affiliate_url: Option<&str>,
    posted_at_ms: Option<i64>,
    seller_id: &str,
    now_ms: i64,
) -> bool {
    if affiliate_url.is_none_or(str::is_empty) {
        return false;
    }
    posted_at_ms.is_none_or(|posted| posted < now_ms - window_days_for(seller_id) * DAY_MS)
}

/// A JavaScript number as JSON holds it: whole numbers without a fraction, `null` for what is not finite.
fn num(n: f64) -> Value {
    js_json::as_javascript(serde_json::Number::from_f64(n).map_or(Value::Null, Value::Number))
}

fn cell_of(stats: &Stats, band: &str, n: f64) -> Value {
    let enough = n >= MIN_CELL_N as f64;
    let figure = |v: Option<f64>| v.map_or(Value::Null, num);
    if enough && band != "nobed" && stats.median.is_some() {
        json!({ "band": band, "status": "published", "n": num(n), "median": figure(stats.median), "p25": figure(stats.p25), "p75": figure(stats.p75) })
    } else if enough && band == "nobed" {
        json!({ "band": band, "status": "published", "n": num(n), "median": null, "p25": null, "p75": null })
    } else {
        json!({ "band": band, "status": "suppressed", "n": null, "median": null, "p25": null, "p75": null })
    }
}

fn row_of(
    [slug, name, name_en]: [&str; 3],
    part_of: Option<&str>,
    apartment: &Stats,
    bands: &dyn Fn(&str) -> Stats,
) -> RefRow {
    let mut banded = 0.0;
    let mut cells: Vec<Value> = APARTMENT_BANDS
        .iter()
        .map(|b| {
            let stats = bands(b.as_str());
            banded += stats.n;
            cell_of(&stats, b.as_str(), stats.n)
        })
        .collect();
    cells.push(cell_of(apartment, "nobed", (apartment.n - banded).max(0.0)));
    let total = if apartment.n >= MIN_CELL_N as f64 {
        json!({ "status": "published", "n": num(apartment.n) })
    } else {
        json!({ "status": "suppressed", "n": null })
    };
    RefRow {
        slug: slug.to_owned(),
        name: name.to_owned(),
        name_en: name_en.to_owned(),
        part_of: part_of.map(str::to_owned),
        total,
        cells,
    }
}

fn published(v: &Value) -> bool {
    v.get("status").and_then(Value::as_str) == Some("published")
}

/// `x.n ?? Infinity`.
fn n_or_infinity(v: &Value) -> f64 {
    v.get("n").and_then(Value::as_f64).unwrap_or(f64::INFINITY)
}

fn by_n(a: &Value, b: &Value) -> std::cmp::Ordering {
    n_or_infinity(a)
        .partial_cmp(&n_or_infinity(b))
        .unwrap_or(std::cmp::Ordering::Equal)
}

fn hide(cell: &mut Value) {
    if let Some(cell) = cell.as_object_mut() {
        cell.insert("status".to_owned(), Value::from("withheld"));
        for key in ["n", "median", "p25", "p75"] {
            cell.insert(key.to_owned(), Value::Null);
        }
    }
}

fn hide_total(row: &mut RefRow) {
    row.total = json!({ "status": "withheld", "n": null });
}

fn hidden_cells(row: &RefRow) -> usize {
    row.cells.iter().filter(|c| !published(c)).count()
}

/// A published total with exactly one hidden cell: one more cell goes, or the total.
fn close_row(row: &mut RefRow) -> bool {
    if !published(&row.total) || hidden_cells(row) != 1 {
        return false;
    }
    match row
        .cells
        .iter_mut()
        .filter(|c| published(c))
        .min_by(|a, b| by_n(a, b))
    {
        Some(next) => hide(next),
        None => hide_total(row),
    }
    true
}

/// Complementary suppression on the district × bedroom table with its margins, repeated until stable.
pub fn suppress_small(city: &mut RefRow, districts: &mut [RefRow]) {
    for _pass in 0..50 {
        let mut changed = close_row(city);
        for row in districts.iter_mut() {
            changed |= close_row(row);
        }
        // Columns: a published city cell with exactly one hidden district cell, counting only rows that do not overlap.
        for k in 0..REF_BANDS.len() {
            let Some(top) = city.cells.get_mut(k).filter(|c| published(c)) else {
                continue;
            };
            let column = || {
                districts
                    .iter()
                    .filter(|d| d.part_of.is_none())
                    .filter_map(|d| d.cells.get(k))
            };
            if column().filter(|c| !published(c)).count() != 1 {
                continue;
            }
            match districts
                .iter_mut()
                .filter(|d| d.part_of.is_none())
                .filter_map(|d| d.cells.get_mut(k))
                .filter(|c| published(c))
                .min_by(|a, b| by_n(a, b))
            {
                Some(next) => hide(next),
                None => hide(top),
            }
            changed = true;
        }
        // The total column.
        if published(&city.total) {
            let hidden = districts
                .iter()
                .filter(|d| d.part_of.is_none() && !published(&d.total))
                .count();
            if hidden == 1 {
                let mut open: Vec<&mut RefRow> = districts
                    .iter_mut()
                    .filter(|d| d.part_of.is_none() && published(&d.total))
                    .collect();
                open.sort_by(|a, b| by_n(&a.total, &b.total));
                let cheap = open.iter().position(|d| hidden_cells(d) >= 2);
                match open.into_iter().nth(cheap.unwrap_or(0)) {
                    Some(next) => {
                        if cheap.is_none() {
                            next.cells.iter_mut().for_each(hide);
                        }
                        hide_total(next);
                    }
                    None => hide_total(city),
                }
                changed = true;
            }
        }
        if !changed {
            return;
        }
    }
}

/// `YYYY-MM-DD` of an instant in Ho Chi Minh City.
fn hcmc_day(now_ms: i64) -> String {
    // JavaScript throws outside its range of times; no caller passes one.
    let mut iso = date::to_iso_string((now_ms + HCMC_OFFSET_MS) as f64).unwrap_or_default();
    iso.truncate(10);
    iso
}

/// Rows in, the dated aggregate out. `photos` and `partners` as in `compute_rent_index`.
#[must_use]
pub fn build_reference_aggregate(
    rows: &[RefInputRow],
    now_ms: i64,
    photos: &HashMap<String, Vec<String>>,
    partners: &HashMap<String, String>,
) -> RefAggregate {
    let past = |r: &RefInputRow| {
        is_import_past_window(
            r.affiliate_url.as_deref(),
            r.posted_at,
            &r.row.seller_id,
            now_ms,
        )
    };
    let stale: Vec<&RefInputRow> = rows.iter().filter(|r| past(r)).collect();
    let stale_ids: HashSet<&str> = stale.iter().map(|r| r.row.id.as_str()).collect();
    let live: Vec<RentRow> = rows
        .iter()
        .filter(|r| !stale_ids.contains(r.row.id.as_str()))
        .map(|r| r.row.clone())
        .collect();
    let index = compute_rent_index(&live, photos, now_ms as f64, partners);

    let mut excluded: Map<String, Value> = index
        .excluded
        .iter()
        .map(|(reason, n)| (reason.clone(), num(*n)))
        .collect();
    excluded.insert("importPastWindow".to_owned(), Value::from(stale.len()));

    let stats = |map: &indexmap::IndexMap<String, Stats>, key: &str| {
        map.get(key).cloned().unwrap_or_default()
    };
    let mut city = row_of(
        ["all", "TP. Hồ Chí Minh", "Ho Chi Minh City"],
        None,
        &stats(&index.city_wide, "apartment"),
        &|band| stats(&index.city_bands, band),
    );
    let mut districts: Vec<RefRow> = index
        .districts
        .iter()
        .filter(|d| stats(&d.cells, "apartment").n > 0.0)
        .map(|d| {
            row_of(
                [&d.slug, &d.name, &d.name_en],
                d.part_of.as_deref(),
                &stats(&d.cells, "apartment"),
                &|band| stats(&d.bands, band),
            )
        })
        .collect();
    suppress_small(&mut city, &mut districts);

    let longest = window_days_by_seller()
        .iter()
        .fold(FRESH_DAYS, |longest, (_, days)| longest.max(*days));
    let mut aggregate = RefAggregate {
        schema: Value::from(REFERENCE_SCHEMA),
        rules_version: RENT_INDEX_RULES_VERSION as f64,
        floor: MIN_CELL_N as f64,
        period: json!({ "asOf": hcmc_day(now_ms), "defaultWindowDays": FRESH_DAYS, "longestWindowDays": longest }),
        supply: json!({ "read": rows.len(), "used": num(index.used), "excluded": excluded }),
        city,
        districts,
        sources: index.sources,
        revision: String::new(),
    };
    aggregate.revision = revision_of(&aggregate.to_value());
    aggregate
}

fn sort_keys(v: &Value) -> Value {
    match v {
        Value::Array(items) => Value::Array(items.iter().map(sort_keys).collect()),
        Value::Object(map) => {
            let mut entries: Vec<(&String, &Value)> = map.iter().collect();
            entries.sort_by(|a, b| compare_utf16(a.0, b.0));
            Value::Object(
                entries
                    .into_iter()
                    .map(|(k, v)| (k.clone(), sort_keys(v)))
                    .collect(),
            )
        }
        other => other.clone(),
    }
}

/// Deterministic JSON: keys sorted, no whitespace.
#[must_use]
pub fn stable_stringify(v: &Value) -> String {
    // A JSON value always serializes.
    js_json::stringify(&js_json::as_javascript(sort_keys(v))).unwrap_or_default()
}

/// The SHA-256 of everything but `revision`, in hex: the store's integrity column.
#[must_use]
pub fn digest_of(v: &Value) -> String {
    let mut rest = v.clone();
    if let Some(map) = rest.as_object_mut() {
        map.shift_remove("revision");
    }
    Sha256::digest(stable_stringify(&rest).as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// `r-` and the first 12 hex digits of [`digest_of`].
#[must_use]
pub fn revision_of(v: &Value) -> String {
    let digest = digest_of(v);
    format!("r-{}", digest.get(..12).unwrap_or_default())
}

/// A stored aggregate without the structure the checks read: JavaScript throws there, and the route answers 500.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MalformedAggregate;

impl std::fmt::Display for MalformedAggregate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a stored rent reference that cannot be read")
    }
}

impl std::error::Error for MalformedAggregate {}

/// `String(v)`; `None` is `undefined`.
fn js_string(v: Option<&Value>) -> String {
    match v {
        None => "undefined".to_owned(),
        Some(Value::Null) => "null".to_owned(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Number(n)) => number::to_string(n.as_f64().unwrap_or(f64::NAN)),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| match item {
                Value::Null => String::new(),
                other => js_string(Some(other)),
            })
            .collect::<Vec<_>>()
            .join(","),
        Some(Value::Object(_)) => "[object Object]".to_owned(),
    }
}

/// `Number(v)`; `None` is `undefined`.
fn js_number(v: Option<&Value>) -> f64 {
    match v {
        None => f64::NAN,
        Some(Value::Null) => 0.0,
        Some(Value::Bool(b)) => f64::from(u8::from(*b)),
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        other => number::from_text(&js_string(other)),
    }
}

/// `v.key` where JavaScript throws for a `v` that is `null` or `undefined`.
fn member<'a>(v: Option<&'a Value>, key: &str) -> Result<Option<&'a Value>, MalformedAggregate> {
    match v {
        None | Some(Value::Null) => Err(MalformedAggregate),
        Some(v) => Ok(v.get(key)),
    }
}

fn list(v: Option<&Value>) -> Result<&[Value], MalformedAggregate> {
    v.and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or(MalformedAggregate)
}

fn status_is_published(v: Option<&Value>) -> Result<bool, MalformedAggregate> {
    Ok(member(v, "status")?.and_then(Value::as_str) == Some("published"))
}

/// Problems found in a dated aggregate; empty = it checks out.
///
/// # Errors
/// [`MalformedAggregate`] where the TypeScript throws.
pub fn verify_aggregate(raw: &Value) -> Result<Vec<String>, MalformedAggregate> {
    let mut out = Vec::new();
    let top = Some(raw);
    let schema = member(top, "schema")?;
    if schema.and_then(Value::as_f64) != Some(REFERENCE_SCHEMA as f64) {
        out.push(format!("unknown schema {}", js_string(schema)));
    }
    if member(top, "revision")?.and_then(Value::as_str) != Some(revision_of(raw).as_str()) {
        out.push("revision does not match the contents (digest)".to_owned());
    }
    let supply = member(top, "supply")?;
    let excluded = member(supply, "excluded")?;
    let mut sum = 0.0;
    for key in EXCLUDED_ORDER {
        match member(excluded, key)? {
            None | Some(Value::Null) => {}
            v => sum += js_number(v),
        }
    }
    let read = member(supply, "read")?;
    let used = member(supply, "used")?;
    if read.and_then(Value::as_f64) != Some(js_number(used) + sum) {
        out.push(format!(
            "supply: read {} != used {} + excluded {}",
            js_string(read),
            js_string(used),
            number::to_string(sum)
        ));
    }

    let city = member(top, "city")?;
    let districts = list(member(top, "districts")?)?;
    let floor = js_number(member(top, "floor")?);
    for row in std::iter::once(city).chain(districts.iter().map(Some)) {
        let slug = js_string(member(row, "slug")?);
        let cells = list(member(row, "cells")?)?;
        let (mut hidden, mut published_n) = (0, 0.0);
        for cell in cells {
            let cell = Some(cell);
            let band = js_string(member(cell, "band")?);
            let n = member(cell, "n")?;
            if status_is_published(cell)? {
                if n == Some(&Value::Null) || js_number(n) < floor {
                    out.push(format!("{slug}/{band}: published below the floor"));
                }
                if !matches!(n, None | Some(Value::Null)) {
                    published_n += js_number(n);
                }
            } else {
                hidden += 1;
                for key in ["n", "median", "p25", "p75"] {
                    if member(cell, key)? != Some(&Value::Null) {
                        out.push(format!("{slug}/{band}: hidden cell carries figures"));
                        break;
                    }
                }
            }
        }
        let total = member(row, "total")?;
        let total_n = member(total, "n")?;
        if status_is_published(total)? {
            if hidden == 1 {
                out.push(format!(
                    "{slug}: one hidden cell recoverable from the row total"
                ));
            }
            if hidden == 0 && total_n.and_then(Value::as_f64) != Some(published_n) {
                out.push(format!(
                    "{slug}: cells sum to {}, total says {}",
                    number::to_string(published_n),
                    js_string(total_n)
                ));
            }
        } else if total_n != Some(&Value::Null) {
            out.push(format!("{slug}: hidden total carries a figure"));
        }
    }

    let flat: Vec<&Value> = districts
        .iter()
        .filter(|d| d.get("partOf") == Some(&Value::Null))
        .collect();
    if status_is_published(member(city, "total")?)? {
        let mut hidden = 0;
        for district in &flat {
            if !status_is_published(district.get("total"))? {
                hidden += 1;
            }
        }
        if hidden == 1 {
            out.push("total: one hidden district total recoverable from the city total".to_owned());
        }
    }
    for (k, band) in REF_BANDS.iter().enumerate() {
        let top = member(city, "cells")?.and_then(|cells| cells.get(k));
        if top.and_then(|c| c.get("status")).and_then(Value::as_str) != Some("published") {
            continue;
        }
        let mut hidden = 0;
        for district in &flat {
            let cells = member(Some(district), "cells")?;
            if !status_is_published(cells.and_then(|cells| cells.get(k)))? {
                hidden += 1;
            }
        }
        if hidden == 1 {
            out.push(format!(
                "{band}: one hidden district cell recoverable from the city figure"
            ));
        }
    }
    Ok(out)
}

/// The percentages the page prints, one for each district cell.
#[must_use]
pub fn derived_figures(a: &RefAggregate) -> Vec<DerivedFigure> {
    let median = |c: &Value| c.get("median").and_then(Value::as_f64);
    a.districts
        .iter()
        .flat_map(|d| {
            d.cells.iter().enumerate().map(move |(k, cell)| {
                let own = published(cell).then(|| median(cell)).flatten();
                let city = a
                    .city
                    .cells
                    .get(k)
                    .filter(|c| published(c))
                    .and_then(median)
                    .filter(|m| *m > 0.0);
                DerivedFigure {
                    district: d.slug.clone(),
                    band: js_string(cell.get("band")),
                    vs_city_pct: own
                        .zip(city)
                        .map(|(own, city)| number::round((own - city) / city * 100.0)),
                }
            })
        })
        .collect()
}

/// One CSV field. `None` is `undefined`. Only a text is defused against spreadsheet formulas.
fn field(v: Option<&Value>) -> String {
    let s = match v {
        Some(Value::Null) => return String::new(),
        Some(Value::String(s)) if s.starts_with(['=', '+', '-', '@', '\t', '\r']) => {
            format!("'{s}")
        }
        other => js_string(other),
    };
    if s.contains(['"', ',', '\r', '\n']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s
    }
}

/// The aggregate as CSV, long format: `row_total`, `cell`, `supply` and `excluded` records.
#[must_use]
pub fn reference_csv(a: &RefAggregate) -> String {
    let mut lines = vec![REF_CSV_COLUMNS.join(",")];
    let head = [
        Value::from(a.revision.as_str()),
        a.period.get("asOf").cloned().unwrap_or_default(),
        num(a.rules_version),
        num(a.floor),
    ];
    let mut put = |[record, slug, name]: [&str; 3],
                   part_of: Option<&str>,
                   band: Option<&Value>,
                   status: Option<&Value>,
                   n: Option<&Value>,
                   cell: Option<&Value>| {
        let mut fields: Vec<String> = head.iter().map(|v| field(Some(v))).collect();
        for text in [record, slug, name] {
            fields.push(field(Some(&Value::from(text))));
        }
        fields.push(field(Some(&part_of.map_or(Value::Null, Value::from))));
        fields.extend([band, status, n].map(field));
        for key in ["median", "p25", "p75"] {
            let figure = cell.and_then(|c| c.get(key)).unwrap_or(&Value::Null);
            fields.push(field(Some(figure)));
        }
        lines.push(fields.join(","));
    };
    let apartment = Value::from("apartment");
    for r in std::iter::once(&a.city).chain(&a.districts) {
        let part_of = r.part_of.as_deref();
        put(
            ["row_total", &r.slug, &r.name_en],
            part_of,
            Some(&apartment),
            r.total.get("status"),
            r.total.get("n"),
            None,
        );
        for c in &r.cells {
            put(
                ["cell", &r.slug, &r.name_en],
                part_of,
                c.get("band"),
                c.get("status"),
                c.get("n"),
                Some(c),
            );
        }
    }
    let status = Value::from("published");
    let mut city_wide = |record: &str, band: &str, n: Option<&Value>| {
        put(
            [record, "all", "Ho Chi Minh City"],
            None,
            Some(&Value::from(band)),
            Some(&status),
            n,
            None,
        );
    };
    city_wide("supply", "read", a.supply.get("read"));
    city_wide("supply", "used", a.supply.get("used"));
    for key in EXCLUDED_ORDER {
        city_wide(
            "excluded",
            key,
            a.supply.get("excluded").and_then(|e| e.get(key)),
        );
    }
    lines.join("\r\n") + "\r\n"
}

/// Release control: on only with `RENT_REFERENCE_ASSET=1`.
#[must_use]
pub fn rent_reference_enabled(flag: Option<&str>) -> bool {
    flag == Some("1")
}

/// `RENT_REFERENCE_STALE_DAYS` when it is a whole number from 7 to 400, else 45.
#[must_use]
pub fn stale_days(raw: Option<&str>) -> u32 {
    let n = raw.map_or(f64::NAN, number::from_text);
    if n.fract() == 0.0 && (7.0..=400.0).contains(&n) {
        n as u32
    } else {
        DEFAULT_STALE_DAYS
    }
}

/// Whole days between the aggregate's day and `now` in Ho Chi Minh City.
#[must_use]
pub fn reference_freshness(as_of: &str, now_ms: i64, limit_days: u32) -> Freshness {
    // A text `Date.parse` would have to guess at counts as no date.
    let midnight = |day: &str| date::parse(&format!("{day}T00:00:00Z")).unwrap_or(f64::NAN);
    let then = midnight(as_of);
    let age_days = if then.is_finite() {
        number::round((midnight(&hcmc_day(now_ms)) - then) / DAY_MS as f64).max(0.0)
    } else {
        f64::INFINITY
    };
    Freshness {
        state: if age_days > f64::from(limit_days) {
            "stale"
        } else {
            "fresh"
        }
        .to_owned(),
        age_days,
        as_of: as_of.to_owned(),
        limit_days: f64::from(limit_days),
    }
}

fn period_day(a: &RefAggregate) -> String {
    js_string(a.period.get("asOf"))
}

/// What staff should know: nothing approved, the approved one is stale, a newer revision waits for a person.
#[must_use]
pub fn monitor_reference(
    approved: Option<&RefAggregate>,
    latest: Option<&RefAggregate>,
    now_ms: i64,
    limit: Option<u32>,
) -> ReferenceMonitor {
    let Some(approved) = approved else {
        return ReferenceMonitor {
            level: "none".to_owned(),
            messages: vec![
                "No revision is approved: the public page shows no dated comparison.".to_owned(),
            ],
        };
    };
    let limit = limit
        .unwrap_or_else(|| stale_days(std::env::var("RENT_REFERENCE_STALE_DAYS").ok().as_deref()));
    let mut messages = Vec::new();
    let f = reference_freshness(&period_day(approved), now_ms, limit);
    if f.state == "stale" {
        messages.push(format!(
            "The approved revision {} is {} days old (limit {limit}): the page shows it with a stale warning.",
            approved.revision,
            number::to_string(f.age_days),
        ));
    }
    if let Some(latest) = latest.filter(|latest| {
        latest.revision != approved.revision
            && compare_utf16(&period_day(latest), &period_day(approved)).is_ge()
    }) {
        messages.push(format!(
            "Revision {} (as of {}) is computed and waits for approval.",
            latest.revision,
            period_day(latest)
        ));
    }
    ReferenceMonitor {
        level: if messages.is_empty() { "ok" } else { "warn" }.to_owned(),
        messages,
    }
}

fn cell_keys(a: &RefAggregate) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for r in std::iter::once(&a.city).chain(&a.districts) {
        let text = |v: &Value, keys: &[&str]| {
            keys.iter()
                .map(|key| js_string(v.get(key)))
                .collect::<Vec<_>>()
                .join(":")
        };
        map.insert(
            format!("{}|total", r.slug),
            text(&r.total, &["status", "n"]),
        );
        for c in &r.cells {
            map.insert(
                format!("{}|{}", r.slug, js_string(c.get("band"))),
                text(c, &["status", "n", "median", "p25", "p75"]),
            );
        }
    }
    map
}

/// What changed between two revisions, as numbers.
#[must_use]
pub fn describe_change(prev: &RefAggregate, next: &RefAggregate) -> RefChange {
    let (a, b) = (cell_keys(prev), cell_keys(next));
    let all: HashSet<&String> = a.keys().chain(b.keys()).collect();
    let changed = all.iter().filter(|k| a.get(**k) != b.get(**k)).count();
    let supply = |agg: &RefAggregate, key: &str| js_number(agg.supply.get(key));
    RefChange {
        cells_changed: changed as f64,
        cells_total: all.len() as f64,
        read_before: supply(prev, "read"),
        read_after: supply(next, "read"),
        used_before: supply(prev, "used"),
        used_after: supply(next, "used"),
    }
}

#[cfg(test)]
#[path = "rent_reference_tests.rs"]
mod tests;
