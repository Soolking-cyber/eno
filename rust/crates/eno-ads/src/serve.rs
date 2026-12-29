//! `src/lib/ads/serve.ts`; unit `shared:lib/ads#4`, note `shared-lib_ads-4.md`.
//!
//! The paid ad in the first page of the feed. An ad for a listing is that listing, put first; an ad of the advertiser's own is a card
//! beside the list, and only for a request that says it can draw one.
//!
//! ⛔ One ad, picked evenly among those that run and fit the request's own filter. Never by their figures: anybody can send a view, so a
//! pick that follows them could be steered against a rival.
//!
//! ⛔ An ad that eno removes must be gone within a minute: the set lives 15 seconds here, and a copy of the feed 45 at the edge.
//! A failure of any kind is a page without an ad.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    collections::{HashMap, HashSet},
    fmt,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use aws_lc_rs::{error::Unspecified, rand};
use eno_ai::translate::{cached_translations, localize_listing_titles};
use eno_base::{
    listing_where::ListingWhere,
    log::{ErrorInfo, log_error},
};
use eno_core::cx::Cx;
use eno_db::{
    Db, DbError, DbTime,
    sqlx::{self, QueryBuilder},
};
use eno_listings::common_words::read_from_rows;
use eno_listings::serialize::{
    BadImages, CARD_COLUMNS, CardRow, LISTING_FROM, serialize_listing_card,
};
use indexmap::IndexMap;
use js_compat::url::Query;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::{
    creative_gate::creative_ads_open,
    review_jev::{provisional_review_allowed, review_counts_here},
};

const ACTIVE_MS: i64 = 15_000;
/// So long after its end an ad is still known: its late events count as invalid, not as nothing.
const KNOWN_AFTER_END_MS: i64 = 86_400_000;
const WORDS_MS: i64 = 600_000;
const MOST_WORDS: usize = 5000;

/// A row of the feed.
pub trait HasId: Send + Sync {
    fn id(&self) -> &str;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PickOpts {
    /// The request can draw an advertiser's own ad (`adc=1`).
    pub creatives: bool,
    /// It is shown before those ads are open to all (`adpreview=1`). Says nothing without `creatives`.
    pub preview: bool,
}

/// The request's whole filter, the edition's scope included.
pub type FeedWhere = ListingWhere;

/// At most one of the two.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdPick {
    pub listing: Option<Value>,
    pub creative: Option<Value>,
}

#[derive(Clone, sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct ActiveAd {
    id: String,
    listing_id: Option<String>,
    creative_id: Option<String>,
    starts_at: Option<DbTime>,
    ends_at: Option<DbTime>,
}

#[derive(Clone, sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct ServedCreative {
    id: String,
    advertiser_name: String,
    headline: String,
    body: Option<String>,
    image_url: String,
    click_url: String,
    review_model: String,
}

#[derive(Default)]
struct AdSet {
    at: i64,
    until: i64,
    ads: Vec<ActiveAd>,
    creatives: HashMap<String, ServedCreative>,
}

/// What of a creative ad runs now.
enum Runs<'a> {
    Listing(&'a str),
    Creative(&'a ServedCreative),
}

impl AdSet {
    fn running<'a>(&'a self, ad: &'a ActiveAd, now: DbTime) -> Option<Runs<'a>> {
        let started = ad.starts_at.is_some_and(|at| at <= now);
        if !started || ad.ends_at.is_none_or(|at| at <= now) {
            return None;
        }
        let given = |id: &'a Option<String>| id.as_deref().filter(|id| !id.is_empty());
        match given(&ad.listing_id) {
            Some(listing) => Some(Runs::Listing(listing)),
            None => self
                .creatives
                .get(given(&ad.creative_id)?)
                .map(Runs::Creative),
        }
    }
}

/// An ad's words in one language, as far as they are translated.
#[derive(Clone, Default)]
struct Translated {
    at: i64,
    headline: Option<String>,
    body: Option<String>,
}

#[derive(Default)]
struct Kept {
    /// Counts the calls of [`AdServe::invalidate`]: a set read before one is not kept after it.
    turn: u64,
    set: Option<Arc<AdSet>>,
    /// By ad and language. The first is the next to go.
    words: IndexMap<(String, String), Translated>,
}

/// The ads that run, read again every 15 seconds. ⛔ One for the service: the feed picks from it, the event route asks it, and whoever
/// removes or starts an ad calls [`AdServe::invalidate`] on it.
pub struct AdServe {
    db: Db,
    open: bool,
    allow_provisional: bool,
    kept: Mutex<Kept>,
}

impl fmt::Debug for AdServe {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AdServe")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdEventState {
    /// Its events count.
    Running,
    /// Paid, but not shown now: its events are invalid traffic.
    Known,
    /// Nothing is counted, so that invented ids fill no table.
    Unknown,
}

/// Why there is no ad.
#[derive(Debug)]
enum NoAd {
    Db(DbError),
    Images(BadImages),
    Json(serde_json::Error),
    Chance,
}

impl fmt::Display for NoAd {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Db(error) => error.fmt(f),
            Self::Images(error) => error.fmt(f),
            Self::Json(error) => error.fmt(f),
            Self::Chance => f.write_str("no random number"),
        }
    }
}

