//! `src/lib/rental-journey-stock.ts`, and of `src/lib/rental-journey.ts` what it reads; unit `gap-lib#3`, note `gap-lib-3.md`.
//!
//! What is on offer now for a district, a kind of home and a budget: counted over the live listings, never taken from the rent index.
//! ⛔ The same filter as the explorer's link and the saved alert ([`journey_search`]), plus Ho Chi Minh City, the edition's scope and the
//! freshness of imported homes. So the count is the one that the "active homes" link shows.
//!
//! The scope, the districts and the SQL of a [`ListingWhere`] are other units' work, so the reads come in through [`StockSource`].

#![warn(unused, clippy::all, clippy::todo)]

use std::{
    cmp::Reverse,
    collections::HashMap,
    fmt::{self, Debug, Display},
    sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use eno_base::listing_where::{Column, ListingWhere, Scalar, Test};
use eno_core::edition_scope::{ListingScope, RequestMemo};
use eno_db::{BoxFuture, DbTime};
use futures_util::stream::{self, StreamExt, TryStreamExt};
use indexmap::IndexMap;
use js_compat::{json::stringify, number::round};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::watch;

use crate::{
    apartment_freshness::{FRESH_DAYS, window_days_by_seller},
    rent_index::{MAX_MONTHLY_VND, MIN_MONTHLY_VND},
    saved_search::SavedSearchParams,
};
use eno_base::{attr_match::attr_needles, province_match::province_city_aliases};

/// `DISPLAY_STEP_VND`: the step of every printed rent. It bounds the budgets, and with them the work.
const BUDGET_STEP_VND: f64 = 100_000.0;
const DAY_MS: i64 = 86_400_000;
const CITY: &str = "Ho Chi Minh";
/// `STOCK_CACHE_SECONDS`.
const FRESH_FOR: Duration = Duration::from_secs(60);
const KEPT_MAX: usize = 2000;
/// Decision 5: with the cheapest rent beside them, one probe holds at most four of the pool's places.
const COUNTS_AT_ONCE: usize = 3;

/// `RentCheckKind`: a kind of home as the rent index prints it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RentCheckKind {
    Studio,
    Br1,
    Br2,
    Br3plus,
    Apartment,
    House,
    Room,
}

impl RentCheckKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Studio => "studio",
            Self::Br1 => "br1",
            Self::Br2 => "br2",
            Self::Br3plus => "br3plus",
            Self::Apartment => "apartment",
            Self::House => "house",
            Self::Room => "room",
        }
    }

    /// `kindFilters`: the subcategory, and the facet with its value.
    const fn filters(self) -> (&'static str, Option<(&'static str, &'static str)>) {
        match self {
            Self::Studio => ("apartment-rental", Some(("aptType", "studio"))),
            Self::Br1 => ("apartment-rental", Some(("bedrooms", "1"))),
            Self::Br2 => ("apartment-rental", Some(("bedrooms", "2"))),
            Self::Br3plus => ("apartment-rental", Some(("bedrooms", "3+"))),
            Self::Apartment => ("apartment-rental", None),
            Self::House => ("house-rental", None),
            Self::Room => ("room-rental", None),
        }
    }

    const fn is_apartment_size(self) -> bool {
        matches!(self, Self::Studio | Self::Br1 | Self::Br2 | Self::Br3plus)
    }
}

/// `adjacentKinds`: one size down and one up. Any size, houses and rooms have none.
#[must_use]
pub fn adjacent_kinds(k: RentCheckKind) -> &'static [RentCheckKind] {
    use RentCheckKind::{Br1, Br2, Br3plus, Studio};
    match k {
        Studio => &[Br1],
        Br1 => &[Studio, Br2],
        Br2 => &[Br1, Br3plus],
        Br3plus => &[Br2],
        _ => &[],
    }
}

