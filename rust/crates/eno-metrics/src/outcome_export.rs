//! `src/lib/outcome-export.ts`; unit `area:reach#1`, note `area-reach-1.md`.
//!
//! One page of the weekly outcome cohorts: range, load, aggregate, suppress, document, page.
#![warn(unused, clippy::all, clippy::todo)]

use std::future::Future;

use axum::http::StatusCode;
use eno_core::outcome_store::load_cohort_input;
use eno_db::Db;
use eno_listings::outcome_cohorts::{
    DEFAULT_PAGE, ExportInput, MAX_PAGE, aggregate_cells, build_export, decode_cursor,
    encode_cursor, min_cell_from_env, resolve_range, suppress, week_key,
};
use eno_listings::rent_index::assign_district;
use serde_json::{Value, json};

#[derive(Clone, Debug)]
pub struct Range {
    pub from: i64,
    pub to_exclusive: i64,
    pub week_keys: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Document {
    /// The export with every row, its keys in the order of the answer.
    pub body: serde_json::Map<String, Value>,
    pub snapshot: String,
    pub contract_version: String,
}

/// The cohort rules (`src/lib/outcome-cohorts.ts` and its loader), which the exports ask: the tests answer in their place.
pub trait Cohorts: Clone + Send + Sync + 'static {
    /// The error is the code of the 400.
    fn resolve_range(
        &self,
        from: Option<&str>,
        to: Option<&str>,
        now: i64,
    ) -> Result<Range, &'static str>;
    fn min_cell(&self, raw: Option<&str>) -> u64;
    fn week_key(&self, at: i64) -> String;
    /// `assignDistrict` of the rent index.
    fn district(&self, raw: Option<&str>) -> Option<String>;
    /// Offset and snapshot.
    fn decode_cursor(&self, raw: &str) -> Option<(f64, String)>;
    fn encode_cursor(&self, offset: usize, snapshot: &str) -> String;
    /// The error is for the log.
    fn document(
        &self,
        db: &Db,
        range: &Range,
        min_cell: u64,
        now: i64,
    ) -> impl Future<Output = Result<Document, String>> + Send;
}

/// The rules as the other modules have them.
#[derive(Clone, Copy, Debug)]
pub struct Live;

impl Cohorts for Live {
    fn resolve_range(
        &self,
        from: Option<&str>,
        to: Option<&str>,
        now: i64,
    ) -> Result<Range, &'static str> {
        use eno_listings::outcome_cohorts::RangeError;
        match resolve_range(from, to, now) {
            Ok(r) => Ok(Range {
                from: r.from,
                to_exclusive: r.to_exclusive,
                week_keys: r.week_keys,
            }),
            Err(RangeError::BadWeek) => Err("bad_week"),
            Err(RangeError::BadRange) => Err("bad_range"),
            Err(RangeError::FutureWeek) => Err("future_week"),
            Err(RangeError::RangeTooLong) => Err("range_too_long"),
        }
    }

    fn min_cell(&self, raw: Option<&str>) -> u64 {
        min_cell_from_env(raw)
    }

    fn week_key(&self, at: i64) -> String {
        week_key(at)
    }

    fn district(&self, raw: Option<&str>) -> Option<String> {
        assign_district(raw).map(str::to_owned)
    }

    fn decode_cursor(&self, raw: &str) -> Option<(f64, String)> {
        decode_cursor(Some(raw)).map(|c| (c.offset, c.snapshot))
    }

    fn encode_cursor(&self, offset: usize, snapshot: &str) -> String {
        encode_cursor(offset, snapshot)
    }

    async fn document(
        &self,
        db: &Db,
        range: &Range,
        min_cell: u64,
        now: i64,
    ) -> Result<Document, String> {
        let input = load_cohort_input(db, range.from, range.to_exclusive, now)
            .await
            .map_err(|e| e.to_string())?;
        let doc = build_export(ExportInput {
            publications: suppress(aggregate_cells(&input), min_cell),
            week_keys: range.week_keys.clone(),
            from: range.from,
            to_exclusive: range.to_exclusive,
            k: min_cell,
            now,
        })
        .map_err(|e| e.to_string())?;
        let rows = serde_json::to_value(&doc.rows).map_err(|e| e.to_string())?;
        let body = [
            ("schemaVersion", json!(doc.schema_version)),
            ("contractVersion", json!(doc.contract_version)),
            ("window", doc.window),
            ("definitions", doc.definitions),
            ("coverage", doc.coverage),
            ("weeks", Value::Array(doc.weeks)),
            ("rows", rows),
            ("snapshot", json!(doc.snapshot)),
            ("generatedAt", json!(doc.generated_at)),
        ];
        Ok(Document {
            body: body.into_iter().map(|(k, v)| (k.to_owned(), v)).collect(),
            snapshot: doc.snapshot,
            contract_version: doc.contract_version,
        })
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ExportQuery<'a> {
    pub from: Option<&'a str>,
    pub to: Option<&'a str>,
    pub limit: Option<&'a str>,
    pub cursor: Option<&'a str>,
}

