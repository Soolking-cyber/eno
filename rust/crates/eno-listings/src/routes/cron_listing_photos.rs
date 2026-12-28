//! `src/app/api/cron/listing-photos/route.ts`; unit `area:cron-listing-photos#1`, note `area-cron-listing-photos-1.md`.
//!
//! The photo sweep: the pass after publish (`listing_photo_pass.rs`) over photos already on the site. This file chooses the
//! rows, keeps the cursors and reports; every write to a listing is the pass's own. Without `PHOTO_RULES_WRITE=1` a run is a
//! dry run.
//!
//! Where it differs from TypeScript: HEAD is a 405 (decision 4), and a run that the service's stop cuts short is a 500.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use axum::extract::{RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Router};
use eno_base::edition::EditionConfig;
use eno_base::eno_run_sellers::ENO_RUN_SELLER_IDS;
use eno_base::listing_removed::LISTING_REMOVED;
use eno_base::listing_where::{
    Column, ListingOrder, ListingWhere, OrderColumn, Scalar, Test, push_order,
};
use eno_base::log::{ErrorInfo, log_error};
use eno_base::review_seat_accounts::STORE_REVIEW_SEAT_EMAILS;
use eno_core::cx::{Cx, Error};
use eno_core::edition_scope::{EditionScope, RequestMemo};
use eno_db::sqlx::{self, Postgres, QueryBuilder};
use eno_db::{BoxFuture, Db, DbError, DbTime, float15};
use eno_guard::{ApiError, Json, cron_allowed, only_get, without_head};
use eno_trust::ai_guard::PhotoCheckLane;
use eno_trust::listing_photo_hold::PHOTO_HELD_NOTE;
use eno_trust::listing_photo_hooks::{photo_check_done, photo_rules_live};
use eno_trust::listing_photo_pass::{
    Breaker, MayWrite, PhotoPassOptions, PhotoPassResult, PhotoPlan, Skip, Wrote, photo_pass_by_id,
};
use eno_trust::listing_photo_queue::PENDING_PHOTO_PREFIX;
use futures_util::FutureExt;
use futures_util::future::join_all;
use indexmap::{IndexMap, IndexSet};
use js_compat::url::Query;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::business_rail::top_business_listings;
use crate::category_rails::{RailOpts, home_category_rails};
use crate::feed_diversity::{
    Diversifiable, GOODS_CATEGORY_SLUGS, GOODS_SEAT_ROWS, HOME_FEED_SEATS, SHARED_SEAT_SELLERS,
    SHARED_SEAT_SUBCATEGORIES, SeatOptions, diversify_by_seller, is_second_hand_goods,
    merge_round_robin, split_repeated_covers,
};
use crate::feed_window::{Diversity, FeedOpts, FeedSource, FeedWindow, SeatRow, SellerRank};
use crate::in_app_listing::push_in_app_only;
use crate::trending_rail::trending_rail_listings;

pub const PATH: &str = "/api/cron/listing-photos";

const DEFAULT_LIMIT: usize = 600;
const MAX_LIMIT: f64 = 5_000.0;
const BUDGET_MS: i64 = 780_000;
const PAGE: usize = 100;
const CONCURRENCY: usize = 4;
const WEEK_MS: i64 = 7 * 24 * 3_600_000;
const DAY_MS: i64 = 24 * 3_600_000;
/// A write committed while the last run read is re-read once.
const SKEW_MS: i64 = 5 * 60_000;
const RUN_WRITES: u32 = 100;
const RUN_LOCK_TTL: Duration = Duration::from_secs(900);
const STATE_TTL: Duration = Duration::from_secs(90 * 24 * 3600);
const PENDING_PER_RUN: i64 = 500;
/// The pending set takes at most one in so many of a run's images.
const PENDING_SHARE: usize = 3;
/// Ranks this close count as equal, and the id decides: the database of the box answers a rank with 15 digits.
const SAME_RANK: f64 = 1e-14;
const SAMPLES: usize = 5;
/// `stopped` of a run that ends because the service stops. No answer shows it: such a run is an error.
const CUT_SHORT: &str = "stop";
/// `PHOTO_CHECK_EXEMPT.categories`.
const EXEMPT_CATEGORIES: [&str; 1] = ["teachers"];
const HOME_FEED_HEAD: usize = 12;
/// Outcomes a storefront is reported for.
const NOTABLE: [&str; 8] = [
    "held",
    "stripped",
    "released",
    "pending",
    "breaker",
    "exempt",
    "not_written",
    "failed",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Dry,
    Write,
}

impl Mode {
    fn key(self, what: &str) -> String {
        let mode = match self {
            Self::Dry => "dry",
            Self::Write => "write",
        };
        format!("listing-photo:{what}:{mode}")
    }
}

fn reported_key(seller_id: &str) -> String {
    format!("listing-photo:tripped-reported:{seller_id}")
}

/// What the address asks for.
#[derive(Debug, PartialEq, Eq)]
struct Params {
    scope: Option<&'static str>,
    limit: usize,
    allow: IndexSet<String>,
    asked_dry: bool,
}

/// `readDryRun`: `dry` and `dryRun` (any case, `_` or `-` between) with 1, true or yes is a dry run, with 0, false or no
/// a real one. Any other value, or another name with "dry" in it, is refused: somebody who typed "dry" never gets a real
/// run.
fn read_dry_run(q: &Query) -> Option<bool> {
    let among =
        |words: &[&str], text: &str| words.iter().any(|word| word.eq_ignore_ascii_case(text));
    let mut dry = false;
    for (name, raw) in q.iter() {
        if !name.to_ascii_lowercase().contains("dry") {
            continue;
        }
        let value = js_compat::text::trim(raw);
        let named = among(&["dry", "dryrun", "dry_run", "dry-run"], name);
        if named && among(&["0", "false", "no"], value) {
            continue;
        }
        if !named || !among(&["1", "true", "yes"], value) {
            return None;
        }
        dry = true;
    }
    Some(dry)
}