impl From<sqlx::Error> for NoAd {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(error.into())
    }
}

impl From<BadImages> for NoAd {
    fn from(error: BadImages) -> Self {
        Self::Images(error)
    }
}

impl From<serde_json::Error> for NoAd {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

impl From<Unspecified> for NoAd {
    fn from(_: Unspecified) -> Self {
        Self::Chance
    }
}

/// `logError(e, { op })`
pub(crate) fn log_failure(op: &str, error: &dyn fmt::Display) {
    let error = ErrorInfo {
        name: Some("Error".to_owned()),
        message: error.to_string(),
        stack: None,
    };
    log_error(error, Map::from_iter([("op".to_owned(), op.into())]));
}

/// `Math.random()`: from 0 to below 1.
fn random() -> Result<f64, Unspecified> {
    let mut bytes = [0; 4];
    rand::fill(&mut bytes)?;
    Ok(f64::from(u32::from_le_bytes(bytes)) / (f64::from(u32::MAX) + 1.0))
}

/// Whether the request may have an ad: the first page of a feed, never a shop's own page, a list of ids, the featured ones or a histogram.
#[must_use]
pub fn ad_eligible_request(q: &Query, offset: i64, histogram: bool) -> bool {
    let has = |name| q.get(name).is_some_and(|value| !value.is_empty());
    offset == 0
        && !histogram
        && q.get("ads") != Some("0")
        && !has("seller")
        && !has("ids")
        && q.get("featured") != Some("true")
}

impl AdServe {
    #[must_use]
    pub fn new(cx: &Cx) -> Self {
        Self {
            db: cx.db.clone(),
            open: creative_ads_open(&cx.config),
            allow_provisional: provisional_review_allowed(&cx.config),
            kept: Mutex::default(),
        }
    }

    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    async fn set(&self, now: DbTime) -> Arc<AdSet> {
        let at = now.millis();
        let turn = {
            let kept = self.kept();
            if let Some(set) = kept
                .set
                .as_ref()
                .filter(|set| (set.at..set.until).contains(&at))
            {
                return set.clone();
            }
            kept.turn
        };
        let set = self.read(at).await.unwrap_or_else(|error| {
            // Kept like any other, so that a broken database is not asked by every request.
            log_failure("ads.active", &error);
            AdSet {
                at,
                until: at + ACTIVE_MS,
                ..AdSet::default()
            }
        });
        let set = Arc::new(set);
        let mut kept = self.kept();
        if kept.turn == turn {
            kept.set = Some(set.clone());
        }
        set
    }

