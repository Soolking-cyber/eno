//! `src/app/api/listings/feed-query.ts`; unit `shared:app/api/listings#1`, note `shared-app_api_listings-1.md`.
//!
//! The one filter of the browse and search feed, read out of an address, and the counts over it. The clauses stay apart, each with a
//! [`Tag`]: two conditions on `sellerId` must meet, never overwrite each other, or the scope of the edition is lost.
//!
//! [`Feeds`] holds what the process remembers; the server keeps one. `listing_db.rs` beside it holds the statements.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

mod listing_db;
mod memo;
#[cfg(test)]
pub(crate) mod tests;

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::Arc;

use eno_base::affiliate_commission::COMMISSION_URL_PREFIXES;
use eno_base::app_review_gates::Gate;
use eno_base::attr_match::{
    AttrClause, AttrNeedles, RangeClause, attr_filters_from, attr_where, range_where_from,
};
use eno_base::district_query::{
    DistrictInference, has_plain_text_fallback, infer_district_from_query,
    stripped_under_explicit_district,
};
use eno_base::eno_run_sellers::ENO_RUN_SELLER_IDS;
use eno_base::fold::fold;
use eno_base::geo_radius::{parse_radius_params, radius_where};
use eno_base::hidden_sellers::{HIDDEN_SELLERS_PARAM, parse_hidden_sellers_param};
use eno_base::job_pay_param::{JOB_PAY_PARAM, JOBS_CATEGORY_SLUG};
use eno_base::listing_condition::{Condition, condition_filter};
use eno_base::listing_ids::IDS_FAST_PATH_MAX;
use eno_base::listing_where::{Column, ListingOrder, ListingWhere, OrderColumn, Scalar, Test};
use eno_base::posted_filter::{POSTED_FACET_KEY, posted_offered};
use eno_base::province_match::{province_where, ward_where};
use eno_base::rental_homes::{HOME_RENTAL_SUBCATS, HOMES_ONLY_PARAM_KEY, homes_only_view};
use eno_base::rental_places::{
    PLACES_KIND_PARAM_KEY, PLACES_KIND_PARAM_VALUE, VEHICLE_RENTAL_SUBCATS,
};
use eno_base::search_match::{
    Col, Op, Pred, exclusion_predicate, split_exclusions, text_predicate,
};
use eno_base::search_synonyms::{IntentType, split_condition_words, split_intent_words};
use eno_base::taxonomy::RangeColumn;
use eno_base::teachers_constants::TEACHERS_CATEGORY_SLUG;
use eno_base::types::SerializedListingCard;
use eno_base::video_filter::{VIDEO_FACET_KEY, video_offered};
use eno_core::category_id::{CategoryIds, category_where};
use eno_core::cx::Cx;
use eno_core::district_slug::DistrictDirectory;
use eno_core::edition_scope::{EditionScope, RequestMemo, ScopeError};
use eno_db::{Db, DbError, DbTime};
use eno_trust::ugc_filter::ReviewGates;
use js_compat::number::parse_int;
use js_compat::text::{to_lower_case, trim, utf16_truncate};
use js_compat::url::Query;
use serde::Serialize;

use crate::common_words::suited;
use crate::feed_window;
use crate::job_pay_first::{JobsHeadError, PaidJobs, PaidJobsError};
use crate::map_area::{MapAreas, map_area_width};
use crate::model_pages::{MODEL_LINEAGE, model_spellings};
use crate::serialize::{BadImages, CARD_COLUMNS, SHELF_COLUMNS, serialize_listing_card};
use memo::Memo;

pub use listing_db::{ListingDb, RequestFeeds};

/// Why the feed has no answer. It then fails as a whole: rows without the edition's scope are worse than none.
#[derive(Clone, Debug)]
pub enum FeedError {
    Scope(ScopeError),
    /// The address holds a value that no query takes. Decision 27: a 400.
    Refused(&'static str),
    Images(BadImages),
    /// A task that others waited for ended without an answer.
    Stopped,
}

impl fmt::Display for FeedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Scope(error) => error.fmt(f),
            Self::Refused(what) => write!(f, "the address has a value no query takes: {what}"),
            Self::Images(error) => error.fmt(f),
            Self::Stopped => f.write_str("[feed-query] the read was not finished"),
        }
    }
}

impl std::error::Error for FeedError {}

impl FeedError {
    /// [`DbError::note`]: the read may have been another request's, or a task of its own. For whoever answers with this error.
    pub fn note(&self) {
        if let Self::Scope(ScopeError::Db(error)) = self {
            error.note();
        }
    }
}

impl From<ScopeError> for FeedError {
    fn from(error: ScopeError) -> Self {
        Self::Scope(error)
    }
}

impl From<DbError> for FeedError {
    fn from(error: DbError) -> Self {
        Self::Scope(error.into())
    }
}