/// `None`: a 400.
fn params(query: &str) -> Option<Params> {
    // The `?` is the one `parse` drops: a second one is part of the first name, as it is for `new URL`.
    let q = Query::parse(&format!("?{query}"));
    let asked_dry = read_dry_run(&q)?;
    let scope = match q.get("scope") {
        None => None,
        Some("recent") => Some("recent"),
        Some("backfill") => Some("backfill"),
        Some("full") => Some("full"),
        Some(_) => return None,
    };
    let limit = match q.get("limit") {
        None => DEFAULT_LIMIT,
        Some(text) => {
            let n = js_compat::number::from_text(text);
            if !(n.fract() == 0.0 && (1.0..=MAX_LIMIT).contains(&n)) {
                return None;
            }
            // A whole number from 1 to 5,000.
            n as usize
        }
    };
    let allow: IndexSet<String> = q
        .get("allow")
        .unwrap_or_default()
        .split(',')
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .collect();
    let id = |s: &String| {
        s.len() <= 64
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    };
    if !allow.iter().all(id) {
        return None;
    }
    Some(Params {
        scope,
        limit,
        allow,
        asked_dry,
    })
}

/// The other units' work this route starts; the tests stand in for it.
trait Units: Send + Sync {
    /// The home page's own cards, deduplicated and sorted.
    fn home_ids(&self) -> BoxFuture<'_, Vec<String>>;
    fn pass<'a>(
        &'a self,
        id: &'a str,
        options: &'a PhotoPassOptions,
    ) -> BoxFuture<'a, PhotoPassResult>;
}

struct Site {
    cx: Cx,
    scope: EditionScope,
}

impl Units for Site {
    fn home_ids(&self) -> BoxFuture<'_, Vec<String>> {
        async move { home_ids(&self.cx, &self.scope).await }.boxed()
    }

    fn pass<'a>(
        &'a self,
        id: &'a str,
        options: &'a PhotoPassOptions,
    ) -> BoxFuture<'a, PhotoPassResult> {
        photo_pass_by_id(&self.cx, id, PhotoCheckLane::Sweep, options).boxed()
    }
}

// ---- the run's state ----

/// A12's cap on holds and strips of one run; four passes ask at once.
#[derive(Default)]
struct Cap {
    writes: AtomicU32,
    capped: AtomicBool,
}

impl MayWrite for Cap {
    fn may_write<'a>(
        &'a self,
        _listing_id: &'a str,
        _seller_id: &'a str,
        _plan: &'a PhotoPlan,
    ) -> BoxFuture<'a, Result<bool, Error>> {
        let under = |n: u32| (n < RUN_WRITES).then_some(n + 1);
        let may = self
            .writes
            .try_update(Ordering::SeqCst, Ordering::SeqCst, under)
            .is_ok();
        if !may {
            self.capped.store(true, Ordering::SeqCst);
        }
        std::future::ready(Ok(may)).boxed()
    }
}

#[derive(Clone, sqlx::FromRow)]
struct Row {
    id: String,
    #[sqlx(rename = "sellerId")]
    seller_id: String,
    images: String,
    #[sqlx(rename = "rankScore")]
    rank_score: f64,
    #[sqlx(rename = "updatedAt")]
    updated_at: DbTime,
    #[sqlx(rename = "createdAt")]
    created_at: DbTime,
}

/// The number of pictures: the length of a JSON list, 0 for anything else.
fn image_count(json: &str) -> usize {
    // Ignored values are read as `JSON.parse` reads them: no number is too large and a lone surrogate passes.
    serde_json::from_str::<Vec<serde::de::IgnoredAny>>(json).map_or(0, |list| list.len())
}

/// What one pass did (or, dry, would do).
fn outcomes_of(result: &PhotoPassResult) -> Vec<&'static str> {
    let (plan, dry_run, wrote) = match result {
        PhotoPassResult::Skipped { skip } => {
            return vec![match skip {
                Skip::Gone => "gone",
                Skip::Exempt => "exempt",
                Skip::Marked => "marked",
                Skip::NotPublic => "not_public",
                Skip::Failed => "failed",
            }];
        }
        PhotoPassResult::Done {
            breaker: Some(_), ..
        } => return vec!["breaker"],
        PhotoPassResult::Done {
            plan,
            dry_run,
            wrote,
            ..
        } => (plan, *dry_run, wrote),
    };
    let hold = plan.hold == Some(true);
    let strip = plan.strip.is_some();
    let release = plan.release == Some(true);
    let mut out: Vec<&'static str> = if dry_run {
        [(hold, "held"), (strip, "stripped"), (release, "released")]
            .into_iter()
            .filter_map(|(does, name)| does.then_some(name))
            .collect()
    } else {
        wrote
            .iter()
            .map(|w| match w {
                Wrote::Held => "held",
                Wrote::Stripped => "stripped",
                Wrote::Released => "released",
            })
            .collect()
    };
    if plan.pending == Some(true) {
        out.push("pending");
    }
    if !dry_run && wrote.is_empty() && (hold || strip || release) {
        out.push("not_written");
    }
    if out.is_empty() {
        out.push("clean");
    }
    out
}

