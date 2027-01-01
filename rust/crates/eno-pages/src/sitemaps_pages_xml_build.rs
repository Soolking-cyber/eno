//! `src/app/sitemaps/pages.xml/build.ts`; unit `shared:app/sitemaps/pages.xml#1`, note `shared-app_sitemaps_pages_xml-1.md`.
//!
//! The body of `/sitemaps/pages.xml`. Three parts: the reads ([`load`]), the document from what was read ([`assemble`]), and
//! what `assemble` asks of other units ([`Others`]), so that the document can be compared with the TypeScript's on given rows.
//!
//! eno.vn only (decisions 1 and 18): every block of the services edition is left out.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{HashMap, HashSet};
use std::fmt;

use eno_base::attr_match::attr_needles;
use eno_base::district_canonical;
use eno_base::edition::Edition;
use eno_base::expat_guides::{expat_guide_path, marketplace_guides};
use eno_base::guides_registry::{
    GuideEntry, Lang, guide_base, guide_dates, guide_path, live_guides,
};
use eno_base::help_center::help_topic_slugs;
use eno_base::index_floor::MIN_INDEXABLE_LISTINGS;
use eno_base::lang_pinned::{VI_PILOT, folder_of, folder_path, indexed_folder_twins, live_folders};
use eno_base::listing_where::{Column, ListingWhere, Scalar, Test};
use eno_base::phone_guides::{PhoneGuide, phone_guides_in};
use eno_base::province_match::province_city_aliases;
use eno_base::rent_tools_registry::RentToolSlug;
use eno_base::rental_cities::RENTAL_CITIES;
use eno_base::rental_places::RENTAL_PLACES_SQL;
use eno_base::retired_categories::is_retired_nav_category;
use eno_base::teach_guides_registry::{
    TEACH_BASE, TEACH_HUB_UPDATED, released_guides, teach_guide_dates, teach_hub_newest, teach_path,
};
use eno_base::tools_content::live_tools;
use eno_core::cx::{Cx, Error};
use eno_core::district_slug::DistrictDirectory;
use eno_core::edition_scope::{EditionScope, ListingScope};
use eno_db::sqlx::{self, Postgres, QueryBuilder, Row};
use eno_db::{DbError, DbTime};
use eno_imports::robusta_coffee_price_vietnam_load_coffee_prices::load_coffee_prices;
use eno_imports::wholesale_green_coffee_vietnam_landing_target as coffee_landing;
use eno_imports::wholesale_green_coffee_vietnam_landing_target::SeoLandingTarget;
use eno_listings::district_rent_cells::publishable_cells;
use eno_listings::hcmc_rent_index_load_rent_index::{RentIndexLoader, RentIndexLookup, StaleMode};
use eno_listings::iphone_18_vietnam_lowest_prices::{
    IPHONE_17_MODELS, IPHONE_18_MODELS, IPHONE_DUO_MODEL, push_new_price_where,
    push_used_price_where,
};
use eno_listings::model_pages::{ModelPageLang, ModelPages, model_hub_path, model_page_path};
use eno_listings::rent_index::DistrictRow;
use eno_listings::rental_buildings::{RENTAL_BUILDINGS, building_rent_cells};
use eno_listings::rental_size_pages::{
    RENTAL_SIZE_PAGES, RentalSizePage, SizeRow, has_size_median,
};
use eno_listings::sitemap::{
    article_folder_entries, lang_url_entries, submitted_listing_filter, urlset_xml,
};
use eno_listings::storefront::storefront_canonicals;
use eno_listings::teacher_cost_index::{TEACHER_COST_INDEX_PATH, series_lastmod};
use eno_listings::teacher_cost_index_editions::{EDITIONS, ERRATA};
use eno_listings::vehicle_hubs::{
    VehicleHubKind, vehicle_hub_kind_by_slug, vehicle_hub_live_count,
};
use eno_schools::queries::{SchoolReads, award_years_for_sitemap};
use indexmap::{IndexMap, IndexSet};
use js_compat::date::to_iso_string;
use js_compat::text::trim;
use url::Url;

use crate::housing_vietnam_expats_landing_target as housing_landing;
use crate::jobs_vietnam_expats_landing_target as jobs_landing;
use crate::moving_sales_vietnam_landing_target as moving_landing;
use crate::regulations_change_log::{change_log, change_log_parts, change_log_path};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RentIndexMode {
    Require,
    Optional,
}

#[derive(Debug)]
pub enum PagesSitemapError {
    RentIndexUnavailable,
    Db(DbError),
    Source(Error),
}

impl fmt::Display for PagesSitemapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RentIndexUnavailable => f.write_str(
                "the rent index snapshot is unavailable (the cause is the \"[hcmc-rent-index] snapshot failed\" line logged at most a minute before); pages.xml is not built without it",
            ),
            Self::Db(error) => error.fmt(f),
            Self::Source(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for PagesSitemapError {}

impl From<sqlx::Error> for PagesSitemapError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(error.into())
    }
}

/// A failure of another unit's read, for the log.
fn source(error: impl fmt::Debug) -> PagesSitemapError {
    PagesSitemapError::Source(Error::Other(format!("pages.xml: {error:?}")))
}

#[derive(Clone, Debug)]
pub struct PagesSitemap {
    pub xml: String,
    pub frozen: Vec<String>,
    pub entries: Vec<String>,
}