#[derive(Debug)]
pub enum ExportError {
    Refused(StatusCode, &'static str),
    /// The bare 500.
    Failed(String),
}

fn page_limit(limit: Option<&str>) -> Result<usize, ExportError> {
    let Some(text) = limit.filter(|t| !t.is_empty()) else {
        return Ok(DEFAULT_PAGE as usize);
    };
    let n = js_compat::number::from_text(text);
    if !n.is_finite() || n.fract() != 0.0 || n < 1.0 {
        return Err(ExportError::Refused(StatusCode::BAD_REQUEST, "bad_limit"));
    }
    Ok(n.min(MAX_PAGE as f64) as usize)
}

/// The export with its rows cut to one page.
pub async fn build_reach_export<C: Cohorts>(
    cohorts: &C,
    db: &Db,
    q: ExportQuery<'_>,
    min_cell: Option<&str>,
    now: i64,
) -> Result<Document, ExportError> {
    let bad = |code| ExportError::Refused(StatusCode::BAD_REQUEST, code);
    // TypeScript reads the floor before anything else.
    let min_cell = cohorts.min_cell(min_cell);
    let range = cohorts.resolve_range(q.from, q.to, now).map_err(bad)?;
    let limit = page_limit(q.limit)?;
    let cursor = match q.cursor.filter(|c| !c.is_empty()) {
        None => None,
        Some(raw) => Some(
            cohorts
                .decode_cursor(raw)
                .ok_or_else(|| bad("bad_cursor"))?,
        ),
    };

    let mut doc = cohorts
        .document(db, &range, min_cell, now)
        .await
        .map_err(ExportError::Failed)?;
    // A cursor of another snapshot would page across changed data.
    if cursor.as_ref().is_some_and(|(_, s)| *s != doc.snapshot) {
        return Err(ExportError::Refused(
            StatusCode::CONFLICT,
            "snapshot_changed",
        ));
    }
    let offset = cursor.map_or(0.0, |(offset, _)| offset);
    let mut none = Vec::new();
    let rows = doc
        .body
        .get_mut("rows")
        .and_then(Value::as_array_mut)
        .unwrap_or(&mut none);
    let total = rows.len();
    let end = offset + limit as f64;
    // An offset past the end is echoed as it is.
    let start = offset.min(total as f64) as usize;
    let page: Vec<Value> = rows.drain(..).skip(start).take(limit).collect();
    *rows = page;
    let next = (end < total as f64).then(|| cohorts.encode_cursor(end as usize, &doc.snapshot));
    doc.body.insert(
        "page".to_owned(),
        json!({ "offset": offset, "limit": limit, "totalRows": total, "nextCursor": next }),
    );
    Ok(doc)
}