struct Run<'u, U> {
    units: &'u U,
    db: Db,
    options: PhotoPassOptions,
    cap: Arc<Cap>,
    dry_run: bool,
    limit: usize,
    deadline: i64,
    counts: IndexMap<&'static str, u64>,
    /// Per storefront: `listings` first, then each outcome in the order first seen.
    stores: IndexMap<String, IndexMap<&'static str, u64>>,
    samples: HashMap<String, Vec<String>>,
    seen: HashSet<String>,
    tripped: IndexSet<String>,
    images: usize,
    stopped: Option<&'static str>,
}

impl<'u, U: Units> Run<'u, U> {
    fn new(units: &'u U, db: Db, p: &Params, dry_run: bool, deadline: i64) -> Self {
        let cap = Arc::new(Cap::default());
        let may_write = (!dry_run).then(|| Arc::clone(&cap) as Arc<dyn MayWrite>);
        Self {
            units,
            db,
            options: PhotoPassOptions {
                dry_run: Some(dry_run),
                allow: p.allow.iter().cloned().collect(),
                may_write,
            },
            cap,
            dry_run,
            limit: p.limit,
            deadline,
            counts: IndexMap::new(),
            stores: IndexMap::new(),
            samples: HashMap::new(),
            seen: HashSet::new(),
            tripped: IndexSet::new(),
            images: 0,
            stopped: None,
        }
    }

    fn left(&mut self) -> bool {
        if self.db.is_stopping() {
            self.stopped = Some(CUT_SHORT);
        }
        if self.stopped.is_none() && self.images >= self.limit {
            self.stopped = Some("limit");
        }
        if self.stopped.is_none() && DbTime::now().millis() >= self.deadline {
            self.stopped = Some("time");
        }
        self.stopped.is_none()
    }

    fn tally(&mut self, row: &Row, result: &PhotoPassResult) {
        let store = self.stores.entry(row.seller_id.clone()).or_default();
        *store.entry("listings").or_default() += 1;
        if let PhotoPassResult::Done {
            breaker: Some(Breaker::Storefront),
            ..
        } = result
        {
            self.tripped.insert(row.seller_id.clone());
        }
        for outcome in outcomes_of(result) {
            *self.counts.entry(outcome).or_default() += 1;
            *store.entry(outcome).or_default() += 1;
            if outcome == "held" || outcome == "stripped" {
                let sample = self.samples.entry(row.seller_id.clone()).or_default();
                if sample.len() < SAMPLES {
                    sample.push(row.id.clone());
                }
            }
        }
    }

    /// Passes `rows`, four at a time, while the budget lasts and at most about `cap` images; how many of them it got
    /// through, in order.
    async fn check(&mut self, rows: &[Row], cap: usize) -> usize {
        let mut done = 0;
        let from = self.images;
        for (at, chunk) in rows.chunks(CONCURRENCY).enumerate() {
            if !self.left() || self.images - from >= cap {
                break;
            }
            let batch: Vec<&Row> = chunk
                .iter()
                .filter(|row| !self.seen.contains(&row.id))
                .collect();
            self.seen.extend(batch.iter().map(|row| row.id.clone()));
            let (units, options) = (self.units, &self.options);
            let results = join_all(batch.iter().map(|row| units.pass(&row.id, options))).await;
            for (row, result) in batch.iter().zip(&results) {
                self.tally(row, result);
                self.images += image_count(&row.images);
            }
            // A row the pass will never act on leaves the queue.
            if !self.dry_run {
                let decided = batch.iter().zip(&results).filter(|(_, result)| {
                    matches!(result, PhotoPassResult::Skipped { skip } if *skip != Skip::Failed)
                });
                join_all(decided.map(|(row, _)| photo_check_done(&self.db, &row.id))).await;
            }
            // A spent lane: stop asking; the cursor stays before this batch.
            let spent = |r: &PhotoPassResult| {
                matches!(
                    r,
                    PhotoPassResult::Done {
                        budget: Some(true),
                        ..
                    }
                )
            };
            if results.iter().any(spent) {
                self.stopped = Some("budget");
                break;
            }
            done = rows.len().min((at + 1) * CONCURRENCY);
        }
        done
    }

    fn storefronts(&self) -> IndexMap<String, Map<String, Value>> {
        self.stores
            .iter()
            .filter(|(_, store)| store.keys().any(|k| NOTABLE.contains(k)))
            .map(|(id, store)| {
                let mut out: Map<String, Value> = store
                    .iter()
                    .map(|(k, n)| ((*k).to_owned(), json!(n)))
                    .collect();
                if let Some(sample) = self.samples.get(id) {
                    out.insert("sample".to_owned(), json!(sample));
                }
                (id.clone(), out)
            })
            .collect()
    }
}

// ---- the rows ----

const ROW_SELECT: &str = r#"SELECT l.id, l."sellerId", l.images, l."rankScore", l."updatedAt", l."createdAt" FROM "Listing" l WHERE "#;

