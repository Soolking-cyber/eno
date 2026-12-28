//! `src/app/[lang]/c/[category]/category-data.ts`; unit `gap-lib#1`, note `gap-lib-1.md`.
//!
//! The category page's live numbers. The pure halves of `category-copy.ts` and `job-cities.ts` that these numbers go through are here
//! too; the words of the page stay in TypeScript. No memo of a render and no cache: the caller keeps what [`rentals_headline`] answers,
//! `None` included, for [`RENTALS_HEADLINE_TTL`].
#![warn(unused, clippy::all, clippy::todo)]

use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::LazyLock;
use std::time::Duration;

use eno_base::district_canonical::{DistrictChip, merge_groups};
use eno_base::fold::fold;
use eno_base::index_floor::is_indexable_count;
use eno_base::province_match::province_city_aliases;
use eno_base::rental_cities::{RENTAL_CITIES, is_rental_city_slug};
use eno_base::rental_homes::HOME_RENTAL_SUBCATS;
use eno_base::rental_places::RENTAL_PLACES_SQL;
use eno_base::taxonomy::{SubcatDef, subcategories_for};
use eno_core::edition_scope::{EditionScope, ListingScope, RequestMemo};
use eno_db::{Db, DbError};
use js_compat::order::{Collation, LocaleOrder};
use js_compat::text;
use serde::{Deserialize, Serialize};
use sqlx::{Postgres, QueryBuilder, Row};

use crate::teacher_shelf::ReadError;

type Query = QueryBuilder<Postgres>;
/// `GROUP BY` one text column with `COUNT(*)`.
type Groups = Vec<(Option<String>, i64)>;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct KindCount {
    pub slug: String,
    pub count: i64,
}