/// What the build reads through. Everything but `cx` and `now` is made once for the process: the rent snapshot and the model
/// pages are remembered inside.
pub struct PagesSitemapDeps<'a> {
    pub cx: &'a Cx,
    pub scope: &'a EditionScope,
    pub rent_index: &'a RentIndexLoader,
    pub model_pages: &'a ModelPages,
    pub districts: &'a DistrictDirectory,
    pub now: DbTime,
}

/// `RENT_FROZEN_PATHS`.
pub fn rent_frozen_paths() -> Vec<String> {
    let mut out = Vec::new();
    for path in ["/c/rentals/", "/hcmc-rent-index"] {
        out.push(path.to_owned());
        out.push(format!("/vi{path}"));
        out.extend(
            live_folders()
                .iter()
                .map(|l| format!("/{}{path}", folder_of(*l))),
        );
    }
    out
}

/// `buildPagesSitemap`. The reads run one after another (decision 5 allows four at once).
///
/// # Errors
/// [`PagesSitemapError::RentIndexUnavailable`] in `Require` mode without a snapshot; otherwise a failed read.
pub async fn build_pages_sitemap(
    deps: &PagesSitemapDeps<'_>,
    mode: RentIndexMode,
) -> Result<PagesSitemap, PagesSitemapError> {
    let origin = origin_of(deps.cx.config.get("NEXT_PUBLIC_APP_URL"));
    let data = load(deps, origin, mode).await?;
    assemble(origin, &data, &Site { origin })
}

/// `siteOrigin()`: `||`, so an empty value is the default too.
fn origin_of(configured: Option<&str>) -> &str {
    configured
        .filter(|value| !value.is_empty())
        .unwrap_or("https://eno.vn")
}

/// What `assemble` asks of units that are not this one.
pub(crate) trait Others {
    /// `langUrlEntries` with the site's lists.
    fn lang(&self, path: &str, lastmod: &str) -> Vec<String>;
    /// `articleFolderEntries` with the site's lists.
    fn folders(&self, path: &str, lastmod: &str) -> Vec<String>;
    /// `districtLinkSlug`
    fn link_slug(&self, district: &str) -> String;
    /// `VEHICLE_HUB_KIND_BY_SLUG`
    fn hub_kind(&self, slug: &str) -> Option<VehicleHubKind>;
    /// `PHONE_GUIDE_PATHS` in its order, each with `updated ?? published`.
    fn phone_guides(&self) -> Vec<(String, String)>;
    /// `liveGuides(now)`: each guide's language, path and `updated ?? published`.
    fn library(&self, now_ms: i64) -> Vec<(Lang, String, String)>;
    /// `liveTools()`: each tool's slug and `reviewed`.
    fn tools(&self) -> Vec<(String, String)>;
    fn urlset(&self, entries: &[String]) -> String;
}

struct Site<'a> {
    origin: &'a str,
}

impl Others for Site<'_> {
    fn lang(&self, path: &str, lastmod: &str) -> Vec<String> {
        lang_url_entries(self.origin, path, lastmod, &VI_PILOT)
    }

    fn folders(&self, path: &str, lastmod: &str) -> Vec<String> {
        article_folder_entries(self.origin, path, lastmod, &VI_PILOT)
    }

    fn link_slug(&self, district: &str) -> String {
        district_canonical::link_slug(district)
    }

    fn hub_kind(&self, slug: &str) -> Option<VehicleHubKind> {
        vehicle_hub_kind_by_slug(slug)
    }

    fn phone_guides(&self) -> Vec<(String, String)> {
        registry_order(
            &phone_guides_in(Lang::En, None),
            &phone_guides_in(Lang::Vi, None),
        )
    }

    fn library(&self, now_ms: i64) -> Vec<(Lang, String, String)> {
        let row = |guide: &GuideEntry| {
            let dates = guide_dates(guide);
            let day = dates.updated.unwrap_or(dates.published);
            (
                guide.lang,
                guide_path(guide.slug, guide.lang),
                day.to_owned(),
            )
        };
        live_guides(now_ms).into_iter().map(row).collect()
    }

    fn tools(&self) -> Vec<(String, String)> {
        live_tools()
            .into_iter()
            .map(|(tool, _)| (tool.slug.to_owned(), tool.reviewed.to_owned()))
            .collect()
    }

    fn urlset(&self, entries: &[String]) -> String {
        urlset_xml(entries, "pages.xml")
    }
}

/// `PHONE_GUIDE_PATHS` from the two language lists: the registry gives each topic as its English guide and then the
/// Vietnamese one, so the pairs give its order (a test holds this against the TypeScript's list).
pub(crate) fn registry_order(
    english: &[&PhoneGuide],
    vietnamese: &[&PhoneGuide],
) -> Vec<(String, String)> {
    let day = |g: &PhoneGuide| g.updated.clone().unwrap_or_else(|| g.published.clone());
    let mut out = IndexMap::new();
    for first in english {
        out.insert(first.slug.clone(), day(first));
        if let Some(twin) = vietnamese.iter().find(|g| g.slug == first.pair) {
            out.insert(twin.slug.clone(), day(twin));
        }
    }
    for g in vietnamese {
        out.entry(g.slug.clone()).or_insert_with(|| day(g));
    }
    out.into_iter().collect()
}

#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct LandingRead {
    pub posted: Option<DbTime>,
    pub updated: Option<DbTime>,
    pub count: i64,
}

#[derive(Debug, Clone)]
pub(crate) struct Combo {
    pub category_id: String,
    pub district: Option<String>,
    pub max: Option<DbTime>,
    pub count: i64,
}