/// `CHECKED`: what the pass may act on. Live or identity-parked, or photo-held; never a teacher, and never an official
/// partner's storefront unless the row still carries the photo mark. A store-review seat is no partner.
fn push_checked(q: &mut QueryBuilder<Postgres>) {
    q.push(r#"(EXISTS (SELECT 1 FROM "Category" c WHERE c.id = l."categoryId" AND c.slug <> ALL("#);
    q.push_bind(EXEMPT_CATEGORIES.map(str::to_owned).to_vec());
    q.push(r#")) AND ((l.status = 'active' AND (l.verified OR l."identityHold")) OR (l."verificationNotes" = "#);
    q.push_bind(PHOTO_HELD_NOTE);
    q.push(" AND l.status <> ");
    q.push_bind(LISTING_REMOVED);
    q.push(r#")) AND (l."verificationNotes" = "#);
    q.push_bind(PHOTO_HELD_NOTE);
    q.push(
        r#" OR NOT EXISTS (SELECT 1 FROM "Seller" s WHERE s.id = l."sellerId" AND s."officialPartner"
 AND NOT EXISTS (SELECT 1 FROM "Profile" p WHERE p.id = s."ownerId" AND p.email IS NOT NULL AND lower(p.email) = ANY("#,
    );
    q.push_bind(STORE_REVIEW_SEAT_EMAILS.map(str::to_owned).to_vec());
    q.push(")))))");
}

fn checked_rows() -> QueryBuilder<Postgres> {
    let mut q = QueryBuilder::new(ROW_SELECT);
    push_checked(&mut q);
    q
}

async fn fetch_rows(db: &Db, mut q: QueryBuilder<Postgres>) -> Result<Vec<Row>, DbError> {
    Ok(q.build_query_as().fetch_all(db).await?)
}

/// The pending set, oldest queued first.
async fn pending_ids(db: &Db) -> Result<Vec<String>, DbError> {
    let keys: Vec<String> = sqlx::query_scalar(
        r#"SELECT key FROM kv_store WHERE key LIKE $1 AND (expires_at IS NULL OR expires_at > now())
 ORDER BY expires_at ASC NULLS FIRST, key LIMIT $2"#,
    )
    .bind(format!("{PENDING_PHOTO_PREFIX}%"))
    .bind(PENDING_PER_RUN)
    .fetch_all(db)
    .await?;
    let strip = |key: String| key.strip_prefix(PENDING_PHOTO_PREFIX).map(str::to_owned);
    Ok(keys.into_iter().filter_map(strip).collect())
}

// ---- recent ----

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Mark {
    at: String,
    id: String,
}

/// The recent scope's two cursors: `at`/`id` on `updatedAt`, `created` on `createdAt`.
#[derive(Serialize, Deserialize)]
struct Marks {
    at: String,
    id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    created: Option<Mark>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Recent {
    queued: usize,
    caught_up: bool,
    mark: String,
}

fn moment(millis: i64) -> Result<DbTime, Error> {
    DbTime::from_millis(millis).ok_or_else(|| Error::Other("a moment out of range".to_owned()))
}

/// `new Date(text)` for a stored mark. Prisma refuses an invalid date, so this does too.
fn mark_time(text: &str) -> Result<DbTime, Error> {
    let millis = js_compat::date::parse(text)
        .ok()
        .filter(|ms| ms.is_finite())
        .ok_or_else(|| Error::Other("a stored mark is no date".to_owned()))?;
    // Whole milliseconds within the range of dates.
    moment(millis as i64)
}

#[derive(Clone, Copy)]
enum Key {
    Updated,
    Created,
}

/// Rows whose `key` is past the mark, read and paged by that same key (then id). Caught up: from this run's start, less
/// the skew.
async fn since_mark<U: Units>(
    run: &mut Run<'_, U>,
    key: Key,
    mut mark: Mark,
    start: i64,
) -> Result<(Mark, bool), Error> {
    let column = match key {
        Key::Updated => r#"l."updatedAt""#,
        Key::Created => r#"l."createdAt""#,
    };
    while run.left() {
        let at = mark_time(&mark.at)?;
        let mut q = checked_rows();
        q.push(" AND (").push(column).push(" > ").push_bind(at);
        q.push(" OR (").push(column).push(" = ").push_bind(at);
        q.push(" AND l.id > ").push_bind(mark.id.clone()).push("))");
        q.push(" ORDER BY ").push(column).push(", l.id LIMIT 100");
        let rows = fetch_rows(&run.db, q).await?;
        let n = run.check(&rows, usize::MAX).await;
        if let Some(last) = n.checked_sub(1).and_then(|i| rows.get(i)) {
            let at = match key {
                Key::Updated => last.updated_at,
                Key::Created => last.created_at,
            };
            mark = Mark {
                at: at.to_string(),
                id: last.id.clone(),
            };
        }
        if n == rows.len() && rows.len() < PAGE {
            let at = moment(start - SKEW_MS)?.to_string();
            return Ok((
                Mark {
                    at,
                    id: String::new(),
                },
                true,
            ));
        }
        if n < rows.len() {
            break;
        }
    }
    Ok((mark, false))
}

async fn sweep_recent<U: Units>(
    run: &mut Run<'_, U>,
    mode: Mode,
    start: i64,
) -> Result<Recent, Error> {
    let pending = pending_ids(&run.db).await?;
    let found = if pending.is_empty() {
        Vec::new()
    } else {
        let mut q = checked_rows();
        q.push(" AND l.id = ANY(")
            .push_bind(pending.clone())
            .push(")");
        fetch_rows(&run.db, q).await?
    };
    // `id IN` answers in the database's order: put the queue's oldest-first order back before the cap.
    let by_id: HashMap<&str, &Row> = found.iter().map(|row| (row.id.as_str(), row)).collect();
    let queued: Vec<Row> = pending
        .iter()
        .filter_map(|id| by_id.get(id.as_str()).map(|row| (*row).clone()))
        .collect();
    // A queued row the pass may no longer act on leaves the queue; a dry run writes nothing.
    if mode == Mode::Write {
        for id in pending.iter().filter(|id| !by_id.contains_key(id.as_str())) {
            photo_check_done(&run.db, id).await;
        }
    }
    let share = run.limit.div_ceil(PENDING_SHARE);
    run.check(&queued, share).await;

    let key = mode.key("recent");
    let db = run.db.clone();
    let saved: Option<Marks> = db.kv().get(&key).await?;
    let first = Mark {
        at: moment(start - DAY_MS)?.to_string(),
        id: String::new(),
    };
    let (from_updated, from_created) = match saved {
        Some(saved) => {
            let updated = Mark {
                at: saved.at,
                id: saved.id,
            };
            let created = saved.created.unwrap_or_else(|| updated.clone());
            (updated, created)
        }
        None => (first.clone(), first),
    };
    let (updated, updated_up) = since_mark(run, Key::Updated, from_updated, start).await?;
    let (created, created_up) = since_mark(run, Key::Created, from_created, start).await?;
    let marks = Marks {
        at: updated.at.clone(),
        id: updated.id,
        created: Some(created),
    };
    db.kv().set(&key, &marks, Some(STATE_TTL)).await?;
    Ok(Recent {
        queued: pending.len(),
        caught_up: updated_up && created_up,
        mark: updated.at,
    })
}

// ---- the walk ----

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Phase {
    Home,
    Ranked,
    Rest,
    Done,
}

#[derive(Clone, Serialize, Deserialize)]
struct After {
    id: String,
    rank: f64,
}

/// Stored as TypeScript stores it: both apps read the same key during the move.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Walk {
    phase: Phase,
    home: Vec<String>,
    after: Option<After>,
    started_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    done_at: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WalkReport {
    phase: Phase,
    #[serde(skip_serializing_if = "Option::is_none")]
    started_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    done_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    home: Option<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum How {
    Continue,
    Restart,
    Due,
}

fn phase_query(walk: &Walk) -> QueryBuilder<Postgres> {
    let after = walk.after.as_ref();
    let mut q = checked_rows();
    if walk.phase == Phase::Ranked {
        q.push(" AND ");
        push_in_app_only(&mut q, "l");
        q.push(" AND l.id <> ALL(")
            .push_bind(walk.home.clone())
            .push(")");
        if let Some(a) = after {
            let near = a.rank.abs() * SAME_RANK;
            q.push(r#" AND (l."rankScore" < "#).push_bind(a.rank - near);
            q.push(r#" OR (l."rankScore" >= "#).push_bind(a.rank - near);
            q.push(r#" AND l."rankScore" <= "#).push_bind(a.rank + near);
            q.push(" AND l.id > ").push_bind(a.id.clone()).push("))");
        }
        q.push(r#" ORDER BY l."rankScore" DESC, l.id LIMIT 100"#);
        return q;
    }
    if walk.phase == Phase::Home {
        q.push(" AND l.id = ANY(")
            .push_bind(walk.home.clone())
            .push(")");
    } else {
        q.push(" AND NOT ");
        push_in_app_only(&mut q, "l");
        q.push(" AND l.id <> ALL(")
            .push_bind(walk.home.clone())
            .push(")");
    }
    if let Some(a) = after {
        q.push(" AND l.id > ").push_bind(a.id.clone());
    }
    q.push(" ORDER BY l.id LIMIT 100");
    q
}

/// The walk. A row whose rank moves past the cursor between runs can be skipped or seen twice.
async fn sweep_walk<U: Units>(
    run: &mut Run<'_, U>,
    mode: Mode,
    how: How,
) -> Result<WalkReport, Error> {
    let key = mode.key("walk");
    let db = run.db.clone();
    let mut stored: Option<Walk> = db.kv().get(&key).await?;
    if let Some(walk) = &stored
        && walk.phase == Phase::Done
    {
        let ended = walk.done_at.as_ref().unwrap_or(&walk.started_at);
        // An unreadable date is never a week old.
        let ended = js_compat::date::parse(ended).unwrap_or(f64::NAN);
        let week_old = DbTime::now().millis() as f64 - ended >= WEEK_MS as f64;
        if how == How::Continue || (how == How::Due && !week_old) {
            return Ok(WalkReport {
                phase: Phase::Done,
                started_at: None,
                done_at: walk.done_at.clone(),
                home: None,
            });
        }
        stored = None;
    }
    let mut walk = match stored {
        Some(walk) => walk,
        None => Walk {
            phase: Phase::Home,
            home: run.units.home_ids().await,
            after: None,
            started_at: DbTime::now().to_string(),
            done_at: None,
        },
    };
    while walk.phase != Phase::Done && run.left() {
        let rows = fetch_rows(&run.db, phase_query(&walk)).await?;
        if rows.is_empty() {
            walk.phase = match walk.phase {
                Phase::Home => Phase::Ranked,
                Phase::Ranked => Phase::Rest,
                Phase::Rest | Phase::Done => Phase::Done,
            };
            walk.after = None;
            if walk.phase == Phase::Done {
                walk.done_at = Some(DbTime::now().to_string());
            }
            db.kv().set(&key, &walk, Some(STATE_TTL)).await?;
            continue;
        }
        let n = run.check(&rows, usize::MAX).await;
        if let Some(last) = n.checked_sub(1).and_then(|i| rows.get(i)) {
            walk.after = Some(After {
                id: last.id.clone(),
                rank: float15(last.rank_score),
            });
        }
        db.kv().set(&key, &walk, Some(STATE_TTL)).await?;
        if n < rows.len() {
            break;
        }
    }
    Ok(WalkReport {
        phase: walk.phase,
        started_at: Some(walk.started_at),
        done_at: walk.done_at,
        home: Some(walk.home.len()),
    })
}

// ---- the home page's cards ----

/// A card of the feed, as much of it as the seat rules read.
#[derive(Clone, sqlx::FromRow)]
struct Card {
    id: String,
    seller_id: String,
    price: f64,
    title: String,
    subcategory: Option<String>,
    listing_type: String,
    condition: Option<String>,
    category: String,
    images: String,
}

impl SeatRow for Card {
    fn id(&self) -> &str {
        &self.id
    }
    fn seller_id(&self) -> Option<&str> {
        Some(&self.seller_id)
    }
    fn price(&self) -> Option<f64> {
        Some(self.price)
    }
    fn title(&self) -> Option<&str> {
        Some(&self.title)
    }
}

impl Diversifiable for Card {
    fn id(&self) -> &str {
        &self.id
    }
    fn seller_id(&self) -> Option<&str> {
        Some(&self.seller_id)
    }
    fn subcategory_slug(&self) -> Option<&str> {
        self.subcategory.as_deref()
    }
    fn listing_type(&self) -> Option<&str> {
        Some(&self.listing_type)
    }
    fn condition(&self) -> Option<&str> {
        self.condition.as_deref()
    }
    fn category_slug(&self) -> Option<&str> {
        Some(&self.category)
    }
}

/// The feed's reads and seat rules, for its first cards.
struct Head {
    db: Db,
    scope: EditionScope,
    memo: RequestMemo,
}

impl Diversity<Card> for Head {
    fn shared_seat_subcategories(&self) -> Vec<String> {
        SHARED_SEAT_SUBCATEGORIES.to_vec()
    }
    fn shared_seat_sellers(&self) -> Vec<Vec<String>> {
        SHARED_SEAT_SELLERS.values().cloned().collect()
    }
    fn goods_category_slugs(&self) -> Vec<String> {
        GOODS_CATEGORY_SLUGS.to_vec()
    }
    fn goods_seat_rows(&self) -> usize {
        GOODS_SEAT_ROWS
    }
    fn is_second_hand_goods(&self, row: &Card) -> bool {
        is_second_hand_goods(row)
    }
    fn merge_round_robin(&self, groups: Vec<Vec<Card>>) -> Vec<Card> {
        merge_round_robin(groups)
    }
    fn split_repeated_covers(&self, rows: Vec<Card>) -> (Vec<Card>, Vec<Card>) {
        split_repeated_covers(rows, |card| Some(card.images.as_str()))
    }
    fn diversify_by_seller(
        &self,
        rows: Vec<Card>,
        shared_seats: bool,
        goods_seats: bool,
    ) -> Vec<Card> {
        let seats = SeatOptions {
            shared_seats,
            goods_seats,
        };
        diversify_by_seller(rows, seats)
    }
}

fn text_of(error: impl std::fmt::Display) -> String {
    error.to_string()
}

impl FeedSource for Head {
    type Row = Card;
    type Error = String;

    fn scope(
        &self,
        where_: ListingWhere,
        teachers: bool,
    ) -> BoxFuture<'_, Result<ListingWhere, String>> {
        async move {
            let scope = self.scope.scoped_listing(Some(&self.memo), teachers).await;
            Ok(scope.map_err(text_of)?.and_onto(where_))
        }
        .boxed()
    }

    fn rows(
        &self,
        where_: ListingWhere,
        order: Arc<[ListingOrder]>,
        skip: usize,
        take: usize,
    ) -> BoxFuture<'_, Result<Vec<Card>, String>> {
        async move {
            let mut q = QueryBuilder::new(
                r#"SELECT l.id, l."sellerId" AS seller_id, l.price, l.title, l."subcategorySlug" AS subcategory,
 l."listingType" AS listing_type, l.condition, c.slug AS category, l.images
 FROM "Listing" l JOIN "Category" c ON c.id = l."categoryId" WHERE "#,
            );
            where_.push_sql(&mut q, "l");
            push_order(&mut q, "l", &order);
            q.push(" LIMIT ").push_bind(i64::try_from(take).map_err(text_of)?);
            q.push(" OFFSET ").push_bind(i64::try_from(skip).map_err(text_of)?);
            q.build_query_as().fetch_all(&self.db).await.map_err(text_of)
        }
        .boxed()
    }

    fn seller_ranks(
        &self,
        where_: ListingWhere,
        take: usize,
    ) -> BoxFuture<'_, Result<Vec<SellerRank>, String>> {
        async move {
            let mut q = QueryBuilder::new(
                r#"SELECT l."sellerId", MAX(l."rankScore") FROM "Listing" l WHERE "#,
            );
            where_.push_sql(&mut q, "l");
            q.push(r#" GROUP BY l."sellerId" ORDER BY MAX(l."rankScore") DESC, l."sellerId" DESC LIMIT "#);
            q.push_bind(i64::try_from(take).map_err(text_of)?);
            q.build_query_as().fetch_all(&self.db).await.map_err(text_of)
        }
        .boxed()
    }

    fn best_rank(&self, where_: ListingWhere) -> BoxFuture<'_, Result<Option<f64>, String>> {
        async move {
            let mut q = QueryBuilder::new(r#"SELECT MAX(l."rankScore") FROM "Listing" l WHERE "#);
            where_.push_sql(&mut q, "l");
            q.build_query_scalar()
                .fetch_one(&self.db)
                .await
                .map_err(text_of)
        }
        .boxed()
    }
}

/// `inAppOnly` as a filter: only listings dealt on eno.
fn in_app_only(where_: ListingWhere) -> ListingWhere {
    let text = |value: &str| Scalar::Text(value.to_owned());
    let sellers = ENO_RUN_SELLER_IDS.iter().map(|id| text(id)).collect();
    ListingWhere::And(vec![
        where_,
        ListingWhere::Or(vec![
            ListingWhere::Is(Column::AffiliateUrl, Test::Null),
            ListingWhere::Is(Column::AffiliateUrl, Test::Equals(text(""))),
        ]),
        ListingWhere::Is(Column::SellerId, Test::NotIn(sellers)),
    ])
}

/// The first twelve of the home feed.
async fn feed_head_ids(db: &Db, scope: &EditionScope) -> Result<Vec<String>, String> {
    let head = Arc::new(Head {
        db: db.clone(),
        scope: scope.clone(),
        memo: RequestMemo::new(),
    });
    let live = ListingWhere::And(vec![
        ListingWhere::Is(Column::Verified, Test::Equals(Scalar::Flag(true))),
        ListingWhere::Is(
            Column::Status,
            Test::Equals(Scalar::Text("active".to_owned())),
        ),
    ]);
    let scoped = head.scope(live, false).await?;
    let order = [OrderColumn::RankScore, OrderColumn::Id].map(|column| ListingOrder {
        column,
        descending: true,
    });
    let options = FeedOpts {
        shared_seats: HOME_FEED_SEATS.shared_seats,
        goods_seats: HOME_FEED_SEATS.goods_seats,
        teachers: false,
        fresh: false,
    };
    let rows = FeedWindow::new(head)
        .head(in_app_only(scoped), &order, options)
        .await
        .map_err(text_of)?;
    let first = rows.into_iter().take(HOME_FEED_HEAD);
    Ok(first.map(|card| card.id).collect())
}

fn logged(op: &str, message: impl std::fmt::Display) {
    let error = ErrorInfo {
        name: None,
        message: message.to_string(),
        stack: None,
    };
    log_error(error, Map::from_iter([("op".to_owned(), Value::from(op))]));
}

/// A rail that failed gives no ids, and the walk goes on without it.
fn or_none(ids: Result<Vec<String>, impl std::fmt::Display>) -> Vec<String> {
    ids.unwrap_or_else(|error| {
        logged("listing-photos.home", error);
        Vec::new()
    })
}

/// The home page's own cards: the category shelves, Trending, Outstanding businesses and the feed's first twelve.
async fn home_ids(cx: &Cx, scope: &EditionScope) -> Vec<String> {
    let memo = RequestMemo::new();
    let (shelves, trending, businesses, feed) = tokio::join!(
        home_category_rails(&cx.db, scope, Some(&memo), Some("vi"), RailOpts::default()),
        trending_rail_listings(cx, None),
        top_business_listings(&cx.db, scope, Some(&memo)),
        feed_head_ids(&cx.db, scope),
    );
    let shelves = shelves.map(|rails| {
        let cards = rails.into_iter().flat_map(|rail| rail.listings);
        cards.map(|card| card.id).collect()
    });
    let trending = trending.map(|cards| {
        let cards = cards.as_array().map(Vec::as_slice).unwrap_or_default();
        let ids = cards.iter().filter_map(|card| card.get("id")?.as_str());
        ids.map(str::to_owned).collect()
    });
    let businesses = businesses.map(|cards| cards.iter().map(|card| card.id.clone()).collect());
    let lists = [
        or_none(shelves),
        or_none(trending),
        or_none(businesses),
        or_none(feed),
    ];
    // JavaScript's default sort; the ids are ASCII.
    let ids: BTreeSet<String> = lists.into_iter().flatten().collect();
    ids.into_iter().collect()
}

// ---- the answer ----

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Report {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    refused: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sellers: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    run_capped: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tripped: Option<Vec<String>>,
    dry_run: bool,
    scope: &'static str,
    limit: usize,
    listings: usize,
    images: usize,
    stopped: Option<&'static str>,
    outcomes: IndexMap<&'static str, u64>,
    storefronts: IndexMap<String, Map<String, Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    recent: Option<Recent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    walk: Option<WalkReport>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Answer {
    #[serde(rename_all = "camelCase")]
    Busy {
        ok: bool,
        skipped: &'static str,
        dry_run: bool,
    },
    Report(Box<Report>),
}

/// The tripped storefronts no run has reported yet, marked reported now. A kv error reports it (again).
async fn report_trips(db: &Db, tripped: &IndexSet<String>) -> Vec<String> {
    let mut out = Vec::new();
    for seller in tripped {
        let key = reported_key(seller);
        let seen: Option<Value> = db.kv().get(&key).await.unwrap_or(None);
        // What JavaScript takes for true.
        let truthy = seen.is_some_and(|v| match v {
            Value::Null => false,
            Value::Bool(b) => b,
            Value::Number(n) => n.as_f64() != Some(0.0),
            Value::String(s) => !s.is_empty(),
            Value::Array(_) | Value::Object(_) => true,
        });
        if truthy {
            continue;
        }
        out.push(seller.clone());
        let mark = json!({ "at": DbTime::now().to_string() });
        if let Err(error) = db.kv().set(&key, &mark, None).await {
            logged("listing-photos.reported", error);
        }
    }
    out
}

fn cut_short(tripped: &IndexSet<String>, capped: bool) -> Error {
    let mut said = "cut short by a stop of the service".to_owned();
    if !tripped.is_empty() {
        let sellers: Vec<&str> = tripped.iter().map(String::as_str).collect();
        said = format!("{said}; mass hold at {}", sellers.join(", "));
    }
    if capped {
        said.push_str("; the run's cap on holds was reached");
    }
    Error::Other(said)
}

async fn swept<U: Units>(
    units: &U,
    db: &Db,
    p: &Params,
    dry_run: bool,
) -> Result<(StatusCode, Answer), Error> {
    let mode = if dry_run { Mode::Dry } else { Mode::Write };
    let start = DbTime::now().millis();
    let mut run = Run::new(units, db.clone(), p, dry_run, start + BUDGET_MS);
    let recent = if matches!(p.scope, None | Some("recent")) {
        Some(sweep_recent(&mut run, mode, start).await?)
    } else {
        None
    };
    let wants_walk = p.scope != Some("recent");
    let walk = if !wants_walk || db.is_stopping() {
        None
    } else {
        let how = match p.scope {
            None => How::Due,
            Some("full") => How::Restart,
            Some(_) => How::Continue,
        };
        Some(sweep_walk(&mut run, mode, how).await?)
    };
    if !dry_run {
        join_all(p.allow.iter().map(|seller| async move {
            if let Err(error) = db.kv().delete(&reported_key(seller)).await {
                logged("listing-photos.reported", error);
            }
        }))
        .await;
    }
    // The cursors are saved: the next run goes on from them. It may not meet these storefronts again, so the line names them; their
    // one-time alert is not spent.
    if run.stopped == Some(CUT_SHORT) || (wants_walk && walk.is_none()) {
        return Err(cut_short(
            &run.tripped,
            run.cap.capped.load(Ordering::SeqCst),
        ));
    }
    // A dry run never spends the one-time alert: its marks are the write runs'.
    let unreported = if dry_run {
        Vec::new()
    } else {
        report_trips(db, &run.tripped).await
    };
    let run_capped = run.cap.capped.load(Ordering::SeqCst);
    let mass_hold = !unreported.is_empty() || run_capped;
    let report = Report {
        ok: !run.counts.contains_key("failed") && !mass_hold,
        refused: mass_hold.then_some("mass_hold"),
        sellers: mass_hold.then_some(unreported),
        run_capped: mass_hold.then_some(run_capped),
        tripped: (!run.tripped.is_empty()).then(|| run.tripped.iter().cloned().collect()),
        dry_run,
        scope: p.scope.unwrap_or("timer"),
        limit: p.limit,
        listings: run.seen.len(),
        images: run.images,
        stopped: run.stopped,
        storefronts: run.storefronts(),
        outcomes: run.counts,
        recent,
        walk,
    };
    let status = if mass_hold {
        StatusCode::INTERNAL_SERVER_ERROR
    } else {
        StatusCode::OK
    };
    Ok((status, Answer::Report(Box::new(report))))
}

/// One run per mode at a time. The lock is released however the sweep ends.
async fn locked<U: Units>(
    units: &U,
    db: &Db,
    p: &Params,
    live: bool,
) -> Result<(StatusCode, Answer), Error> {
    let dry_run = p.asked_dry || !live;
    let mode = if dry_run { Mode::Dry } else { Mode::Write };
    let key = mode.key("run");
    if !db.kv().set_if_absent(&key, &1, Some(RUN_LOCK_TTL)).await? {
        let busy = Answer::Busy {
            ok: true,
            skipped: "busy",
            dry_run,
        };
        return Ok((StatusCode::OK, busy));
    }
    let answer = swept(units, db, p, dry_run).await;
    if let Err(error) = db.kv().delete(&key).await {
        logged("listing-photos.release", error);
    }
    answer
}

/// What `route()` does with an error nobody caught.
fn unhandled(error: &Error) -> ApiError {
    let context = [("op", "route.unhandled"), ("path", PATH), ("method", "GET")];
    let context = context.map(|(name, value)| (name.to_owned(), Value::from(value)));
    let error = ErrorInfo {
        name: None,
        message: error.to_string(),
        stack: None,
    };
    log_error(error, Map::from_iter(context));
    ApiError::internal()
}

/// The one [`EditionScope`] of the route, made on the first run: [`Cx`] has no place for it.
type Scope = Arc<OnceLock<EditionScope>>;

fn edition_scope(cx: &Cx, scope: &Scope) -> Result<EditionScope, Error> {
    if let Some(scope) = scope.get() {
        return Ok(scope.clone());
    }
    let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned))
        .map_err(Error::Other)?;
    let made = scope.get_or_init(|| EditionScope::new(cx.db.clone(), &edition));
    Ok(made.clone())
}

async fn get(
    State(cx): State<Cx>,
    Extension(scope): Extension<Scope>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    if !cron_allowed(cx.config.secret("CRON_SECRET").as_ref(), &headers) {
        return Err(ApiError::not_cron());
    }
    let asked = params(query.as_deref().unwrap_or_default()).ok_or_else(ApiError::bad_request)?;
    let live = photo_rules_live(&cx.config);
    let scope = edition_scope(&cx, &scope).map_err(|error| unhandled(&error))?;
    let db = cx.db.clone();
    // A caller that hangs up (curl after 900 s) must not stop the run and leave its lock behind, nor lose the line about
    // its error.
    let run = db.run_to_end(async move {
        let site = Site { cx, scope };
        let answer = locked(&site, &site.cx.db, &asked, live).await;
        Ok(answer.map_err(|error| unhandled(&error)))
    });
    let (status, answer) = run.await.map_err(|error: Error| unhandled(&error))??;
    Ok((status, Json(answer)).into_response())
}

/// HEAD is a 405 and starts nothing: Next would run the whole job for it (decision 4).
pub fn routes() -> Router<Cx> {
    let router = Router::new()
        .route(PATH, only_get(get))
        .layer(Extension(Scope::default()));
    without_head(router)
}

#[cfg(test)]
#[path = "cron_listing_photos_tests.rs"]
mod tests;