impl From<eno_db::sqlx::Error> for FeedError {
    fn from(error: eno_db::sqlx::Error) -> Self {
        DbError::from(error).into()
    }
}

impl From<BadImages> for FeedError {
    fn from(error: BadImages) -> Self {
        Self::Images(error)
    }
}

impl From<PaidJobsError> for FeedError {
    fn from(error: PaidJobsError) -> Self {
        match error {
            PaidJobsError::Read(error) => Self::Scope(error),
            PaidJobsError::Stopped => Self::Stopped,
        }
    }
}

impl From<feed_window::FeedError<Self>> for FeedError {
    fn from(error: feed_window::FeedError<Self>) -> Self {
        match error {
            feed_window::FeedError::Source(error) => (*error).clone(),
            feed_window::FeedError::Stopped => Self::Stopped,
        }
    }
}

impl From<JobsHeadError<Self>> for FeedError {
    fn from(error: JobsHeadError<Self>) -> Self {
        match error {
            JobsHeadError::Paid(error) => error.into(),
            JobsHeadError::Feed(error) => error.into(),
        }
    }
}

/// Which clause it is, for those that some reader leaves out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tag {
    /// Every other one.
    Scope,
    Price,
    /// `pgTextFilter`: the words. The excluded words are [`Tag::Scope`].
    Text,
    Subcategory,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Clause {
    pub tag: Tag,
    pub filter: ListingWhere,
}

#[derive(Clone, Copy, Debug)]
pub struct FeedOptions {
    /// `false`: `q` is only words, no district is read out of it.
    pub infer_district: bool,
    /// Teachers stay in without `category=teachers`: for the count per category only.
    pub include_teachers: bool,
    /// The request's one moment, for the time windows.
    pub now: DbTime,
    /// Without the listings that pay eno a commission: the MCP server's search only.
    pub no_commission: bool,
    /// `false`: "for rent" and the like leave the words but choose no listing type.
    pub intent_scope: bool,
}

