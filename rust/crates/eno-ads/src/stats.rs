//! `src/lib/ads/stats.ts`; unit `shared:lib/ads#5`, note `shared-lib_ads-5.md`.
//!
//! What an advertiser reads about an ad: viewable impressions, clicks, invalid traffic, reach, and the price paid for the part of the run
//! that is over. Events are counted in memory and written every ten seconds, never one row for each event; the figures are the stored
//! counts plus what is not written yet.
//!
//! One [`AdStats`] for each process, shared by the event route and by every reader. A session, an address or a viewer is remembered only
//! here, and a kill loses what was not written.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fmt, mem,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use eno_db::{Db, DbError, DbErrorKind, DbTime, sqlx};
use indexmap::IndexMap;
use js_compat::{number, text};
use serde::{Serialize, Serializer};

use crate::{
    bank_periods::{BANK_AWAITING, BANK_CANCELLED},
    currency::{AdCurrency, ad_currency},
    x402_config::usdc_text,
};

pub const FLUSH_EVERY: Duration = Duration::from_secs(10);
/// A session's second view or click of one ad counts again after this long.
pub const DEDUPE_MS: i64 = 30 * 60_000;
pub const IP_WINDOW_MS: i64 = 10 * 60_000;
/// Sessions remembered for one ad and UTC day. Past it a new session adds no reach: too few, never too many.
pub const REACH_PER_AD_DAY: usize = 50_000;
/// Bounds of the memories; past them the oldest entries go first.
const MAX_SEEN: usize = 200_000;
const MAX_IPS: usize = 50_000;
const MAX_FLUSH_TRIES: u32 = 3;
const HOUR_MS: i64 = 3_600_000;
const DAY_MS: i64 = 86_400_000;
/// A run is at most 90 days, 2,160 hours.
const MAX_HOURS: i64 = 2_200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AdEventKind {
    Impression,
    Click,
}

impl AdEventKind {
    /// Valid events of one ad from one address in [`IP_WINDOW_MS`]: many phones share the address of a mobile network.
    #[must_use]
    pub const fn cap(self) -> u32 {
        match self {
            Self::Impression => 60,
            Self::Click => 20,
        }
    }