    async fn read(&self, at: i64) -> Result<AdSet, DbError> {
        // The latest to end first: were there ever more, those nearest to their end would be left out.
        let ads = sqlx::query_as(
            r#"SELECT id, "listingId", "creativeId", "startsAt", "endsAt" FROM "ListingAd"
               WHERE status = 'active' AND "endsAt" > $1 ORDER BY "endsAt" DESC, id LIMIT 5000"#,
        );
        let since = DbTime::from_millis(at - KNOWN_AFTER_END_MS);
        let ads: Vec<ActiveAd> = ads.bind(since).fetch_all(&self.db).await?;
        let ids: HashSet<&str> = ads
            .iter()
            .filter_map(|a| a.creative_id.as_deref())
            .collect();
        let ids: Vec<&str> = ids.into_iter().filter(|id| !id.is_empty()).collect();
        let creatives: Vec<ServedCreative> = if ids.is_empty() {
            Vec::new()
        } else {
            let rows = sqlx::query_as(
                r#"SELECT id, "advertiserName", headline, body, "imageUrl", "clickUrl", "reviewModel" FROM "AdCreative"
                   WHERE id = ANY($1) AND status = 'approved'"#,
            );
            rows.bind(ids).fetch_all(&self.db).await?
        };
        let served = creatives.into_iter().filter(|c| {
            !c.image_url.is_empty() && review_counts_here(&c.review_model, self.allow_provisional)
        });
        // The next start or end among the ads ends the set too.
        let turns = ads.iter().flat_map(|ad| [ad.starts_at, ad.ends_at]);
        let next = turns
            .flatten()
            .map(DbTime::millis)
            .filter(|t| *t > at)
            .min();
        let until = at + ACTIVE_MS;
        Ok(AdSet {
            at,
            until: next.map_or(until, |next| next.min(until)),
            creatives: served.map(|c| (c.id.clone(), c)).collect(),
            ads,
        })
    }

    /// What an event of this ad is worth now. Ads that cannot be read are unknown.
    ///
    /// ⛔ Under the login of the service an ad that has ended or not begun cannot be read (scripts/db-gate/grants.toml), so it is `Unknown`
    /// where Next says `Known`. Before a route that asks this is mounted, it needs a function of its own in the database.
    pub async fn ad_event_state(&self, id: &str, now: DbTime) -> AdEventState {
        let set = self.set(now).await;
        match set.ads.iter().find(|ad| ad.id == id) {
            None => AdEventState::Unknown,
            Some(ad) if set.running(ad, now).is_some() => AdEventState::Running,
            Some(_) => AdEventState::Known,
        }
    }

    /// One ad for this request, or none. A failure is logged and is none.
    pub async fn pick_ad(
        &self,
        feed: &FeedWhere,
        lang: Option<&str>,
        now: DbTime,
        o: PickOpts,
    ) -> AdPick {
        self.pick(feed, lang, now, o, random)
            .await
            .unwrap_or_else(|error| {
                log_failure("ads.pick", &error);
                AdPick::default()
            })
    }