impl FeedOptions {
    #[must_use]
    pub const fn at(now: DbTime) -> Self {
        Self {
            infer_district: true,
            include_teachers: false,
            now,
            no_commission: false,
            intent_scope: true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct FeedFilters {
    pub category: Option<String>,
    /// The words that are left when the district, the condition and the intent are read out of them, not the address's `q`.
    pub q: Option<String>,
    /// The district that was read out of the words and applied.
    pub inferred_district: Option<String>,
    pub district_inference: Option<DistrictInference>,
    pub sort: String,
    pub featured_only: bool,
    /// 1 to 100.
    pub limit: i64,
    pub offset: i64,
    pub price_min: Option<f64>,
    pub price_max: Option<f64>,
    pub histogram: bool,
    pub loose_match: bool,
    pub priority_category: Option<String>,
    pub clauses: Vec<Clause>,
    /// The words were only a condition ("second hand"): what is for sale.
    pub sale_scope_from_words: bool,
    pub intent_scope_from_words: Option<IntentType>,
    /// The decision about teachers that the clauses carry. A later scope passes this on.
    pub teachers_in: bool,
}

impl FeedFilters {
    /// `where`.
    #[must_use]
    pub fn all(&self) -> ListingWhere {
        ListingWhere::And(self.without(&[]))
    }

    /// `andFilters` without the clauses of these tags.
    #[must_use]
    pub fn without(&self, tags: &[Tag]) -> Vec<ListingWhere> {
        let kept = self.clauses.iter().filter(|c| !tags.contains(&c.tag));
        kept.map(|c| c.filter.clone()).collect()
    }

    /// The same filters, with the words read the way that suits how common they are ([`suited`]).
    pub async fn suit_words(&mut self, db: &Db) {
        let words = |c: &&mut Clause| c.tag == Tag::Text;
        let asked = self
            .clauses
            .iter_mut()
            .filter(words)
            .map(|c| c.filter.clone());
        let suited = suited(db, asked.collect()).await;
        for (clause, filter) in self.clauses.iter_mut().filter(words).zip(suited) {
            clause.filter = filter;
        }
    }
}

/// The listing type as it is stored.
#[must_use]
pub const fn intent_word(intent: IntentType) -> &'static str {
    match intent {
        IntentType::Rent => "rent",
        IntentType::Sell => "sell",
        IntentType::Job => "job",
    }
}

fn is(column: Column, test: Test) -> ListingWhere {
    ListingWhere::Is(column, test)
}

fn text(value: impl Into<String>) -> Scalar {
    Scalar::Text(value.into())
}

fn equals(column: Column, value: impl Into<String>) -> ListingWhere {
    is(column, Test::Equals(text(value)))
}

fn texts<T: Into<String>>(values: impl IntoIterator<Item = T>) -> Vec<Scalar> {
    values.into_iter().map(text).collect()
}

fn contains(column: Column, value: &str, any_case: bool) -> ListingWhere {
    let text = value.to_owned();
    is(column, Test::Contains { text, any_case })
}

/// `NOT_COMMISSION_WHERE`. ⛔ The NULL is spelled out: every ordinary listing has no link, and `NOT` over NULL drops the row.
#[must_use]
pub fn not_commission() -> ListingWhere {
    let prefixes = COMMISSION_URL_PREFIXES.iter().flat_map(|secure| {
        let plain = secure.replacen("https:", "http:", 1);
        [(*secure).to_owned(), plain]
    });
    let starts = prefixes.map(|text| {
        let any_case = true;
        is(Column::AffiliateUrl, Test::StartsWith { text, any_case })
    });
    ListingWhere::And(vec![
        is(Column::SellerId, Test::NotIn(texts(ENO_RUN_SELLER_IDS))),
        ListingWhere::Or(vec![
            is(Column::AffiliateUrl, Test::Null),
            ListingWhere::Not(Box::new(ListingWhere::Or(starts.collect()))),
        ]),
    ])
}

/// `inAppOnly(where)`: only what is dealt on eno. The same rule as [`crate::in_app_listing::push_in_app_only`].
#[must_use]
pub fn in_app_only(r#where: ListingWhere) -> ListingWhere {
    ListingWhere::And(vec![
        r#where,
        ListingWhere::Or(vec![
            is(Column::AffiliateUrl, Test::Null),
            equals(Column::AffiliateUrl, ""),
        ]),
        is(Column::SellerId, Test::NotIn(texts(ENO_RUN_SELLER_IDS))),
    ])
}

/// `hiddenShopsParam`: the shops the visitor blocked, while the gate is on.
#[must_use]
pub fn hidden_shops_param(p: &Query, gates: &ReviewGates) -> Vec<String> {
    if gates.on(Gate::UgcSafety) {
        parse_hidden_sellers_param(p.get(HIDDEN_SELLERS_PARAM))
    } else {
        Vec::new()
    }
}

/// `conditionWhere`. ⚠️ Used is what has a condition that is not new-ish: a service has none and is not used.
fn condition_where(condition: Condition) -> ListingWhere {
    let newish = ListingWhere::Or(vec![
        contains(Column::Condition, "new", true),
        contains(Column::Condition, "mới", true),
    ]);
    match condition {
        Condition::New => newish,
        Condition::Used => ListingWhere::And(vec![
            is(Column::Condition, Test::NotNull),
            ListingWhere::Not(Box::new(newish)),
        ]),
    }
}

/// `RENTAL_PLACES`: homes and offices, no vehicle hire.
#[must_use]
pub fn rental_places() -> ListingWhere {
    ListingWhere::Or(vec![
        is(Column::SubcategorySlug, Test::Null),
        is(
            Column::SubcategorySlug,
            Test::NotIn(texts(VEHICLE_RENTAL_SUBCATS)),
        ),
    ])
}

/// A predicate over the words as a filter.
#[must_use]
pub fn words_where(pred: &Pred) -> ListingWhere {
    let all = |parts: &[Pred]| parts.iter().map(words_where).collect();
    match pred {
        Pred::Like { col, op, v } => {
            let column = match col {
                Col::SearchText => Column::SearchText,
                Col::City => Column::City,
            };
            let (text, any_case) = (v.clone(), false);
            let test = match op {
                Op::Contains => Test::Contains { text, any_case },
                Op::StartsWith => Test::StartsWith { text, any_case },
                Op::EndsWith => Test::EndsWith { text, any_case },
            };
            is(column, test)
        }
        Pred::And(parts) => ListingWhere::And(all(parts)),
        Pred::Or(parts) => ListingWhere::Or(all(parts)),
        Pred::Not(inner) => ListingWhere::Not(Box::new(words_where(inner))),
    }
}

/// `attrWhere` as a filter. An unknown value filters nothing.
#[must_use]
pub fn attr_filter(clause: AttrClause) -> ListingWhere {
    match clause {
        AttrClause::NoFilter => ListingWhere::And(Vec::new()),
        AttrClause::PostedSince(at) => is(Column::PostedAt, Test::AtLeast(Scalar::Time(at))),
        AttrClause::HasVideo => is(Column::Video, Test::NotNull),
        AttrClause::All(picks) => ListingWhere::And(picks.iter().map(needle_where).collect()),
    }
}

/// Any of the needles, or a rent priced by one of the units.
fn needle_where(needles: &AttrNeedles) -> ListingWhere {
    let stored = needles.attributes.iter().map(|n| (Column::Attributes, n));
    let tokens = needles.tokens.iter().map(|n| (Column::FacetTokens, n));
    let has = stored.chain(tokens).map(|(c, n)| contains(c, n, false));
    let units = needles.units.map(|units| {
        ListingWhere::And(vec![
            equals(Column::ListingType, "rent"),
            is(
                Column::PriceUnit,
                Test::In(texts(units.iter().map(|unit| (*unit).to_owned()))),
            ),
        ])
    });
    ListingWhere::Or(has.chain(units).collect())
}

/// A range over a numeric column. Prisma cuts the fraction off for a whole-number column and fails on what 32 bits cannot hold.
///
/// # Errors
/// [`FeedError::Refused`] for such a bound.
pub fn range_filter(range: RangeClause) -> Result<ListingWhere, FeedError> {
    let (column, whole) = match range.column {
        RangeColumn::Year => (Column::Year, true),
        RangeColumn::MileageKm => (Column::MileageKm, true),
        RangeColumn::EngineCc => (Column::EngineCc, true),
        RangeColumn::SalaryM => (Column::SalaryM, true),
        RangeColumn::EngineL => (Column::EngineL, false),
        RangeColumn::AreaM2 => (Column::AreaM2, false),
    };
    let scalar = |n: f64| {
        if !whole {
            return Ok(Scalar::Number(n.into()));
        }
        let cut = n.trunc();
        if cut < f64::from(i32::MIN) || cut > f64::from(i32::MAX) {
            return Err(FeedError::Refused(range.column.as_str()));
        }
        // Exact: a whole number within 32 bits.
        #[allow(clippy::cast_possible_truncation)]
        Ok(Scalar::Whole(cut as i64))
    };
    let low = range.gte.map(scalar).transpose()?.map(Test::AtLeast);
    let high = range.lte.map(scalar).transpose()?.map(Test::AtMost);
    let both = low.into_iter().chain(high).map(|test| is(column, test));
    Ok(ListingWhere::And(both.collect()))
}

/// `?line=`: the model itself or what follows it after a space. ⚠️ Never an open prefix: "iPhone 17" is not "iPhone 17e".
fn line_where(line: &str, brand: Option<&str>) -> ListingWhere {
    let longer = format!("{line} ");
    let mut or = vec![
        equals(Column::Model, line),
        is(
            Column::Model,
            Test::StartsWith {
                text: longer.clone(),
                any_case: false,
            },
        ),
    ];
    // Another spelling of a model of the line need not start with the line.
    let aliases = brand.and_then(|brand| MODEL_LINEAGE.get(brand));
    let aliases = aliases.into_iter().flat_map(|brand| &brand.aliases);
    let mut others: Vec<&str> = aliases
        .filter(|(_, model)| *model == line || model.starts_with(&longer))
        .map(|(raw, _)| raw.as_str())
        .collect();
    others.sort_unstable();
    or.extend(others.into_iter().map(|raw| equals(Column::Model, raw)));
    ListingWhere::Or(or)
}

/// `parseInt(value, 10)`, `None` for NaN.
fn whole(value: Option<&str>) -> Option<f64> {
    Some(parse_int(value?, Some(10))).filter(|n| !n.is_nan())
}

/// Past the end of `i64` it stays at the end: no list is that long.
#[allow(clippy::cast_possible_truncation)]
fn count_of(n: Option<f64>) -> i64 {
    n.map_or(0, |n| n as i64)
}

/// `value || undefined`.
fn given(value: Option<&str>) -> Option<&str> {
    value.filter(|value| !value.is_empty())
}

/// `value?.trim()`, unless it is empty or `all`.
fn picked(value: Option<&str>) -> Option<&str> {
    given(value.map(trim)).filter(|value| *value != "all")
}

const fn by(column: OrderColumn, descending: bool) -> ListingOrder {
    ListingOrder { column, descending }
}

const RANK: ListingOrder = by(OrderColumn::RankScore, true);
const KEY: ListingOrder = by(OrderColumn::Id, true);

/// `buildFeedOrderBy`. Any word it does not know is the default order.
#[must_use]
pub fn feed_order_by(sort: &str) -> &'static [ListingOrder] {
    match sort {
        "recent" => &const { [by(OrderColumn::PostedAt, true), KEY] },
        "price-low" => &const { [by(OrderColumn::Price, false), RANK, KEY] },
        "price-high" => &const { [by(OrderColumn::Price, true), RANK, KEY] },
        "popular" => {
            &const {
                [
                    by(OrderColumn::ContactCount, true),
                    by(OrderColumn::Views, true),
                    RANK,
                    KEY,
                ]
            }
        }
        "verified-first" => &const { [by(OrderColumn::Verified, true), RANK, KEY] },
        _ => &const { [RANK, KEY] },
    }
}

/// The answer about a set of ids. ⛔ `evaluated` names the ids it is about, and only an id in `gone` may be deleted from a device.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct IdsAnswer {
    pub listings: Vec<SerializedListingCard>,
    pub total: usize,
    pub evaluated: Vec<String>,
    pub complete: bool,
    /// Removed, hidden or never there: nobody learns which. Not sent when no id was asked for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gone: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sold: Option<Vec<String>>,
}