/// `confirmedBudget` of a number: a whole monthly amount within the index's bounds, at the nearest 100,000. The text of an address is the
/// page's to read.
#[must_use]
pub fn confirmed_budget(n: f64) -> Option<i64> {
    // Both bounds are far inside what a double holds exactly.
    let bounds = MIN_MONTHLY_VND as f64..=MAX_MONTHLY_VND as f64;
    (n.fract() == 0.0 && bounds.contains(&n))
        .then(|| (round(n / BUDGET_STEP_VND) * BUDGET_STEP_VND) as i64)
}

/// A budget that [`confirmed_budget`] leaves as it is. ⛔ Where [`ConfirmedBudget::new`] says `None` nothing can be checked: that is not the
/// same as no budget.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ConfirmedBudget(i64);

impl ConfirmedBudget {
    #[must_use]
    pub fn new(vnd: i64) -> Option<Self> {
        (confirmed_budget(vnd as f64) == Some(vnd)).then_some(Self(vnd))
    }

    #[must_use]
    pub const fn vnd(self) -> i64 {
        self.0
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JourneyState {
    /// A slug of the picker's list. An empty one is none.
    pub district: Option<String>,
    pub kind: Option<RentCheckKind>,
    pub budget: Option<ConfirmedBudget>,
}

impl JourneyState {
    fn district(&self) -> Option<&str> {
        self.district.as_deref().filter(|slug| !slug.is_empty())
    }
}

/// `journeySearch`: the state as a saved search. The explorer's link, the alert and the counts here all read this.
#[must_use]
pub fn journey_search(s: &JourneyState) -> SavedSearchParams {
    let (subcategory, facet) = s.kind.unwrap_or(RentCheckKind::Apartment).filters();
    SavedSearchParams {
        category: Some("rentals".to_owned()),
        subcategory: Some(subcategory.to_owned()),
        district: s.district().map(str::to_owned),
        price_max: s.budget.map(|budget| budget.vnd() as f64),
        attrs: facet
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value.to_owned()))
            .collect(),
        ..SavedSearchParams::default()
    }
}

/// `freshCutoffs`: from when on an imported home counts as offered. A day is 24 hours back from now, not a day of the calendar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FreshCutoffs {
    pub default: DbTime,
    /// The sellers with a window of their own, by window.
    pub long: Vec<(Vec<&'static str>, DbTime)>,
}

/// `None` for a time that is no date.
#[must_use]
pub fn fresh_cutoffs(now_ms: i64) -> Option<FreshCutoffs> {
    let days_ago = |days: i64| DbTime::from_millis(now_ms.checked_sub(days.checked_mul(DAY_MS)?)?);
    let mut by_days: IndexMap<i64, Vec<&'static str>> = IndexMap::new();
    for (seller, days) in window_days_by_seller() {
        by_days.entry(*days).or_default().push(seller);
    }
    let long = by_days
        .into_iter()
        .map(|(days, sellers)| Some((sellers, days_ago(days)?)));
    Some(FreshCutoffs {
        default: days_ago(FRESH_DAYS)?,
        long: long.collect::<Option<_>>()?,
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct NearbyCount {
    pub slug: String,
    pub n: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct KindCount {
    pub kind: RentCheckKind,
    pub n: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StockProbe {
    /// Homes that match all of the state.
    pub exact: i64,
    /// The lowest rent without the budget. Asked only with a district and a budget.
    pub cheapest: Option<f64>,
    /// Apartments of the district within the budget that name no number of bedrooms.
    pub unknown_bedrooms: i64,
    /// Within the budget, the most first; none with 0.
    pub nearby: Vec<NearbyCount>,
    pub adjacent: Vec<KindCount>,
}

/// The reads of a probe.
pub trait StockSource: Send + Sync + 'static {
    type Error: Debug + Display + Send + Sync + 'static;

    /// `scopedListingWhere` without teachers: `EditionScope::scoped_listing(memo, false)`.
    fn scope<'a>(
        &'a self,
        memo: Option<&'a RequestMemo>,
    ) -> BoxFuture<'a, Result<ListingScope, Self::Error>>;

    /// `searchDistrictScopeForSlug`: `DistrictDirectory::search_scope`. `None` is no filter (`all`).
    fn district<'a>(
        &'a self,
        memo: Option<&'a RequestMemo>,
        slug: &'a str,
    ) -> BoxFuture<'a, Result<Option<ListingWhere>, Self::Error>>;

    /// `count(*)` of `"Listing"`.
    fn count(&self, where_: ListingWhere) -> BoxFuture<'_, Result<i64, Self::Error>>;

    /// `min(price)` of `"Listing"`; `None` without a row.
    fn cheapest(&self, where_: ListingWhere) -> BoxFuture<'_, Result<Option<f64>, Self::Error>>;
}

#[derive(Debug)]
pub enum StockError<E> {
    /// Shared: everybody who waited for one probe gets its failure.
    Source(Arc<E>),
    /// The time is no date.
    Time,
    /// The task of the probe ended without an answer.
    Stopped,
}

impl<E> Clone for StockError<E> {
    fn clone(&self) -> Self {
        match self {
            Self::Source(error) => Self::Source(Arc::clone(error)),
            Self::Time => Self::Time,
            Self::Stopped => Self::Stopped,
        }
    }
}

impl<E: Display> Display for StockError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Source(error) => error.fmt(f),
            Self::Time => f.write_str("[rental-journey-stock] no such time"),
            Self::Stopped => f.write_str("[rental-journey-stock] the probe was not finished"),
        }
    }
}