/// Everything the document is made of, as read.
#[derive(Debug, Default, Clone)]
pub(crate) struct Data {
    pub now_ms: i64,
    /// `(id, slug)`
    pub categories: Vec<(String, String)>,
    /// `(categoryId, max postedAt)`
    pub by_category: Vec<(String, Option<DbTime>)>,
    pub by_combo: Vec<Combo>,
    /// `(sellerId, max postedAt)`
    pub by_seller: Vec<(String, Option<DbTime>)>,
    /// `(id, editedAt, createdAt)`
    pub help: Vec<(String, Option<DbTime>, DbTime)>,
    /// `(id, handle)` by id.
    pub sellers: Vec<(String, Option<String>)>,
    pub canonicals: IndexMap<String, String>,
    /// In the order of [`landings`]; `None` for a failed read.
    pub landing: Vec<Option<LandingRead>>,
    /// The snapshot's `computedAt`; `None` while it is unknown.
    pub rent_computed_at: Option<String>,
    /// Only with [`RentIndexMode::Optional`] and no snapshot.
    pub frozen: bool,
    /// Outer `None`: the read failed. Inner `None`: no lots.
    pub coffee: Option<Option<DbTime>>,
    /// Live hire listings; 1 for a failed count.
    pub car_live: i64,
    pub motorbike_live: i64,
    /// `None` for a failed read.
    pub schools: Option<Vec<(String, Option<DbTime>)>>,
    pub awards: Vec<(i32, DbTime)>,
    pub linked_models: bool,
    pub models: Vec<(String, Option<DbTime>)>,
    pub rental_districts: Vec<String>,
    pub rental_cities: Vec<String>,
    pub rental_buildings: Vec<String>,
    pub rental_sizes: Vec<String>,
}

pub(crate) enum LandingRows {
    Rail(&'static SeoLandingTarget),
    Prices(Vec<&'static str>),
}

pub(crate) struct Landing {
    pub path: String,
    pub rows: LandingRows,
    pub gated: bool,
}

/// The keyword landings, in the order of the file.
pub(crate) fn landings() -> Vec<Landing> {
    let rail = |path: &str, target, gated| Landing {
        path: path.to_owned(),
        rows: LandingRows::Rail(target),
        gated,
    };
    let price = |path: String, models| Landing {
        path,
        rows: LandingRows::Prices(models),
        gated: false,
    };
    let hub: Vec<&str> = IPHONE_18_MODELS
        .into_iter()
        .chain([IPHONE_DUO_MODEL])
        .chain(IPHONE_17_MODELS)
        .collect();
    let mut out = vec![
        rail(
            "housing-vietnam-expats",
            &housing_landing::LANDING_TARGET,
            false,
        ),
        price("iphone-18-vietnam".to_owned(), hub),
    ];
    out.extend(
        IPHONE_18_MODELS
            .into_iter()
            .chain([IPHONE_DUO_MODEL])
            .map(|model| {
                // ASCII names with single spaces.
                let name = model.to_ascii_lowercase().replace(' ', "-");
                price(format!("{name}-vietnam"), vec![model])
            }),
    );
    out.push(rail(
        "jobs-vietnam-expats",
        &jobs_landing::LANDING_TARGET,
        true,
    ));
    out.push(rail(
        "moving-sales-vietnam",
        &moving_landing::LANDING_TARGET,
        false,
    ));
    out.push(rail(
        "wholesale-green-coffee-vietnam",
        &coffee_landing::LANDING_TARGET,
        false,
    ));
    out
}

fn iso(at: DbTime) -> String {
    #[expect(
        clippy::cast_precision_loss,
        reason = "exact for every instant a JavaScript Date holds"
    )]
    let ms = at.millis() as f64;
    to_iso_string(ms).unwrap_or_default()
}

/// `lm` of a text.
fn lm(day: &str) -> String {
    if day.is_empty() {
        String::new()
    } else {
        format!("<lastmod>{day}</lastmod>")
    }
}

/// `lm` of a `Date`.
fn lm_at(at: Option<DbTime>) -> String {
    at.map_or_else(String::new, |at| lm(&iso(at)))
}

fn entry(loc: &str, lastmod: &str) -> String {
    format!("  <url><loc>{loc}</loc>{lastmod}</url>\n")
}

/// `new URL(address).host`
fn host_of(address: &str) -> Result<(Option<String>, Option<u16>), PagesSitemapError> {
    let url = Url::parse(address).map_err(source)?;
    Ok((url.host_str().map(str::to_owned), url.port()))
}

fn indexable(count: i64) -> bool {
    count >= MIN_INDEXABLE_LISTINGS
}