/// `SAVED_KEEPABLE_STATUSES` of `src/lib/listing-ids.ts`: live, or ended by its own course.
const KEEPABLE: [&str; 4] = ["active", "sold", "expired", "stale"];

struct Inner {
    listings: ListingDb,
    gates: ReviewGates,
    categories: CategoryIds,
    paid_jobs: PaidJobs,
    map_areas: MapAreas,
    counts: Memo<i64>,
    exists: Memo<bool>,
    aisles: Memo<Arc<[(String, i64)]>>,
}

/// The feed's filters and counts, and what the process remembers of them. The server keeps one.
#[derive(Clone)]
pub struct Feeds(Arc<Inner>);

impl fmt::Debug for Feeds {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Feeds")
    }
}

impl Feeds {
    #[must_use]
    pub fn new(cx: &Cx, edition: EditionScope) -> Self {
        Self::reading(cx, edition, CARD_COLUMNS)
    }

    /// For a surface that shows no teacher, whose login need not read the mark of a checked identity.
    #[must_use]
    pub fn without_teachers(cx: &Cx, edition: EditionScope) -> Self {
        Self::reading(cx, edition, SHELF_COLUMNS)
    }

    fn reading(cx: &Cx, edition: EditionScope, cards: &'static str) -> Self {
        let gates = cx.config.get("NEXT_PUBLIC_APP_REVIEW_GATES");
        Self(Arc::new(Inner {
            gates: ReviewGates::parse(gates.unwrap_or_default()),
            categories: CategoryIds::new(),
            paid_jobs: PaidJobs::new(cx.db.clone(), edition.clone()),
            listings: ListingDb {
                districts: DistrictDirectory::new(cx.db.clone(), edition.clone()),
                db: cx.db.clone(),
                edition,
                cards,
            },
            map_areas: MapAreas::new(cx.db.clone()),
            counts: Memo::default(),
            exists: Memo::default(),
            aisles: Memo::default(),
        }))
    }