impl<E: Debug + Display> std::error::Error for StockError<E> {}

fn source<E>(error: E) -> StockError<E> {
    StockError::Source(Arc::new(error))
}

/// `stockCacheKey`: one key for each pick. The order of `nearby` and what is in it twice change no count.
#[must_use]
pub fn stock_cache_key(s: &JourneyState, nearby: Option<&[String]>) -> String {
    let nearby = nearby.map(|slugs| {
        let mut slugs = slugs.to_vec();
        slugs.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
        slugs.dedup();
        slugs
    });
    let budget = s.budget.map_or_else(|| json!(""), |b| json!(b.vnd()));
    let kind = s.kind.map_or("", RentCheckKind::as_str);
    let key = json!([s.district().unwrap_or_default(), kind, budget, nearby]);
    // Texts and numbers: the text can always be made.
    stringify(&key).unwrap_or_else(|_| key.to_string())
}

/// The slugs of the picker's list without `all`.
static KNOWN: LazyLock<Vec<String>> = LazyLock::new(|| {
    #[derive(Deserialize)]
    struct District {
        slug: String,
    }
    let list: Vec<District> =
        serde_json::from_str(include_str!("../../../contract/listings-districts.json"))
            .inspect_err(|error| tracing::error!(%error, "listings-districts.json"))
            .unwrap_or_default();
    let slugs = list.into_iter().map(|district| district.slug);
    slugs.filter(|slug| slug != "all").collect()
});

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Journey {
    /// `NEARBY_DISTRICTS`: what a renter reads as near, by hand from the map.
    nearby_districts: HashMap<String, Vec<String>>,
}

static JOURNEY: LazyLock<Journey> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contract/rental-journey.json"))
        .inspect_err(|error| tracing::error!(%error, "rental-journey.json"))
        .unwrap_or_default()
});

fn is(column: Column, test: Test) -> ListingWhere {
    ListingWhere::Is(column, test)
}

fn text(value: &str) -> Scalar {
    Scalar::Text(value.to_owned())
}

fn contains(column: Column, value: &str) -> ListingWhere {
    let text = value.to_owned();
    let any_case = false;
    is(column, Test::Contains { text, any_case })
}

/// `provinceWhere(CITY)`: any spelling as the city, the sent one also in the free text of the place.
fn in_city() -> ListingWhere {
    let sent = [Column::City, Column::Location].map(|column| contains(column, CITY));
    let aliases = province_city_aliases(CITY);
    let aliases = aliases.iter().map(|alias| contains(Column::City, alias));
    ListingWhere::Or(sent.into_iter().chain(aliases).collect())
}

