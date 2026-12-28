//! `src/lib/site-facts.ts`: how much is listed, by category and in three cities, for the pages that describe the site.
//!
//! One [`SiteFactsCache`] for the process. The counts are full scans, so one read serves ten minutes of callers.

#![warn(unused, clippy::all, clippy::todo)]

use std::{
    fmt::Debug,
    future::Future,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use eno_base::{eno_run_sellers::ENO_RUN_SELLER_IDS, province_match::province_city_aliases};
use eno_core::edition_scope::{EditionScope, ListingScope};
use eno_db::{Db, DbError};
use indexmap::IndexMap;
use tokio::sync::watch;

/// In TypeScript's order, which is that of [`SiteFacts::by_city`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum City {
    Hcmc,
    Hanoi,
    DaNang,
}

impl City {
    /// `CITY_KEYS`.
    pub const ALL: [Self; 3] = [Self::Hcmc, Self::Hanoi, Self::DaNang];

    /// `CITY_PROVINCES`: the word the area filter sends, so that the numbers are those of `/api/listings`.
    #[must_use]
    pub const fn province(self) -> &'static str {
        match self {
            Self::Hcmc => "Ho Chi Minh",
            Self::Hanoi => "Ha Noi",
            Self::DaNang => "Da Nang",
        }
    }

    /// `CITY_NAMES`: in an English sentence.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Hcmc => "Ho Chi Minh City",
            Self::Hanoi => "Hanoi",
            Self::DaNang => "Da Nang",
        }
    }
}

/// By the slug of the category, in the order of the categories' ids. A category with nothing is not there.
pub type Counts = IndexMap<String, u64>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SiteFacts {
    pub live: u64,
    /// Those of [`SiteFacts::live`] that open on a partner's site.
    pub linked: u64,
    /// Those of [`SiteFacts::live`] in the home page's default feed, counted by the feed's own rule ([`crate::in_app_listing`]) and not as
    /// `live` less `linked`: the shops with a "Buy at" button have no link of their own and are not in that feed either.
    pub home_feed: u64,
    pub by_category: Counts,
    pub motorbikes: u64,
    /// By [`City`].
    pub by_city: [Counts; 3],
    /// `siteFactsReadAt`: when the read of these counts ended. `None` for facts that [`SiteFactsCache::load`] did not give.
    pub read_at_ms: Option<i64>,
}

/// A row of `GROUP BY "categoryId"`.
#[derive(Clone, Debug)]
pub struct Grouped {
    pub category_id: String,
    pub count: i64,
}

fn by_slug(rows: &[Grouped], categories: &[(String, String)]) -> Counts {
    let mut counts = Counts::new();
    for row in rows {
        // Of two categories with one id the last counts, as in a `Map`.
        let category = categories.iter().rfind(|(id, _)| *id == row.category_id);
        let (Some((_, slug)), Ok(count)) = (category, u64::try_from(row.count)) else {
            continue;
        };
        if !slug.is_empty() && count > 0 {
            *counts.entry(slug.clone()).or_default() += count;
        }
    }
    counts
}

/// No count above that of the same category in `whole`.
fn capped(part: Counts, whole: &Counts) -> Counts {
    let cap = |(slug, count): (String, u64)| {
        let most = *whole.get(&slug)?;
        Some((slug, count.min(most)))
    };
    part.into_iter().filter_map(cap).collect()
}

/// `categories` are pairs of id and slug. `linked`, `home_feed` and the counts of a city never exceed their whole, also when an import ran between two of
/// the reads: `share_of` would answer "all" for them. `motorbikes` is as read, as in the TypeScript.
#[must_use]
pub fn assemble_facts(
    categories: &[(String, String)],
    live: &[Grouped],
    linked: &[Grouped],
    home_feed: &[Grouped],
    motorbikes: u64,
    by_city: [&[Grouped]; 3],
) -> SiteFacts {
    let by_category = by_slug(live, categories);
    let live = by_category.values().sum();
    let part = |rows| by_slug(rows, categories).values().sum::<u64>().min(live);
    SiteFacts {
        live,
        linked: part(linked),
        home_feed: part(home_feed),
        by_city: by_city.map(|rows| capped(by_slug(rows, categories), &by_category)),
        by_category,
        motorbikes,
        read_at_ms: None,
    }
}

impl SiteFacts {
    /// What is live in a city, in one category or (without one, or with an empty slug) in all.
    #[must_use]
    pub fn in_city(&self, c: City, slug: Option<&str>) -> u64 {
        let [hcmc, hanoi, da_nang] = &self.by_city;
        let counts = match c {
            City::Hcmc => hcmc,
            City::Hanoi => hanoi,
            City::DaNang => da_nang,
        };
        match slug {
            Some(slug) if !slug.is_empty() => counts.get(slug).copied().unwrap_or(0),
            _ => counts.values().sum(),
        }
    }
}

/// The words the pages may use for a part of a whole. `Most` is more than half, `Almost` nine tenths and up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Share {
    All,
    Almost,
    Most,
    Some,
    None,
}