    /// The reads that the rankers, the window and the counts take.
    #[must_use]
    pub fn listings(&self) -> &ListingDb {
        &self.0.listings
    }

    /// Where the listings stand on the browse map.
    #[must_use]
    pub fn map_areas(&self) -> &MapAreas {
        &self.0.map_areas
    }

    #[must_use]
    pub fn paid_jobs(&self) -> &PaidJobs {
        &self.0.paid_jobs
    }

    #[must_use]
    pub fn hidden_shops(&self, p: &Query) -> Vec<String> {
        hidden_shops_param(p, &self.0.gates)
    }

    /// `buildFeedFilters`.
    ///
    /// # Errors
    /// The desk, a category, the districts or the paid jobs could not be read; [`FeedError::Refused`].
    pub async fn build_feed_filters(
        &self,
        memo: Option<&RequestMemo>,
        p: &Query,
        o: &FeedOptions,
    ) -> Result<FeedFilters, FeedError> {
        if p.iter().any(|(_, value)| value.contains('\0')) {
            return Err(FeedError::Refused("a NUL character"));
        }
        let me = &*self.0;
        let edition = &me.listings.edition;
        let category = given(p.get("category"));
        let subcategory = given(p.get("subcategory"));
        let histogram = p.get("histogram") == Some("1");
        let (rest, excluded) = split_exclusions(p.get("q").unwrap_or_default());
        let q = given(Some(trim(&rest)));

        let mut clauses = Vec::new();
        let mut push = |tag, filter| clauses.push(Clause { tag, filter });

        // ⚠️ Always: the queue of listings nobody has checked holds guests' phone numbers.
        push(
            Tag::Scope,
            is(Column::Verified, Test::Equals(Scalar::Flag(true))),
        );
        push(Tag::Scope, equals(Column::Status, "active"));
        if o.no_commission {
            push(Tag::Scope, not_commission());
        }
        // ⚠️ The edition's scope. When the desk cannot be found the feed fails; it is never served without.
        if let Some(sellers) = edition.marketplace_listing_scope(memo).await? {
            push(Tag::Scope, sellers.to_where());
        }
        let hidden = self.hidden_shops(p);
        if !hidden.is_empty() {
            push(Tag::Scope, is(Column::SellerId, Test::NotIn(texts(hidden))));
        }
        let teachers_in = category == Some(TEACHERS_CATEGORY_SLUG) || o.include_teachers;
        if let Some(teachers) = edition.teacher_exclusion(teachers_in).await? {
            push(
                Tag::Scope,
                is(Column::CategoryId, Test::Differs(text(teachers))),
            );
        }
        if let Some(seller) = given(p.get("seller").map(trim)) {
            push(Tag::Scope, equals(Column::SellerId, seller));
        }
        if let Some(seller) = given(p.get("excludeSeller").map(trim)) {
            push(
                Tag::Scope,
                is(Column::SellerId, Test::Differs(text(seller))),
            );
        }
        let featured_only = p.get("featured") == Some("true");
        if featured_only {
            push(
                Tag::Scope,
                is(Column::Featured, Test::Equals(Scalar::Flag(true))),
            );
        }
        let (price_min, price_max) = (whole(p.get("priceMin")), whole(p.get("priceMax")));
        if !histogram && (price_min.is_some() || price_max.is_some()) {
            let number = |n: f64| Scalar::Number(n.into());
            let low = price_min.map(|n| Test::AtLeast(number(n)));
            let high = price_max.map(|n| Test::AtMost(number(n)));
            let band = low.into_iter().chain(high);
            push(
                Tag::Price,
                ListingWhere::And(band.map(|test| is(Column::Price, test)).collect()),
            );
        }
        if let Some(category) = category.filter(|category| *category != "all") {
            push(
                Tag::Scope,
                category_where(&me.listings.db, &me.categories, category).await?,
            );
        }
        let condition = p.get("condition").map(|c| to_lower_case(trim(c)));
        if let Some(condition) = condition_filter(condition.as_deref()) {
            push(Tag::Scope, condition_where(condition));
        }

        // The place. ⛔ A picked one wins over one in the words, and one that names nothing matches nothing.
        let explicit = given(p.get("district")).filter(|district| *district != "all");
        let phrase = q
            .filter(|_| o.infer_district)
            .and_then(|q| infer_district_from_query(Some(q)));
        let inferred = phrase.as_ref().filter(|_| explicit.is_none());
        let slug = explicit.or(inferred.map(|i| i.slug)).unwrap_or("all");
        if let Some(place) = me.listings.districts.search_scope(memo, slug).await? {
            push(Tag::Scope, place);
        }
        // ⛔ A numbered district leaves the words also under a picked one: as words, "Quận 7" is `quan`, which every row of the city has.
        let stripped = phrase
            .as_ref()
            .filter(|i| explicit.is_none() || stripped_under_explicit_district(i));
        let words = stripped.map_or(q, |i| given(Some(&i.rest)));

        // Words of condition and of intent are no text. Only the intent filters, and only when no type is picked.
        let (rest, condition_used) = words.map(split_condition_words).unwrap_or_default();
        let words = if condition_used {
            given(Some(&rest))
        } else {
            words
        };
        let (rest, intent, intent_used) = words.map(split_intent_words).unwrap_or_default();
        let words = if intent_used {
            given(Some(&rest))
        } else {
            words
        };
        let listing_type = picked(p.get("type"));
        let intent = intent.filter(|_| listing_type.is_none() && o.intent_scope);
        if let Some(intent) = intent {
            push(Tag::Scope, equals(Column::ListingType, intent_word(intent)));
        }
        let sale = condition_used && words.is_none() && !intent_used && listing_type.is_none();
        if sale {
            push(Tag::Scope, equals(Column::ListingType, "sell"));
        }

        if let Some(radius) = parse_radius_params(p) {
            let area = match map_area_width(p) {
                Some(wide) => {
                    let db = &me.listings.db;
                    let areas = &me.map_areas;
                    areas.filter(db, edition, memo, &radius, wide).await?
                }
                None => radius_where(&radius),
            };
            push(Tag::Scope, area);
        }
        if let Some(building) = given(p.get("building").map(trim)) {
            push(Tag::Scope, equals(Column::BuildingKey, building));
        }
        let province = p.get("province").map(trim);
        if let Some(province) = given(province) {
            push(Tag::Scope, province_where(province));
        }
        if let Some(ward) = given(p.get("ward").map(trim)) {
            push(Tag::Scope, ward_where(ward, province));
        }

        let loose_match = p.get("match") == Some("any");
        if let Some(pred) =
            words.and_then(|words| text_predicate(&fold(words), loose_match, Some(words)))
        {
            push(Tag::Text, words_where(&pred));
        }
        if let Some(pred) = exclusion_predicate(&excluded) {
            push(Tag::Scope, words_where(&pred));
        }

        if let Some(subcategory) = subcategory.filter(|subcategory| *subcategory != "all") {
            push(
                Tag::Subcategory,
                equals(Column::SubcategorySlug, subcategory),
            );
        }
        if category == Some("rentals")
            && p.get(PLACES_KIND_PARAM_KEY) == Some(PLACES_KIND_PARAM_VALUE)
        {
            push(Tag::Scope, rental_places());
        }
        // The homes are a choice of subcategory, so the counts of the subcategories release it.
        if homes_only_view(category, subcategory, p.get(HOMES_ONLY_PARAM_KEY)) {
            push(
                Tag::Subcategory,
                is(
                    Column::SubcategorySlug,
                    Test::In(texts(HOME_RENTAL_SUBCATS)),
                ),
            );
        }
        let (pay, stated) = JOB_PAY_PARAM;
        if category == Some(JOBS_CATEGORY_SLUG) && p.get(pay) == Some(stated) {
            let ids = me.paid_jobs.ids().await?;
            push(
                Tag::Scope,
                is(Column::Id, Test::In(texts(ids.iter().cloned()))),
            );
        }
        if let Some(listing_type) = listing_type {
            push(Tag::Scope, equals(Column::ListingType, listing_type));
        }
        let brand = picked(p.get("brand"));
        if let Some(brand) = brand {
            push(Tag::Scope, equals(Column::BrandSlug, brand));
        }
        if let Some(model) = picked(p.get("model")) {
            let spellings = brand.map_or_else(|| vec![model], |b| model_spellings(b, model));
            push(
                Tag::Scope,
                if spellings.len() > 1 {
                    is(Column::Model, Test::In(texts(spellings)))
                } else {
                    equals(Column::Model, model)
                },
            );
        }
        let line = p.get("line").map(|line| utf16_truncate(trim(line), 120));
        if let Some(line) = given(line.as_deref()).filter(|line| *line != "all") {
            push(Tag::Scope, line_where(line, brand));
        }
        if p.get("deal") == Some("good") {
            push(Tag::Scope, equals(Column::MarketPosition, "low"));
        }

        let pairs: Vec<(String, String)> = p
            .iter()
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect();
        for (key, value) in attr_filters_from(&pairs) {
            // These two filter a column, so they count only where the panel offers them: elsewhere nobody could see them.
            if (key == POSTED_FACET_KEY && !posted_offered(category, subcategory))
                || (key == VIDEO_FACET_KEY && !video_offered(category, subcategory))
            {
                continue;
            }
            push(
                Tag::Scope,
                attr_filter(attr_where(&key, &value, o.now.millis())),
            );
        }
        for range in range_where_from(&pairs) {
            push(Tag::Scope, range_filter(range)?);
        }
        if p.get("hasVideo") == Some("1") {
            push(Tag::Scope, is(Column::Video, Test::NotNull));
        }

        let limit = count_of(whole(p.get("limit"))).min(100);
        Ok(FeedFilters {
            q: words.map(str::to_owned),
            inferred_district: inferred.map(|i| i.slug.to_owned()),
            district_inference: inferred.cloned(),
            category: category.map(str::to_owned),
            sort: given(p.get("sort")).unwrap_or("newest").to_owned(),
            featured_only,
            // Below 1 it is the usual 24 (decision 27).
            limit: if limit < 1 { 24 } else { limit },
            offset: count_of(whole(p.get("offset"))).max(0),
            price_min,
            price_max,
            histogram,
            loose_match,
            priority_category: p.get("priorityCategory").map(|c| trim(c).to_owned()),
            clauses,
            sale_scope_from_words: sale,
            intent_scope_from_words: intent,
            teachers_in,
        })
    }