/// The document, in the order of the TypeScript.
pub(crate) fn assemble(
    origin: &str,
    data: &Data,
    others: &impl Others,
) -> Result<PagesSitemap, PagesSitemapError> {
    let mut urls: Vec<String> = Vec::new();
    let slug_by_id: HashMap<&str, &str> = data
        .categories
        .iter()
        .map(|(id, slug)| (id.as_str(), slug.as_str()))
        .collect();
    let mut category_max: HashMap<&str, DbTime> = HashMap::new();
    let mut site_lastmod: Option<DbTime> = None;
    for (id, max) in &data.by_category {
        site_lastmod = site_lastmod.max(*max);
        // `if (slug && max)`: an empty slug dates nothing.
        let named = slug_by_id.get(id.as_str()).filter(|slug| !slug.is_empty());
        if let (Some(slug), Some(max)) = (named, max) {
            category_max.insert(slug, *max);
        }
    }
    let mut combos: IndexMap<(&str, String), (Option<DbTime>, i64)> = IndexMap::new();
    for g in &data.by_combo {
        let district = match g.district.as_deref() {
            Some(name) if !name.is_empty() => others.link_slug(name),
            _ => String::new(),
        };
        let Some(slug) = slug_by_id.get(g.category_id.as_str()) else {
            continue;
        };
        if slug.is_empty() || district.is_empty() || *slug == "rentals" {
            continue;
        }
        let at = combos.entry((slug, district)).or_default();
        at.0 = at.0.max(g.max);
        at.1 += g.count;
    }
    let seller_max: HashMap<&str, DbTime> = data
        .by_seller
        .iter()
        .filter_map(|(id, max)| Some((id.as_str(), (*max)?)))
        .collect();

    let site_host = host_of(origin)?;
    let mut seller_locs: HashMap<&str, String> = HashMap::new();
    for (id, handle) in &data.sellers {
        let loc = match handle {
            Some(handle) => data.canonicals.get(handle).cloned(),
            None => Some(format!("{origin}/sellers/{id}")),
        };
        if let Some(loc) = loc.filter(|loc| !loc.is_empty())
            && host_of(&loc)? == site_host
        {
            seller_locs.insert(id, loc);
        }
    }

    let root = origin.trim_end_matches('/');
    let site_day = lm_at(site_lastmod);
    urls.push(entry(&format!("{root}/"), &site_day));
    for lang in indexed_folder_twins("/", &VI_PILOT) {
        urls.push(entry(
            &format!("{root}{}", folder_path(lang, "/")),
            &site_day,
        ));
    }

    for page in [
        "about",
        "safety",
        "help",
        "guide",
        "trust",
        "terms",
        "privacy",
        "regulations",
        "returns",
        "account-deletion",
        "prohibited",
        "advertising-policy",
        "brands",
        "developers",
        "developers/mcp",
        "developers/cli",
        "developers/versioning",
        "contact",
        "partners",
        "legal/ranking",
    ] {
        urls.extend(others.lang(&format!("/{page}"), ""));
    }
    urls.extend(others.lang("/how-we-make-guides", ""));
    for (i, _) in change_log_parts(change_log(Edition::Marketplace)).enumerate() {
        urls.extend(others.lang(&change_log_path(i + 1), ""));
    }
    for (id, edited, created) in &data.help {
        urls.extend(others.lang(
            &format!("/help/{id}"),
            &lm_at(Some(edited.unwrap_or(*created))),
        ));
    }

    for (i, landing) in landings().iter().enumerate() {
        let loc = format!("{origin}/{}", landing.path);
        match data.landing.get(i).copied().flatten() {
            Some(read) => {
                if landing.gated && read.count == 0 {
                    continue;
                }
                let at = match landing.rows {
                    LandingRows::Rail(_) => read.posted,
                    LandingRows::Prices(_) => read.updated,
                };
                urls.push(entry(&loc, &lm_at(at)));
            }
            None => urls.push(entry(&loc, "")),
        }
    }

    if let Some(computed_at) = &data.rent_computed_at {
        urls.extend(others.lang("/hcmc-rent-index", &lm(computed_at)));
    }
    match data.coffee {
        None => urls.extend(others.lang("/robusta-coffee-price-vietnam", "")),
        Some(Some(priced_at)) => {
            urls.extend(others.lang("/robusta-coffee-price-vietnam", &lm_at(Some(priced_at))));
        }
        Some(None) => {}
    }
    if !EDITIONS.is_empty() {
        let day = series_lastmod(&EDITIONS, &ERRATA).unwrap_or_default();
        urls.push(entry(
            &format!("{origin}{TEACHER_COST_INDEX_PATH}"),
            &lm(day),
        ));
    }

    for tool in RentToolSlug::ALL {
        urls.extend(others.lang(&format!("/{}", tool.as_str()), ""));
    }
    urls.extend(others.lang("/tools", ""));
    for (slug, reviewed) in others.tools() {
        urls.extend(others.lang(&format!("/tools/{slug}"), &lm(&reviewed)));
    }

    let schools = data.schools.as_deref().unwrap_or_default();
    let newest = schools.iter().filter_map(|(_, at)| *at).max();
    urls.extend(others.lang("/schools", &lm_at(newest)));
    urls.push(entry(&format!("{origin}/teachers/cover"), ""));
    for (slug, at) in schools {
        urls.extend(others.lang(&format!("/schools/{slug}"), &lm_at(*at)));
    }
    for (year, at) in &data.awards {
        urls.extend(others.lang(&format!("/schools/awards/{year}"), &lm_at(Some(*at))));
    }

    for guide in marketplace_guides() {
        let hub = others.hub_kind(&guide.slug);
        let live = match hub {
            Some(VehicleHubKind::Car) => data.car_live,
            Some(VehicleHubKind::Motorbike) => data.motorbike_live,
            None => 1,
        };
        if live == 0 {
            continue;
        }
        let day = match hub {
            Some(_) => String::new(),
            None => lm(guide.updated.as_deref().unwrap_or(&guide.published)),
        };
        urls.push(entry(
            &format!("{origin}{}", expat_guide_path(&guide.slug)),
            &day,
        ));
    }

    for (slug, day) in others.phone_guides() {
        let day = lm(&day);
        urls.push(entry(&format!("{origin}/{slug}"), &day));
        urls.extend(others.folders(&format!("/{slug}"), &day));
    }

    if data.linked_models {
        for lang in [ModelPageLang::Vi, ModelPageLang::En] {
            urls.push(entry(&format!("{origin}{}", model_hub_path(lang)), ""));
        }
    }
    for (slug, at) in &data.models {
        for lang in [ModelPageLang::Vi, ModelPageLang::En] {
            urls.push(entry(
                &format!("{origin}{}", model_page_path(slug, lang)),
                &lm_at(*at),
            ));
        }
    }

    let live = released_guides(data.now_ms);
    if !live.is_empty() {
        let slugs: Vec<&str> = live.iter().map(|g| g.slug).collect();
        let newest = teach_hub_newest(&slugs, &TEACH_HUB_UPDATED).map_err(source)?;
        urls.push(entry(&format!("{origin}{TEACH_BASE}"), &lm(&newest)));
        for slug in slugs {
            let dates = teach_guide_dates(slug).map_err(source)?;
            let day = lm(dates.updated.unwrap_or(dates.published));
            let path = teach_path(slug);
            urls.push(entry(&format!("{origin}{path}"), &day));
            urls.extend(others.folders(&path, &day));
        }
    }
    let library = others.library(data.now_ms);
    for lang in [Lang::En, Lang::Vi] {
        if library.iter().any(|g| g.0 == lang) {
            urls.push(entry(&format!("{origin}{}", guide_base(lang)), ""));
            if lang == Lang::En {
                urls.extend(others.folders(guide_base(Lang::En), ""));
            }
        }
    }
    for (lang, path, day) in library {
        let day = lm(&day);
        urls.push(entry(&format!("{origin}{path}"), &day));
        if lang == Lang::En {
            urls.extend(others.folders(&path, &day));
        }
    }

    let live_categories: HashSet<&str> = data.by_category.iter().map(|g| g.0.as_str()).collect();
    for (id, slug) in &data.categories {
        if !live_categories.contains(id.as_str()) || is_retired_nav_category(Some(slug)) {
            continue;
        }
        let day = lm_at(category_max.get(slug.as_str()).copied());
        urls.extend(others.lang(&format!("/c/{slug}"), &day));
    }
    for ((slug, district), (max, count)) in &combos {
        if !indexable(*count) || is_retired_nav_category(Some(slug)) {
            continue;
        }
        urls.extend(others.lang(&format!("/c/{slug}/{district}"), &lm_at(*max)));
    }

    // The loader leaves these three empty where the TypeScript does not read them.
    for slug in data
        .rental_districts
        .iter()
        .chain(&data.rental_cities)
        .chain(&data.rental_buildings)
        .chain(&data.rental_sizes)
    {
        urls.extend(others.lang(&format!("/c/rentals/{slug}"), ""));
    }

    for (id, _) in &data.sellers {
        if let (Some(loc), Some(max)) = (seller_locs.get(id.as_str()), seller_max.get(id.as_str()))
        {
            urls.push(entry(loc, &lm_at(Some(*max))));
        }
    }

    Ok(PagesSitemap {
        xml: others.urlset(&urls),
        frozen: if data.frozen {
            rent_frozen_paths()
        } else {
            Vec::new()
        },
        entries: urls,
    })
}

