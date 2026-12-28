//! What `src/app/[lang]/c/[category]/[district]/page.tsx` reads, with `lib/district-wards.ts` and `liveRentalBands` of
//! `lib/rental-price-bands.ts`; unit `gap-pages#2`, note `gap-pages-2.md`.
//!
//! The page itself stays in TypeScript: titles, descriptions, crumbs, guides and links come from what [`Places::load`] answers. The rows of
//! the feed and the SQL of a [`ListingWhere`] are another unit's work, so they come in through [`PlaceSource`].

#![warn(unused, clippy::all, clippy::todo)]

use std::{
    borrow::Borrow,
    collections::HashMap,
    fmt,
    sync::{Arc, LazyLock},
};

use eno_ai::translate::{HasTitles, localize_listing_titles};
use eno_base::{
    district_canonical::{DistrictChip, canonical_district_slug, is_curated, label, merge_groups},
    district_page_base::page_rows,
    hcmc_old_wards::HCMC_OLD_WARDS,
    index_floor::{MIN_INDEXABLE_LISTINGS, is_indexable_count},
    listing_where::{Column, ListingOrder, ListingWhere, OrderColumn, Scalar, Test},
    province_match::{matches_province_row, province_where},
    rental_cities::{
        HCMC_RENTAL_CITY, RENTAL_CITIES, RentalCity, dominant_rental_city, is_rental_city_slug,
        rental_city_for_slug,
    },
    rental_homes::HOME_RENTAL_SUBCATS,
    rental_places::VEHICLE_RENTAL_SUBCATS,
    slug::slugify,
    teachers_constants::TEACHERS_CATEGORY_SLUG,
    types::SerializedListingCard,
};
use eno_core::{
    district_slug::{DistrictDirectory, DistrictScope},
    edition_scope::{EditionScope, RequestMemo, ScopeError},
};
use eno_db::{BoxFuture, Db, DbError, DbTime, float15};
use futures_util::future::FutureExt;
use indexmap::IndexMap;
use js_compat::{
    order::{Collation, LocaleOrder},
    text::{is_space, nfc, to_lower_case},
};
use regress::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Postgres, QueryBuilder};

use crate::{
    c_category_category_data::{
        CategoryRow, HomesFacts, LinkedTier, category_row, home_facts, linked_tier,
    },
    district_rent_cells::RentCell,
    facet_counts::read_count,
    feed_diversity::shared_seats_for,
    feed_window::{FeedOpts, FeedSource, FeedWindow, feed_page_after_head},
    job_pay_first::PaidJobs,
    rental_buildings::{RentalBuilding, building_rent_cells, rental_building_for_slug},
    serialize::{BadImages, CardRow, serialize_listing_card},
    stale_noindex::{Departures, stale_below_floor},
};

/// `CATEGORY_PAGE_SIZE` of `category-pages.ts`.
const PAGE_SIZE: usize = 24;
/// `MAX_CATEGORY_PAGE`.
const MAX_PAGE: u32 = 200;
/// The locations the wards are read from, the most frequent first.
const LOCATIONS: i64 = 300;
/// `topWards`' default.
const WARDS: usize = 5;
const BUILDING_ROWS: i64 = 1000;
const RENTALS: &str = "rentals";
const JOBS: &str = "jobs";

const ORDER: [ListingOrder; 2] = [
    ListingOrder {
        column: OrderColumn::RankScore,
        descending: true,
    },
    ListingOrder {
        column: OrderColumn::Id,
        descending: true,
    },
];

/// The feed's rows, and any filter as SQL. The page must read the very window that the feed's answer reads, so both use one source.
pub trait PlaceSource: FeedSource<Row: Borrow<CardRow>> {
    /// The filter as a condition on `"Listing"`, which has no alias.
    fn push_where(&self, sql: &mut QueryBuilder<Postgres>, where_: &ListingWhere);
}

#[derive(Debug)]
pub enum PlaceError {
    Scope(ScopeError),
    Db(DbError),
    Images(BadImages),
    /// The feed's window or a page of it.
    Feed(String),
}

impl fmt::Display for PlaceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Scope(error) => error.fmt(f),
            Self::Db(error) => error.fmt(f),
            Self::Images(error) => error.fmt(f),
            Self::Feed(error) => f.write_str(error),
        }
    }
}