    /// Whether a live listing matches, whatever its price.
    async fn any_row(
        &self,
        memo: Option<&RequestMemo>,
        f: &FeedFilters,
    ) -> Result<bool, FeedError> {
        self.any_listing_cached(&self.scoped_without_price(memo, f).await?)
            .await
    }

    async fn scoped_without_price(
        &self,
        memo: Option<&RequestMemo>,
        f: &FeedFilters,
    ) -> Result<ListingWhere, FeedError> {
        let edition = &self.0.listings.edition;
        let scope = edition.scoped_listing(memo, f.teachers_in).await?;
        Ok(scope.and_onto(ListingWhere::And(f.without(&[Tag::Price]))))
    }

    /// `resolveFeedFilters`: what was read out of the words never makes a search worse. Where the place or the listing type leaves nothing
    /// and the plain words find something, the plain words are served, and the answer says that nothing was applied.
    ///
    /// The price band is left out of the question, or the feed and its price slider would read one search in two ways.
    ///
    /// # Errors
    /// Those of [`Feeds::build_feed_filters`]. A question that fails keeps the first reading.
    pub async fn resolve_feed_filters(
        &self,
        memo: Option<&RequestMemo>,
        p: &Query,
        now: DbTime,
        no_commission: bool,
    ) -> Result<FeedFilters, FeedError> {
        let base = FeedOptions {
            no_commission,
            ..FeedOptions::at(now)
        };
        let first = self.build_feed_filters(memo, p, &base).await?;
        let district = first
            .district_inference
            .as_ref()
            .is_some_and(has_plain_text_fallback);
        let intent = first.intent_scope_from_words.is_some();
        if !district && !intent {
            return Ok(first);
        }
        if self.any_row(memo, &first).await.unwrap_or(true) {
            return Ok(first);
        }
        // The same place without the type, then the words with the type, then only the words.
        let tries = [
            (intent, true, false),
            (district, false, true),
            (district && intent, false, false),
        ];
        for (_, infer_district, intent_scope) in tries.into_iter().filter(|t| t.0) {
            let other = FeedOptions {
                infer_district,
                intent_scope,
                ..base
            };
            let other = self.build_feed_filters(memo, p, &other).await?;
            if self.any_row(memo, &other).await.unwrap_or(false) {
                return Ok(other);
            }
        }
        Ok(first)
    }