    const fn letter(self) -> char {
        match self {
            Self::Impression => 'i',
            Self::Click => 'c',
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Delta {
    pub impressions: i64,
    pub clicks: i64,
    pub invalid: i64,
    pub reach_new: i64,
}

impl Delta {
    fn add(&mut self, other: Self) {
        self.impressions += other.impressions;
        self.clicks += other.clicks;
        self.invalid += other.invalid;
        self.reach_new += other.reach_new;
    }
}

/// Nothing in it is checked here: the route does that.
#[derive(Clone, Debug)]
pub struct AdEvent<'a> {
    pub ad_id: &'a str,
    pub kind: AdEventKind,
    /// The random id a browser keeps for one session. Without it the address stands in.
    pub sid: Option<&'a str>,
    /// The address as the rate limiter writes it: of IPv6 only the first half.
    pub ip: &'a str,
    /// General invalid traffic: a known bot or a prefetch.
    pub givt: bool,
    /// The ad is paid, runs now, and its creative was not removed.
    pub running: bool,
    pub now: DbTime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recorded {
    Valid,
    /// Counted, as invalid traffic.
    Invalid,
    /// Not counted at all.
    Duplicate,
}

/// Ad, then UTC hour. Both in the order they came, which is the order they are written in.
type Counts = IndexMap<String, IndexMap<DbTime, Delta>>;

struct Entry {
    count: u32,
    until: i64,
    place: u64,
}

/// Keys that lapse. It holds at most `max` of them and forgets the oldest, as a JavaScript `Map` that is trimmed from its front.
struct Lapsing {
    max: usize,
    entries: HashMap<Arc<str>, Entry>,
    order: BTreeMap<u64, Arc<str>>,
    next: u64,
}

impl Lapsing {
    fn new(max: usize) -> Self {
        Self {
            max,
            entries: HashMap::new(),
            order: BTreeMap::new(),
            next: 0,
        }
    }

    fn holds(&self, key: &str, now: i64) -> bool {
        self.entries.get(key).is_some_and(|entry| entry.until > now)
    }

    /// As the newest entry, also when the key was there.
    fn put_last(&mut self, key: &str, until: i64) {
        let key = Arc::<str>::from(key);
        let place = self.next;
        self.next += 1;
        let entry = Entry {
            count: 1,
            until,
            place,
        };
        if let Some(old) = self.entries.insert(key.clone(), entry) {
            self.order.remove(&old.place);
        }
        self.order.insert(place, key);
        while self.entries.len() > self.max {
            let Some((_, oldest)) = self.order.pop_first() else {
                break;
            };
            self.entries.remove(&oldest);
        }
    }

    /// How many came for this key since its window opened, this one included. A window that lapsed opens again in its old place.
    fn count(&mut self, key: &str, now: i64, window: i64) -> u32 {
        match self.entries.get_mut(key) {
            Some(entry) if entry.until > now => entry.count = entry.count.saturating_add(1),
            Some(entry) => (entry.count, entry.until) = (1, now + window),
            None => {
                self.put_last(key, now + window);
                return 1;
            }
        }
        self.entries.get(key).map_or(1, |entry| entry.count)
    }

    fn prune(&mut self, now: i64) {
        let order = &mut self.order;
        self.entries.retain(|_, entry| {
            let keep = entry.until > now;
            if !keep {
                order.remove(&entry.place);
            }
            keep
        });
    }
}

struct State {
    pending: Counts,
    /// Failed flushes of an ad in a row.
    tries: HashMap<String, u32>,
    /// Who saw or clicked what: the 30 minutes.
    seen: Lapsing,
    /// Events of one address, ad and kind: the cap.
    ips: Lapsing,
    /// The sessions that saw an ad on a UTC day, counted from 1970.
    reach: HashMap<(String, i64), HashSet<String>>,
    timer: bool,
    flushing: bool,
}

impl State {
    fn new() -> Self {
        Self {
            pending: Counts::new(),
            tries: HashMap::new(),
            seen: Lapsing::new(MAX_SEEN),
            ips: Lapsing::new(MAX_IPS),
            reach: HashMap::new(),
            timer: false,
            flushing: false,
        }
    }

    fn record(&mut self, e: &AdEvent<'_>) -> Recorded {
        let AdEvent { ad_id, ip, .. } = *e;
        let kind = e.kind.letter();
        let now = e.now.millis();
        if e.givt || !e.running {
            return self.record_invalid(e);
        }
        let who = match e.sid {
            Some(sid) if !sid.is_empty() => format!("s:{sid}"),
            _ => format!("ip:{ip}"),
        };
        let key = format!("{who}|{ad_id}|{kind}");
        if self.seen.holds(&key, now) {
            return Recorded::Duplicate;
        }
        let events = self
            .ips
            .count(&format!("{ip}|{ad_id}|{kind}"), now, IP_WINDOW_MS);
        if events > e.kind.cap() {
            return self.record_invalid(e);
        }
        self.seen.put_last(&key, now + DEDUPE_MS);
        let mut new = Delta::default();
        match e.kind {
            AdEventKind::Click => new.clicks = 1,
            AdEventKind::Impression => {
                new.impressions = 1;
                let day = (ad_id.to_owned(), now.div_euclid(DAY_MS));
                let sessions = self.reach.entry(day).or_default();
                if sessions.len() < REACH_PER_AD_DAY && sessions.insert(who) {
                    new.reach_new = 1;
                }
            }
        }
        self.add(ad_id, hour_of(e.now), new);
        Recorded::Valid
    }

    /// Once for each address, not for each session id, which a client can invent: nobody can push up a rival's invalid figure.
    fn record_invalid(&mut self, e: &AdEvent<'_>) -> Recorded {
        let key = format!("x|{}|{}|{}", e.ip, e.ad_id, e.kind.letter());
        let now = e.now.millis();
        if self.seen.holds(&key, now) {
            return Recorded::Duplicate;
        }
        self.seen.put_last(&key, now + DEDUPE_MS);
        let new = Delta {
            invalid: 1,
            ..Delta::default()
        };
        self.add(e.ad_id, hour_of(e.now), new);
        Recorded::Invalid
    }

    fn add(&mut self, ad_id: &str, hour: DbTime, new: Delta) {
        if !self.pending.contains_key(ad_id) {
            self.pending.insert(ad_id.to_owned(), IndexMap::new());
        }
        if let Some(hours) = self.pending.get_mut(ad_id) {
            hours.entry(hour).or_default().add(new);
        }
    }

    fn pending_for(&self, ad_id: &str) -> Vec<(DbTime, Delta)> {
        let hours = self.pending.get(ad_id).into_iter().flatten();
        hours.map(|(hour, delta)| (*hour, *delta)).collect()
    }

    /// Reach keeps today and yesterday.
    fn prune(&mut self, now: DbTime) {
        let now = now.millis();
        self.seen.prune(now);
        self.ips.prune(now);
        let yesterday = (now - DAY_MS).div_euclid(DAY_MS);
        self.reach.retain(|(_, day), _| *day >= yesterday);
    }
}

fn hour_of(time: DbTime) -> DbTime {
    let past = time.millis().rem_euclid(HOUR_MS);
    DbTime::from(time.as_utc() - Duration::from_millis(past.unsigned_abs()))
}

/// Why a batch was not saved.
enum Unsaved {
    /// The hours have no table, or that table refused them. The totals of the ad may still be saved alone.
    Hours(DbError),
    Other(DbError),
}

impl From<DbError> for Unsaved {
    fn from(error: DbError) -> Self {
        Self::Other(error)
    }
}

impl From<sqlx::Error> for Unsaved {
    /// `/AdStat|42P01/` on the text of Prisma's error, which is Postgres' code and message.
    fn from(error: sqlx::Error) -> Self {
        let hours = error.as_database_error().is_some_and(|error| {
            error.code().as_deref() == Some("42P01") || error.message().contains("AdStat")
        });
        if hours {
            Self::Hours(error.into())
        } else {
            Self::Other(error.into())
        }
    }
}

/// The counters of this process. A clone is another handle to the same ones.
#[derive(Clone)]
pub struct AdStats {
    state: Arc<Mutex<State>>,
    db: Db,
}

/// The memory holds addresses of visitors.
impl fmt::Debug for AdStats {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AdStats").finish_non_exhaustive()
    }
}

/// A flush that runs. Its task owns it, so the flush is over however that task ends, also when nobody waits for it any more.
struct Flushing(AdStats);

impl Drop for Flushing {
    fn drop(&mut self) {
        self.0.lock().flushing = false;
    }
}

impl AdStats {
    /// Once, when the service starts. A second one would count the same session again.
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self {
            state: Arc::new(Mutex::new(State::new())),
            db,
        }
    }

    /// Never held across an `await`.
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Counts one event. Must be called in a Tokio runtime: the first count starts the clock of the next flush.
    pub fn record(&self, e: AdEvent<'_>) -> Recorded {
        let recorded = self.lock().record(&e);
        if recorded != Recorded::Duplicate {
            self.schedule();
        }
        recorded
    }

    /// What was counted for this ad and is not written yet. While a flush writes, its batch is in neither place for a moment.
    #[must_use]
    pub fn pending_for(&self, ad_id: &str) -> Vec<(DbTime, Delta)> {
        self.lock().pending_for(ad_id)
    }

    fn schedule(&self) {
        if mem::replace(&mut self.lock().timer, true) {
            return;
        }
        let stats = self.clone();
        // Past the limit only the waiting ends: `flush` writes, and ends, in a task of its own.
        let limit = FLUSH_EVERY + Duration::from_secs(60);
        self.db.spawn_tracked("ads.stats.flush", limit, async move {
            tokio::select! {
                () = tokio::time::sleep(FLUSH_EVERY) => {}
                // The service stops: write now, or its counts are lost.
                () = stats.db.stopping() => {}
            }
            stats.lock().timer = false;
            stats.flush(DbTime::now()).await;
        });
    }

    /// Writes what was counted. Does nothing while another flush runs; that one starts the clock again if more came meanwhile.
    pub async fn flush(&self, now: DbTime) {
        if mem::replace(&mut self.lock().flushing, true) {
            return;
        }
        let running = Flushing(self.clone());
        let written = self.db.run_to_end(async move {
            let stats = running.0.clone();
            stats.write_all(now).await;
            drop(running);
            if !stats.lock().pending.is_empty() {
                stats.schedule();
            }
            Ok::<(), DbError>(())
        });
        if let Err(error) = written.await {
            tracing::error!(%error, op = "ads.stats.flush");
        }
    }

    async fn write_all(&self, now: DbTime) {
        let batch = mem::take(&mut self.lock().pending);
        for (ad_id, hours) in batch {
            self.write_ad(&ad_id, hours.into_iter().collect()).await;
        }
        self.lock().prune(now);
    }

    /// One ad: its totals and its hours together or not at all. What failed is put back, three times.
    async fn write_ad(&self, ad_id: &str, hours: Vec<(DbTime, Delta)>) {
        let impressions: i64 = hours.iter().map(|(_, d)| d.impressions).sum();
        let clicks: i64 = hours.iter().map(|(_, d)| d.clicks).sum();
        let mut saved = self.save(ad_id, impressions, clicks, hours.clone()).await;
        if matches!(saved, Err(Unsaved::Hours(_))) && (impressions != 0 || clicks != 0) {
            saved = self.save(ad_id, impressions, clicks, Vec::new()).await;
            if saved.is_ok() {
                tracing::info!(adId = ad_id, "ads_stats_no_hourly_table");
            }
        }
        let (Err(Unsaved::Hours(error)) | Err(Unsaved::Other(error))) = saved else {
            self.lock().tries.remove(ad_id);
            return;
        };
        let mut state = self.lock();
        let failed = state.tries.remove(ad_id).unwrap_or(0) + 1;
        // Nobody knows whether these rows were saved. An advertiser pays for the figures, so rather too few than twice.
        if error.kind() == DbErrorKind::CommitUnknown {
            tracing::error!(%error, op = "ads.stats.flush-unknown", adId = ad_id, impressions, clicks);
        } else if failed >= MAX_FLUSH_TRIES {
            tracing::error!(%error, op = "ads.stats.flush-dropped", adId = ad_id, impressions, clicks);
        } else {
            tracing::info!(adId = ad_id, "try" = failed, "ads_stats_flush_retry");
            state.tries.insert(ad_id.to_owned(), failed);
            for (hour, delta) in hours {
                state.add(ad_id, hour, delta);
            }
        }
    }

    async fn save(
        &self,
        ad_id: &str,
        impressions: i64,
        clicks: i64,
        hours: Vec<(DbTime, Delta)>,
    ) -> Result<(), Unsaved> {
        let ad_id = ad_id.to_owned();
        self.db
            .transaction(move |tx| {
                Box::pin(async move {
                    if impressions != 0 || clicks != 0 {
                        // updatedAt: a view is not an edit of the ad, so the column stays.
                        sqlx::query(
                            r#"UPDATE "ListingAd" SET "impressions" = "impressions" + $1::bigint, "clicks" = "clicks" + $2::bigint
                               WHERE "id" = $3"#,
                        )
                        .bind(impressions)
                        .bind(clicks)
                        .bind(&ad_id)
                        .execute(&mut **tx)
                        .await?;
                    }
                    for (hour, delta) in &hours {
                        sqlx::query(
                            r#"INSERT INTO "AdStat" ("adId", "bucket", "impressions", "clicks", "invalid", "reachNew")
                               VALUES ($1, $2, $3::bigint, $4::bigint, $5::bigint, $6::bigint)
                               ON CONFLICT ("adId", "bucket") DO UPDATE SET
                                 "impressions" = "AdStat"."impressions" + EXCLUDED."impressions",
                                 "clicks" = "AdStat"."clicks" + EXCLUDED."clicks",
                                 "invalid" = "AdStat"."invalid" + EXCLUDED."invalid",
                                 "reachNew" = "AdStat"."reachNew" + EXCLUDED."reachNew""#,
                        )
                        .bind(&ad_id)
                        .bind(hour)
                        .bind(delta.impressions)
                        .bind(delta.clicks)
                        .bind(delta.invalid)
                        .bind(delta.reach_new)
                        .execute(&mut **tx)
                        .await?;
                    }
                    Ok(())
                })
            })
            .await
    }

    /// The stored hours and the counts of this process, live to the event. Impressions and clicks are the ad's own totals, so a caller that
    /// passes only the last days still shows the whole run; invalid traffic and reach exist by hour only and cover the hours passed.
    pub fn figures(
        &self,
        ad: &AdFacts,
        rows: &[HourRow],
        now: DbTime,
    ) -> Result<AdFigures, BadAmount> {
        figures_of(ad, rows, &self.pending_for(&ad.id), now)
    }

    /// `None`: not an ad of this shop, or a bank order that is not paid or was cancelled, which is no ad yet.
    pub async fn shop_ad_figures(
        &self,
        ad_id: &str,
        seller_id: &str,
        now: DbTime,
    ) -> Result<Option<AdFigures>, AdStatsError> {
        if seller_id.is_empty()
            || !is_ad_id(ad_id)
            // Postgres refuses a NUL, and no shop has one.
            || seller_id.contains('\0')
        {
            return Ok(None);
        }
        let ad = sqlx::query_as::<_, AdFacts>(
            r#"SELECT "id", "listingId", "creativeId", "status", "startsAt", "endsAt", "amount", "asset", "impressions", "clicks"
               FROM "ListingAd" WHERE "id" = $1 AND "sellerId" = $2"#,
        )
        .bind(ad_id)
        .bind(seller_id)
        .fetch_optional(&self.db)
        .await?;
        let Some(ad) = ad.filter(|ad| ![BANK_AWAITING, BANK_CANCELLED].contains(&&*ad.status))
        else {
            return Ok(None);
        };
        let rows = sqlx::query_as::<_, HourRow>(
            r#"SELECT "bucket", "impressions", "clicks", "invalid", "reachNew" FROM "AdStat"
               WHERE "adId" = $1 ORDER BY "bucket" LIMIT $2"#,
        )
        .bind(ad_id)
        .bind(MAX_HOURS)
        .fetch_all(&self.db)
        .await?;
        Ok(Some(self.figures(&ad, &rows, now)?))
    }
}

/// `^[A-Za-z0-9_-]{1,64}$`
fn is_ad_id(id: &str) -> bool {
    let known = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-');
    (1..=64).contains(&id.len()) && id.bytes().all(known)
}

/// [`AdStats::shop_ad_figures`] of the shop of an API key, read by functions that look the key up (`scripts/rust-login-ads.sql`). What another
/// process has counted and not yet written, up to ten seconds of it, is not in the figures.
///
/// # Errors
/// Those of the database, and an amount that is no number.
pub async fn key_ad_figures(
    db: &Db,
    key_id: &str,
    ad_id: &str,
    now: DbTime,
) -> Result<Option<AdFigures>, AdStatsError> {
    if !is_ad_id(ad_id) {
        return Ok(None);
    }
    let ad: Option<AdFacts> = sqlx::query_as(
        r#"SELECT id, "listingId", "creativeId", status, "startsAt", "endsAt", amount, asset, impressions, clicks FROM public.ad_of_key($1, $2)"#,
    )
    .bind(key_id)
    .bind(ad_id)
    .fetch_optional(db)
    .await?;
    let Some(ad) = ad else {
        return Ok(None);
    };
    let rows: Vec<HourRow> = sqlx::query_as(
        r#"SELECT bucket, impressions, clicks, invalid, "reachNew" FROM public.ad_hours_of_key($1, $2)"#,
    )
    .bind(key_id)
    .bind(ad_id)
    .fetch_all(db)
    .await?;
    Ok(Some(figures_of(&ad, &rows, &[], now)?))
}

/// The stored price is no whole number. Checkout writes digits only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadAmount;

impl fmt::Display for BadAmount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the amount of an ad is not a whole number")
    }
}