/// The rows of the rent snapshot that may qualify a district page, in its order, each slug once. A curated key is its own
/// canonical slug, so `isCuratedDistrict` is the whole of rule 3.
pub(crate) fn district_candidates(
    rows: &[DistrictRow],
    is_curated: impl Fn(&str) -> bool,
) -> Vec<&str> {
    #[expect(clippy::cast_precision_loss, reason = "the floor is ten")]
    let floor = MIN_INDEXABLE_LISTINGS as f64;
    let slugs: IndexSet<&str> = rows
        .iter()
        .filter(|r| is_curated(&r.slug) && !publishable_cells(r).is_empty() && r.total >= floor)
        .map(|r| r.slug.as_str())
        .collect();
    slugs.into_iter().collect()
}

/// `scopedListingWhere`'s part, on the table named or aliased `table`.
fn push_scope(q: &mut QueryBuilder<Postgres>, table: &str, scope: &ListingScope) {
    if let Some(seller) = &scope.seller {
        if let Some(ids) = &seller.r#in {
            q.push(format_args!(r#" AND {table}."sellerId" = ANY("#));
            q.push_bind(ids.clone()).push(")");
        }
        if let Some(ids) = &seller.not_in {
            q.push(format_args!(r#" AND {table}."sellerId" <> ALL("#));
            q.push_bind(ids.clone()).push(")");
        }
    }
    if let Some(category) = &scope.category_not {
        q.push(format_args!(r#" AND {table}."categoryId" <> "#));
        q.push_bind(category.clone());
    }
}

/// The shapes a district scope is made of; `%` and `_` stay wildcards, as Prisma leaves them.
fn push_district(
    q: &mut QueryBuilder<Postgres>,
    filter: &ListingWhere,
) -> Result<(), PagesSitemapError> {
    let (parts, joint, none) = match filter {
        ListingWhere::And(parts) => (parts, " AND ", "TRUE"),
        ListingWhere::Or(parts) => (parts, " OR ", "FALSE"),
        ListingWhere::Not(inner) => {
            q.push("(NOT ");
            push_district(q, inner)?;
            q.push(")");
            return Ok(());
        }
        ListingWhere::Is(column, test) => {
            q.push(match column {
                Column::District => r#"l."district""#,
                Column::Location => r#"l."location""#,
                Column::City => r#"l."city""#,
                _ => return Err(source(filter)),
            });
            match test {
                Test::Null => {
                    q.push(" IS NULL");
                }
                Test::Equals(Scalar::Text(text)) => {
                    q.push(" = ").push_bind(text.clone());
                }
                Test::In(values) => {
                    let texts = values
                        .iter()
                        .map(|v| match v {
                            Scalar::Text(text) => Ok(text.clone()),
                            _ => Err(source(filter)),
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    q.push(" = ANY(").push_bind(texts).push(")");
                }
                Test::Contains { text, any_case } => {
                    q.push(if *any_case { " ILIKE " } else { " LIKE " });
                    q.push_bind(format!("%{text}%"));
                }
                Test::StartsWith { text, any_case } => {
                    q.push(if *any_case { " ILIKE " } else { " LIKE " });
                    q.push_bind(format!("{text}%"));
                }
                Test::EndsWith { text, any_case } => {
                    q.push(if *any_case { " ILIKE " } else { " LIKE " });
                    q.push_bind(format!("%{text}"));
                }
                _ => return Err(source(filter)),
            }
            return Ok(());
        }
        ListingWhere::CategorySlug(_) => return Err(source(filter)),
    };
    // The neutral start of a chain: an empty one is what Prisma makes of it.
    q.push("(").push(none);
    for part in parts {
        q.push(joint);
        push_district(q, part)?;
    }
    q.push(")");
    Ok(())
}

async fn read_categories(db: &eno_db::Db) -> Result<Vec<(String, String)>, sqlx::Error> {
    sqlx::query_as(r#"SELECT id, slug FROM "Category" ORDER BY id"#)
        .fetch_all(db)
        .await
}

/// The newest posting per category, teachers included.
async fn read_category_max(
    db: &eno_db::Db,
    scope: &ListingScope,
) -> Result<Vec<(String, Option<DbTime>)>, sqlx::Error> {
    let mut q = QueryBuilder::new(
        r#"SELECT l."categoryId", max(l."postedAt") FROM "Listing" l WHERE l."verified" AND l."status" = 'active'"#,
    );
    push_scope(&mut q, "l", scope);
    q.push(r#" GROUP BY l."categoryId" ORDER BY l."categoryId""#);
    q.build_query_as().fetch_all(db).await
}

/// Our own listings per category and stored district name.
async fn read_combos(
    db: &eno_db::Db,
    submitted: impl FnOnce(&mut QueryBuilder<Postgres>) + Send,
) -> Result<Vec<Combo>, sqlx::Error> {
    let mut q = QueryBuilder::new(
        r#"SELECT l."categoryId", l."district", max(l."postedAt"), count(*) FROM "Listing" l WHERE l."district" IS NOT NULL AND "#,
    );
    submitted(&mut q);
    q.push(r#" GROUP BY l."categoryId", l."district" ORDER BY l."categoryId", l."district""#);
    let rows = q.build().fetch_all(db).await?;
    rows.iter()
        .map(|r| {
            Ok(Combo {
                category_id: r.try_get(0)?,
                district: r.try_get(1)?,
                max: r.try_get(2)?,
                count: r.try_get(3)?,
            })
        })
        .collect()
}

/// Our own listings per seller, teacher profiles aside.
async fn read_seller_max(
    db: &eno_db::Db,
    submitted: impl FnOnce(&mut QueryBuilder<Postgres>) + Send,
) -> Result<Vec<(String, Option<DbTime>)>, sqlx::Error> {
    let mut q = QueryBuilder::new(
        r#"SELECT l."sellerId", max(l."postedAt") FROM "Listing" l WHERE l."listingType" <> "#,
    );
    q.push_bind(eno_base::teachers_constants::TEACHER_LISTING_TYPE);
    q.push(" AND ");
    submitted(&mut q);
    q.push(r#" GROUP BY l."sellerId" ORDER BY l."sellerId""#);
    q.build_query_as().fetch_all(db).await
}

async fn read_help(
    db: &eno_db::Db,
    topics: &[&str],
) -> Result<Vec<(String, Option<DbTime>, DbTime)>, sqlx::Error> {
    let topics: Vec<String> = topics.iter().map(|t| (*t).to_owned()).collect();
    sqlx::query_as(
        r#"SELECT id, "editedAt", "createdAt" FROM "ForumPost" WHERE status = 'published' AND "communitySlug" = ANY($1) ORDER BY id"#,
    )
    .bind(topics)
    .fetch_all(db)
    .await
}

async fn read_sellers(
    db: &eno_db::Db,
    ids: Vec<String>,
) -> Result<Vec<(String, Option<String>)>, sqlx::Error> {
    sqlx::query_as(
        r#"SELECT s.id, h.handle FROM "Seller" s LEFT JOIN "Handle" h ON h."sellerId" = s.id WHERE s.id = ANY($1) ORDER BY s.id"#,
    )
    .bind(ids)
    .fetch_all(db)
    .await
}

/// `seoLandingWhere` for the fields the four targets set (a test holds that they set no other), and the price pages' rows.
async fn read_landing(
    db: &eno_db::Db,
    scope: &ListingScope,
    rows: &LandingRows,
    now: DbTime,
) -> Result<LandingRead, sqlx::Error> {
    let mut q = QueryBuilder::new(
        r#"SELECT max("Listing"."postedAt"), max("Listing"."updatedAt"), count(*) FROM "Listing" WHERE "#,
    );
    match rows {
        LandingRows::Rail(target) => {
            q.push(r#""Listing"."verified" AND "Listing"."status" = 'active' AND "Listing"."categoryId" IN (SELECT id FROM "Category" WHERE slug = "#);
            q.push_bind(target.category_slug).push(")");
            if let Some(sub) = target.subcategory_slug {
                q.push(r#" AND "Listing"."subcategorySlug" = "#)
                    .push_bind(sub);
            }
            if let Some(kind) = target.listing_type {
                q.push(r#" AND "Listing"."listingType" = "#).push_bind(kind);
            }
            if target.condition == Some("used") {
                q.push(r#" AND "Listing"."condition" IS NOT NULL AND NOT ("Listing"."condition" ILIKE '%new%' OR "Listing"."condition" ILIKE '%mới%')"#);
            }
        }
        LandingRows::Prices(models) => {
            q.push("(");
            push_used_price_where(&mut q, models);
            q.push(" OR ");
            push_new_price_where(&mut q, models, now);
            q.push(")");
        }
    }
    push_scope(&mut q, r#""Listing""#, scope);
    let row = q.build().fetch_one(db).await?;
    Ok(LandingRead {
        posted: row.try_get(0)?,
        updated: row.try_get(1)?,
        count: row.try_get(2)?,
    })
}

/// `districtPageRows` of rentals, in edition scope.
fn places_query(select: &str, rentals: &str, scope: &ListingScope) -> QueryBuilder<Postgres> {
    let mut q = QueryBuilder::new(format!(
        r#"SELECT {select} FROM "Listing" l WHERE l."verified" AND l."status" = 'active' AND {RENTAL_PLACES_SQL} AND l."categoryId" = "#
    ));
    q.push_bind(rentals.to_owned());
    push_scope(&mut q, "l", scope);
    q
}

async fn count_district(
    db: &eno_db::Db,
    rentals: &str,
    scope: &ListingScope,
    district: &ListingWhere,
) -> Result<i64, PagesSitemapError> {
    let mut q = places_query("count(*)", rentals, scope);
    q.push(" AND ");
    push_district(&mut q, district)?;
    Ok(q.build_query_scalar().fetch_one(db).await?)
}

/// `provinceWhere` on top of the places.
async fn count_province(
    db: &eno_db::Db,
    rentals: &str,
    scope: &ListingScope,
    province: &str,
    aliases: &[&str],
) -> Result<i64, sqlx::Error> {
    let mut q = places_query("count(*)", rentals, scope);
    q.push(r#" AND (l."city" LIKE "#);
    q.push_bind(format!("%{province}%"));
    q.push(r#" OR l."location" LIKE "#);
    q.push_bind(format!("%{province}%"));
    for alias in aliases {
        q.push(r#" OR l."city" LIKE "#);
        q.push_bind(format!("%{alias}%"));
    }
    q.push(")");
    q.build_query_scalar().fetch_one(db).await
}

/// The building pages at the floor that have a median of their own.
async fn read_buildings(
    db: &eno_db::Db,
    rentals: &str,
    scope: &ListingScope,
) -> Result<Vec<String>, sqlx::Error> {
    let mut q = places_query(
        r#"l."buildingKey", l."price", l."attributes""#,
        rentals,
        scope,
    );
    q.push(r#" AND l."buildingKey" = ANY("#);
    q.push_bind(
        RENTAL_BUILDINGS
            .iter()
            .map(|b| b.key.clone())
            .collect::<Vec<_>>(),
    );
    q.push(") ORDER BY l.id");
    let rows: Vec<(String, Option<f64>, Option<String>)> = q.build_query_as().fetch_all(db).await?;
    let qualifies = |key: &str| {
        let homes: Vec<(Option<f64>, Option<&str>)> = rows
            .iter()
            .filter(|r| r.0 == key)
            .map(|r| (r.1, r.2.as_deref()))
            .collect();
        indexable(i64::try_from(homes.len()).unwrap_or(i64::MAX))
            && !building_rent_cells(&homes).is_empty()
    };
    Ok(RENTAL_BUILDINGS
        .iter()
        .filter(|b| qualifies(&b.key))
        .map(|b| b.slug.clone())
        .collect())
}

/// `submittedRentalSizes` for one page: at the floor, with a median.
async fn size_page_qualifies(
    db: &eno_db::Db,
    rentals: &str,
    scope: &ListingScope,
    page: &RentalSizePage,
    district: &ListingWhere,
) -> Result<bool, PagesSitemapError> {
    let mut q = places_query(
        r#"l."price", l."priceUnit", l."currency", l."sellerId""#,
        rentals,
        scope,
    );
    q.push(" AND ");
    push_district(&mut q, district)?;
    q.push(r#" AND l."subcategorySlug" = 'apartment-rental' AND l."sellerId" <> "#);
    q.push_bind(RENTAL_SIZE_PAGES.closed_to_foreigners.clone());
    let needles = attr_needles("bedrooms", &page.bedrooms.to_string());
    let like = |texts: &[String]| texts.iter().map(|t| format!("%{t}%")).collect::<Vec<_>>();
    q.push(r#" AND (l."attributes" LIKE ANY("#);
    q.push_bind(like(&needles.attributes));
    q.push(r#") OR l."facetTokens" LIKE ANY("#);
    q.push_bind(like(&needles.tokens));
    q.push("))");
    // price, priceUnit, currency, sellerId
    type Read = (Option<f64>, Option<String>, Option<String>, String);
    let rows: Vec<Read> = q.build_query_as().fetch_all(db).await?;
    let rows: Vec<SizeRow> = rows
        .into_iter()
        .map(|(price, price_unit, currency, seller_id)| SizeRow {
            price,
            price_unit,
            currency,
            seller_id,
        })
        .collect();
    Ok(indexable(i64::try_from(rows.len()).unwrap_or(i64::MAX)) && has_size_median(&rows))
}

/// Every read, in the order in which a failure of the TypeScript would show.
async fn load(
    deps: &PagesSitemapDeps<'_>,
    origin: &str,
    mode: RentIndexMode,
) -> Result<Data, PagesSitemapError> {
    let db = &deps.cx.db;
    let now = deps.now;
    let mut data = Data {
        now_ms: now.millis(),
        ..Data::default()
    };

    let with_teachers = deps
        .scope
        .scoped_listing(None, true)
        .await
        .map_err(source)?;
    data.by_category = read_category_max(db, &with_teachers).await?;
    // One read of the predicate for both groupings.
    let submitted = submitted_listing_filter(db, deps.scope)
        .await
        .map_err(source)?;
    data.by_combo = read_combos(db, |q| submitted.push_sql(q)).await?;
    data.by_seller = read_seller_max(db, |q| submitted.push_sql(q)).await?;
    data.categories = read_categories(db).await?;
    data.help = read_help(db, help_topic_slugs()).await?;

    let own: Vec<String> = data
        .by_seller
        .iter()
        .filter(|(_, max)| max.is_some())
        .map(|(id, _)| id.clone())
        .collect();
    if !own.is_empty() {
        data.sellers = read_sellers(db, own).await?;
    }
    let handles: Vec<String> = data.sellers.iter().filter_map(|s| s.1.clone()).collect();
    data.canonicals = storefront_canonicals(db, &handles, origin)
        .await
        .map_err(PagesSitemapError::Source)?;

    for landing in landings() {
        // A failed read keeps the address, undated.
        let read = match deps.scope.scoped_listing(None, false).await {
            Ok(scope) => read_landing(db, &scope, &landing.rows, now).await.ok(),
            Err(_) => None,
        };
        data.landing.push(read);
    }
    let stale = match mode {
        RentIndexMode::Require => StaleMode::WaitForFresh,
        RentIndexMode::Optional => StaleMode::ServeStale,
    };
    let rent = match deps.rent_index.load(stale).await {
        RentIndexLookup::Known(index) => Some(index),
        RentIndexLookup::Unknown => None,
    };
    if rent.is_none() {
        if mode == RentIndexMode::Require {
            return Err(PagesSitemapError::RentIndexUnavailable);
        }
        data.frozen = true;
    }
    data.rent_computed_at = rent.as_ref().map(|index| index.computed_at.clone());

    let coffee_scope = deps.scope.scoped_listing(None, false).await;
    data.coffee = load_coffee_prices(db, coffee_scope, now)
        .await
        .map(|list| (!list.lots.is_empty()).then_some(list.priced_at));

    let schools = SchoolReads::new(db, deps.scope).schools_for_sitemap().await;
    data.schools = schools
        .inspect_err(|error| tracing::warn!(?error, "pages.xml without school pages"))
        .ok()
        .map(|all| all.into_iter().map(|s| (s.slug, s.lastmod)).collect());
    data.awards = award_years_for_sitemap(db)
        .await
        .inspect_err(|error| tracing::warn!(?error, "pages.xml without the award years"))
        .map(|all| all.into_iter().map(|y| (y.year, y.lastmod)).collect())
        .unwrap_or_default();

    let car = vehicle_hub_live_count(db, deps.scope, VehicleHubKind::Car).await;
    data.car_live = car.unwrap_or(1);
    let motorbike = vehicle_hub_live_count(db, deps.scope, VehicleHubKind::Motorbike).await;
    data.motorbike_live = motorbike.unwrap_or(1);

    let linked = deps
        .model_pages
        .linked_model_pages()
        .await
        .map_err(source)?;
    data.linked_models = !linked.is_empty();
    data.models = deps
        .model_pages
        .submittable_model_pages()
        .await
        .map_err(source)?
        .into_iter()
        .map(|p| (p.slug, p.lastmod))
        .collect();

    let Some(rentals) = data
        .categories
        .iter()
        .find(|c| c.1 == "rentals")
        .map(|c| c.0.clone())
    else {
        return Ok(data);
    };
    if let Some(index) = &rent {
        let slugs = district_candidates(&index.districts, district_canonical::is_curated);
        let places = deps
            .scope
            .scoped_listing(None, false)
            .await
            .map_err(source)?;
        for slug in slugs {
            let district = deps.districts.scope(None, slug).await.map_err(source)?;
            let live = match district {
                Some(district) => count_district(db, &rentals, &places, &district).await?,
                None => 0,
            };
            if indexable(live) {
                data.rental_districts.push(slug.to_owned());
            }
        }
    }
    if !data.frozen {
        let places = deps
            .scope
            .scoped_listing(None, false)
            .await
            .map_err(source)?;
        for city in RENTAL_CITIES.iter() {
            let province = trim(&city.province);
            let aliases = province_city_aliases(province);
            if indexable(count_province(db, &rentals, &places, province, &aliases).await?) {
                data.rental_cities.push(city.slug.clone());
            }
        }
        data.rental_buildings = read_buildings(db, &rentals, &places).await?;
        for page in &RENTAL_SIZE_PAGES.pages {
            let district = deps
                .districts
                .scope(None, &page.district)
                .await
                .map_err(source)?;
            if let Some(district) = district
                && size_page_qualifies(db, &rentals, &places, page, &district).await?
            {
                data.rental_sizes.push(page.slug.clone());
            }
        }
    }
    Ok(data)
}

#[cfg(test)]
#[path = "sitemaps_pages_xml_build_tests.rs"]
mod tests;