/// Not imported, or seen at its source inside the source's window.
fn fresh(cutoffs: &FreshCutoffs) -> ListingWhere {
    let since = |sellers: Test, cutoff: DbTime| {
        let posted = Test::AtLeast(Scalar::Time(cutoff));
        ListingWhere::And(vec![
            is(Column::SellerId, sellers),
            is(Column::PostedAt, posted),
        ])
    };
    let ids = |sellers: &[&str]| sellers.iter().map(|id| text(id)).collect::<Vec<_>>();
    let long = cutoffs.long.iter().flat_map(|(sellers, _)| ids(sellers));
    let mut any = vec![
        is(Column::AffiliateUrl, Test::Null),
        since(Test::NotIn(long.collect()), cutoffs.default),
    ];
    let windows = cutoffs.long.iter();
    any.extend(windows.map(|(sellers, cutoff)| since(Test::In(ids(sellers)), *cutoff)));
    ListingWhere::Or(any)
}

/// `attrWhere` for the facets of a [`RentCheckKind`]: the text stored in `attributes` or the token.
fn has_attribute(key: &str, value: &str) -> ListingWhere {
    let needles = attr_needles(key, value);
    let attributes = needles.attributes.iter();
    let attributes = attributes.map(|needle| contains(Column::Attributes, needle));
    let tokens = needles.tokens.iter();
    let tokens = tokens.map(|needle| contains(Column::FacetTokens, needle));
    ListingWhere::Or(attributes.chain(tokens).collect())
}

/// ⛔ NOT over a NULL is NULL: without its first half the filter drops a listing without any attributes.
fn no_attribute(key: &str) -> ListingWhere {
    ListingWhere::Or(vec![
        is(Column::Attributes, Test::Null),
        ListingWhere::Not(Box::new(contains(Column::Attributes, key))),
    ])
}

/// What a count of a probe is for.
#[derive(Clone, Debug)]
enum Question {
    Exact,
    UnknownBedrooms,
    Nearby(String),
    Adjacent(RentCheckKind),
}

/// What all reads of one probe have in common.
struct Frame<'a, S> {
    source: &'a S,
    memo: Option<&'a RequestMemo>,
    scope: ListingScope,
    city: ListingWhere,
    fresh: ListingWhere,
}

impl<S: StockSource> Frame<'_, S> {
    /// `freshWhere`, with `buildListingWhere` for the few fields that [`journey_search`] fills.
    async fn listed(&self, state: &JourneyState) -> Result<ListingWhere, StockError<S::Error>> {
        let search = journey_search(state);
        let mut all = vec![
            is(Column::Verified, Test::Equals(Scalar::Flag(true))),
            is(Column::Status, Test::Equals(text("active"))),
        ];
        all.extend(
            search
                .category
                .map(|slug| ListingWhere::CategorySlug(vec![slug])),
        );
        let subcategory = search.subcategory.map(|slug| Test::Equals(text(&slug)));
        all.extend(subcategory.map(|test| is(Column::SubcategorySlug, test)));
        let price = search.price_max;
        let price = price.map(|price| Test::AtMost(Scalar::Number(price.into())));
        all.extend(price.map(|test| is(Column::Price, test)));
        if let Some(slug) = &search.district {
            let district = self.source.district(self.memo, slug).await;
            all.extend(district.map_err(source)?);
        }
        for (key, value) in &search.attrs {
            all.push(has_attribute(key, value));
        }
        let here = vec![
            ListingWhere::And(all),
            self.city.clone(),
            self.fresh.clone(),
        ];
        Ok(self.scope.and_onto(ListingWhere::And(here)))
    }

    async fn count(
        &self,
        state: &JourneyState,
        question: Question,
    ) -> Result<(Question, i64), StockError<S::Error>> {
        let mut state = state.clone();
        match &question {
            Question::Exact => {}
            Question::UnknownBedrooms => state.kind = Some(RentCheckKind::Apartment),
            Question::Nearby(slug) => state.district = Some(slug.clone()),
            Question::Adjacent(kind) => state.kind = Some(*kind),
        }
        let mut where_ = self.listed(&state).await?;
        if matches!(question, Question::UnknownBedrooms) {
            let unnamed = [r#""bedrooms""#, r#""aptType""#].map(no_attribute);
            where_ = ListingWhere::And([where_].into_iter().chain(unnamed).collect());
        }
        let n = self.source.count(where_).await.map_err(source)?;
        Ok((question, n))
    }

    async fn cheapest(&self, state: &JourneyState) -> Result<Option<f64>, StockError<S::Error>> {
        if state.budget.is_none() || state.district().is_none() {
            return Ok(None);
        }
        let any_price = JourneyState {
            budget: None,
            ..state.clone()
        };
        let where_ = self.listed(&any_price).await?;
        self.source.cheapest(where_).await.map_err(source)
    }
}