impl std::error::Error for BadAmount {}

/// A missing table or column is a [`DbErrorKind::SchemaMismatch`] in [`AdStatsError::Db`].
#[derive(Debug)]
pub enum AdStatsError {
    Db(DbError),
    Amount(BadAmount),
}

impl From<sqlx::Error> for AdStatsError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(error.into())
    }
}

impl From<BadAmount> for AdStatsError {
    fn from(error: BadAmount) -> Self {
        Self::Amount(error)
    }
}

impl fmt::Display for AdStatsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Db(error) => error.fmt(f),
            Self::Amount(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for AdStatsError {}

/// What the figures need of a row of `ListingAd`.
#[derive(Clone, Debug, sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
pub struct AdFacts {
    pub id: String,
    pub listing_id: Option<String>,
    pub creative_id: Option<String>,
    pub status: String,
    pub starts_at: Option<DbTime>,
    pub ends_at: Option<DbTime>,
    /// In the smallest unit of its currency: millionths of a USDC, or whole đồng.
    pub amount: String,
    pub asset: String,
    pub impressions: i32,
    pub clicks: i32,
}

#[derive(Clone, Debug, sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
pub struct HourRow {
    pub bucket: DbTime,
    pub impressions: i32,
    pub clicks: i32,
    pub invalid: i32,
    pub reach_new: i32,
}

/// Write it with `js_compat::json::stringify`: a frequency of 3 is `3` in JavaScript, not `3.0`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AdFigures {
    pub ad_id: String,
    pub listing_id: Option<String>,
    pub creative_id: Option<String>,
    pub status: String,
    pub starts_at: Option<DbTime>,
    pub ends_at: Option<DbTime>,
    pub totals: AdTotals,
    pub hourly: Vec<AdHour>,
    pub updated_at: DbTime,
}