    /// `countForQuery`: how many the feed would find for `q` under the other filters of the address, the price band left out.
    ///
    /// # Errors
    /// Those of [`Feeds::resolve_feed_filters`] and of the count.
    pub async fn count_for_query(
        &self,
        memo: Option<&RequestMemo>,
        p: &Query,
        q: &str,
        now: DbTime,
    ) -> Result<i64, FeedError> {
        let mut p = p.clone();
        p.set("q", q);
        let f = self.resolve_feed_filters(memo, &p, now, false).await?;
        self.count_listings_cached(&self.scoped_without_price(memo, &f).await?)
            .await
    }

    /// `anyListingCached`, remembered for a minute.
    ///
    /// # Errors
    /// The database's. They are not remembered.
    pub async fn any_listing_cached(&self, f: &ListingWhere) -> Result<bool, FeedError> {
        let (listings, filter) = (self.0.listings.clone(), f.clone());
        let read = async move { listings.any(&filter).await };
        self.0.exists.get(f, false, read).await
    }

    /// `countListingsCached`, remembered for a minute. The one asked for last is forgotten last.
    ///
    /// # Errors
    /// The database's. They are not remembered.
    pub async fn count_listings_cached(&self, f: &ListingWhere) -> Result<i64, FeedError> {
        let (listings, filter) = (self.0.listings.clone(), f.clone());
        let read = async move { listings.count_all(&filter).await };
        self.0.counts.get(f, true, read).await
    }