    async fn pick(
        &self,
        feed: &FeedWhere,
        lang: Option<&str>,
        now: DbTime,
        o: PickOpts,
        random: impl FnOnce() -> Result<f64, Unspecified> + Send,
    ) -> Result<AdPick, NoAd> {
        let creatives = o.creatives && (o.preview || self.open);
        let set = self.set(now).await;
        let running = set.ads.iter();
        let running = running.filter_map(|ad| Some((ad, set.running(ad, now)?)));
        let running: Vec<(&ActiveAd, Runs<'_>)> = running.collect();
        let ids = running.iter().filter_map(|(_, runs)| match runs {
            Runs::Listing(id) => Some(*id),
            Runs::Creative(_) => None,
        });
        let ids: HashSet<&str> = ids.collect();
        let fitting = self.listings(feed, ids.into_iter().collect()).await?;
        let candidates = running.into_iter().filter(|(_, runs)| match runs {
            Runs::Listing(id) => fitting.contains_key(*id),
            Runs::Creative(_) => creatives,
        });
        let candidates: Vec<_> = candidates.collect();
        if candidates.is_empty() {
            return Ok(AdPick::default());
        }
        let at = (random()? * candidates.len() as f64) as usize;
        match candidates.get(at) {
            None => Ok(AdPick::default()),
            Some((ad, Runs::Creative(creative))) => Ok(AdPick {
                listing: None,
                creative: Some(self.creative_card(&ad.id, creative, lang, now).await),
            }),
            Some((ad, Runs::Listing(id))) => {
                let Some(row) = fitting.get(*id) else {
                    return Ok(AdPick::default());
                };
                let card = vec![serialize_listing_card(row, now)?];
                let mut cards = localize_listing_titles(&self.db, card, lang).await;
                let card = cards.pop().map(|mut card| {
                    card.is_sponsored = true;
                    card.ad_id = Some(ad.id.clone());
                    serde_json::to_value(card)
                });
                Ok(AdPick {
                    listing: card.transpose()?,
                    creative: None,
                })
            }
        }
    }

    /// Those of the listings that the request itself could show.
    async fn listings(
        &self,
        feed: &FeedWhere,
        ids: Vec<&str>,
    ) -> Result<HashMap<String, CardRow>, NoAd> {
        if ids.is_empty() {
            return Ok(HashMap::new());
        }
        let mut sql =
            QueryBuilder::new(format!("SELECT {CARD_COLUMNS} FROM {LISTING_FROM} WHERE "));
        read_from_rows(feed.clone()).push_sql(&mut sql, "l");
        let ids: Vec<String> = ids.into_iter().map(str::to_owned).collect();
        sql.push(" AND l.id = ANY(").push_bind(ids).push(")");
        let rows: Vec<CardRow> = sql.build_query_as().fetch_all(&self.db).await?;
        Ok(rows.into_iter().map(|row| (row.id.clone(), row)).collect())
    }

    /// `AdCreativeCardData`. `headlineI18n` and `bodyI18n` only when they are translated already.
    async fn creative_card(
        &self,
        ad: &str,
        c: &ServedCreative,
        lang: Option<&str>,
        now: DbTime,
    ) -> Value {
        let mut card = Map::new();
        let mut put = |name: &str, value: Value| card.insert(name.to_owned(), value);
        put("adId", ad.into());
        put("advertiserName", c.advertiser_name.as_str().into());
        put("headline", c.headline.as_str().into());
        put("body", c.body.as_deref().into());
        put("imageUrl", c.image_url.as_str().into());
        put("clickUrl", c.click_url.as_str().into());
        if let Some(lang) = lang.filter(|lang| !lang.is_empty()) {
            let said = self.translated(c, lang, now.millis()).await;
            for (name, text) in [("headlineI18n", said.headline), ("bodyI18n", said.body)] {
                if let Some(text) = text.filter(|text| !text.is_empty()) {
                    put(name, json!({ lang: text }));
                }
            }
        }
        Value::Object(card)
    }

    /// Read from the store once in ten minutes, also when there is nothing in it.
    async fn translated(&self, c: &ServedCreative, lang: &str, now: i64) -> Translated {
        let key = (c.id.clone(), lang.to_owned());
        if let Some(said) = self.kept().words.get(&key)
            && now - said.at <= WORDS_MS
        {
            return said.clone();
        }
        let body = c.body.as_ref().filter(|body| !body.is_empty());
        let texts: Vec<String> = [Some(&c.headline), body]
            .into_iter()
            .flatten()
            .cloned()
            .collect();
        let found = cached_translations(&self.db, &texts, None, false, false).await;
        let found = found.unwrap_or_else(|error| {
            log_failure("ads.creative.i18n", &error);
            HashMap::new()
        });
        let of = |text: &String| found.get(text)?.get(lang).cloned();
        let said = Translated {
            at: now,
            headline: of(&c.headline),
            body: body.and_then(of),
        };
        let mut kept = self.kept();
        kept.words.insert(key, said.clone());
        if kept.words.len() > MOST_WORDS {
            kept.words.shift_remove_index(0);
        }
        said
    }

    /// `invalidateAdServeCache`: an ad was removed or started, so the next request reads them again. Only in this process.
    pub fn invalidate(&self) {
        let mut kept = self.kept();
        kept.turn += 1;
        kept.set = None;
        kept.words.clear();
    }
}

/// The ad first, and the same listing no second time. The page may be one longer.
#[must_use]
pub fn with_ad<T: HasId>(rows: Vec<T>, ad: Option<T>) -> Vec<T> {
    let Some(ad) = ad else { return rows };
    let mut page = Vec::with_capacity(rows.len() + 1);
    let others = rows.into_iter().filter(|row| row.id() != ad.id());
    let others: Vec<T> = others.collect();
    page.push(ad);
    page.extend(others);
    page
}

#[cfg(test)]
#[path = "serve_tests.rs"]
mod tests;