/// Money is in the ad's own currency; the fields of the other one are null. Never a conversion.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AdTotals {
    pub impressions: i64,
    pub clicks: i64,
    pub invalid: i64,
    /// Clicks for each impression, 4 decimals.
    pub ctr: Option<f64>,
    /// Sessions that saw it, each once a UTC day.
    pub reach: i64,
    /// Impressions for each of them, 2 decimals.
    pub frequency: Option<f64>,
    #[serde(serialize_with = "currency_code")]
    pub currency: AdCurrency,
    /// The price paid, for the part of the run that is over.
    pub spend_usdc: Option<String>,
    pub paid_usdc: Option<String>,
    /// The spend for 1,000 impressions, and for one click.
    pub ecpm_usdc: Option<String>,
    pub ecpc_usdc: Option<String>,
    pub spend_vnd: Option<f64>,
    pub paid_vnd: Option<f64>,
    pub ecpm_vnd: Option<f64>,
    pub ecpc_vnd: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AdHour {
    pub hour_utc: DbTime,
    pub hour_ict: String,
    pub impressions: i64,
    pub clicks: i64,
    pub invalid: i64,
    pub reach_new: i64,
}

fn currency_code<S: Serializer>(currency: &AdCurrency, to: S) -> Result<S::Ok, S::Error> {
    to.serialize_str(match currency {
        AdCurrency::Usdc => "USDC",
        AdCurrency::Vnd => "VND",
    })
}

/// The hour as Vietnam reads it: `2026-11-25 15:00 ICT`.
fn ict_label(hour: DbTime) -> String {
    let there = hour.as_utc().checked_add(time::Duration::hours(7));
    let there = DbTime::from(there.unwrap_or(hour.as_utc())).to_string();
    let (day, clock) = there.split_once('T').unwrap_or_default();
    format!("{day} {} ICT", clock.get(..5).unwrap_or_default())
}