impl std::error::Error for PlaceError {}

impl From<ScopeError> for PlaceError {
    fn from(error: ScopeError) -> Self {
        Self::Scope(error)
    }
}

impl From<DbError> for PlaceError {
    fn from(error: DbError) -> Self {
        Self::Db(error)
    }
}

impl From<sqlx::Error> for PlaceError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(error.into())
    }
}

impl From<BadImages> for PlaceError {
    fn from(error: BadImages) -> Self {
        Self::Images(error)
    }
}

fn feed_error(error: impl fmt::Display) -> PlaceError {
    PlaceError::Feed(error.to_string())
}

/// What the page asks: its route parameters, decoded once.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaceQuery {
    pub category: String,
    /// The route's text decoded, or as it is where it cannot be decoded.
    pub place: String,
    /// The route's `~p` parameter. Page 1 has none.
    #[serde(default)]
    pub page: Option<String>,
    /// `pageTitleLang`: `vi`, a folder's language, or none for English.
    #[serde(default)]
    pub title_lang: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PlaceScope {
    City(&'static RentalCity),
    Building(&'static RentalBuilding),
    District(DistrictScope),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PlaceKind {
    City,
    Building,
    District,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct WardName {
    pub en: String,
    pub vi: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryName {
    pub slug: String,
    pub name: String,
    pub name_vi: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PlaceName {
    pub slug: String,
    pub kind: PlaceKind,
    /// `{ en, vi }`
    pub label: Value,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaceCity {
    pub slug: String,
    /// Whether the city's own page may be linked.
    pub at_floor: bool,
}

/// A page of a category in a place.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaceView {
    pub page: u32,
    pub last_page: u32,
    pub category: CategoryName,
    pub place: PlaceName,
    /// Every listing in scope, also those the grid leaves out.
    pub total: i64,
    pub linked: LinkedTier,
    /// Under the floor for the whole window. A retired category is the page's own business.
    pub noindex: bool,
    /// None unless the grid lists homes only.
    pub homes: Option<HomesFacts>,
    pub homes_linked: LinkedTier,
    pub city: Option<PlaceCity>,
    /// The places of the category at the floor, this one among them, the busiest first.
    pub places: Vec<DistrictChip>,
    pub wards: Vec<WardName>,
    pub price_bands: Vec<&'static str>,
    pub building_rents: Vec<RentCell>,
    pub listings: Vec<SerializedListingCard>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(
    tag = "outcome",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum PlaceAnswer {
    NotFound,
    /// The one address of the place that was asked for. It has listings.
    Redirect {
        place: String,
    },
    PastLast {
        last_page: u32,
    },
    Found(Box<PlaceView>),
}

/// What the page reads with. The server keeps one, and the feed's answer uses the same window.
pub struct Places<S: PlaceSource> {
    pub db: Db,
    pub edition: EditionScope,
    pub districts: DistrictDirectory,
    pub paid: PaidJobs,
    pub source: Arc<S>,
    pub feed: Arc<FeedWindow<S>>,
}

impl<S: PlaceSource> fmt::Debug for Places<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Places")
    }
}

type Groups = Vec<(Option<String>, i64)>;

impl<S: PlaceSource> Places<S> {
    /// The slug of the place that `raw` names. It does not say that the place has listings.
    ///
    /// # Errors
    /// Those of the district names.
    pub async fn resolve(
        &self,
        memo: Option<&RequestMemo>,
        category: &str,
        raw: &str,
    ) -> Result<String, PlaceError> {
        if category == RENTALS
            && let Some(city) = rental_city_for_slug(raw)
        {
            return Ok(city.slug.clone());
        }
        let slug = canonical_district_slug(raw);
        let prefixed = slug.starts_with("quan-") || slug.starts_with("huyen-");
        if prefixed
            && !is_curated(&slug)
            && let Some(plain) = self.districts.admin_prefix_target(memo, &slug).await?
        {
            return Ok(plain);
        }
        Ok(slug)
    }

    /// The whole answer. In the page's order: no such page, no listings, another address, past the last page. The later reads are left out
    /// where an earlier step has answered.
    ///
    /// # Errors
    /// [`PlaceError`]. The page then keeps its last render.
    pub async fn load(&self, asked: &PlaceQuery, now: DbTime) -> Result<PlaceAnswer, PlaceError> {
        let Some(page) = page_number(asked.page.as_deref()) else {
            return Ok(PlaceAnswer::NotFound);
        };
        let memo = RequestMemo::new();
        let memo = Some(&memo);
        let slug = self.resolve(memo, &asked.category, &asked.place).await?;
        if slug.is_empty() {
            return Ok(PlaceAnswer::NotFound);
        }
        let Some(category) = category_row(&self.db, &asked.category).await? else {
            return Ok(PlaceAnswer::NotFound);
        };
        let Some(scope) = self.scope_of(memo, &category.slug, &slug).await? else {
            return Ok(PlaceAnswer::NotFound);
        };
        // With teachers on every read here: each is pinned to one category.
        let edition = self.edition.scoped_listing(memo, true).await?;
        let rentals = category.slug == RENTALS;
        let here = scope.to_where();
        let base = edition.and_onto(page_rows(&category.id, &category.slug));
        let all = and(vec![base.clone(), here.clone()]);

        let kinds = self.groups("subcategorySlug", &all, None).await?;
        let total: i64 = kinds.iter().map(|(_, n)| n).sum();
        if total == 0 {
            return Ok(PlaceAnswer::NotFound);
        }
        if slug != asked.place {
            return Ok(PlaceAnswer::Redirect { place: slug });
        }
        let homes = homes_listed(rentals, kinds, total);
        let listed = match homes {
            Some(_) => and(vec![
                all.clone(),
                is(
                    Column::SubcategorySlug,
                    Test::In(texts(&HOME_RENTAL_SUBCATS)),
                ),
            ]),
            None => all.clone(),
        };
        let last_page = last_page(homes.as_ref().map_or(total, |homes| homes.total));
        if page > last_page {
            return Ok(PlaceAnswer::PastLast { last_page });
        }

        let dealt = self.dealt(&category.slug, &listed).await?;
        let first = dealt.get(..PAGE_SIZE).unwrap_or(&dealt);
        if first.is_empty() {
            return Ok(PlaceAnswer::NotFound);
        }
        let stored_name = first.iter().find_map(|row| {
            let row: &CardRow = row.borrow();
            row.district.as_deref().filter(|name| !name.is_empty())
        });
        let place = scope.name(&slug, stored_name);

        let curated = is_curated(&slug);
        let city = match &scope {
            PlaceScope::City(city) => Some(*city),
            _ if !rentals => None,
            PlaceScope::Building(_) => Some(*HCMC_RENTAL_CITY),
            PlaceScope::District(_) if curated => Some(*HCMC_RENTAL_CITY),
            PlaceScope::District(_) => {
                let cities = self.groups("city", &all, None).await?;
                dominant_rental_city(&cities, &|stored, province| {
                    matches_province_row(Some(stored), None, province)
                })
            }
        };
        let is_city = matches!(scope, PlaceScope::City(_));
        // A district of the picker's list keeps the places of the whole category beside it; any other one those of its city.
        let beside = city.filter(|_| is_city || !curated);
        let mut siblings = vec![base.clone(), is(Column::District, Test::NotNull)];
        siblings.extend(beside.map(|city| province_where(&city.province)));
        let siblings = and(siblings);
        let linked = and(vec![all.clone(), is(Column::AffiliateUrl, Test::NotNull)]);
        let left = Left { places: self, memo };
        let held = and(vec![of_category(&category), here]);
        let teachers = category.slug == TEACHERS_CATEGORY_SLUG;

        // Four places of the pool at once.
        let (siblings, linked, noindex, locations) = tokio::try_join!(
            self.groups("district", &siblings, None),
            self.groups("subcategorySlug", &linked, None),
            stale_below_floor(
                &left,
                held,
                total,
                MIN_INDEXABLE_LISTINGS,
                now.millis(),
                teachers
            ),
            self.groups("location", &listed, Some(LOCATIONS)),
        )?;
        let at_floor = async {
            match city {
                Some(_) if is_city => Ok::<_, PlaceError>(is_indexable_count(total)),
                Some(city) => {
                    let all = and(vec![base.clone(), province_where(&city.province)]);
                    let n = read_count(&self.db, |sql| self.source.push_where(sql, &all)).await?;
                    Ok(is_indexable_count(n))
                }
                None => Ok(false),
            }
        };
        let prices = async {
            match homes {
                Some(_) => self.prices(&listed).await,
                None => Ok(Vec::new()),
            }
        };
        let rents = async {
            match scope {
                PlaceScope::Building(_) => self.rents(&listed).await,
                _ => Ok(Vec::new()),
            }
        };
        let rows = self.page_rows(&dealt, &listed, page);
        let (at_floor, prices, building_rents, rows) =
            tokio::try_join!(at_floor, prices, rents, rows)?;

        let mut places = merge_groups(&siblings);
        // The count is a tally of rows: a whole number.
        places.retain(|p| {
            is_indexable_count(p.count as i64) && !(rentals && is_rental_city_slug(&p.slug))
        });
        let homes_linked = homes.as_ref().map_or(LinkedTier::None, |homes| {
            let of_homes = linked.iter().filter(|(kind, _)| is_home(kind.as_deref()));
            linked_tier(of_homes.map(|(_, n)| n).sum(), homes.total)
        });
        Ok(PlaceAnswer::Found(Box::new(PlaceView {
            page,
            last_page,
            place,
            total,
            linked: linked_tier(linked.iter().map(|(_, n)| n).sum(), total),
            noindex,
            homes_linked,
            homes,
            city: city.map(|city| PlaceCity {
                slug: city.slug.clone(),
                at_floor,
            }),
            places,
            wards: top_wards(&locations, WARDS),
            price_bands: live_rental_bands(&prices),
            building_rents,
            listings: self.cards(&rows, asked.title_lang.as_deref(), now).await?,
            category: CategoryName {
                slug: category.slug,
                name: category.name,
                name_vi: category.name_vi,
            },
        })))
    }

    async fn scope_of(
        &self,
        memo: Option<&RequestMemo>,
        category: &str,
        slug: &str,
    ) -> Result<Option<PlaceScope>, PlaceError> {
        if category == RENTALS {
            if let Some(city) = RENTAL_CITIES.iter().find(|city| city.slug == slug) {
                return Ok(Some(PlaceScope::City(city)));
            }
            if let Some(building) = rental_building_for_slug(slug) {
                return Ok(Some(PlaceScope::Building(building)));
            }
        }
        // The strict one: the feed's own takes in more for Districts 2 and 9.
        let scope = self.districts.scope(memo, slug).await?;
        Ok(scope.map(PlaceScope::District))
    }

    /// The head of the feed as it is dealt: page 1 is its beginning, and the later pages leave it out.
    async fn dealt(
        &self,
        category: &str,
        listed: &ListingWhere,
    ) -> Result<Vec<S::Row>, PlaceError> {
        let opts = FeedOpts {
            shared_seats: shared_seats_for(None, Some(category)),
            goods_seats: false,
            teachers: true,
            // No purge clears the window's memo, and a saved teacher profile must show at once.
            fresh: category == TEACHERS_CATEGORY_SLUG,
        };
        let listed = listed.clone();
        if category == JOBS {
            let head = self.paid.first_head(&self.feed, listed, &ORDER, opts).await;
            return head.map_err(feed_error);
        }
        self.feed
            .head(listed, &ORDER, opts)
            .await
            .map_err(feed_error)
    }

    async fn page_rows(
        &self,
        dealt: &[S::Row],
        listed: &ListingWhere,
        page: u32,
    ) -> Result<Vec<S::Row>, PlaceError> {
        if page == 1 {
            return Ok(dealt.get(..PAGE_SIZE).unwrap_or(dealt).to_vec());
        }
        let offset = (page as usize - 1) * PAGE_SIZE;
        let listed = listed.clone();
        feed_page_after_head(
            &*self.source,
            dealt,
            listed,
            &ORDER,
            offset,
            PAGE_SIZE,
            true,
        )
        .await
        .map_err(feed_error)
    }

    async fn cards(
        &self,
        rows: &[S::Row],
        title_lang: Option<&str>,
        now: DbTime,
    ) -> Result<Vec<SerializedListingCard>, PlaceError> {
        let card = |row: &S::Row| serialize_listing_card(row.borrow(), now).map(Titled);
        let cards = rows.iter().map(card).collect::<Result<Vec<_>, _>>()?;
        let cards = localize_listing_titles(&self.db, cards, title_lang).await;
        Ok(cards.into_iter().map(|card| card.0).collect())
    }

    /// `groupBy` one text column, the largest group first and then by the value, which TypeScript leaves open.
    async fn groups(
        &self,
        column: &'static str,
        where_: &ListingWhere,
        take: Option<i64>,
    ) -> Result<Groups, PlaceError> {
        let mut sql = QueryBuilder::new(format!(
            r#"SELECT "{column}", count(*) FROM "Listing" WHERE "#
        ));
        self.source.push_where(&mut sql, where_);
        sql.push(format!(
            r#" GROUP BY "{column}" ORDER BY count(*) DESC, "{column}""#
        ));
        if let Some(take) = take {
            sql.push(" LIMIT ").push_bind(take);
        }
        Ok(sql.build_query_as().fetch_all(&self.db).await?)
    }

    async fn prices(&self, listed: &ListingWhere) -> Result<Vec<(f64, i64)>, PlaceError> {
        let mut sql = QueryBuilder::new(r#"SELECT price, count(*) FROM "Listing" WHERE "#);
        self.source.push_where(&mut sql, listed);
        sql.push(" GROUP BY price");
        let rows: Vec<(f64, i64)> = sql.build_query_as().fetch_all(&self.db).await?;
        Ok(rows.into_iter().map(|(p, n)| (float15(p), n)).collect())
    }

    async fn rents(&self, listed: &ListingWhere) -> Result<Vec<RentCell>, PlaceError> {
        let mut sql = QueryBuilder::new(r#"SELECT price, attributes FROM "Listing" WHERE "#);
        self.source.push_where(&mut sql, listed);
        sql.push(" ORDER BY id LIMIT ").push_bind(BUILDING_ROWS);
        let rows: Vec<(f64, Option<String>)> = sql.build_query_as().fetch_all(&self.db).await?;
        let rows: Vec<_> = rows
            .iter()
            .map(|(price, attributes)| (Some(float15(*price)), attributes.as_deref()))
            .collect();
        Ok(building_rent_cells(&rows))
    }
}

/// The reads behind `noindex`.
struct Left<'a, S: PlaceSource> {
    places: &'a Places<S>,
    memo: Option<&'a RequestMemo>,
}

impl<S: PlaceSource> Departures for Left<'_, S> {
    type Error = PlaceError;

    fn scope(
        &self,
        where_: ListingWhere,
        teachers: bool,
    ) -> BoxFuture<'_, Result<ListingWhere, PlaceError>> {
        async move {
            let edition = &self.places.edition;
            Ok(edition
                .scoped_listing(self.memo, teachers)
                .await?
                .and_onto(where_))
        }
        .boxed()
    }

    fn count(&self, where_: ListingWhere, take: i64) -> BoxFuture<'_, Result<i64, PlaceError>> {
        async move {
            let mut sql =
                QueryBuilder::new(r#"SELECT count(*) FROM (SELECT 1 FROM "Listing" WHERE "#);
            self.places.source.push_where(&mut sql, &where_);
            sql.push(" LIMIT ").push_bind(take).push(") some_rows");
            Ok(sql.build_query_scalar().fetch_one(&self.places.db).await?)
        }
        .boxed()
    }
}

/// A card whose title can be given in the page's language.
struct Titled(SerializedListingCard);

impl HasTitles for Titled {
    fn title(&self) -> &str {
        &self.0.title
    }

    fn title_vi(&self) -> Option<&str> {
        self.0.title_vi.as_deref()
    }

    fn set_title_i18n(&mut self, lang: &str, value: String) {
        self.0.title_i18n = Some(IndexMap::from([(lang.to_owned(), value)]));
    }
}

impl PlaceScope {
    fn to_where(&self) -> ListingWhere {
        match self {
            Self::City(city) => province_where(&city.province),
            Self::Building(building) => is(
                Column::BuildingKey,
                Test::Equals(Scalar::Text(building.key.clone())),
            ),
            Self::District(scope) => scope.clone(),
        }
    }

    /// `stored`: how a listing of the first page writes a district that is not in the picker's list.
    fn name(&self, slug: &str, stored: Option<&str>) -> PlaceName {
        let (kind, label) = match self {
            Self::City(city) => (PlaceKind::City, city.label.clone()),
            Self::Building(building) => (PlaceKind::Building, building.label.clone()),
            Self::District(_) => {
                let label = label(slug, stored);
                let label = json!({ "en": label.en, "vi": label.vi });
                (PlaceKind::District, label)
            }
        };
        PlaceName {
            slug: slug.to_owned(),
            kind,
            label,
        }
    }
}

fn and(all: Vec<ListingWhere>) -> ListingWhere {
    ListingWhere::And(all)
}

fn is(column: Column, test: Test) -> ListingWhere {
    ListingWhere::Is(column, test)
}

fn texts(values: &[&str]) -> Vec<Scalar> {
    let text = |value: &&str| Scalar::Text((*value).to_owned());
    values.iter().map(text).collect()
}

/// The category's rows, live or not; of rentals only the places.
fn of_category(category: &CategoryRow) -> ListingWhere {
    let id = Scalar::Text(category.id.clone());
    let rows = is(Column::CategoryId, Test::Equals(id));
    if category.slug != RENTALS {
        return rows;
    }
    let vehicles = texts(&VEHICLE_RENTAL_SUBCATS);
    and(vec![
        rows,
        ListingWhere::Or(vec![
            is(Column::SubcategorySlug, Test::Null),
            is(Column::SubcategorySlug, Test::NotIn(vehicles)),
        ]),
    ])
}

fn is_home(subcategory: Option<&str>) -> bool {
    subcategory.is_some_and(|slug| HOME_RENTAL_SUBCATS.contains(&slug))
}

/// `listsHomesOnly`: the homes, when the grid lists nothing else. A page that may be indexed never lists fewer than the floor.
fn homes_listed(rentals: bool, kinds: Groups, total: i64) -> Option<HomesFacts> {
    if !rentals {
        return None;
    }
    let by_kind: HashMap<String, i64> = kinds
        .into_iter()
        .map(|(kind, n)| (kind.unwrap_or_default(), n))
        .collect();
    let floor = MIN_INDEXABLE_LISTINGS;
    Some(home_facts(&by_kind))
        .filter(|homes| homes.total > 0 && (homes.total >= floor || total < floor))
}

/// `categoryPageNumber`: none is page 1, which has no number of its own.
fn page_number(raw: Option<&str>) -> Option<u32> {
    let Some(raw) = raw else { return Some(1) };
    let whole = !raw.starts_with('0') && raw.bytes().all(|b| b.is_ascii_digit());
    let page = raw.parse().ok().filter(|_| whole)?;
    (2..=MAX_PAGE).contains(&page).then_some(page)
}

/// `lastCategoryPage`
fn last_page(total: i64) -> u32 {
    let pages = u64::try_from(total)
        .unwrap_or_default()
        .div_ceil(PAGE_SIZE as u64);
    u32::try_from(pages).unwrap_or(MAX_PAGE).clamp(1, MAX_PAGE)
}

/// The names of wards in the official spelling. `None`: two wards share the key.
#[derive(Default)]
struct Wards {
    /// By the Vietnamese name in lower case.
    exact: HashMap<String, Option<&'static str>>,
    /// By the slug, which has no accents.
    bare: HashMap<String, Option<&'static str>>,
}

impl Wards {
    fn add(&mut self, key: &str, name: &'static str, accented: bool) {
        fn put(map: &mut HashMap<String, Option<&'static str>>, key: String, name: &'static str) {
            map.entry(key)
                .and_modify(|had| *had = had.filter(|had| *had == name))
                .or_insert(Some(name));
        }
        if accented {
            put(&mut self.exact, to_lower_case(&nfc(key)), name);
        }
        let slug = slugify(key);
        if !slug.is_empty() {
            put(&mut self.bare, slug, name);
        }
    }
}

/// The wards of today, of the whole country, and those Ho Chi Minh City had until 2025, which many listings still name.
static KNOWN: LazyLock<Wards> = LazyLock::new(|| {
    #[derive(Deserialize)]
    struct Province {
        /// `[code, name, name without accents]`
        wards: Vec<[String; 3]>,
    }
    #[derive(Default, Deserialize)]
    struct Geo {
        provinces: Vec<Province>,
    }
    static GEO: LazyLock<Geo> = LazyLock::new(|| {
        serde_json::from_str(include_str!("../../../contract/geo.json"))
            .inspect_err(|error| tracing::error!(%error, "geo.json"))
            .unwrap_or_default()
    });
    let mut known = Wards::default();
    for [_, name, plain] in GEO.provinces.iter().flat_map(|province| &province.wards) {
        known.add(name, name, true);
        known.add(plain, name, false);
    }
    for (_, _, _, wards) in &*HCMC_OLD_WARDS {
        for ward in wards.split('|') {
            if !ward.bytes().all(|b| b.is_ascii_digit()) {
                known.add(ward, ward, true);
            }
        }
    }
    known
});

/// "Phường Thảo Điền", then "Thao Dien Ward". Letter case counts: "near the ward office" names none.
static WARD: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [r"Phường\s+([^,()]+)", r"([^,()]+?)\s+Ward\b"]
        .into_iter()
        .filter_map(|pattern| {
            Regex::with_flags(pattern, "u")
                .inspect_err(|error| tracing::error!(%error, "a pattern of the wards"))
                .ok()
        })
        .collect()
});

/// `wardOf`: the ward a stored location names, in its official spelling. A location is free text, and only a name of the lists is printed.
#[must_use]
pub fn ward_of(location: &str) -> Option<String> {
    let text = nfc(location);
    let raw = WARD.iter().find_map(|ward| ward.find(&text)?.group(1))?;
    let words = text.get(raw)?.split(is_space);
    let words: Vec<&str> = words.filter(|word| !word.is_empty()).collect();
    let raw = words.join(" ");
    if raw.is_empty() {
        return None;
    }
    if raw.len() <= 2 && raw.bytes().all(|b| b.is_ascii_digit()) {
        let number: u32 = raw.parse().ok()?;
        // The numbered wards the city had.
        return (1..=28).contains(&number).then(|| number.to_string());
    }
    let exact = KNOWN.exact.get(&to_lower_case(&raw)).copied().flatten();
    let name = exact.or_else(|| KNOWN.bare.get(&slugify(&raw)).copied().flatten())?;
    Some(name.to_owned())
}

/// `topWards`: the `max` wards that most listings name, out of `(location, listings)`. "Thao Dien" and "Thảo Điền" are one.
#[must_use]
pub fn top_wards(groups: &[(Option<String>, i64)], max: usize) -> Vec<WardName> {
    let mut wards: IndexMap<String, (String, i64)> = IndexMap::new();
    for (location, count) in groups {
        let Some(name) = location.as_deref().and_then(ward_of) else {
            continue;
        };
        let key = slugify(&name);
        if !key.is_empty() {
            wards.entry(key).or_insert((name, 0)).1 += count;
        }
    }
    let mut wards: Vec<_> = wards.into_values().collect();
    let by_name = LocaleOrder::new(Collation::Vietnamese);
    wards.sort_by(|(a, n), (b, m)| {
        m.cmp(n).then_with(|| {
            by_name
                .as_ref()
                .map_or_else(|| a.cmp(b), |order| order.compare(a, b))
        })
    });
    wards.truncate(max);
    let named = |(name, _): (String, i64)| {
        if name.bytes().all(|b| b.is_ascii_digit()) {
            WardName {
                en: format!("Ward {name}"),
                vi: format!("Phường {name}"),
            }
        } else {
            WardName {
                en: name.clone(),
                vi: name,
            }
        }
    };
    wards.into_iter().map(named).collect()
}

/// `RENTAL_PRICE_BANDS`: the price buttons, both ends inclusive, as the explorer writes them.
const BANDS: [(f64, f64, &str); 4] = [
    (0.0, 5e6, "-5000000"),
    (5e6, 1e7, "5000000-10000000"),
    (1e7, 2e7, "10000000-20000000"),
    (2e7, f64::INFINITY, "20000000-"),
];

/// `liveRentalBands`: the buttons with a home behind them, out of `(price, homes)`. One alone would narrow nothing.
#[must_use]
pub fn live_rental_bands(prices: &[(f64, i64)]) -> Vec<&'static str> {
    let live: Vec<_> = BANDS
        .iter()
        .filter(|(min, max, _)| prices.iter().any(|(p, n)| *n > 0 && p >= min && p <= max))
        .map(|(_, _, range)| *range)
        .collect();
    if live.len() > 1 { live } else { Vec::new() }
}

#[cfg(test)]
#[path = "category_place_tests.rs"]
mod tests;