/// `None` when there is no whole to have a part of.
#[must_use]
pub fn share_of(part: u64, whole: u64) -> Option<Share> {
    let (exact_part, exact_whole) = (u128::from(part), u128::from(whole));
    if whole == 0 {
        None
    } else if part >= whole {
        Some(Share::All)
    } else if exact_part * 10 >= exact_whole * 9 {
        Some(Share::Almost)
    } else if exact_part * 2 > exact_whole {
        Some(Share::Most)
    } else if part > 0 {
        Some(Share::Some)
    } else {
        Some(Share::None)
    }
}

/// `provinceWhere(sent)` as `LIKE` patterns: any spelling in `city`, only the sent word in `location`.
#[derive(Clone, Debug)]
struct Place {
    city: Vec<String>,
    location: String,
}

impl Place {
    fn new(sent: &str, aliases: &[&str]) -> Self {
        let contains = |text: &str| format!("%{text}%");
        let spellings = std::iter::once(sent).chain(aliases.iter().copied());
        Self {
            city: spellings.map(contains).collect(),
            location: contains(sent),
        }
    }
}

/// What every count has in common: live, and not left out by the edition ($1 to $3).
macro_rules! live {
    () => {
        r#""Listing" l WHERE l.verified AND l.status = 'active' AND ($1::text[] IS NULL OR l."sellerId" = ANY($1)) AND ($2::text[] IS NULL OR l."sellerId" <> ALL($2)) AND ($3::text IS NULL OR l."categoryId" <> $3)"#
    };
}

/// Counts by category. TypeScript asks for no order; here it is the category's id, so that equal counts always print alike.
macro_rules! by_category {
    ($also:literal) => {
        concat!(
            r#"SELECT l."categoryId", COUNT(*) FROM "#,
            live!(),
            $also,
            r#" GROUP BY l."categoryId" ORDER BY l."categoryId""#
        )
    };
}