/// `probeStock`: all of it or a failure, never a part. `nearby`: the districts to count beside this one, or the table's own.
async fn probe<S: StockSource>(
    reads: &S,
    memo: Option<&RequestMemo>,
    s: &JourneyState,
    nearby: Option<&[String]>,
    now_ms: i64,
) -> Result<StockProbe, StockError<S::Error>> {
    let district = s.district();
    if district.is_some_and(|slug| !KNOWN.iter().any(|known| known == slug)) {
        return Ok(StockProbe::default());
    }
    let kind = s.kind.unwrap_or(RentCheckKind::Apartment);
    let nearby = nearby.unwrap_or_else(|| {
        let table = district.and_then(|slug| JOURNEY.nearby_districts.get(slug));
        table.map_or(&[], Vec::as_slice)
    });
    let cutoffs = fresh_cutoffs(now_ms).ok_or(StockError::Time)?;
    let frame = Frame {
        source: reads,
        memo,
        scope: reads.scope(memo).await.map_err(source)?,
        city: in_city(),
        fresh: fresh(&cutoffs),
    };

    let mut questions = vec![Question::Exact];
    if district.is_some() && kind.is_apartment_size() {
        questions.push(Question::UnknownBedrooms);
    }
    questions.extend(nearby.iter().cloned().map(Question::Nearby));
    let adjacent = adjacent_kinds(kind).iter();
    questions.extend(adjacent.copied().map(Question::Adjacent));

    let mut counts: Vec<BoxFuture<'_, _>> = Vec::with_capacity(questions.len());
    for question in questions {
        counts.push(Box::pin(frame.count(s, question)));
    }
    let counts = stream::iter(counts).buffered(COUNTS_AT_ONCE);
    let (cheapest, counts) = tokio::try_join!(
        frame.cheapest(s),
        counts.try_collect::<Vec<(Question, i64)>>()
    )?;

    let mut probe = StockProbe {
        cheapest,
        ..StockProbe::default()
    };
    for (question, n) in counts {
        match question {
            Question::Exact => probe.exact = n,
            Question::UnknownBedrooms => probe.unknown_bedrooms = n,
            Question::Nearby(slug) if n > 0 => probe.nearby.push(NearbyCount { slug, n }),
            Question::Adjacent(kind) if n > 0 => probe.adjacent.push(KindCount { kind, n }),
            Question::Nearby(_) | Question::Adjacent(_) => {}
        }
    }
    // Stable: equal counts stay in the order they were asked in.
    probe.nearby.sort_by_key(|near| Reverse(near.n));
    Ok(probe)
}

type Answer<E> = Result<Arc<StockProbe>, StockError<E>>;
/// `None` until the probe has ended.
type Flight<E> = watch::Receiver<Option<Answer<E>>>;

struct Memory<E> {
    /// In the order they were read: the first is let go.
    kept: IndexMap<String, (Instant, Arc<StockProbe>)>,
    running: HashMap<String, Flight<E>>,
}

struct Inner<S: StockSource> {
    source: S,
    fresh_for: Duration,
    memory: Mutex<Memory<S::Error>>,
}

impl<S: StockSource> Inner<S> {
    fn memory(&self) -> MutexGuard<'_, Memory<S::Error>> {
        self.memory.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// One for the process; clones share the memory.
pub struct RentalStock<S: StockSource> {
    inner: Arc<Inner<S>>,
}

impl<S: StockSource> Clone for RentalStock<S> {
    fn clone(&self) -> Self {
        let inner = Arc::clone(&self.inner);
        Self { inner }
    }
}

impl<S: StockSource> Debug for RentalStock<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RentalStock")
    }
}