pub(crate) fn figures_of(
    ad: &AdFacts,
    rows: &[HourRow],
    pending: &[(DbTime, Delta)],
    now: DbTime,
) -> Result<AdFigures, BadAmount> {
    let mut hours: BTreeMap<DbTime, Delta> = BTreeMap::new();
    for row in rows {
        let stored = Delta {
            impressions: row.impressions.into(),
            clicks: row.clicks.into(),
            invalid: row.invalid.into(),
            reach_new: row.reach_new.into(),
        };
        hours.insert(row.bucket, stored);
    }
    let mut impressions = i64::from(ad.impressions);
    let mut clicks = i64::from(ad.clicks);
    for (hour, delta) in pending {
        impressions += delta.impressions;
        clicks += delta.clicks;
        hours.entry(*hour).or_default().add(*delta);
    }
    let invalid = hours.values().map(|d| d.invalid).sum();
    let reach: i64 = hours.values().map(|d| d.reach_new).sum();

    let rate = |part: i64, whole: i64, scale: f64| {
        (whole != 0).then(|| number::round(part as f64 / whole as f64 * scale) / scale)
    };
    let spend = spend_atomic(
        &ad.amount,
        &ad.status,
        ad.starts_at,
        ad.ends_at,
        now.millis(),
    )?;
    let ecpm = match impressions {
        0 => None,
        n => Some(spend.checked_mul(1000).ok_or(BadAmount)? / i128::from(n)),
    };
    let ecpc = (clicks != 0).then(|| spend / i128::from(clicks));
    let currency = ad_currency(&ad.asset);
    let usdc = |atomic: Option<String>| match (currency, atomic) {
        (AdCurrency::Usdc, Some(atomic)) => usdc_text(&atomic).map(Some).map_err(|_| BadAmount),
        _ => Ok(None),
    };
    let vnd =
        |dong: Option<f64>| dong.filter(|dong| currency == AdCurrency::Vnd && dong.is_finite());
    let text = |n: i128| n.to_string();
    let float = |n: i128| n as f64;
    Ok(AdFigures {
        ad_id: ad.id.clone(),
        listing_id: ad.listing_id.clone(),
        creative_id: ad.creative_id.clone(),
        status: ad.status.clone(),
        starts_at: ad.starts_at,
        ends_at: ad.ends_at,
        totals: AdTotals {
            impressions,
            clicks,
            invalid,
            ctr: rate(clicks, impressions, 10_000.0),
            reach,
            frequency: rate(impressions, reach, 100.0),
            currency,
            spend_usdc: usdc(Some(text(spend)))?,
            paid_usdc: usdc(Some(ad.amount.clone()))?,
            ecpm_usdc: usdc(ecpm.map(text))?,
            ecpc_usdc: usdc(ecpc.map(text))?,
            spend_vnd: vnd(Some(float(spend))),
            paid_vnd: vnd(Some(number::from_text(&ad.amount))),
            ecpm_vnd: vnd(ecpm.map(float)),
            ecpc_vnd: vnd(ecpc.map(float)),
        },
        hourly: hours
            .into_iter()
            .map(|(hour, d)| AdHour {
                hour_utc: hour,
                hour_ict: ict_label(hour),
                impressions: d.impressions,
                clicks: d.clicks,
                invalid: d.invalid,
                reach_new: d.reach_new,
            })
            .collect(),
        updated_at: now,
    })
}

/// The price paid for the part of the run that is over, in the smallest unit of the ad's currency, rounded down. The amount is only read
/// of an ad that runs or ran.
pub fn spend_atomic(
    amount: &str,
    status: &str,
    starts_at: Option<DbTime>,
    ends_at: Option<DbTime>,
    now_ms: i64,
) -> Result<i128, BadAmount> {
    let (Some(start), Some(end)) = (starts_at, ends_at) else {
        return Ok(0);
    };
    let total = end.millis() - start.millis();
    if status != "active" || total <= 0 {
        return Ok(0);
    }
    let elapsed = now_ms.saturating_sub(start.millis()).clamp(0, total);
    let share = big_int(amount)?
        .checked_mul(elapsed.into())
        .ok_or(BadAmount)?;
    Ok(share / i128::from(total))
}

