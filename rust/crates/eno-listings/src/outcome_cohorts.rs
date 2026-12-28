//! `src/lib/outcome-cohorts.ts`; unit `shared:lib#35`, note `shared-lib-35.md`.
//!
//! Weekly outcome cohorts for Reach. Pure: the time is a parameter. One session is one browser tab that landed with consent; it counts below
//! the line and, with what it claimed, above it. An action is credited once, to the week of the earliest session that claimed it, so a
//! late reply raises the number of that original week.
//!
//! `pageRows` is in `eno_metrics::outcome_export`, its only caller.
#![warn(unused, clippy::all, clippy::todo)]

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write;

use eno_base::outcome_contract::{
    ConversationStatus, OUTCOME_CONTRACT_VERSION, QUALIFICATION_WINDOW_MS, classify_conversation,
    consent_held_at, first_valid_listing_by_seller, pair_key,
};
use eno_core::outcome_store::CohortInput;
pub use eno_core::outcome_store::{ConversationClaim, ListingClaim, SessionRow};
use js_compat::order::compare_utf16;
use serde::Serialize;
use serde::ser::Error as _;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub const EXPORT_SCHEMA_VERSION: &str = "1.0.0";
/// An action later than this after its session started is not that session's.
pub const ACTION_CREDIT_WINDOW_MS: i64 = 24 * HOUR_MS;
pub const DEFAULT_PAGE: i64 = 200;
pub const MAX_PAGE: i64 = 500;

const HOUR_MS: i64 = 3_600_000;
const DAY_MS: i64 = 24 * HOUR_MS;
const WEEK_MS: i64 = 7 * DAY_MS;
/// Weeks run from Monday 00:00 in Vietnam, which has no summer time.
const WEEK_TZ_OFFSET_MS: i64 = 7 * HOUR_MS;
/// After a week ends: its last action may still start, and then has its full time to qualify.
const MATURITY_LAG_MS: i64 = ACTION_CREDIT_WINDOW_MS + QUALIFICATION_WINDOW_MS;
const DEFAULT_MIN_CELL: u64 = 10;
const MIN_CELL_FLOOR: f64 = 5.0;
const MAX_WEEKS_PER_REQUEST: i64 = 26;

/// The fewest sessions of a published cell, from `REACH_OUTCOMES_MIN_CELL`.
pub fn min_cell_from_env(raw: Option<&str>) -> u64 {
    let n = raw.map_or(f64::NAN, js_compat::number::from_text);
    if n.is_finite() && n.fract() == 0.0 && n >= MIN_CELL_FLOOR {
        n as u64
    } else {
        DEFAULT_MIN_CELL
    }
}

/// The Monday 00:00 (UTC+7) of the week with `t`.
fn week_start_ms(t: i64) -> i64 {
    let day = (t + WEEK_TZ_OFFSET_MS).div_euclid(DAY_MS);
    // JavaScript's `%`, which answers below zero for days before 1969-12-29.
    let weekday = (day + 3) % 7;
    (day - weekday) * DAY_MS - WEEK_TZ_OFFSET_MS
}

/// The date of that Monday, `2026-11-02`.
pub fn week_key(t: i64) -> String {
    match js_compat::date::utc_fields((week_start_ms(t) + WEEK_TZ_OFFSET_MS) as f64) {
        Some(d) => format!("{}-{:02}-{:02}", d.year, d.month + 1, d.day),
        None => "NaN-NaN-NaN".to_owned(),
    }
}

/// None unless the key is the date of a real Monday.
fn week_start_from_key(key: &str) -> Option<i64> {
    let digits = |from: usize, to: usize| {
        let part = key.get(from..to)?;
        let whole = part.bytes().all(|b| b.is_ascii_digit());
        whole.then(|| part.parse::<f64>().ok()).flatten()
    };
    let dashes = key.len() == 10 && key.get(4..5) == Some("-") && key.get(7..8) == Some("-");
    let (year, month, day) = (digits(0, 4)?, digits(5, 7)?, digits(8, 10)?);
    let midnight = js_compat::date::utc(year, month - 1.0, day, 0.0, 0.0, 0.0, 0.0);
    let start = midnight as i64 - WEEK_TZ_OFFSET_MS;
    (dashes && week_key(start) == key).then_some(start)
}

fn week_status(start: i64, now: i64) -> &'static str {
    let end = start + WEEK_MS;
    if now < end {
        "open"
    } else if now < end + MATURITY_LAG_MS {
        "maturing"
    } else {
        "mature"
    }
}

/// The six numbers of a cell, in the order of the answer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Metrics {
    pub eligible_sessions: u64,
    pub sessions_with_action: u64,
    pub first_valid_listings: u64,
    pub qualified_conversations: u64,
    pub pending_conversations: u64,
    pub expired_conversations: u64,
}