impl<S: StockSource> RentalStock<S> {
    #[must_use]
    pub fn new(source: S) -> Self {
        Self::with(source, FRESH_FOR)
    }

    fn with(source: S, fresh_for: Duration) -> Self {
        let memory = Mutex::new(Memory {
            kept: IndexMap::new(),
            running: HashMap::new(),
        });
        let inner = Inner {
            source,
            fresh_for,
            memory,
        };
        Self {
            inner: Arc::new(inner),
        }
    }

    /// `probeStock`: a district that nobody knows counts nothing, and never the whole city. The slugs of `nearby` are not checked.
    ///
    /// # Errors
    /// Any read that fails; there is no part of an answer.
    pub async fn probe(
        &self,
        memo: Option<&RequestMemo>,
        s: &JourneyState,
        nearby: Option<&[String]>,
        now_ms: i64,
    ) -> Result<StockProbe, StockError<S::Error>> {
        probe(&self.inner.source, memo, s, nearby, now_ms).await
    }

    /// `probeStockCached`: remembered for a minute. After that the next caller still gets the old counts, however old, and a new probe runs
    /// behind the answer. Callers at one time share one probe, and a caller who leaves does not end it.
    ///
    /// # Errors
    /// As [`RentalStock::probe`], and only when nothing is remembered. A failure is not.
    pub async fn probe_cached(
        &self,
        s: &JourneyState,
        nearby: Option<&[String]>,
    ) -> Answer<S::Error> {
        let key = stock_cache_key(s, nearby);
        let mut flight = {
            let mut memory = self.inner.memory();
            let old = match memory.kept.get(&key) {
                Some((at, probe)) if at.elapsed() <= self.inner.fresh_for => {
                    return Ok(Arc::clone(probe));
                }
                Some((_, probe)) => Some(Arc::clone(probe)),
                None => None,
            };
            // A probe that panicked has closed its channel.
            let running = memory.running.get(&key);
            let running = running.filter(|flight| flight.has_changed().is_ok());
            let flight = match running {
                Some(flight) => flight.clone(),
                None => {
                    let flight = self.start(key.clone(), s.clone(), nearby.map(<[_]>::to_vec));
                    memory.running.insert(key, flight.clone());
                    flight
                }
            };
            if let Some(old) = old {
                return Ok(old);
            }
            flight
        };
        match flight.wait_for(Option::is_some).await {
            Ok(answer) => answer.clone().unwrap_or(Err(StockError::Stopped)),
            Err(_) => Err(StockError::Stopped),
        }
    }

    /// Called with the memory locked, so the entry is in before the task can take it out.
    fn start(&self, key: String, s: JourneyState, nearby: Option<Vec<String>>) -> Flight<S::Error> {
        let (done, flight) = watch::channel(None);
        let inner = Arc::clone(&self.inner);
        tokio::spawn(async move {
            let memo = RequestMemo::new();
            let now_ms = DbTime::now().millis();
            let answer = probe(&inner.source, Some(&memo), &s, nearby.as_deref(), now_ms).await;
            let answer = answer.map(Arc::new);
            let mut memory = inner.memory();
            memory.running.remove(&key);
            let old = memory.kept.contains_key(&key);
            match &answer {
                Ok(probe) => {
                    memory.kept.shift_remove(&key);
                    if memory.kept.len() >= KEPT_MAX {
                        memory.kept.shift_remove_index(0);
                    }
                    let entry = (Instant::now(), Arc::clone(probe));
                    memory.kept.insert(key, entry);
                }
                // Nobody else is told.
                Err(error) if old => {
                    tracing::error!(%error, key, "[rental-journey-stock] the old counts stay");
                }
                Err(_) => {}
            }
            done.send_replace(Some(answer));
        });
        flight
    }
}

#[cfg(test)]
#[path = "rental_journey_stock_tests.rs"]
mod tests;