/// `BigInt(text)`, up to what an `i128` holds.
fn big_int(amount: &str) -> Result<i128, BadAmount> {
    let digits = text::trim(amount);
    if digits.is_empty() {
        return Ok(0);
    }
    let radix = match digits.get(..2) {
        Some("0x" | "0X") => 16,
        Some("0o" | "0O") => 8,
        Some("0b" | "0B") => 2,
        _ => return digits.parse().map_err(|_| BadAmount),
    };
    // Rust would take a sign here.
    if !digits[2..].starts_with(|c: char| c.is_digit(radix)) {
        return Err(BadAmount);
    }
    i128::from_str_radix(&digits[2..], radix).map_err(|_| BadAmount)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use eno_db::sqlx::{Connection, PgConnection};
    use eno_db::{DbConfig, RoleCheck};
    use serde_json::{Value, json};

    use super::*;

    const T0: i64 = 1_795_594_200_000; // 2026-11-25T08:10:00Z

    fn at(ms: i64) -> DbTime {
        DbTime::from_millis(ms).unwrap()
    }

    fn time(ms: &Value) -> Option<DbTime> {
        ms.as_i64().map(at)
    }

    fn event<'a>(ad_id: &'a str, kind: &str, sid: Option<&'a str>, ip: &'a str) -> AdEvent<'a> {
        AdEvent {
            ad_id,
            kind: match kind {
                "i" => AdEventKind::Impression,
                "c" => AdEventKind::Click,
                other => panic!("{other}"),
            },
            sid,
            ip,
            givt: false,
            running: true,
            now: at(T0),
        }
    }

    fn word(recorded: Recorded) -> &'static str {
        match recorded {
            Recorded::Valid => "valid",
            Recorded::Invalid => "invalid",
            Recorded::Duplicate => "duplicate",
        }
    }

    fn hours<'a>(hours: impl IntoIterator<Item = (&'a DbTime, &'a Delta)>) -> Value {
        hours
            .into_iter()
            .map(|(h, d)| json!([h.millis(), d.impressions, d.clicks, d.invalid, d.reach_new]))
            .collect()
    }

    fn pending(state: &State, ad_id: &str) -> Value {
        hours(state.pending_for(ad_id).iter().map(|(h, d)| (h, d)))
    }

    /// `oracle/memory.ts`: random events, each with the answer of the TypeScript, and what each flush wrote.
    fn counting(recorded: &str) -> usize {
        let mut steps_seen = 0;
        for line in recorded.lines() {
            let line: Value = serde_json::from_str(line).unwrap();
            let mut state = State::new();
            for step in line[0].as_array().unwrap() {
                steps_seen += 1;
                let now = time(&step[0]).unwrap();
                if let Some(written) = step[1].as_array() {
                    let batch = mem::take(&mut state.pending);
                    let batch: Value = batch.iter().map(|(ad, h)| json!([ad, hours(h)])).collect();
                    let written: Value = written.iter().map(|w| json!([w[0], w[1]])).collect();
                    assert_eq!(batch, written);
                    state.prune(now);
                    continue;
                }
                let text = |n: usize| step[n].as_str().unwrap();
                let e = AdEvent {
                    givt: step[5] == 1,
                    running: step[6] == 1,
                    now,
                    ..event(text(1), text(2), step[3].as_str(), text(4))
                };
                assert_eq!(word(state.record(&e))[..1], *text(7), "{step}");
            }
            let left: Value = ["ad1", "ad2", "a|d", "none"]
                .iter()
                .map(|ad| pending(&state, ad))
                .collect();
            assert_eq!(left, line[1]);
        }
        steps_seen
    }

    #[test]
    fn events_count_as_in_typescript() {
        let recorded = include_str!("../tests/fixtures/shared-lib_ads-5-counting.jsonl");
        assert!(counting(recorded) > 1000);
    }

    /// The TypeScript's answers are printed by `oracle/bounds.ts`.
    #[test]
    fn the_memories_are_bounded() {
        let mut state = State::new();
        let go = |state: &mut State, ad: &str, kind: &str, sid: &str, ip: &str, later: i64| {
            let now = at(T0 + later);
            word(state.record(&AdEvent {
                now,
                ..event(ad, kind, Some(sid), ip)
            }))
        };
        for i in 0..50_010 {
            let ip = format!("ip{}", i / 60);
            go(&mut state, "ad", "i", &format!("s{i}"), &ip, 0);
        }
        let seen: i64 = state
            .pending_for("ad")
            .iter()
            .map(|x| x.1.impressions)
            .sum();
        let reach: i64 = state.pending_for("ad").iter().map(|x| x.1.reach_new).sum();
        assert_eq!((seen, reach), (50_010, 50_000));
        for i in 0..150_001 {
            let ip = format!("q{}", i / 20);
            go(&mut state, "b", "c", &format!("t{i}"), &ip, 1);
        }
        assert_eq!(state.seen.order.len(), MAX_SEEN);
        let again = ["s12", "s11", "s10"].map(|sid| go(&mut state, "ad", "i", sid, "fresh", 2));
        assert_eq!(again, ["duplicate", "duplicate", "valid"]);

        // An address whose window lapsed keeps its old place, so it is the first to be forgotten.
        let mut state = State::new();
        for (name, ip, later) in [
            ("o", "old", 0),
            ("n", "next", 600_000),
            ("p", "old", 600_000),
        ] {
            for i in 0..20 {
                go(&mut state, "ad", "c", &format!("{name}{i}"), ip, later);
            }
        }
        assert_eq!(go(&mut state, "ad", "c", "z1", "next", 600_001), "invalid");
        assert_eq!(go(&mut state, "ad", "c", "z2", "old", 600_001), "invalid");
        for i in 0..49_999 {
            let ip = format!("g{i}");
            go(&mut state, "ad", "c", &format!("f{i}"), &ip, 600_002);
        }
        assert_eq!(state.ips.order.len(), MAX_IPS);
        assert_eq!(
            go(&mut state, "ad", "c", "z3", "next", 600_003),
            "duplicate"
        );
        assert_eq!(go(&mut state, "ad", "c", "z4", "old", 600_003), "valid");

        state.prune(at(T0 + 10 * DAY_MS));
        assert!(state.seen.entries.is_empty() && state.seen.order.is_empty());
        assert!(state.ips.entries.is_empty() && state.ips.order.is_empty());
        assert!(state.reach.is_empty());
    }

    fn int(n: &Value) -> i32 {
        n.as_i64().unwrap().try_into().unwrap()
    }

    /// `oracle/memory.ts`: ads with prices no shop would have, stored hours in any order, and counts that are not written.
    fn figures(recorded: &str, money: bool) -> usize {
        for line in recorded.lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let text = |n: usize| case[n].as_str().map(str::to_owned);
            let ad = AdFacts {
                id: "ad1".into(),
                listing_id: text(0),
                creative_id: text(1),
                status: text(2).unwrap(),
                starts_at: time(&case[3]),
                ends_at: time(&case[4]),
                amount: text(5).unwrap(),
                asset: text(6).unwrap(),
                impressions: int(&case[7]),
                clicks: int(&case[8]),
            };
            let now = time(&case[11]).unwrap();
            let spend = spend_atomic(
                &ad.amount,
                &ad.status,
                ad.starts_at,
                ad.ends_at,
                now.millis(),
            );
            assert_eq!(spend.ok().map(|n| n.to_string()), text(12), "{line}");
            if !money {
                continue;
            }
            let rows: Vec<HourRow> = case[9]
                .as_array()
                .unwrap()
                .iter()
                .map(|row| HourRow {
                    bucket: time(&row[0]).unwrap(),
                    impressions: int(&row[1]),
                    clicks: int(&row[2]),
                    invalid: int(&row[3]),
                    reach_new: int(&row[4]),
                })
                .collect();
            let mut state = State::new();
            for e in case[10].as_array().unwrap() {
                let text = |n: usize| e[n].as_str().unwrap();
                state.record(&AdEvent {
                    givt: e[3] == 1,
                    now: time(&e[4]).unwrap(),
                    ..event(text(0), text(1), Some(text(2)), "1")
                });
            }
            let got = figures_of(&ad, &rows, &state.pending_for("ad1"), now);
            let got = got.ok().map(|f| js_compat::json::stringify(&f).unwrap());
            assert_eq!(got, text(13), "{line}");
        }
        recorded.lines().count()
    }

    const FIGURES: &str = include_str!("../tests/fixtures/shared-lib_ads-5-figures.jsonl");

    #[test]
    fn the_spend_is_the_part_of_the_price_that_ran() {
        assert!(figures(FIGURES, false) > 70);
    }

    #[test]
    fn figures_as_in_typescript() {
        assert!(figures(FIGURES, true) > 70);
    }

    #[test]
    #[ignore = "needs ENO_ADS_STATS_FULL, the folder of the unpacked full recording"]
    fn the_full_recording() {
        let folder = std::env::var("ENO_ADS_STATS_FULL").unwrap();
        let read = |name: &str| {
            std::fs::read_to_string(format!("{folder}/shared-lib_ads-5-{name}.jsonl")).unwrap()
        };
        let counted = counting(&read("counting"));
        eprintln!("{counted} steps, {} ads", figures(&read("figures"), true));
    }

    /// Nobody listens there.
    fn away() -> Db {
        let config = DbConfig::new("postgresql://nobody@127.0.0.1:9/none").unwrap();
        Db::open(&config).unwrap()
    }

    #[tokio::test]
    async fn an_unsaved_batch_is_put_back_twice_and_then_dropped() {
        let stats = AdStats::new(away());
        assert_eq!(
            stats.record(event("ad1", "i", Some("a"), "1")),
            Recorded::Valid
        );
        stats.flush(at(T0)).await;
        stats.record(event("ad1", "i", Some("b"), "1"));
        let both = Delta {
            impressions: 2,
            reach_new: 2,
            ..Delta::default()
        };
        let hour = at(T0 - 600_000);
        assert_eq!(stats.pending_for("ad1"), [(hour, both)]);
        stats.flush(at(T0)).await;
        assert_eq!(stats.pending_for("ad1"), [(hour, both)]);
        stats.flush(at(T0)).await;
        assert!(stats.pending_for("ad1").is_empty());
        assert!(stats.lock().tries.is_empty() && !stats.lock().flushing);
        assert_eq!(
            stats.record(event("ad1", "i", Some("a"), "1")),
            Recorded::Duplicate
        );
    }

    /// `flush` is asked once, which starts the write, and is then dropped, as the time limit of `schedule` does.
    async fn flush_without_waiting(stats: &AdStats) {
        tokio::select! {
            biased;
            () = stats.flush(at(T0)) => panic!("written at once"),
            () = std::future::ready(()) => {}
        }
        assert!(stats.lock().flushing);
    }

    async fn flushed(stats: &AdStats) {
        let ended = async {
            while stats.lock().flushing {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        let ended = tokio::time::timeout(Duration::from_secs(8), ended).await;
        assert!(ended.is_ok(), "still flushing");
    }

    #[tokio::test]
    async fn a_flush_nobody_waits_for_lets_the_next_one_write() {
        let stats = AdStats::new(away());
        stats.lock().record(&event("ad1", "i", Some("a"), "1"));
        flush_without_waiting(&stats).await;
        flushed(&stats).await;
        assert_eq!(stats.pending_for("ad1").len(), 1, "put back");
        tokio::task::yield_now().await;
        assert!(stats.lock().timer, "its clock runs");
        stats.flush(at(T0)).await;
        assert_eq!(stats.lock().tries["ad1"], 2);
    }

    #[test]
    fn a_flush_that_breaks_off_is_over() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let stats = runtime.block_on(async {
            let stats = AdStats::new(away());
            stats.lock().record(&event("ad1", "i", Some("a"), "1"));
            flush_without_waiting(&stats).await;
            stats
        });
        // Drops the task where it stands, as a panic does.
        drop(runtime);
        assert!(!stats.lock().flushing);
    }

    /// The lines as `oracle/flush.ts` keeps them: the name, the ad, then the numbers.
    #[derive(Clone, Default)]
    struct Log(Arc<Mutex<Vec<String>>>);

    impl tracing::Subscriber for Log {
        fn enabled(&self, m: &tracing::Metadata<'_>) -> bool {
            m.target().starts_with("eno_ads")
        }
        fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
        fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
        fn event(&self, event: &tracing::Event<'_>) {
            #[derive(Default)]
            struct Line(HashMap<&'static str, String>);
            impl tracing::field::Visit for Line {
                fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
                    self.0.insert(field.name(), value.to_owned());
                }
                fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn fmt::Debug) {
                    self.0.insert(field.name(), format!("{value:?}"));
                }
            }
            let mut line = Line::default();
            event.record(&mut line);
            let error = *event.metadata().level() == tracing::Level::ERROR;
            assert_eq!(error, line.0.contains_key("op"));
            let names = ["message", "op", "adId", "try", "impressions", "clicks"];
            let words: Vec<String> = names.iter().filter_map(|n| line.0.remove(n)).collect();
            self.0.lock().unwrap().push(words.join(" "));
        }
        fn enter(&self, _: &tracing::span::Id) {}
        fn exit(&self, _: &tracing::span::Id) {}
    }

    /// The database of `fleetdb shared-lib_ads-5` in `ENO_ADS_STATS_DB`. It is emptied.
    async fn throwaway() -> (Db, PgConnection) {
        let url = std::env::var("ENO_ADS_STATS_DB").unwrap();
        assert!(
            url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"),
            "not a throwaway database"
        );
        let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
        let mut admin = PgConnection::connect(&url).await.unwrap();
        run(&mut admin, r#"TRUNCATE "ListingAd", "AdStat""#).await;
        (Db::connect(&config).await.unwrap(), admin)
    }

    async fn run(admin: &mut PgConnection, sql: &str) {
        let sql = sqlx::AssertSqlSafe(sql.to_owned());
        sqlx::raw_sql(sql).execute(admin).await.unwrap();
    }

    const STATE: &str = r#"SELECT coalesce((SELECT string_agg(concat_ws('|', id, impressions, clicks, "updatedAt"), ';' ORDER BY id) FROM "ListingAd"), '') || ' / ' || coalesce((SELECT string_agg(concat_ws('|', "adId", bucket, impressions, clicks, invalid, "reachNew"), ';' ORDER BY "adId", bucket) FROM "AdStat"), '')"#;

    /// `oracle/flush.ts` ran the same steps through Prisma: tables that are missing or refuse, retries, drops, and the shop's reads.
    #[tokio::test]
    #[ignore = "needs a throwaway database"]
    async fn the_same_rows_as_the_typescript_flush() {
        let (db, mut admin) = throwaway().await;
        let stats = AdStats::new(db);
        let recorded = include_str!("../tests/fixtures/shared-lib_ads-5-flush.jsonl");
        assert!(recorded.lines().count() > 100);
        // Every task of this test runs on its one thread.
        let log = Log::default();
        let _guard = tracing::subscriber::set_default(log.clone());
        for line in recorded.lines() {
            let step: Value = serde_json::from_str(line).unwrap();
            for sql in step["sql"].as_array().into_iter().flatten() {
                run(&mut admin, sql.as_str().unwrap()).await;
            }
            let mut answer = Value::Null;
            if let Some(e) = step["ev"].as_array() {
                let text = |n: usize| e[n].as_str().unwrap();
                let e = AdEvent {
                    givt: e[4] == 1,
                    now: time(&e[5]).unwrap(),
                    ..event(text(0), text(1), e[2].as_str(), text(3))
                };
                // Without the clock, which would write in between.
                answer = word(stats.lock().record(&e)).into();
            }
            if let Some(now) = time(&step["flush"]) {
                stats.flush(now).await;
            }
            if let Some(ask) = step["fig"].as_array() {
                let long = ask[2] == -1;
                let now = if long { at(T0) } else { time(&ask[2]).unwrap() };
                let (ad, seller) = (ask[0].as_str().unwrap(), ask[1].as_str().unwrap());
                answer = match stats.shop_ad_figures(ad, seller, now).await {
                    Err(_) => "throws".into(),
                    Ok(None) => Value::Null,
                    Ok(Some(f)) if long => {
                        json!([
                            f.hourly.len(),
                            f.hourly.last().unwrap().hour_utc,
                            f.totals.reach
                        ])
                    }
                    Ok(Some(f)) => js_compat::json::stringify(&f).unwrap().into(),
                };
            }
            assert_eq!(answer, step["answer"], "{line}");
            let logged = mem::take(&mut *log.0.lock().unwrap());
            assert_eq!(json!(logged), step["logs"], "{line}");
            let left: Value = ["ad1", "ad2", "nobody", "full"]
                .iter()
                .map(|ad| pending(&stats.lock(), ad))
                .collect();
            assert_eq!(left, step["pending"], "{line}");
            if let Some(expected) = step["left"].as_str() {
                let rows: String = sqlx::query_scalar(STATE)
                    .fetch_one(&mut admin)
                    .await
                    .unwrap();
                assert_eq!(rows, expected, "{line}");
            }
        }
        run(&mut admin, r#"ALTER TABLE "AdStat" RENAME TO away"#).await;
        let missing = stats.shop_ad_figures("ad1", "s1", at(T0)).await;
        run(&mut admin, r#"ALTER TABLE away RENAME TO "AdStat""#).await;
        assert!(
            matches!(missing, Err(AdStatsError::Db(e)) if e.kind() == DbErrorKind::SchemaMismatch)
        );
    }

    async fn stored(admin: &mut PgConnection) -> i64 {
        sqlx::query_scalar(r#"SELECT coalesce(sum(impressions), 0)::bigint FROM "AdStat""#)
            .fetch_one(admin)
            .await
            .unwrap()
    }

    /// Only in Rust: the clock, the write at the end of the service, and a COMMIT without an answer.
    #[tokio::test]
    #[ignore = "needs a throwaway database"]
    async fn the_clock_the_stop_and_a_lost_commit() {
        let (db, mut admin) = throwaway().await;
        let stats = AdStats::new(db.clone());

        run(
            &mut admin,
            "CREATE FUNCTION t_end() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM pg_terminate_backend(pg_backend_pid()); RETURN NULL; END $$;
             CREATE CONSTRAINT TRIGGER t_end AFTER INSERT ON \"AdStat\" DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION t_end()",
        )
        .await;
        stats.lock().record(&event("lost", "i", Some("a"), "1"));
        stats.flush(at(T0)).await;
        run(
            &mut admin,
            "DROP TRIGGER t_end ON \"AdStat\"; DROP FUNCTION t_end()",
        )
        .await;
        assert!(stats.pending_for("lost").is_empty(), "never written twice");
        assert!(stats.lock().tries.is_empty());
        assert_eq!(stored(&mut admin).await, 0);

        stats.record(event("ad", "i", Some("a"), "1"));
        tokio::time::sleep(Duration::from_secs(5)).await;
        stats.record(event("ad", "i", Some("b"), "1"));
        assert_eq!(stored(&mut admin).await, 0);
        // Ten seconds after the first event, not the last.
        tokio::time::sleep(Duration::from_millis(5800)).await;
        assert_eq!(stored(&mut admin).await, 2);

        // Two flushes at once: one writes, and what came in between gets a clock of its own.
        stats.lock().record(&event("ad", "i", Some("c"), "1"));
        tokio::join!(stats.flush(at(T0)), stats.flush(at(T0)));
        assert_eq!(stored(&mut admin).await, 3);
        assert!(!stats.lock().timer);

        // The first flush waits for a lock and nobody waits for it; the next one writes what came meanwhile.
        run(&mut admin, r#"BEGIN; LOCK TABLE "AdStat""#).await;
        stats.lock().record(&event("ad", "i", Some("e"), "1"));
        flush_without_waiting(&stats).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        stats.lock().record(&event("ad", "i", Some("f"), "1"));
        run(&mut admin, "COMMIT").await;
        flushed(&stats).await;
        assert_eq!(stored(&mut admin).await, 4);
        stats.flush(at(T0)).await;
        assert_eq!(stored(&mut admin).await, 5);

        stats.record(event("ad", "i", Some("d"), "1"));
        assert!(db.shutdown(Duration::from_secs(5)).await);
        assert_eq!(stored(&mut admin).await, 6);
    }
}