impl Metrics {
    fn add(&mut self, more: &Self) {
        self.eligible_sessions += more.eligible_sessions;
        self.sessions_with_action += more.sessions_with_action;
        self.first_valid_listings += more.first_valid_listings;
        self.qualified_conversations += more.qualified_conversations;
        self.pending_conversations += more.pending_conversations;
        self.expired_conversations += more.expired_conversations;
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Cell {
    pub week: String,
    pub channel: String,
    pub family: String,
    pub lang: String,
    pub market: String,
    #[serde(flatten)]
    pub metrics: Metrics,
}

/// The cells of a week that are too small to show, as one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OtherBucket {
    pub week: String,
    /// This and the next three are always `other`.
    pub channel: &'static str,
    pub family: &'static str,
    pub lang: &'static str,
    pub market: &'static str,
    pub merged_cells: usize,
    #[serde(flatten)]
    pub metrics: Metrics,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WeekPublication {
    pub week: String,
    pub cells: Vec<Cell>,
    /// Only when the bucket itself is large enough to publish.
    pub other: Option<OtherBucket>,
    /// `cells` and `other` hold every session of the week, so its total may be shown.
    pub complete: bool,
    /// Some cells can be neither shown nor merged.
    pub withheld_small_week: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum ExportRow {
    Cell(Cell),
    Other(OtherBucket),
}

fn cell_key(c: &Cell) -> String {
    [&*c.week, &*c.channel, &*c.family, &*c.lang, &*c.market].join("\u{1f}")
}

fn compare_cells(a: &Cell, b: &Cell) -> Ordering {
    compare_utf16(&cell_key(a), &cell_key(b))
}

/// The sessions that may claim, and for each claimed thing the one that gets it.
struct Claims<'a, T> {
    sessions: &'a HashMap<&'a str, (&'a SessionRow, usize)>,
    won: HashMap<String, (&'a SessionRow, usize, T)>,
}

impl<'a, T> Claims<'a, T> {
    fn new(sessions: &'a HashMap<&'a str, (&'a SessionRow, usize)>) -> Self {
        Self {
            sessions,
            won: HashMap::new(),
        }
    }

    /// The earliest session wins, then the lowest id; of one session's claims the first.
    fn claim(&mut self, thing: String, session_id: &str, at: i64, with: T) {
        let Some(&(s, cell)) = self.sessions.get(session_id) else {
            return;
        };
        if at < s.started_at || at > s.started_at + ACTION_CREDIT_WINDOW_MS {
            return;
        }
        let earlier = |old: &SessionRow| {
            let by_time = s.started_at.cmp(&old.started_at);
            by_time.then_with(|| compare_utf16(&s.id, &old.id)).is_lt()
        };
        if self.won.get(&thing).is_none_or(|(old, ..)| earlier(old)) {
            self.won.insert(thing, (s, cell, with));
        }
    }
}

/// ⛔ Small cells and all: never export this without [`suppress`].
pub fn aggregate_cells(input: &CohortInput) -> Vec<Cell> {
    let mut cells: Vec<Cell> = Vec::new();
    let mut cell_at: HashMap<String, usize> = HashMap::new();
    // Each session with the place of its cell. A repeated row counts once.
    let mut sessions: HashMap<&str, (&SessionRow, usize)> = HashMap::new();
    for s in &input.sessions {
        let withdrawn = s
            .consent
            .as_ref()
            .is_some_and(|c| !consent_held_at(Some(c), s.started_at));
        if withdrawn || sessions.contains_key(s.id.as_str()) {
            continue;
        }
        let cell = Cell {
            week: week_key(s.started_at),
            channel: s.channel.clone(),
            family: s.family.clone(),
            lang: s.lang.clone(),
            market: s.market.clone(),
            metrics: Metrics::default(),
        };
        let at = *cell_at.entry(cell_key(&cell)).or_insert_with(|| {
            cells.push(cell);
            cells.len() - 1
        });
        cells[at].metrics.eligible_sessions += 1;
        sessions.insert(&s.id, (s, at));
    }
    let mut acting: HashMap<&str, usize> = HashMap::new();

    // First of the seller's whole history: a listing put up again is not a second first.
    let (firsts, _) = first_valid_listing_by_seller(&input.seller_listings);
    let firsts: HashSet<&str> = firsts.iter().map(|f| f.listing_id.as_str()).collect();
    let mut listings = Claims::new(&sessions);
    for c in &input.listing_claims {
        if firsts.contains(c.listing_id.as_str()) {
            listings.claim(c.listing_id.clone(), &c.session_id, c.initiated_at, ());
        }
    }
    for (s, at, ()) in listings.won.into_values() {
        cells[at].metrics.first_valid_listings += 1;
        acting.insert(&s.id, at);
    }

    let mut talks = Claims::new(&sessions);
    for c in &input.conversation_claims {
        if let Some(m) = c.messages.first() {
            let pair = pair_key(&m.buyer_id, &m.listing_id);
            talks.claim(pair, &c.session_id, c.initiated_at, c);
        }
    }
    for (s, at, c) in talks.won.into_values() {
        let verdict = classify_conversation(&c.messages, &c.replies, c.qualification_at, input.now);
        let metrics = &mut cells[at].metrics;
        let count = match verdict.status {
            ConversationStatus::Qualified => &mut metrics.qualified_conversations,
            ConversationStatus::Pending => &mut metrics.pending_conversations,
            ConversationStatus::Expired => &mut metrics.expired_conversations,
            ConversationStatus::Excluded | ConversationStatus::NoContact => continue,
        };
        *count += 1;
        acting.insert(&s.id, at);
    }
    for at in acting.into_values() {
        cells[at].metrics.sessions_with_action += 1;
    }
    cells.sort_by_cached_key(|c| cell_key(c).encode_utf16().collect::<Vec<u16>>());
    cells
}

/// Folds the cells of a week with fewer than `k` sessions into one bucket. A single folded cell, or a bucket below `k`, could be found by
/// subtracting from a total, so the smallest shown cells follow until the bucket has two cells and `k` sessions. A week that cannot
/// reach that shows neither the bucket nor a total.
pub fn suppress(cells: Vec<Cell>, k: u64) -> Vec<WeekPublication> {
    let mut weeks: BTreeMap<String, Vec<Cell>> = BTreeMap::new();
    for cell in cells {
        weeks.entry(cell.week.clone()).or_default().push(cell);
    }
    let publish = |(week, all): (String, Vec<Cell>)| {
        let (mut keep, small): (Vec<Cell>, Vec<Cell>) = all
            .into_iter()
            .partition(|c| c.metrics.eligible_sessions >= k);
        keep.sort_by(|a, b| {
            let by_size = a
                .metrics
                .eligible_sessions
                .cmp(&b.metrics.eligible_sessions);
            by_size.then_with(|| compare_cells(a, b))
        });
        let mut merged = small.len();
        let mut sum = Metrics::default();
        small.iter().for_each(|c| sum.add(&c.metrics));
        let safe = |merged: usize, sum: &Metrics| merged >= 2 && sum.eligible_sessions >= k;
        let mut keep = keep.into_iter();
        while merged > 0 && !safe(merged, &sum) {
            let Some(next) = keep.next() else { break };
            sum.add(&next.metrics);
            merged += 1;
        }
        let mut cells: Vec<Cell> = keep.collect();
        cells.sort_by(compare_cells);
        let safe = safe(merged, &sum);
        WeekPublication {
            other: safe.then(|| OtherBucket {
                week: week.clone(),
                channel: "other",
                family: "other",
                lang: "other",
                market: "other",
                merged_cells: merged,
                metrics: sum,
            }),
            week,
            cells,
            complete: merged == 0 || safe,
            withheld_small_week: merged > 0 && !safe,
        }
    };
    weeks.into_iter().map(publish).collect()
}

#[derive(Clone, Debug)]
pub struct ExportInput {
    pub publications: Vec<WeekPublication>,
    pub week_keys: Vec<String>,
    pub from: i64,
    pub to_exclusive: i64,
    pub k: u64,
    pub now: i64,
}

/// ⛔ The order of the fields is the order of the answer, and part of the snapshot.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportDoc {
    pub schema_version: String,
    pub contract_version: String,
    pub window: Value,
    pub definitions: Value,
    pub coverage: Value,
    pub weeks: Vec<Value>,
    pub rows: Vec<ExportRow>,
    /// A digest of all the fields above.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub snapshot: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub generated_at: String,
}

fn iso(ms: i64) -> Result<String, serde_json::Error> {
    js_compat::date::to_iso_string(ms as f64)
        .ok_or_else(|| serde_json::Error::custom("Invalid time value"))
}

/// # Errors
/// For a time that is no date.
pub fn build_export(input: ExportInput) -> Result<ExportDoc, serde_json::Error> {
    let mut publications: HashMap<String, WeekPublication> = input
        .publications
        .into_iter()
        .map(|p| (p.week.clone(), p))
        .collect();
    let mut rows = Vec::new();
    let mut weeks = Vec::new();
    for week in &input.week_keys {
        // The keys come from `resolve_range`; TypeScript reckons with 0 for any other.
        let start = week_start_from_key(week).unwrap_or(0);
        let (tracked, folded) = match publications.remove(week) {
            None => (Some(0), "none"),
            Some(p) => {
                let folded = match &p.other {
                    Some(_) => "other",
                    None if p.withheld_small_week => "withheld",
                    None => "none",
                };
                let shown = p.cells.iter().map(|c| &c.metrics);
                let shown = shown.chain(p.other.iter().map(|o| &o.metrics));
                let total: u64 = shown.map(|m| m.eligible_sessions).sum();
                rows.extend(p.cells.into_iter().map(ExportRow::Cell));
                rows.extend(p.other.map(ExportRow::Other));
                (p.complete.then_some(total), folded)
            }
        };
        weeks.push(json!({
            "week": week,
            "start": iso(start)?,
            "end": iso(start + WEEK_MS)?,
            "status": week_status(start, input.now),
            "matureAt": iso(start + WEEK_MS + MATURITY_LAG_MS)?,
            "trackedSessions": tracked,
            "smallCellsFoldedInto": folded,
        }));
    }
    let credit_hours = ACTION_CREDIT_WINDOW_MS / HOUR_MS;
    let mut doc = ExportDoc {
        schema_version: EXPORT_SCHEMA_VERSION.to_owned(),
        contract_version: OUTCOME_CONTRACT_VERSION.to_owned(),
        window: json!({
            "from": iso(input.from)?,
            "toExclusive": iso(input.to_exclusive)?,
            "weeks": input.week_keys,
            "timezone": "UTC+07:00",
            "weekStartsOn": "monday",
        }),
        definitions: json!({
            "session": "One browser tab-session that landed on a public eno.vn page with analytics consent in force; crawlers and staff browsers excluded. Numerator and denominator both count these.",
            "action": "First valid public listing (one per seller, ever) or a delivered first message to a seller (one per buyer-listing pair). Excluded actors never count.",
            "creditRule": format!("An action is credited once, to the week of the session that initiated it (within {credit_hours}h of landing). Qualification matures for 7 days and updates that original week."),
            "qualification": "A seller substantive reply or confirmation within 7 days (inclusive) of the first delivered message. pendingConversations are still inside the window; expiredConversations are not misses of a week still open.",
            "untracked": "Visits without analytics consent are neither counted nor identified.",
            "minCellSessions": input.k,
        }),
        coverage: json!({
            "consentRequired": true,
            "untrackedVisits": "not_counted",
            "sessionCreditWindowHours": credit_hours,
        }),
        weeks,
        rows,
        snapshot: String::new(),
        generated_at: String::new(),
    };
    // Without the time of writing, so equal data gives an equal snapshot.
    let digest = Sha256::digest(js_compat::json::stringify(&doc)?);
    for byte in digest.iter().take(16) {
        let _ = write!(doc.snapshot, "{byte:02x}");
    }
    doc.generated_at = iso(input.now)?;
    Ok(doc)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cursor {
    pub offset: f64,
    pub snapshot: String,
}

pub fn encode_cursor(offset: usize, snapshot: &str) -> String {
    let snapshot = Value::from(snapshot);
    js_compat::base64::encode_url(format!(r#"{{"o":{offset},"s":{snapshot}}}"#).as_bytes())
}

pub fn decode_cursor(raw: Option<&str>) -> Option<Cursor> {
    let bytes = js_compat::base64::decode_lenient(raw?);
    let cursor = js_compat::json::parse(&String::from_utf8_lossy(&bytes)).ok()?;
    let offset = cursor.get("o")?.as_f64()?;
    let snapshot = cursor.get("s")?.as_str()?.to_owned();
    (offset.fract() == 0.0 && offset >= 0.0).then_some(Cursor { offset, snapshot })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RangeError {
    BadWeek,
    BadRange,
    FutureWeek,
    RangeTooLong,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeekRange {
    pub week_keys: Vec<String>,
    pub from: i64,
    pub to_exclusive: i64,
}

/// `from` and `to` are Mondays, both included, by default the last eight weeks. At most 26, and none after the current one.
pub fn resolve_range(
    from: Option<&str>,
    to: Option<&str>,
    now: i64,
) -> Result<WeekRange, RangeError> {
    let current = week_start_ms(now);
    let start = |key: Option<&str>, default: i64| match key.filter(|k| !k.is_empty()) {
        Some(key) => week_start_from_key(key).ok_or(RangeError::BadWeek),
        None => Ok(default),
    };
    let to = start(to, current)?;
    let from = start(from, to - 7 * WEEK_MS)?;
    if from > to {
        return Err(RangeError::BadRange);
    }
    if to > current {
        return Err(RangeError::FutureWeek);
    }
    let weeks = (to - from) / WEEK_MS + 1;
    if weeks > MAX_WEEKS_PER_REQUEST {
        return Err(RangeError::RangeTooLong);
    }
    Ok(WeekRange {
        week_keys: (0..weeks).map(|i| week_key(from + i * WEEK_MS)).collect(),
        from,
        to_exclusive: to + WEEK_MS,
    })
}

#[cfg(test)]
#[path = "outcome_cohorts_tests.rs"]
mod tests;