const CATEGORIES: &str = r#"SELECT id, slug FROM "Category" ORDER BY id"#;
const LIVE: &str = by_category!("");
/// NULL and an empty address are both no link, as the card of a listing reads it.
const LINKED: &str = by_category!(r#" AND l."affiliateUrl" > ''"#);
/// `inAppOnly(live)`, as [`crate::in_app_listing::push_in_app_only`] writes it; $4 the shops with a "Buy at" button.
const HOME_FEED: &str = by_category!(
    r#" AND (l."affiliateUrl" IS NULL OR l."affiliateUrl" = '') AND l."sellerId" <> ALL($4)"#
);
const IN_CITY: &str = by_category!(" AND (l.city LIKE ANY($4) OR l.location LIKE $5)");
const MOTORBIKES: &str = concat!(
    "SELECT COUNT(*) FROM ",
    live!(),
    r#" AND l."subcategorySlug" = 'motorbike' AND l."categoryId" IN (SELECT id FROM "Category" WHERE slug = 'vehicles')"#
);

/// The eight counts, in two waves: a page about the site must not take every connection from the feed.
async fn read_counts(
    db: &Db,
    scope: &ListingScope,
    places: &[Place; 3],
) -> Result<SiteFacts, DbError> {
    let (sellers, hidden) = scope
        .seller
        .as_ref()
        .map_or((None, None), |s| (s.r#in.as_deref(), s.not_in.as_deref()));
    let teachers = scope.category_not.as_deref();
    let grouped = async |sql: &'static str, place: Option<&Place>| {
        let mut query = sqlx::query_as::<_, (String, i64)>(sql)
            .bind(sellers)
            .bind(hidden)
            .bind(teachers);
        if let Some(place) = place {
            query = query.bind(&place.city).bind(&place.location);
        }
        let rows = query.fetch_all(db).await?;
        let rows = rows
            .into_iter()
            .map(|(category_id, count)| Grouped { category_id, count });
        Ok::<_, sqlx::Error>(rows.collect::<Vec<_>>())
    };
    let home_feed = async {
        let rows = sqlx::query_as::<_, (String, i64)>(HOME_FEED)
            .bind(sellers)
            .bind(hidden)
            .bind(teachers)
            .bind(ENO_RUN_SELLER_IDS.as_slice())
            .fetch_all(db)
            .await?;
        let rows = rows
            .into_iter()
            .map(|(category_id, count)| Grouped { category_id, count });
        Ok::<_, sqlx::Error>(rows.collect::<Vec<_>>())
    };
    let motorbikes = sqlx::query_scalar::<_, i64>(MOTORBIKES)
        .bind(sellers)
        .bind(hidden)
        .bind(teachers)
        .fetch_one(db);
    let (categories, live, linked, home_feed, motorbikes) = tokio::try_join!(
        sqlx::query_as::<_, (String, String)>(CATEGORIES).fetch_all(db),
        grouped(LIVE, None),
        grouped(LINKED, None),
        home_feed,
        motorbikes,
    )?;
    let [hcmc, hanoi, da_nang] = places;
    let (hcmc, hanoi, da_nang) = tokio::try_join!(
        grouped(IN_CITY, Some(hcmc)),
        grouped(IN_CITY, Some(hanoi)),
        grouped(IN_CITY, Some(da_nang)),
    )?;
    Ok(assemble_facts(
        &categories,
        &live,
        &linked,
        &home_feed,
        motorbikes.unsigned_abs(),
        [&hcmc, &hanoi, &da_nang],
    ))
}

/// For the log. A desk that cannot be resolved ends here too: then nothing was counted, and nothing leaks.
fn reason(error: impl Debug) -> Arc<str> {
    format!("{error:?}").into()
}

async fn read_facts(db: &Db, scope: &EditionScope) -> Result<SiteFacts, Arc<str>> {
    let scope = scope.scoped_listing(None, false).await.map_err(reason)?;
    let places = City::ALL.map(|city| {
        let sent = city.province();
        Place::new(sent, &province_city_aliases(sent))
    });
    read_counts(db, &scope, &places).await.map_err(reason)
}

/// `None` until the read has ended.
type Outcome = Option<Result<Arc<SiteFacts>, Arc<str>>>;

#[derive(Debug, Default)]
struct State {
    kept: Option<(Instant, Arc<SiteFacts>)>,
    /// The read under way, which every caller shares.
    running: Option<watch::Receiver<Outcome>>,
}

#[derive(Clone, Copy, Debug)]
struct Limits {
    /// How long counts are served.
    keep: Duration,
    /// `READ_BUDGET_MS`: how long one caller waits.
    wait: Duration,
    /// How long a read may go on, with nobody waiting any more. Its statements have limits of their own; this ends one that hangs all the
    /// same, so that the next caller starts another.
    read: Duration,
}

const LIMITS: Limits = Limits {
    keep: Duration::from_secs(600),
    wait: Duration::from_millis(8000),
    read: Duration::from_secs(120),
};

#[derive(Clone, Debug)]
struct Memory {
    db: Db,
    state: Arc<Mutex<State>>,
}

/// Cheap to clone; all clones are one memory.
#[derive(Clone, Debug)]
pub struct SiteFactsCache {
    memory: Memory,
    scope: EditionScope,
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

impl SiteFactsCache {
    #[must_use]
    pub fn new(db: Db, scope: EditionScope) -> Self {
        let state = Arc::default();
        Self {
            memory: Memory { db, state },
            scope,
        }
    }

    /// `loadSiteFacts`: the facts, or `None` when they cannot be had now; the page then says less, never something false. Counts older
    /// than ten minutes are not served, also not when the new read fails, and a failure is not remembered.
    pub async fn load(&self) -> Option<Arc<SiteFacts>> {
        let (db, scope) = (self.memory.db.clone(), self.scope.clone());
        let read = async move { read_facts(&db, &scope).await };
        self.memory.load(LIMITS, read).await
    }
}

impl Memory {
    /// `read` runs only when no counts are kept and no other read is under way.
    async fn load(
        &self,
        limits: Limits,
        read: impl Future<Output = Result<SiteFacts, Arc<str>>> + Send + 'static,
    ) -> Option<Arc<SiteFacts>> {
        let mut outcome = {
            let mut state = lock(&self.state);
            if let Some((at, facts)) = &state.kept
                && at.elapsed() < limits.keep
            {
                return Some(Arc::clone(facts));
            }
            // A read that was dropped or panicked has closed its channel.
            let running = state.running.take().filter(|r| r.has_changed().is_ok());
            let running = running.unwrap_or_else(|| self.start(limits.read, read));
            state.running.insert(running).clone()
        };
        let ended = async {
            match outcome.wait_for(Option::is_some).await {
                Ok(outcome) => outcome.clone(),
                Err(_) => None,
            }
        };
        match tokio::time::timeout(limits.wait, ended).await {
            Ok(Some(Ok(facts))) => Some(facts),
            Ok(outcome) => {
                let error = outcome.and_then(Result::err);
                let error = error.as_deref().unwrap_or("the read was given up");
                tracing::error!(
                    error,
                    "[site-facts] live counts unavailable — describing the site without them"
                );
                None
            }
            Err(_) => {
                tracing::error!(
                    "[site-facts] live counts took over {}ms — describing the site without them",
                    limits.wait.as_millis()
                );
                None
            }
        }
    }

    /// The read is a task of its own: a caller who leaves or has waited long enough does not end it.
    fn start(
        &self,
        limit: Duration,
        read: impl Future<Output = Result<SiteFacts, Arc<str>>> + Send + 'static,
    ) -> watch::Receiver<Outcome> {
        let (ended, outcome) = watch::channel(None);
        let state = Arc::clone(&self.state);
        self.db.spawn_tracked("site facts", limit, async move {
            let facts = read.await.map(|facts| {
                let now = time::OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000;
                Arc::new(SiteFacts {
                    read_at_ms: i64::try_from(now).ok(),
                    ..facts
                })
            });
            let mut state = lock(&state);
            if let Ok(facts) = &facts {
                state.kept = Some((Instant::now(), Arc::clone(facts)));
            }
            state.running = None;
            ended.send_replace(Some(facts));
        });
        outcome
    }
}

#[cfg(test)]
#[path = "site_facts_tests.rs"]
mod tests;