    /// `getSubcategoryCounts`: the live rows of each subcategory, the most first, remembered for a minute.
    ///
    /// # Errors
    /// The database's. They are not remembered.
    pub async fn subcategory_counts(
        &self,
        base: &[ListingWhere],
    ) -> Result<Arc<[(String, i64)]>, FeedError> {
        let filter = ListingWhere::And(base.to_vec());
        let (listings, mine) = (self.0.listings.clone(), filter.clone());
        let read = async move { listings.by_subcategory(&mine).await };
        self.0.aisles.get(&filter, false, read).await
    }

    /// `idsFastPath`: the listings with these ids. `None`: the address has no `ids`, it asks for the feed; an empty `ids` asks for nothing.
    ///
    /// # Errors
    /// The scope or the read failed, or a listing's pictures cannot be read.
    pub async fn ids_fast_path(
        &self,
        memo: Option<&RequestMemo>,
        p: &Query,
        now: DbTime,
    ) -> Result<Option<IdsAnswer>, FeedError> {
        let Some(asked) = p.get("ids") else {
            return Ok(None);
        };
        if asked.contains('\0') {
            return Err(FeedError::Refused("a NUL character"));
        }
        let mut seen = HashSet::new();
        let requested: Vec<&str> = asked
            .split(',')
            .map(trim)
            .filter(|id| !id.is_empty() && seen.insert(*id))
            .collect();
        let most = usize::try_from(IDS_FAST_PATH_MAX).unwrap_or(0);
        let ids: Vec<String> = requested
            .iter()
            .take(most)
            .map(|id| (*id).to_owned())
            .collect();
        if ids.is_empty() {
            return Ok(Some(IdsAnswer {
                listings: Vec::new(),
                total: 0,
                evaluated: Vec::new(),
                complete: true,
                gone: None,
                sold: None,
            }));
        }
        let listings = &self.0.listings;
        let scope = listings.edition.scoped_listing(memo, true).await?;
        let kept = scope.and_onto(ListingWhere::And(vec![
            is(Column::Id, Test::In(texts(ids.iter().cloned()))),
            is(Column::Verified, Test::Equals(Scalar::Flag(true))),
            is(Column::Status, Test::In(texts(KEEPABLE))),
        ]));
        let rows = listings.cards_with_status(&kept).await?;
        let rows: HashMap<&str, _> = rows
            .iter()
            .map(|(card, status)| (card.id.as_str(), (card, status.as_str())))
            .collect();
        let cards = ids
            .iter()
            .filter_map(|id| rows.get(id.as_str()))
            .filter(|(_, status)| *status == "active")
            .map(|(card, _)| serialize_listing_card(card, now))
            .collect::<Result<Vec<_>, _>>()?;
        let of = |want: Option<&str>| -> Vec<String> {
            let status = |id: &str| rows.get(id).map(|(_, status)| *status);
            let ids = ids.iter().filter(|id| status(id) == want);
            ids.cloned().collect()
        };
        let (gone, sold) = (of(None), of(Some("sold")));
        let lang = given(p.get("lang"));
        let total = cards.len();
        Ok(Some(IdsAnswer {
            listings: eno_ai::translate::localize_listing_titles(&listings.db, cards, lang).await,
            total,
            complete: requested.len() == ids.len(),
            evaluated: ids,
            gone: Some(gone),
            sold: Some(sold),
        }))
    }
}