/// The homes of a rentals scope (`HomeFacts` of `category-copy.ts`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct HomesFacts {
    pub total: i64,
    pub kinds: Vec<KindCount>,
    pub offices: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LinkedTier {
    All,
    Most,
    Some,
    None,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TopSubcategory {
    pub name: String,
    pub name_vi: String,
    pub count: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum RentalsHeadline {
    ApartmentsHousesHcmc,
    ApartmentsHcmc,
    RentalsHcmc,
    ApartmentsCities,
    RentalsVietnam,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Vehicles {
    pub cars: i64,
    pub motorbikes: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RentalsFacts {
    pub total: i64,
    pub all_hcmc: bool,
    pub linked: LinkedTier,
    pub homes_linked: LinkedTier,
    pub kinds: Vec<KindCount>,
    pub top: Vec<DistrictChip>,
    pub vehicles: Vehicles,
    pub homes: HomesFacts,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeacherLink {
    pub id: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProvinceGeo {
    pub code: String,
    pub name: String,
    pub name_en: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CityLabel {
    pub en: String,
    pub vi: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct JobCity {
    pub geo: ProvinceGeo,
    pub label: CityLabel,
    pub count: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct TeachingJobs {
    pub category: &'static str,
    pub subcategory: &'static str,
}

#[derive(Clone, Debug, sqlx::FromRow)]
pub struct CategoryRow {
    pub id: String,
    pub name: String,
    #[sqlx(rename = "nameVi")]
    pub name_vi: String,
    pub slug: String,
    pub icon: String,
    pub color: String,
    pub description: Option<String>,
}

pub const TEACHING_JOBS: TeachingJobs = TeachingJobs {
    category: "jobs",
    subcategory: "teaching",
};

pub const RENTALS_HEADLINE_TTL: Duration = Duration::from_secs(21_600);

/// `JOB_CITY_CHIPS` of `job-cities.ts`.
pub const JOB_CITY_CHIPS: usize = 8;

/// `RENTAL_KINDS` of `category-copy.ts`, the slugs, in the order the copy names them.
const RENTAL_KINDS: [&str; 5] = [
    "apartment-rental",
    "house-rental",
    "room-rental",
    "homestay-serviced",
    "office-rental",
];

const NAMED_CITY_FLOOR: i64 = 25;
const NAMED_CITIES_SHARE: f64 = 0.9;

/// `DISTRICTS_PROVINCE_CODE`: the province the curated districts are keyed to (Ho Chi Minh City).
const DISTRICTS_PROVINCE_CODE: &str = "79";

/// The provinces of `vn-units.json`, in its order: `teacher-places.json` holds the same three columns.
static PROVINCES: LazyLock<Vec<ProvinceGeo>> = LazyLock::new(|| {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Unit {
        code: String,
        name: String,
        name_en: String,
    }
    #[derive(Deserialize)]
    struct File {
        provinces: Vec<Unit>,
    }
    // Compiled in and read by a test, so the empty list is never served.
    serde_json::from_str::<File>(include_str!("../../../contract/teacher-places.json"))
        .map(|file| {
            file.provinces
                .into_iter()
                .map(|u| ProvinceGeo {
                    code: u.code,
                    name: u.name,
                    name_en: u.name_en,
                })
                .collect()
        })
        .unwrap_or_else(|error| {
            tracing::error!(%error, "teacher-places.json");
            Vec::new()
        })
});

/// `HCMC_PROVINCE`: the word the area filter sends for Ho Chi Minh City.
fn hcmc_province() -> &'static str {
    PROVINCES
        .iter()
        .find(|p| p.code == DISTRICTS_PROVINCE_CODE)
        .map_or("Ho Chi Minh", |p| p.name_en.as_str())
}

/// `scopedListingWhere` as SQL, `AND`ed onto a query whose `Listing` is `l`.
pub(crate) fn push_scope(q: &mut Query, scope: &ListingScope) {
    if let Some(seller) = &scope.seller {
        if let Some(ids) = &seller.not_in {
            q.push(r#" AND l."sellerId" <> ALL("#);
            q.push_bind(ids.clone());
            q.push(")");
        }
        if let Some(ids) = &seller.r#in {
            q.push(r#" AND l."sellerId" = ANY("#);
            q.push_bind(ids.clone());
            q.push(")");
        }
    }
    if let Some(category) = &scope.category_not {
        q.push(r#" AND l."categoryId" <> "#);
        q.push_bind(category.clone());
    }
}

/// `SELECT <select> FROM "Listing" l WHERE` the category's live rows.
fn live(select: &str, category_id: &str) -> Query {
    let mut q = Query::new(format!(
        r#"SELECT {select} FROM "Listing" l WHERE l."categoryId" = "#
    ));
    q.push_bind(category_id.to_owned());
    q.push(" AND l.verified AND l.status = 'active'");
    q
}

fn push_places(q: &mut Query) {
    q.push(" AND ");
    q.push(RENTAL_PLACES_SQL);
}

/// `provinceWhere(sent)` for one of this file's province names: the word on city or location, its other spellings on city. The words go
/// into `LIKE` unescaped, as Prisma sends them; no province name holds a wildcard.
fn push_province(q: &mut Query, sent: &str, aliases: &[&str]) {
    let sent = text::trim(sent);
    q.push(" AND (l.city LIKE ");
    q.push_bind(format!("%{sent}%"));
    q.push(" OR l.location LIKE ");
    q.push_bind(format!("%{sent}%"));
    for alias in aliases {
        q.push(" OR l.city LIKE ");
        q.push_bind(format!("%{alias}%"));
    }
    q.push(")");
}

async fn count(db: &Db, mut q: Query) -> Result<i64, sqlx::Error> {
    q.build_query_scalar().fetch_one(db).await
}

/// Groups in the column's own order: TypeScript leaves it open, and a tie of two spellings must not change from run to run.
async fn groups(db: &Db, mut q: Query) -> Result<Groups, sqlx::Error> {
    q.push(" GROUP BY 1 ORDER BY 1");
    q.build()
        .fetch_all(db)
        .await?
        .iter()
        .map(|row| Ok((row.try_get(0)?, row.try_get(1)?)))
        .collect()
}

/// The category's live listings: `loadCategory`'s count.
pub(crate) async fn live_count(
    db: &Db,
    scope: &ListingScope,
    category_id: &str,
) -> Result<i64, sqlx::Error> {
    let mut q = live("COUNT(*)", category_id);
    push_scope(&mut q, scope);
    count(db, q).await
}

/// The row by its unique slug, as sent: no trim, no case folding.
///
/// # Errors
/// [`DbError`].
pub async fn category_row(db: &Db, slug: &str) -> Result<Option<CategoryRow>, DbError> {
    Ok(sqlx::query_as(
        r#"SELECT id, name, "nameVi", slug, icon, color, description FROM "Category" WHERE slug = $1"#,
    )
    .bind(slug)
    .fetch_optional(db)
    .await?)
}

async fn district_groups(
    db: &Db,
    scope: &ListingScope,
    category_id: &str,
    places_only: bool,
) -> Result<Groups, sqlx::Error> {
    let mut q = live("l.district, COUNT(*)", category_id);
    q.push(" AND l.district IS NOT NULL");
    if places_only {
        push_places(&mut q);
    }
    push_scope(&mut q, scope);
    groups(db, q).await
}

/// The chips at the indexing floor. On a places-only row, a stored "district" that names a rentals city is none.
fn keep_chips(
    chips: Vec<DistrictChip>,
    places_only: bool,
    is_city: impl Fn(&str) -> bool,
) -> Vec<DistrictChip> {
    chips
        .into_iter()
        .filter(|c| {
            // The count is a tally of rows: a whole number.
            is_indexable_count(c.count as i64) && !(places_only && is_city(&c.slug))
        })
        .collect()
}

async fn chips_of(
    db: &Db,
    scope: &ListingScope,
    category_id: &str,
    places_only: bool,
    merge: impl Fn(&[(Option<String>, i64)]) -> Vec<DistrictChip>,
    is_city: impl Fn(&str) -> bool,
) -> Result<Vec<DistrictChip>, sqlx::Error> {
    let groups = district_groups(db, scope, category_id, places_only).await?;
    Ok(keep_chips(merge(&groups), places_only, is_city))
}

/// `loadDistrictChips`: one chip per canonical place, busiest first.
///
/// # Errors
/// [`ReadError`].
pub async fn district_chips(
    db: &Db,
    scope: &EditionScope,
    memo: Option<&RequestMemo>,
    category_id: &str,
    places_only: bool,
) -> Result<Vec<DistrictChip>, ReadError> {
    let scope = scope.scoped_listing(memo, true).await?;
    Ok(chips_of(
        db,
        &scope,
        category_id,
        places_only,
        merge_groups,
        is_rental_city_slug,
    )
    .await?)
}

async fn city_counts(
    db: &Db,
    scope: &ListingScope,
    category_id: &str,
    aliases: impl Fn(&str) -> Vec<&'static str>,
) -> Result<Vec<DistrictChip>, sqlx::Error> {
    let [hcmc, hanoi, da_nang] = &*RENTAL_CITIES;
    let of = |province: &str| {
        let mut q = live("COUNT(*)", category_id);
        push_places(&mut q);
        push_province(&mut q, province, &aliases(province));
        push_scope(&mut q, scope);
        count(db, q)
    };
    let (a, b, c) = tokio::try_join!(
        of(&hcmc.province),
        of(&hanoi.province),
        of(&da_nang.province)
    )?;
    Ok([(hcmc, a), (hanoi, b), (da_nang, c)]
        .into_iter()
        .filter(|(_, n)| is_indexable_count(*n))
        .map(|(city, n)| DistrictChip {
            slug: city.slug.clone(),
            label: city.label.clone(),
            count: n as f64,
        })
        .collect())
}

/// `loadRentalCityChips`: the city chips of `/c/rentals`; another slug asks nothing.
///
/// # Errors
/// [`ReadError`].
pub async fn rental_city_chips(
    db: &Db,
    scope: &EditionScope,
    memo: Option<&RequestMemo>,
    category_id: &str,
    slug: &str,
) -> Result<Vec<DistrictChip>, ReadError> {
    if slug != "rentals" {
        return Ok(Vec::new());
    }
    let scope = scope.scoped_listing(memo, true).await?;
    Ok(city_counts(db, &scope, category_id, province_city_aliases).await?)
}

async fn job_city_groups(
    db: &Db,
    scope: &ListingScope,
    category_id: &str,
) -> Result<Groups, sqlx::Error> {
    let mut q = live("l.city, COUNT(*)", category_id);
    push_scope(&mut q, scope);
    groups(db, q).await
}

/// `loadJobCities`: `/c/jobs` "By city".
///
/// # Errors
/// [`ReadError`].
pub async fn job_cities(
    db: &Db,
    scope: &EditionScope,
    memo: Option<&RequestMemo>,
    category_id: &str,
) -> Result<Vec<JobCity>, ReadError> {
    let scope = scope.scoped_listing(memo, true).await?;
    let groups = job_city_groups(db, &scope, category_id).await?;
    Ok(job_city_chips(&groups, JOB_CITY_CHIPS))
}

async fn teaching_count(db: &Db, scope: &ListingScope) -> Result<i64, sqlx::Error> {
    let mut q = Query::new(
        r#"SELECT COUNT(*) FROM "Listing" l JOIN "Category" c ON c.id = l."categoryId"
 WHERE l.verified AND l.status = 'active' AND c.slug = "#,
    );
    q.push_bind(TEACHING_JOBS.category);
    q.push(r#" AND l."subcategorySlug" = "#);
    q.push_bind(TEACHING_JOBS.subcategory);
    push_scope(&mut q, scope);
    count(db, q).await
}

/// `loadTeachingJobsCount`: the one count here that keeps teacher profiles out.
///
/// # Errors
/// [`ReadError`].
pub async fn teaching_jobs_count(
    db: &Db,
    scope: &EditionScope,
    memo: Option<&RequestMemo>,
) -> Result<i64, ReadError> {
    let scope = scope.scoped_listing(memo, false).await?;
    Ok(teaching_count(db, &scope).await?)
}

async fn link_rows(
    db: &Db,
    scope: &ListingScope,
    category_id: &str,
    take: i64,
) -> Result<Vec<TeacherLink>, sqlx::Error> {
    let mut q = live("l.id, l.title", category_id);
    push_scope(&mut q, scope);
    q.push(r#" ORDER BY l."rankScore" DESC, l.id DESC LIMIT "#);
    q.push_bind(take);
    q.build()
        .fetch_all(db)
        .await?
        .iter()
        .map(|row| {
            Ok(TeacherLink {
                id: row.try_get("id")?,
                title: row.try_get("title")?,
            })
        })
        .collect()
}

/// `loadTeacherLinks`: the live profiles of `/c/teachers` in the page's order, at most `take`. TypeScript is handed the page's `where`
/// (live, scoped with the teachers, this category); here it is built from the same three parts.
///
/// # Errors
/// [`ReadError`].
pub async fn teacher_links(
    db: &Db,
    scope: &EditionScope,
    memo: Option<&RequestMemo>,
    category_id: &str,
    take: i64,
) -> Result<Vec<TeacherLink>, ReadError> {
    let scope = scope.scoped_listing(memo, true).await?;
    Ok(link_rows(db, &scope, category_id, take).await?)
}

async fn linked_rows(db: &Db, scope: &ListingScope, category_id: &str) -> Result<i64, sqlx::Error> {
    let mut q = live("COUNT(*)", category_id);
    q.push(r#" AND l."affiliateUrl" IS NOT NULL"#);
    push_scope(&mut q, scope);
    count(db, q).await
}

/// `loadLinkedCount`: live listings with an outbound link. An empty string counts, as in TypeScript.
///
/// # Errors
/// [`ReadError`].
pub async fn linked_count(
    db: &Db,
    scope: &EditionScope,
    memo: Option<&RequestMemo>,
    category_id: &str,
) -> Result<i64, ReadError> {
    let scope = scope.scoped_listing(memo, true).await?;
    Ok(linked_rows(db, &scope, category_id).await?)
}

/// `Object.fromEntries` of the groups: a row without a subcategory sits under `''`.
fn by_subcategory(groups: &[(Option<String>, i64)]) -> HashMap<String, i64> {
    groups
        .iter()
        .map(|(slug, n)| (slug.clone().unwrap_or_default(), *n))
        .collect()
}

async fn facts(
    db: &Db,
    scope: &ListingScope,
    category_id: &str,
    aliases: impl Fn(&str) -> Vec<&'static str>,
    merge: impl Fn(&[(Option<String>, i64)]) -> Vec<DistrictChip>,
    is_city: impl Fn(&str) -> bool,
) -> Result<Option<RentalsFacts>, sqlx::Error> {
    let mut total = live("COUNT(*)", category_id);
    push_places(&mut total);
    push_scope(&mut total, scope);
    let mut in_hcmc = live("COUNT(*)", category_id);
    push_places(&mut in_hcmc);
    let hcmc = hcmc_province();
    push_province(&mut in_hcmc, hcmc, &aliases(hcmc));
    push_scope(&mut in_hcmc, scope);
    let mut linked = live(r#"l."subcategorySlug", COUNT(*)"#, category_id);
    push_places(&mut linked);
    linked.push(r#" AND l."affiliateUrl" IS NOT NULL"#);
    push_scope(&mut linked, scope);
    let mut kinds = live(r#"l."subcategorySlug", COUNT(*)"#, category_id);
    push_scope(&mut kinds, scope);

    // Four places of the pool at once, not five.
    let (chips, total, in_hcmc, linked) = tokio::try_join!(
        chips_of(db, scope, category_id, true, merge, is_city),
        count(db, total),
        count(db, in_hcmc),
        groups(db, linked),
    )?;
    let kinds = groups(db, kinds).await?;
    if total == 0 {
        return Ok(None);
    }
    let by_sub = by_subcategory(&kinds);
    let homes = home_facts(&by_sub);
    let linked_all = linked.iter().map(|(_, n)| n).sum();
    let linked_homes = home_facts(&by_subcategory(&linked)).total;
    let of = |slug: &str| by_sub.get(slug).copied().unwrap_or(0);
    Ok(Some(RentalsFacts {
        total,
        all_hcmc: in_hcmc >= total,
        linked: linked_tier(linked_all, total),
        homes_linked: linked_tier(linked_homes, homes.total),
        kinds: rental_kinds(&by_sub),
        top: chips.into_iter().take(5).collect(),
        vehicles: Vehicles {
            cars: of("car-rental"),
            motorbikes: of("motorbike-rental"),
        },
        homes,
    }))
}

/// `loadRentalsFacts`: what `/c/rentals` may say about its stock; `None` while no place is live. TypeScript's second argument only keys
/// React's cache and is not taken.
///
/// # Errors
/// [`ReadError`].
pub async fn rentals_facts(
    db: &Db,
    scope: &EditionScope,
    memo: Option<&RequestMemo>,
    category_id: &str,
) -> Result<Option<RentalsFacts>, ReadError> {
    let scope = scope.scoped_listing(memo, true).await?;
    Ok(facts(
        db,
        &scope,
        category_id,
        province_city_aliases,
        merge_groups,
        is_rental_city_slug,
    )
    .await?)
}

async fn headline(
    db: &Db,
    scope: &ListingScope,
    category_id: &str,
    aliases: impl Fn(&str) -> Vec<&'static str>,
) -> Result<Option<RentalsHeadline>, sqlx::Error> {
    let in_province = |province: &str, only: Option<&'static str>| {
        let mut q = live("COUNT(*)", category_id);
        push_places(&mut q);
        push_province(&mut q, province, &aliases(province));
        if let Some(subcategory) = only {
            q.push(r#" AND l."subcategorySlug" = "#);
            q.push_bind(subcategory);
        }
        push_scope(&mut q, scope);
        count(db, q)
    };
    let mut kinds = live(r#"l."subcategorySlug", COUNT(*)"#, category_id);
    push_places(&mut kinds);
    push_scope(&mut kinds, scope);
    let (in_hcmc, kinds) = tokio::try_join!(in_province(hcmc_province(), None), groups(db, kinds))?;
    let total: i64 = kinds.iter().map(|(_, n)| n).sum();
    if total == 0 {
        return Ok(None);
    }
    let all_hcmc = in_hcmc >= total;
    let named = if all_hcmc {
        false
    } else {
        // `CITY_PROVINCES` of site-facts.ts: the same three words as the rentals cities'.
        let [_, hanoi, da_nang] = &*RENTAL_CITIES;
        let apartments = Some("apartment-rental");
        let (a, b, c) = tokio::try_join!(
            in_province(hcmc_province(), apartments),
            in_province(&hanoi.province, apartments),
            in_province(&da_nang.province, apartments),
        )?;
        named_cities_hold(total, a, b, c)
    };
    Ok(Some(headline_for(
        all_hcmc,
        named,
        &rental_kinds(&by_subcategory(&kinds)),
    )))
}

/// `loadRentalsHeadline` without its cache: which headline `/c/rentals` prints, `None` while no place is live.
///
/// # Errors
/// [`ReadError`].
pub async fn rentals_headline(
    db: &Db,
    scope: &EditionScope,
    memo: Option<&RequestMemo>,
    category_id: &str,
) -> Result<Option<RentalsHeadline>, ReadError> {
    let scope = scope.scoped_listing(memo, true).await?;
    Ok(headline(db, &scope, category_id, province_city_aliases).await?)
}

async fn subcategory_groups(
    db: &Db,
    scope: &ListingScope,
    category_id: &str,
) -> Result<Groups, sqlx::Error> {
    let mut q = live(r#"l."subcategorySlug", COUNT(*)"#, category_id);
    q.push(r#" AND l."subcategorySlug" IS NOT NULL"#);
    push_scope(&mut q, scope);
    groups(db, q).await
}

/// Rentals and jobs write their own lede, and an empty category names nothing: no query for those.
fn names_subcategories(slug: &str, total: i64) -> bool {
    total > 0 && slug != "rentals" && slug != "jobs"
}

/// `loadTopSubcategories`: the three busiest named subcategories of the category.
///
/// # Errors
/// [`ReadError`].
pub async fn top_subcategories(
    db: &Db,
    scope: &EditionScope,
    memo: Option<&RequestMemo>,
    category_id: &str,
    slug: &str,
    total: i64,
) -> Result<Vec<TopSubcategory>, ReadError> {
    if !names_subcategories(slug, total) {
        return Ok(Vec::new());
    }
    let scope = scope.scoped_listing(memo, true).await?;
    let groups = subcategory_groups(db, &scope, category_id).await?;
    Ok(pick_top_subcategories(
        &groups,
        subcategories_for(slug),
        total,
        3,
    ))
}

/// Diacritics, case and spacing folded: every run of other than `a-z0-9` is one space.
fn place_key(name: &str) -> String {
    fold(name)
        .split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit()))
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// `jobCityOf`: the province a stored city names, by its Vietnamese or English name; a later unit wins a shared key.
fn job_city_of(city: &str) -> Option<&'static ProvinceGeo> {
    if city.is_empty() {
        return None;
    }
    let key = place_key(city);
    PROVINCES
        .iter()
        .rev()
        .find(|p| place_key(&p.name_en) == key || place_key(&p.name) == key)
}

/// `jobCityChips`: one chip per province, largest first, ties by the Vietnamese name.
#[must_use]
pub fn job_city_chips(groups: &[(Option<String>, i64)], max: usize) -> Vec<JobCity> {
    let mut chips: Vec<JobCity> = Vec::new();
    for (city, n) in groups {
        if *n <= 0 {
            continue;
        }
        let Some(unit) = city.as_deref().and_then(job_city_of) else {
            continue;
        };
        if let Some(chip) = chips.iter_mut().find(|c| c.geo.code == unit.code) {
            chip.count += n;
            continue;
        }
        // The English an expat reads, for the two largest cities.
        let en = match unit.code.as_str() {
            "79" => "Ho Chi Minh City",
            "01" => "Hanoi",
            _ => &unit.name_en,
        };
        chips.push(JobCity {
            geo: unit.clone(),
            label: CityLabel {
                en: en.to_owned(),
                vi: unit.name.clone(),
            },
            count: *n,
        });
    }
    let order = LocaleOrder::new(Collation::Vietnamese);
    chips.sort_by(|a, b| {
        b.count.cmp(&a.count).then_with(|| {
            order
                .as_ref()
                .map_or(Ordering::Equal, |o| o.compare(&a.geo.name, &b.geo.name))
        })
    });
    chips.truncate(max);
    chips
}

/// `linkedTier`: how much of the stock links out.
#[must_use]
pub fn linked_tier(linked: i64, total: i64) -> LinkedTier {
    if total <= 0 || linked <= 0 {
        LinkedTier::None
    } else if linked >= total {
        LinkedTier::All
    } else if linked.saturating_mul(2) > total {
        LinkedTier::Most
    } else {
        LinkedTier::Some
    }
}

/// `homeFacts`: the homes of a scope out of its per-subcategory counts.
#[must_use]
pub fn home_facts(by_sub: &HashMap<String, i64>) -> HomesFacts {
    let homes: HashMap<String, i64> = HOME_RENTAL_SUBCATS
        .iter()
        .map(|s| ((*s).to_owned(), by_sub.get(*s).copied().unwrap_or(0)))
        .collect();
    let kinds = rental_kinds(&homes);
    HomesFacts {
        total: kinds.iter().map(|k| k.count).sum(),
        kinds,
        offices: by_sub.get("office-rental").copied().unwrap_or(0),
    }
}

/// `rentalKinds`: the kinds with stock, in display order.
#[must_use]
pub fn rental_kinds(by_sub: &HashMap<String, i64>) -> Vec<KindCount> {
    RENTAL_KINDS
        .iter()
        .filter_map(|slug| {
            let count = by_sub.get(*slug).copied().unwrap_or(0);
            (count > 0).then(|| KindCount {
                slug: (*slug).to_owned(),
                count,
            })
        })
        .collect()
}

/// `namedCitiesHold`: may the headline say "Apartments" of the three cities?
#[must_use]
pub fn named_cities_hold(total: i64, hcmc: i64, hanoi: i64, da_nang: i64) -> bool {
    if total <= 0 || [hcmc, hanoi, da_nang].iter().any(|n| *n < NAMED_CITY_FLOOR) {
        return false;
    }
    // In doubles, as JavaScript computes it.
    (hcmc + hanoi + da_nang) as f64 >= NAMED_CITIES_SHARE * total as f64
}

/// `rentalsHeadline`.
#[must_use]
pub fn headline_for(all_hcmc: bool, named_cities: bool, kinds: &[KindCount]) -> RentalsHeadline {
    let has = |slug: &str| kinds.iter().any(|k| k.slug == slug);
    if !all_hcmc {
        return if named_cities && has("apartment-rental") {
            RentalsHeadline::ApartmentsCities
        } else {
            RentalsHeadline::RentalsVietnam
        };
    }
    match (has("apartment-rental"), has("house-rental")) {
        (true, true) => RentalsHeadline::ApartmentsHousesHcmc,
        (true, false) => RentalsHeadline::ApartmentsHcmc,
        (false, _) => RentalsHeadline::RentalsHcmc,
    }
}

/// `/^other\b/i`.
fn is_catch_all(name: &str) -> bool {
    name.get(..5)
        .is_some_and(|start| start.eq_ignore_ascii_case("other"))
        && !name[5..].starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
}

/// `topSubcategories`: named by the taxonomy, not the whole category, not a catch-all; busiest first, ties by name.
#[must_use]
pub fn pick_top_subcategories(
    groups: &[(Option<String>, i64)],
    defs: &[SubcatDef],
    total: i64,
    max: usize,
) -> Vec<TopSubcategory> {
    let mut picked: Vec<TopSubcategory> = groups
        .iter()
        .filter_map(|(slug, count)| {
            let slug = slug.as_deref().filter(|s| !s.is_empty())?;
            let def = defs.iter().rev().find(|d| d.slug == slug)?;
            (!is_catch_all(&def.name) && *count < total).then(|| TopSubcategory {
                name: def.name.clone(),
                name_vi: def.name_vi.clone(),
                count: *count,
            })
        })
        .collect();
    let order = LocaleOrder::new(Collation::Default);
    picked.sort_by(|a, b| {
        b.count.cmp(&a.count).then_with(|| {
            order
                .as_ref()
                .map_or(Ordering::Equal, |o| o.compare(&a.name, &b.name))
        })
    });
    picked.truncate(max);
    picked
}

#[cfg(test)]
#[path = "c_category_category_data_tests.rs"]
mod tests;
