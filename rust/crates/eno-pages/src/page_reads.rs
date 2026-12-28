//! What the marketplace pages read (handle, brands, admin), not the trips queue; unit `gap-pages#1`, note `gap-pages-1.md`.
//!
//! Reads that belong to other units come in as arguments ([`HomeReads`], the feed's
//! [`FeedSource`], [`Departures`], the live brand counts, the dispute's timeline): the route that calls these wires them.

use std::borrow::Borrow;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use eno_ai::translate::localize_listing_titles;
use eno_base::{
    category_lead::category_lead_rank,
    district_canonical::DistrictChip,
    eno_run_sellers::ENO_RUN_SELLER_IDS,
    goods_surface::is_goods_category,
    index_floor::MIN_CATEGORY_LISTINGS,
    listing_where::{Column, ListingOrder, ListingWhere, OrderColumn, Scalar, Test},
    partner_leads::{LeadStatus, PARTNER_LEAD_KIND},
    rental_homes::HOME_RENTAL_SUBCATS,
    rental_places::{RENTAL_PLACES_SQL, VEHICLE_RENTAL_SUBCATS},
    retired_categories::UNLINKED_CATEGORIES,
    types::SerializedListingCard,
};
use eno_core::{
    cx::{Config, Error},
    edition_scope::{EditionScope, ListingScope, ScopeError},
    thread_kind::{ThreadKind, thread_kind},
};
use eno_db::{BoxFuture, Db, DbError, DbTime, sqlx, sqlx::Row, sqlx::postgres::PgRow};
use eno_guard::ApiError;
use eno_listings::{
    c_category_category_data::{
        JobCity, RentalsFacts, TeacherLink, TopSubcategory, district_chips, job_cities,
        linked_count, rental_city_chips, rentals_facts, teacher_links, teaching_jobs_count,
        top_subcategories,
    },
    c_category_load_category::load_category,
    feed_diversity::{HOME_FEED_SEATS, shared_seats_for},
    feed_window::{FeedOpts, FeedSource, FeedWindow, feed_page_after_head},
    in_app_listing::push_in_app_only,
    job_pay_first::PaidJobs,
    model_pages::ModelPages,
    serialize::{CardRow, serialize_listing_card},
    stale_noindex::{Departures, stale_below_floor},
    teacher_shelf::{ReadError, home_teacher_shelf},
};
use eno_messages::admin_reports::{
    RawReport, Reporter, TargetInfo, report_context, target_context,
};
use eno_messages::support_desk_list::{DeskList, desk_thread_ids};
use eno_schools::{award_rank::current_award_year, suggest::website_key};
use eno_trust::dispute::{Stage, TimelineItem, stage};
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::admin_queues::{LicenceQueueCounts, licence_queue_counts};
use crate::chatgpt_feed_body::push_scope;

/// `SUPPORT_SELLER_ID` of the marketplace (`src/lib/support-thread.ts`).
const SUPPORT_SELLER_ID: &str = "eno-support-desk";
/// `AWARD_FIRST_YEAR` (`src/lib/schools/constants.ts`).
const AWARD_FIRST_YEAR: i64 = 2026;
const DAY_MS: i64 = 86_400_000;
/// The dispute page signs evidence for six hours: what the caller gives `timeline`, for the audience admin.
pub const EVIDENCE_TTL_S: u32 = 6 * 3600;

/// A type that names a person prints nothing.
macro_rules! private_debug {
    ($($name:ident),+) => {$(
        impl std::fmt::Debug for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(stringify!($name))
            }
        }
    )+};
}

private_debug!(
    HandlePage,
    Person,
    SellerName,
    BrandsPage,
    AdminThread,
    Buyer,
    ThreadMessage,
    AdminCase,
    CaseRow,
    Analysis,
    SchoolsTabData,
    Author,
    AdminReview,
    AdminProof,
    AdminSuggestion,
    AdminReport,
    AdminAwards,
    EndedAward,
    SupportList,
    SupportThreadRow,
    SupportOpened,
    SupportMsg,
    PartnerLead,
    CategoryPage
);

impl<C, B, R> std::fmt::Debug for HomePage<C, B, R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HomePage")
    }
}

fn db_error(error: sqlx::Error) -> ApiError {
    Error::Db(DbError::from(error)).into()
}

fn failed(error: DbError) -> ApiError {
    Error::Db(error).into()
}

fn scope_error(error: ScopeError) -> ApiError {
    tracing::error!(?error, "the edition scope did not resolve");
    ApiError::internal()
}

/// Postgres has no NUL in a text, so no row has such an id.
fn no_such_id(id: &str) -> bool {
    id.contains('\0')
}

/// `a || b` for a text that may be missing: an empty one falls through.
fn or_else(value: Option<String>, fallback: &str) -> String {
    value
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| fallback.to_owned())
}

/// The parts of `scopedListingWhere` as three binds: sellers in, sellers not in, category not.
type ScopeBinds = (Option<Vec<String>>, Option<Vec<String>>, Option<String>);

fn scope_binds(scope: ListingScope) -> ScopeBinds {
    let (within, without) = scope.seller.map_or((None, None), |s| (s.r#in, s.not_in));
    (within, without, scope.category_not)
}

async fn listing_scope(scope: &EditionScope) -> Result<ScopeBinds, ApiError> {
    scope
        .scoped_listing(None, false)
        .await
        .map(scope_binds)
        .map_err(scope_error)
}

// ---------------------------------------------------------------- E2: handle

#[derive(Clone, Serialize)]
pub struct SellerName {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Person {
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
    pub avatar_color: String,
    pub created_at: DbTime,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HandlePage {
    pub handle: String,
    pub seller: Option<SellerName>,
    pub own_handle: bool,
    pub serves_shop: bool,
    /// Only for a person without a shop: a shop's page draws nothing of its owner from here.
    pub person: Option<Person>,
}

/// `decodeURIComponent(raw).replace(/^@/, '').toLowerCase()`; `None` where JavaScript throws.
fn handle_candidate(raw: &str) -> Option<String> {
    let decoded = js_compat::url::decode_component(raw)?;
    let bare = decoded.strip_prefix('@').unwrap_or(&decoded);
    Some(js_compat::text::to_lower_case(bare))
}

struct HandleRow {
    handle: String,
    own: Option<(SellerName, Option<Uuid>)>,
    of_profile: Option<(SellerName, Option<Uuid>)>,
    person: Option<Person>,
}

async fn handle_row(db: &Db, handle: &str) -> Result<Option<HandleRow>, sqlx::Error> {
    let row = sqlx::query(
        r#"SELECT h."handle", s."id" AS own_id, s."name" AS own_name, s."ownerId" AS own_owner,
                  p."id" AS profile_id, p."displayName", p."avatarUrl", p."avatarColor", p."createdAt",
                  ps."id" AS ps_id, ps."name" AS ps_name, ps."ownerId" AS ps_owner
             FROM "Handle" h
             LEFT JOIN "Seller" s ON s."id" = h."sellerId"
             LEFT JOIN "Profile" p ON p."id" = h."profileId"
             LEFT JOIN "Seller" ps ON ps."ownerId" = p."id"
            WHERE h."handle" = $1"#,
    )
    .bind(handle)
    .fetch_optional(db)
    .await?;
    let Some(row) = row else { return Ok(None) };
    let seller = |id: &str, name: &str, owner: &str| -> Result<_, sqlx::Error> {
        Ok(match row.try_get::<Option<String>, _>(id)? {
            None => None,
            Some(id) => Some((
                SellerName {
                    id,
                    name: row.try_get(name)?,
                },
                row.try_get::<Option<Uuid>, _>(owner)?,
            )),
        })
    };
    let person = match row.try_get::<Option<Uuid>, _>("profile_id")? {
        None => None,
        Some(_) => Some(Person {
            display_name: row.try_get("displayName")?,
            avatar_url: row.try_get("avatarUrl")?,
            avatar_color: row.try_get("avatarColor")?,
            created_at: row.try_get("createdAt")?,
        }),
    };
    Ok(Some(HandleRow {
        handle: row.try_get("handle")?,
        own: seller("own_id", "own_name", "own_owner")?,
        of_profile: seller("ps_id", "ps_name", "ps_owner")?,
        person,
    }))
}

/// A handle that is also a brand's address serves no shop page of its own.
async fn is_brand_slug(db: &Db, handle: &str) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(r#"SELECT EXISTS (SELECT 1 FROM "Brand" WHERE "slug" = $1)"#)
        .bind(handle)
        .fetch_one(db)
        .await
}

/// `None` = 404: not a handle, unknown, or a shop that is hidden or gone.
pub async fn page_handle(
    db: &Db,
    scope: &EditionScope,
    raw: &str,
) -> Result<Option<HandlePage>, ApiError> {
    let Some(candidate) = handle_candidate(raw) else {
        return Ok(None);
    };
    if no_such_id(&candidate) || !eno_base::handle_format::is_handle_shape(&candidate) {
        return Ok(None);
    }
    let Some(row) = handle_row(db, &candidate).await.map_err(db_error)? else {
        return Ok(None);
    };
    let own_handle = row.own.is_some();
    let Some((seller, owner)) = row.own.or(row.of_profile) else {
        return Ok(row.person.map(|person| HandlePage {
            handle: row.handle,
            seller: None,
            own_handle: false,
            serves_shop: false,
            person: Some(person),
        }));
    };
    let hidden = scope
        .is_seller_hidden_here(None, Some(&seller.id))
        .await
        .map_err(scope_error)?;
    // `known_public` 0: the gone test then looks for a public listing itself, which answers the same.
    if hidden
        || eno_core::storefront_gone::is_storefront_gone(db, &seller.id, owner, 0)
            .await
            .map_err(failed)?
    {
        return Ok(None);
    }
    let serves_shop = own_handle && !is_brand_slug(db, &row.handle).await.map_err(db_error)?;
    Ok(Some(HandlePage {
        handle: row.handle,
        seller: Some(seller),
        own_handle,
        serves_shop,
        person: None,
    }))
}

// ---------------------------------------------------------------- E3: brands

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrandItem {
    pub slug: String,
    pub name: String,
    pub icon_slug: Option<String>,
    pub logo_path: Option<String>,
    pub count: i64,
    pub category: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrandsPage {
    pub brands: Vec<BrandItem>,
    pub model_pages: Vec<Value>,
}

/// `listedBrands`: brands with a live listing, the fullest first, then by name; the slug breaks a tie.
async fn listed(db: &Db, live: &HashMap<String, i64>) -> Result<Vec<BrandItem>, sqlx::Error> {
    let slugs: Vec<&str> = live
        .iter()
        .filter(|(_, n)| **n > 0)
        .map(|(slug, _)| slug.as_str())
        .collect();
    let rows = sqlx::query(
        r#"SELECT "slug", "name", "iconSlug", "logoPath" FROM "Brand"
            WHERE "status" = 'active' AND "slug" = ANY($1) ORDER BY "slug""#,
    )
    .bind(slugs)
    .fetch_all(db)
    .await?;
    let mut brands = rows
        .iter()
        .map(|row| {
            let slug: String = row.try_get("slug")?;
            Ok(BrandItem {
                count: live.get(&slug).copied().unwrap_or(0),
                name: row.try_get("name")?,
                icon_slug: row.try_get("iconSlug")?,
                logo_path: row.try_get("logoPath")?,
                category: None,
                slug,
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()?;
    let order = js_compat::order::LocaleOrder::new(js_compat::order::Collation::Default);
    brands.sort_by(|a, b| {
        b.count.cmp(&a.count).then_with(|| {
            order.as_ref().map_or_else(
                || js_compat::order::compare_utf16(&a.name, &b.name),
                |o| o.compare(&a.name, &b.name),
            )
        })
    });
    Ok(brands)
}

/// `dominantCategories`: the aisle with most of a brand's live listings, rentals left out unless they are all it has.
async fn dominant_categories(
    db: &Db,
    scope: &ScopeBinds,
    slugs: &[String],
) -> Result<HashMap<String, String>, sqlx::Error> {
    if slugs.is_empty() {
        return Ok(HashMap::new());
    }
    let rows: Vec<(String, String, i64, i64)> = sqlx::query_as(
        r#"SELECT "brandSlug", "categoryId",
                  count(*) FILTER (WHERE "listingType" <> 'rent'), count(*)
             FROM "Listing"
            WHERE "verified" AND "status" = 'active' AND "brandSlug" = ANY($1)
              AND ($2::text[] IS NULL OR "sellerId" = ANY($2))
              AND ($3::text[] IS NULL OR "sellerId" <> ALL($3))
              AND ($4::text IS NULL OR "categoryId" <> $4)
            GROUP BY "brandSlug", "categoryId"
            ORDER BY "brandSlug", "categoryId""#,
    )
    .bind(slugs)
    .bind(&scope.0)
    .bind(&scope.1)
    .bind(&scope.2)
    .fetch_all(db)
    .await?;
    let mut without_rent: HashMap<&str, (&str, i64)> = HashMap::new();
    let mut all: HashMap<&str, (&str, i64)> = HashMap::new();
    for (brand, category, sale, total) in &rows {
        for (best, n) in [(&mut without_rent, *sale), (&mut all, *total)] {
            if n > 0 && best.get(brand.as_str()).is_none_or(|seen| n > seen.1) {
                best.insert(brand, (category, n));
            }
        }
    }
    let picks: Vec<(&str, &str)> = slugs
        .iter()
        .filter_map(|slug| {
            without_rent
                .get(slug.as_str())
                .or_else(|| all.get(slug.as_str()))
                .map(|pick| (slug.as_str(), pick.0))
        })
        .collect();
    let ids: Vec<&str> = picks.iter().map(|p| p.1).collect();
    let categories: Vec<(String, String)> =
        sqlx::query_as(r#"SELECT "id", "slug" FROM "Category" WHERE "id" = ANY($1)"#)
            .bind(ids)
            .fetch_all(db)
            .await?;
    let slug_of: HashMap<String, String> = categories.into_iter().collect();
    Ok(picks
        .into_iter()
        .filter_map(|(brand, id)| slug_of.get(id).map(|slug| (brand.to_owned(), slug.clone())))
        .collect())
}

/// A missing table is an empty page (`P2021`, SQLSTATE 42P01); everything else, a missing column too, fails the read.
fn or_no_table(error: DbError) -> Result<Vec<BrandItem>, ApiError> {
    if error.sqlstate().as_deref() == Some("42P01") {
        Ok(Vec::new())
    } else {
        Err(failed(error))
    }
}

/// `live` is `liveBrandCounts()`.
pub async fn page_brands(
    db: &Db,
    scope: &EditionScope,
    models: &ModelPages,
    live: impl Future<Output = Result<Arc<HashMap<String, i64>>, Error>> + Send,
) -> Result<BrandsPage, ApiError> {
    let mut brands = match live.await {
        Ok(live) => match listed(db, &live).await {
            Ok(brands) => brands,
            Err(error) => or_no_table(DbError::from(error))?,
        },
        Err(Error::Db(error)) => or_no_table(error)?,
        Err(error) => return Err(error.into()),
    };
    // Fails soft to bare links, as the page does.
    let slugs: Vec<String> = brands.iter().map(|b| b.slug.clone()).collect();
    if let Ok(binds) = listing_scope(scope).await
        && let Ok(mut categories) = dominant_categories(db, &binds, &slugs).await
    {
        for brand in &mut brands {
            brand.category = categories.remove(&brand.slug);
        }
    }
    let model_pages = match models.linked_model_pages().await {
        Ok(pages) => pages
            .into_iter()
            .map(|p| json!({ "slug": p.slug, "name": p.name }))
            .collect(),
        Err(error) => {
            tracing::error!(
                ?error,
                op = "brands.modelPages",
                "price page links are left out"
            );
            Vec::new()
        }
    };
    Ok(BrandsPage {
        brands,
        model_pages,
    })
}

// ---------------------------------------------------------------- E7: counts

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CountName {
    Identity,
    Business,
    Reports,
    Appeals,
    Enforcement,
    AwaitingListings,
    Users,
    Users7d,
    Listings7d,
    SupportUnread,
    NewPartners,
    Licence,
    PageLoads,
}

impl CountName {
    pub const ALL: [(&'static str, Self); 13] = [
        ("identity", Self::Identity),
        ("business", Self::Business),
        ("reports", Self::Reports),
        ("appeals", Self::Appeals),
        ("enforcement", Self::Enforcement),
        ("awaitingListings", Self::AwaitingListings),
        ("users", Self::Users),
        ("users7d", Self::Users7d),
        ("listings7d", Self::Listings7d),
        ("supportUnread", Self::SupportUnread),
        ("newPartners", Self::NewPartners),
        ("licence", Self::Licence),
        ("pageLoads", Self::PageLoads),
    ];

    /// The allow-list of `?of=`.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.iter().find(|(n, _)| *n == name).map(|(_, c)| *c)
    }
}

/// What `pageLoadsLastDays(7)` gives. Its reader lives in `eno-metrics`, above this crate, so the caller brings it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct PageLoads {
    pub phone: i32,
    pub other: i32,
}

/// One answer. `None` is what the page shows as "—" (partner leads, licence, page loads).
#[derive(Clone, Debug)]
pub enum CountValue {
    Number(Option<i64>),
    Licence(Option<LicenceQueueCounts>),
    PageLoads(Option<PageLoads>),
}

#[derive(Clone, Debug)]
pub struct Counts {
    pub counts: Vec<(CountName, CountValue)>,
}

/// The counts that one statement of this file answers. `since` is seven days before now.
async fn count(
    db: &Db,
    name: CountName,
    scope: &ScopeBinds,
    since: DbTime,
) -> Result<i64, sqlx::Error> {
    let fixed = match name {
        CountName::Identity => {
            r#"SELECT count(*) FROM identity_verifications WHERE "status" = 'pending' AND "profileId" IS NOT NULL"#
        }
        CountName::Business => {
            r#"SELECT count(*) FROM "SellerVerification" WHERE "status" = 'pending'"#
        }
        CountName::Reports => r#"SELECT count(*) FROM "Report" WHERE "status" = 'open'"#,
        CountName::Appeals => {
            r#"SELECT count(*) FROM "Report" WHERE "status" = 'open' AND "appealedAt" IS NOT NULL"#
        }
        CountName::Enforcement => {
            r#"SELECT count(*) FROM "Profile" WHERE "enforcementState" <> 'good_standing'"#
        }
        CountName::Users => r#"SELECT count(*) FROM "Profile""#,
        CountName::Users7d => {
            return sqlx::query_scalar(r#"SELECT count(*) FROM "Profile" WHERE "createdAt" >= $1"#)
                .bind(since)
                .fetch_one(db)
                .await;
        }
        CountName::AwaitingListings => {
            return sqlx::query_scalar(
                r#"SELECT count(*) FROM "Listing"
                    WHERE NOT "verified" AND "status" = 'active'
                      AND ($1::text[] IS NULL OR "sellerId" = ANY($1))
                      AND ($2::text[] IS NULL OR "sellerId" <> ALL($2))
                      AND ($3::text IS NULL OR "categoryId" <> $3)"#,
            )
            .bind(&scope.0)
            .bind(&scope.1)
            .bind(&scope.2)
            .fetch_one(db)
            .await;
        }
        CountName::Listings7d => {
            return sqlx::query_scalar(
                r#"SELECT count(*) FROM "Listing"
                    WHERE "postedAt" >= $1
                      AND ($2::text[] IS NULL OR "sellerId" = ANY($2))
                      AND ($3::text[] IS NULL OR "sellerId" <> ALL($3))
                      AND ($4::text IS NULL OR "categoryId" <> $4)"#,
            )
            .bind(since)
            .bind(&scope.0)
            .bind(&scope.1)
            .bind(&scope.2)
            .fetch_one(db)
            .await;
        }
        CountName::SupportUnread => {
            return sqlx::query_scalar(
                r#"SELECT coalesce(sum("sellerUnread"), 0)::bigint FROM "Conversation" WHERE "sellerId" = $1"#,
            )
            .bind(SUPPORT_SELLER_ID)
            .fetch_one(db)
            .await;
        }
        CountName::NewPartners => {
            return sqlx::query_scalar(
                r#"SELECT count(*) FROM "Feedback" WHERE "kind" = $1 AND "status" = 'open'"#,
            )
            .bind(PARTNER_LEAD_KIND)
            .fetch_one(db)
            .await;
        }
        // Not one statement: admin_counts answers these from their own readers.
        CountName::Licence | CountName::PageLoads => return Ok(0),
    };
    sqlx::query_scalar(fixed).fetch_one(db).await
}

/// One read at a time, so the fan-out bound of the pool holds by itself.
pub async fn admin_counts(
    db: &Db,
    scope: &EditionScope,
    of: &[CountName],
    now: DbTime,
    page_loads: Option<PageLoads>,
) -> Result<Counts, ApiError> {
    let listing_counts = of
        .iter()
        .any(|n| matches!(n, CountName::AwaitingListings | CountName::Listings7d));
    let binds = if listing_counts {
        listing_scope(scope).await?
    } else {
        (None, None, None)
    };
    let since = DbTime::from_millis(now.millis() - 7 * DAY_MS).unwrap_or(now);
    let mut counts = Vec::with_capacity(of.len());
    let mut seen = HashSet::new();
    for &name in of {
        if !seen.insert(name) {
            continue;
        }
        let value = match name {
            CountName::Licence => CountValue::Licence(
                licence_queue_counts(db, scope, now.millis() as f64)
                    .await
                    .ok(),
            ),
            CountName::PageLoads => CountValue::PageLoads(page_loads),
            CountName::SupportUnread => {
                CountValue::Number(Some(count(db, name, &binds, since).await.unwrap_or(0)))
            }
            CountName::NewPartners => CountValue::Number(count(db, name, &binds, since).await.ok()),
            _ => CountValue::Number(Some(
                count(db, name, &binds, since).await.map_err(db_error)?,
            )),
        };
        counts.push((name, value));
    }
    Ok(Counts { counts })
}

// ---------------------------------------------------------------- E8: partner leads

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PartnerLead {
    pub id: String,
    pub status: LeadStatus,
    pub created_at: DbTime,
    pub website: Option<String>,
    pub business: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub lang: Option<String>,
}

/// `leadStatusOf`: `resolved` is the old word for imported; any other unknown word is a new lead.
fn lead_status(raw: &str) -> LeadStatus {
    match raw {
        "contacted" => LeadStatus::Contacted,
        "imported" | "resolved" => LeadStatus::Imported,
        "declined" => LeadStatus::Declined,
        _ => LeadStatus::Open,
    }
}

/// The first line `Label: value` of the lead's message.
fn lead_field(message: &str, label: &str) -> Option<String> {
    let value = message
        .split('\n')
        .find_map(|line| line.strip_prefix(label)?.strip_prefix(": "))?;
    let value = js_compat::text::trim(value);
    (!value.is_empty()).then(|| value.to_owned())
}

fn parse_lead(row: &PgRow) -> Result<PartnerLead, sqlx::Error> {
    let message: String = row.try_get("message")?;
    Ok(PartnerLead {
        id: row.try_get("id")?,
        status: lead_status(row.try_get("status")?),
        created_at: row.try_get("createdAt")?,
        website: row
            .try_get::<Option<String>, _>("url")?
            .or_else(|| lead_field(&message, "Website")),
        business: lead_field(&message, "Business"),
        email: row
            .try_get::<Option<String>, _>("email")?
            .or_else(|| lead_field(&message, "Email")),
        phone: lead_field(&message, "Phone/Zalo"),
        lang: lead_field(&message, "Page language"),
    })
}

/// Every working lead and the 500 newest closed ones, sorted by status and then newest first.
pub async fn admin_partner_leads(db: &Db) -> Result<Vec<PartnerLead>, ApiError> {
    let working = sqlx::query(
        r#"SELECT "id", "status", "createdAt", "message", "url", "email" FROM "Feedback"
            WHERE "kind" = $1 AND "status" NOT IN ('imported', 'declined', 'resolved')
            ORDER BY "createdAt" DESC, "id" DESC"#,
    )
    .bind(PARTNER_LEAD_KIND)
    .fetch_all(db)
    .await
    .map_err(db_error)?;
    let closed = sqlx::query(
        r#"SELECT "id", "status", "createdAt", "message", "url", "email" FROM "Feedback"
            WHERE "kind" = $1 AND "status" IN ('imported', 'declined', 'resolved')
            ORDER BY "createdAt" DESC, "id" DESC LIMIT 500"#,
    )
    .bind(PARTNER_LEAD_KIND)
    .fetch_all(db)
    .await
    .map_err(db_error)?;
    let mut leads = working
        .iter()
        .chain(&closed)
        .map(parse_lead)
        .collect::<Result<Vec<_>, _>>()
        .map_err(db_error)?;
    // Stable: two leads of one status and one instant stay in the order the database gave.
    leads.sort_by(|a, b| {
        a.status
            .cmp(&b.status)
            .then_with(|| b.created_at.cmp(&a.created_at))
    });
    Ok(leads)
}

// ---------------------------------------------------------------- E9: one conversation

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Buyer {
    pub profile_id: Uuid,
    pub name: String,
}

#[derive(Clone, Serialize)]
pub struct ListingTitle {
    pub id: String,
    pub title: String,
}

/// A removed message keeps its text here, for moderation; `deleted` marks it.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadMessage {
    pub id: String,
    pub from_buyer: bool,
    pub body: String,
    pub kind: String,
    pub offer_amount: Option<f64>,
    pub offer_status: Option<String>,
    pub deleted: bool,
    pub created_at: DbTime,
}

#[derive(Clone, Serialize)]
pub struct AdminThread {
    pub id: String,
    pub kind: &'static str,
    pub buyer: Buyer,
    pub seller: SellerName,
    pub listing: Option<ListingTitle>,
    pub messages: Vec<ThreadMessage>,
}

/// The thread as stored; `kind` is `listing` until the caller has asked.
async fn thread_row(db: &Db, id: &str) -> Result<Option<AdminThread>, sqlx::Error> {
    let Some(row) = sqlx::query(
        r#"SELECT c."id", c."buyerProfileId", p."displayName", p."email",
                  s."id" AS seller_id, s."name" AS seller_name, l."id" AS listing_id, l."title"
             FROM "Conversation" c
             JOIN "Profile" p ON p."id" = c."buyerProfileId"
             JOIN "Seller" s ON s."id" = c."sellerId"
             LEFT JOIN "Listing" l ON l."id" = c."listingId"
            WHERE c."id" = $1"#,
    )
    .bind(id)
    .fetch_optional(db)
    .await?
    else {
        return Ok(None);
    };
    let buyer: Uuid = row.try_get("buyerProfileId")?;
    let messages = sqlx::query(
        r#"SELECT "id", "senderProfileId", "body", "kind", "offerAmount", "offerStatus", "deletedAt", "createdAt"
             FROM "Message" WHERE "conversationId" = $1 ORDER BY "createdAt", "id""#,
    )
    .bind(id)
    .fetch_all(db)
    .await?
    .iter()
    .map(|m| {
        Ok(ThreadMessage {
            id: m.try_get("id")?,
            from_buyer: m.try_get::<Uuid, _>("senderProfileId")? == buyer,
            body: m.try_get("body")?,
            kind: m.try_get("kind")?,
            offer_amount: m.try_get("offerAmount")?,
            offer_status: m.try_get("offerStatus")?,
            deleted: m.try_get::<Option<DbTime>, _>("deletedAt")?.is_some(),
            created_at: m.try_get("createdAt")?,
        })
    })
    .collect::<Result<Vec<_>, sqlx::Error>>()?;
    let name = or_else(
        row.try_get("displayName")?,
        &or_else(row.try_get("email")?, "Buyer"),
    );
    let listing = match row.try_get::<Option<String>, _>("listing_id")? {
        None => None,
        Some(id) => Some(ListingTitle {
            id,
            title: row.try_get("title")?,
        }),
    };
    Ok(Some(AdminThread {
        id: row.try_get("id")?,
        kind: "listing",
        buyer: Buyer {
            profile_id: buyer,
            name,
        },
        seller: SellerName {
            id: row.try_get("seller_id")?,
            name: or_else(row.try_get("seller_name")?, "Seller"),
        },
        listing,
        messages,
    }))
}

/// `config` says whether visa and itinerary threads exist at all.
pub async fn admin_conversation(
    db: &Db,
    config: &Config,
    id: &str,
) -> Result<Option<AdminThread>, ApiError> {
    if no_such_id(id) {
        return Ok(None);
    }
    let Some(mut thread) = thread_row(db, id).await.map_err(db_error)? else {
        return Ok(None);
    };
    let listing = thread.listing.as_ref().map(|l| l.id.as_str());
    thread.kind = match thread_kind(db, config, listing).await {
        ThreadKind::Visa => "visa",
        ThreadKind::Itinerary => "itinerary",
        ThreadKind::Listing => "listing",
    };
    Ok(Some(thread))
}

// ---------------------------------------------------------------- E10: one dispute

/// The stored analysis; the page spreads `value` and adds `analyzedAt`.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Analysis {
    pub value: Value,
    pub analyzed_at: DbTime,
}

/// A report without what other units read about it.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaseRow {
    pub id: String,
    pub reason: String,
    pub detail: Option<String>,
    pub severity: Option<String>,
    pub status: String,
    pub withdrawn: bool,
    pub appealed: bool,
    pub created_at: DbTime,
    pub evidence_until: Option<DbTime>,
    pub resolved_by: Option<String>,
    pub resolved_at: Option<DbTime>,
    pub decision_note: Option<String>,
    pub internal_note: Option<String>,
    pub listing_id: Option<String>,
    pub prior_confirmed: i64,
    pub ai: Option<Analysis>,
}

#[derive(Clone)]
pub struct AdminCase {
    pub row: CaseRow,
    pub stage: Stage,
    pub conversation_id: Option<String>,
    pub reporter: Option<Reporter>,
    pub target: Option<TargetInfo>,
    pub timeline: Vec<TimelineItem>,
}

fn analysis(text: Option<String>, at: Option<DbTime>) -> Option<Analysis> {
    let text = text.filter(|t| !t.is_empty())?;
    let analyzed_at = at?;
    let value = js_compat::json::parse(&text).ok()?;
    Some(Analysis { value, analyzed_at })
}

async fn case_row(db: &Db, id: &str) -> Result<Option<(CaseRow, RawReport)>, sqlx::Error> {
    let Some(r) = sqlx::query(
        r#"SELECT "id", "reason", "detail", "severity", "status", "reporterProfileId", "targetProfileId",
                  "targetSellerId", "listingId", "conversationId", "evidenceUntil", "decisionNote", "internalNote",
                  "appealedAt", "aiAnalysis", "aiAnalyzedAt", "resolvedBy", "resolvedAt", "createdAt"
             FROM "Report" WHERE "id" = $1"#,
    )
    .bind(id)
    .fetch_optional(db)
    .await?
    else {
        return Ok(None);
    };
    let raw = RawReport {
        id: r.try_get("id")?,
        reporter_profile_id: r.try_get("reporterProfileId")?,
        listing_id: r.try_get("listingId")?,
        conversation_id: r.try_get("conversationId")?,
        target_seller_id: r.try_get("targetSellerId")?,
        target_profile_id: r.try_get("targetProfileId")?,
    };
    // Other confirmed cases against the same person or the same shop; none when the case names neither.
    let seller = raw.target_seller_id.as_deref().filter(|s| !s.is_empty());
    let prior_confirmed = if raw.target_profile_id.is_none() && seller.is_none() {
        0
    } else {
        sqlx::query_scalar(
            r#"SELECT count(*) FROM "Report"
                WHERE "status" = 'confirmed' AND "id" <> $1
                  AND ("targetProfileId" = $2 OR "targetSellerId" = $3)"#,
        )
        .bind(&raw.id)
        .bind(raw.target_profile_id)
        .bind(seller)
        .fetch_one(db)
        .await?
    };
    let resolved_by: Option<String> = r.try_get("resolvedBy")?;
    let row = CaseRow {
        id: raw.id.clone(),
        reason: r.try_get("reason")?,
        detail: r.try_get("detail")?,
        severity: r.try_get("severity")?,
        status: r.try_get("status")?,
        withdrawn: resolved_by.as_deref() == Some("withdrawn-by-reporter"),
        appealed: r.try_get::<Option<DbTime>, _>("appealedAt")?.is_some(),
        created_at: r.try_get("createdAt")?,
        evidence_until: r.try_get("evidenceUntil")?,
        resolved_by,
        resolved_at: r.try_get("resolvedAt")?,
        decision_note: r.try_get("decisionNote")?,
        internal_note: r.try_get("internalNote")?,
        listing_id: raw.listing_id.clone(),
        prior_confirmed,
        ai: analysis(r.try_get("aiAnalysis")?, r.try_get("aiAnalyzedAt")?),
    };
    Ok(Some((row, raw)))
}

/// `evidence` is `timeline` of this report for the admin, its links signed for [`EVIDENCE_TTL_S`].
pub async fn admin_dispute(
    db: &Db,
    id: &str,
    now: DbTime,
    evidence: impl Future<Output = Result<Vec<TimelineItem>, DbError>> + Send,
) -> Result<Option<AdminCase>, ApiError> {
    if no_such_id(id) {
        return Ok(None);
    }
    let Some((row, raw)) = case_row(db, id).await.map_err(db_error)? else {
        return Ok(None);
    };
    let raw = [raw];
    let (context, targets, timeline) =
        tokio::join!(report_context(db, &raw), target_context(db, &raw), evidence,);
    let mut context = context.map_err(failed)?;
    let mut targets = targets.map_err(failed)?;
    let reporter = raw[0]
        .reporter_profile_id
        .and_then(|id| context.reporter_by_id.remove(&id));
    let stage = stage(&row.status, row.evidence_until, now);
    Ok(Some(AdminCase {
        stage,
        conversation_id: context.convo_by_report_id.remove(&row.id),
        reporter,
        target: targets.remove(&row.id),
        timeline: timeline.map_err(failed)?,
        row,
    }))
}

// ---------------------------------------------------------------- E11: schools

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SchoolsTab {
    #[default]
    Reviews,
    Proofs,
    Reports,
    Suggestions,
    Directory,
}

impl SchoolsTab {
    /// `pickTab`: the first value of `?tab=`; unknown means the default.
    #[must_use]
    pub fn pick(value: Option<&str>) -> Self {
        match value {
            Some("proofs") => Self::Proofs,
            Some("reports") => Self::Reports,
            Some("suggestions") => Self::Suggestions,
            Some("directory") => Self::Directory,
            _ => Self::Reviews,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct SchoolCounts {
    pub reviews: i64,
    pub proofs: i64,
    pub reports: i64,
    pub suggestions: i64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Author {
    pub id: Uuid,
    pub created_at: DbTime,
    pub trust_tier: String,
    pub enforcement_state: String,
    pub account_type: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SchoolName {
    pub name: String,
    pub slug: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct SchoolSite {
    pub name: String,
    pub slug: String,
    pub website: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Pay {
    pub amount: i32,
    pub currency: String,
    pub period: String,
    pub vnd: Option<i32>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Proof {
    pub id: String,
    pub status: String,
    pub method: String,
    pub revocable: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminReview {
    pub id: String,
    pub school: SchoolName,
    pub current: bool,
    pub tenure: String,
    pub role: String,
    pub employment: String,
    pub left_year: Option<i32>,
    pub district: Option<String>,
    pub pros: String,
    pub cons: String,
    pub advice: Option<String>,
    pub good_tags: Vec<String>,
    pub bad_tags: Vec<String>,
    pub pay: Option<Pay>,
    pub flags: Vec<String>,
    pub status: String,
    pub reply_text: Option<String>,
    pub created_at: DbTime,
    pub updated_at: DbTime,
    pub author: Option<Author>,
    pub proof: Option<Proof>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminProof {
    pub id: String,
    pub method: String,
    pub linkedin_url: Option<String>,
    pub challenge: Option<String>,
    pub flags: Vec<String>,
    pub created_at: DbTime,
    pub updated_at: DbTime,
    pub school: SchoolSite,
    pub author: Option<Author>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SchoolMatch {
    pub slug: String,
    pub name: String,
    pub status: String,
    pub why: &'static str,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminSuggestion {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub website: Option<String>,
    pub districts: Vec<String>,
    pub note: String,
    pub created_at: DbTime,
    pub author: Option<Author>,
    pub matches: Vec<SchoolMatch>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminReport {
    pub id: String,
    pub kind: String,
    pub reason: String,
    pub detail: Option<String>,
    pub contact_email: Option<String>,
    pub created_at: DbTime,
    pub due_by: Option<DbTime>,
    pub school: SchoolSite,
    pub reporter: Option<Author>,
    pub review: Option<AdminReview>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AdminSchool {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub kind: String,
    pub status: String,
    pub reviews: i64,
    pub published: i64,
    pub aliases: i64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EndedAward {
    pub year: i64,
    pub finalised_at: Option<DbTime>,
    pub finalised_by: Option<String>,
}

#[derive(Clone, Serialize)]
pub struct AdminAwards {
    pub open: i64,
    pub ended: Vec<EndedAward>,
}

/// The four counts always; of the lists only the open tab's are filled.
#[derive(Clone, Serialize)]
pub struct SchoolsTabData {
    pub counts: SchoolCounts,
    pub reviews: Vec<AdminReview>,
    pub reports: Vec<AdminReport>,
    pub schools: Vec<AdminSchool>,
    pub proofs: Vec<AdminProof>,
    pub suggestions: Vec<AdminSuggestion>,
    pub awards: Option<AdminAwards>,
}

// The queue is `QUEUED` of `src/lib/schools/queries.ts` with `REVIEWS_NEED_PROOF` off (decision 57).

async fn school_counts(db: &Db, now: DbTime) -> Result<SchoolCounts, sqlx::Error> {
    let reviews = sqlx::query_scalar(
        r#"SELECT count(*) FROM "SchoolReview" r WHERE r."status" = 'pending'
              AND NOT EXISTS (SELECT 1 FROM "SchoolEmployment" x
                   WHERE x."profileId" = r."profileId" AND x."schoolId" = r."schoolId" AND x."status" = 'rejected')"#,
    )
    .fetch_one(db)
    .await?;
    let reports =
        sqlx::query_scalar(r#"SELECT count(*) FROM "SchoolReport" WHERE "status" = 'open'"#)
            .fetch_one(db)
            .await?;
    let proofs = sqlx::query_scalar(
        r#"SELECT count(*) FROM "SchoolEmployment"
            WHERE "status" = 'pending' AND "linkedinHash" IS NOT NULL AND "purgeAt" > $1"#,
    )
    .bind(now)
    .fetch_one(db)
    .await?;
    let suggestions =
        sqlx::query_scalar(r#"SELECT count(*) FROM "SchoolSuggestion" WHERE "status" = 'pending'"#)
            .fetch_one(db)
            .await?;
    Ok(SchoolCounts {
        reviews,
        proofs,
        reports,
        suggestions,
    })
}

async fn authors(db: &Db, ids: &[Uuid]) -> Result<HashMap<Uuid, Author>, sqlx::Error> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    sqlx::query(
        r#"SELECT "id", "createdAt", "trustTier", "enforcementState", "accountType"
             FROM "Profile" WHERE "id" = ANY($1)"#,
    )
    .bind(ids)
    .fetch_all(db)
    .await?
    .iter()
    .map(|p| {
        let id: Uuid = p.try_get("id")?;
        let author = Author {
            id,
            created_at: p.try_get("createdAt")?,
            trust_tier: p.try_get("trustTier")?,
            enforcement_state: p.try_get("enforcementState")?,
            account_type: p.try_get("accountType")?,
        };
        Ok((id, author))
    })
    .collect()
}

/// The proof of each writer at each school, by the pair.
async fn proofs_of(
    db: &Db,
    pairs: &[(Uuid, String)],
) -> Result<HashMap<(Uuid, String), Proof>, sqlx::Error> {
    if pairs.is_empty() {
        return Ok(HashMap::new());
    }
    let (profiles, schools): (Vec<Uuid>, Vec<&str>) =
        pairs.iter().map(|(p, s)| (*p, s.as_str())).unzip();
    let rows = sqlx::query(
        r#"SELECT "id", "profileId", "schoolId", "status", "method" FROM "SchoolEmployment"
            WHERE ("profileId", "schoolId") IN (SELECT * FROM unnest($1::uuid[], $2::text[]))
            ORDER BY "id""#,
    )
    .bind(&profiles)
    .bind(schools)
    .fetch_all(db)
    .await?;
    let owners: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT "profileId" FROM "SchoolProofKey"
            WHERE "kind" = 'linkedin' AND "profileId" = ANY($1) AND "rejectedAt" IS NULL"#,
    )
    .bind(&profiles)
    .fetch_all(db)
    .await?;
    let owners: HashSet<Uuid> = owners.into_iter().collect();
    rows.iter()
        .map(|p| {
            let profile: Uuid = p.try_get("profileId")?;
            let status: String = p.try_get("status")?;
            let proof = Proof {
                id: p.try_get("id")?,
                revocable: status == "verified" || owners.contains(&profile),
                method: p.try_get("method")?,
                status,
            };
            Ok(((profile, p.try_get("schoolId")?), proof))
        })
        .collect()
}

/// A review row with its school, and who wrote it about where.
struct ReviewRow {
    profile: Uuid,
    school: String,
    review: AdminReview,
}

async fn reviews_by_id(db: &Db, ids: &[String]) -> Result<Vec<ReviewRow>, sqlx::Error> {
    sqlx::query(
        r#"SELECT r."id", r."profileId", r."schoolId", r."current", r."tenure", r."role", r."employment", r."leftYear",
                  r."district", r."pros", r."cons", r."advice", r."goodTags", r."badTags", r."payAmount",
                  r."payCurrency", r."payPeriod", r."payVnd", r."flags", r."status", r."replyText",
                  r."createdAt", r."updatedAt", s."name" AS school_name, s."slug" AS school_slug
             FROM "SchoolReview" r JOIN "School" s ON s."id" = r."schoolId"
            WHERE r."id" = ANY($1)"#,
    )
    .bind(ids)
    .fetch_all(db)
    .await?
    .iter()
    .map(|r| {
        let amount: Option<i32> = r.try_get("payAmount")?;
        let currency: Option<String> = r.try_get("payCurrency")?;
        let period: Option<String> = r.try_get("payPeriod")?;
        // An amount of 0 and an empty word are no pay, as JavaScript reads them.
        let pay = match (
            amount.filter(|a| *a != 0),
            currency.filter(|c| !c.is_empty()),
            period.filter(|p| !p.is_empty()),
        ) {
            (Some(amount), Some(currency), Some(period)) => Some(Pay {
                amount,
                currency,
                period,
                vnd: r.try_get("payVnd")?,
            }),
            _ => None,
        };
        let list = |name: &str| -> Result<Vec<String>, sqlx::Error> {
            Ok(r.try_get::<Option<Vec<String>>, _>(name)?.unwrap_or_default())
        };
        Ok(ReviewRow {
            profile: r.try_get("profileId")?,
            school: r.try_get("schoolId")?,
            review: AdminReview {
                id: r.try_get("id")?,
                school: SchoolName {
                    name: r.try_get("school_name")?,
                    slug: r.try_get("school_slug")?,
                },
                current: r.try_get("current")?,
                tenure: r.try_get("tenure")?,
                role: r.try_get("role")?,
                employment: r.try_get("employment")?,
                left_year: r.try_get("leftYear")?,
                district: r.try_get("district")?,
                pros: r.try_get("pros")?,
                cons: r.try_get("cons")?,
                advice: r.try_get("advice")?,
                good_tags: list("goodTags")?,
                bad_tags: list("badTags")?,
                pay,
                flags: list("flags")?,
                status: r.try_get("status")?,
                reply_text: r.try_get("replyText")?,
                created_at: r.try_get("createdAt")?,
                updated_at: r.try_get("updatedAt")?,
                author: None,
                proof: None,
            },
        })
    })
    .collect()
}

/// The first 100 of the queue, approvable first, oldest first within each.
async fn review_tab(db: &Db) -> Result<Vec<AdminReview>, sqlx::Error> {
    let queue: Vec<String> = sqlx::query_scalar(
        r#"SELECT r."id" FROM "SchoolReview" r
             LEFT JOIN "SchoolEmployment" e ON e."profileId" = r."profileId" AND e."schoolId" = r."schoolId"
            WHERE r."status" = 'pending'
              AND NOT EXISTS (SELECT 1 FROM "SchoolEmployment" x
                   WHERE x."profileId" = r."profileId" AND x."schoolId" = r."schoolId" AND x."status" = 'rejected')
            ORDER BY (e."status" IS NOT DISTINCT FROM 'verified') DESC, r."updatedAt", r."id"
            LIMIT 100"#,
    )
    .fetch_all(db)
    .await?;
    let place: HashMap<&str, usize> = queue
        .iter()
        .enumerate()
        .map(|(i, id)| (id.as_str(), i))
        .collect();
    let mut rows = reviews_by_id(db, &queue).await?;
    rows.sort_by_key(|r| place.get(r.review.id.as_str()).copied().unwrap_or(0));
    let ids: Vec<Uuid> = rows.iter().map(|r| r.profile).collect();
    let people = authors(db, &ids).await?;
    let pairs: Vec<(Uuid, String)> = rows.iter().map(|r| (r.profile, r.school.clone())).collect();
    let proofs = proofs_of(db, &pairs).await?;
    Ok(rows
        .into_iter()
        .map(|r| AdminReview {
            author: people.get(&r.profile).cloned(),
            proof: proofs.get(&(r.profile, r.school)).cloned(),
            ..r.review
        })
        .collect())
}

async fn proof_tab(db: &Db, now: DbTime) -> Result<Vec<AdminProof>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT e."id", e."method", e."linkedinUrl", e."challenge", e."flags", e."createdAt", e."updatedAt",
                  e."profileId", s."name", s."slug", s."website"
             FROM "SchoolEmployment" e JOIN "School" s ON s."id" = e."schoolId"
            WHERE e."status" = 'pending' AND e."linkedinHash" IS NOT NULL AND e."purgeAt" > $1
            ORDER BY e."updatedAt", e."id" LIMIT 100"#,
    )
    .bind(now)
    .fetch_all(db)
    .await?;
    let ids = rows
        .iter()
        .map(|r| r.try_get("profileId"))
        .collect::<Result<Vec<Uuid>, _>>()?;
    let people = authors(db, &ids).await?;
    rows.iter()
        .zip(ids)
        .map(|(r, profile)| {
            Ok(AdminProof {
                id: r.try_get("id")?,
                method: r.try_get("method")?,
                linkedin_url: r.try_get("linkedinUrl")?,
                challenge: r.try_get("challenge")?,
                flags: r
                    .try_get::<Option<Vec<String>>, _>("flags")?
                    .unwrap_or_default(),
                created_at: r.try_get("createdAt")?,
                updated_at: r.try_get("updatedAt")?,
                school: SchoolSite {
                    name: r.try_get("name")?,
                    slug: r.try_get("slug")?,
                    website: r.try_get("website")?,
                },
                author: people.get(&profile).cloned(),
            })
        })
        .collect()
}

struct KnownSchool {
    id: String,
    slug: String,
    name: String,
    status: String,
    website: Option<String>,
}

/// At most eight schools that may be the suggested one: by the same name, then the same website, then a similar name.
fn likely_matches(
    name_key: &str,
    host: Option<&str>,
    schools: &[KnownSchool],
    aliases: &[(String, String)],
    by_id: &HashMap<&str, &KnownSchool>,
) -> Vec<SchoolMatch> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let mut add = |id: &str, why: &'static str| {
        if let Some(x) = by_id.get(id)
            && seen.insert(x.id.clone())
        {
            out.push(SchoolMatch {
                slug: x.slug.clone(),
                name: x.name.clone(),
                status: x.status.clone(),
                why,
            });
        }
    };
    for (alias, school) in aliases {
        if alias == name_key {
            add(school, "name");
        }
    }
    if let Some(host) = host.filter(|h| !h.is_empty()) {
        for x in schools {
            if website_key(x.website.as_deref()).as_deref() == Some(host) {
                add(&x.id, "website");
            }
        }
    }
    let long = |s: &str| js_compat::text::utf16_len(s) >= 4;
    if long(name_key) {
        for (alias, school) in aliases {
            if long(alias) && (alias.contains(name_key) || name_key.contains(alias.as_str())) {
                add(school, "similar");
            }
        }
    }
    out.truncate(8);
    out
}

async fn suggestion_tab(db: &Db) -> Result<Vec<AdminSuggestion>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT "id", "name", "kind", "website", "districts", "note", "nameKey", "host", "createdAt", "profileId"
             FROM "SchoolSuggestion" WHERE "status" = 'pending' ORDER BY "createdAt", "id" LIMIT 100"#,
    )
    .fetch_all(db)
    .await?;
    let ids = rows
        .iter()
        .map(|r| r.try_get("profileId"))
        .collect::<Result<Vec<Uuid>, _>>()?;
    let people = authors(db, &ids).await?;
    let schools = sqlx::query(
        r#"SELECT "id", "slug", "name", "status", "website" FROM "School" ORDER BY "id""#,
    )
    .fetch_all(db)
    .await?
    .iter()
    .map(|s| {
        Ok(KnownSchool {
            id: s.try_get("id")?,
            slug: s.try_get("slug")?,
            name: s.try_get("name")?,
            status: s.try_get("status")?,
            website: s.try_get("website")?,
        })
    })
    .collect::<Result<Vec<_>, sqlx::Error>>()?;
    let aliases: Vec<(String, String)> = sqlx::query_as(
        r#"SELECT "alias", "schoolId" FROM "SchoolAlias" ORDER BY "alias", "schoolId""#,
    )
    .fetch_all(db)
    .await?;
    let by_id: HashMap<&str, &KnownSchool> = schools.iter().map(|s| (s.id.as_str(), s)).collect();
    rows.iter()
        .zip(ids)
        .map(|(r, profile)| {
            let name_key: String = r.try_get("nameKey")?;
            let host: Option<String> = r.try_get("host")?;
            Ok(AdminSuggestion {
                id: r.try_get("id")?,
                name: r.try_get("name")?,
                kind: r.try_get("kind")?,
                website: r.try_get("website")?,
                districts: r
                    .try_get::<Option<Vec<String>>, _>("districts")?
                    .unwrap_or_default(),
                note: r.try_get("note")?,
                created_at: r.try_get("createdAt")?,
                author: people.get(&profile).cloned(),
                matches: likely_matches(&name_key, host.as_deref(), &schools, &aliases, &by_id),
            })
        })
        .collect()
}

async fn report_tab(db: &Db) -> Result<Vec<AdminReport>, sqlx::Error> {
    let rows = sqlx::query(
        r#"SELECT p."id", p."kind", p."reason", p."detail", p."contactEmail", p."createdAt", p."reporterProfileId",
                  p."reviewId", s."name", s."slug", s."website"
             FROM "SchoolReport" p JOIN "School" s ON s."id" = p."schoolId"
            WHERE p."status" = 'open' ORDER BY p."createdAt", p."id" LIMIT 200"#,
    )
    .fetch_all(db)
    .await?;
    let review_ids = rows
        .iter()
        .filter_map(|r| r.try_get::<Option<String>, _>("reviewId").transpose())
        .collect::<Result<Vec<_>, _>>()?;
    let reviews = reviews_by_id(db, &review_ids).await?;
    let mut ids: Vec<Uuid> = reviews.iter().map(|r| r.profile).collect();
    for r in &rows {
        ids.extend(r.try_get::<Option<Uuid>, _>("reporterProfileId")?);
    }
    let people = authors(db, &ids).await?;
    let pairs: Vec<(Uuid, String)> = reviews
        .iter()
        .map(|r| (r.profile, r.school.clone()))
        .collect();
    let proofs = proofs_of(db, &pairs).await?;
    let reviews: HashMap<String, AdminReview> = reviews
        .into_iter()
        .map(|r| {
            let review = AdminReview {
                author: people.get(&r.profile).cloned(),
                proof: proofs.get(&(r.profile, r.school)).cloned(),
                ..r.review
            };
            (review.id.clone(), review)
        })
        .collect();
    rows.iter()
        .map(|r| {
            let kind: String = r.try_get("kind")?;
            let created_at: DbTime = r.try_get("createdAt")?;
            let due_by = (kind == "school_complaint")
                .then(|| DbTime::from_millis(created_at.millis() + DAY_MS))
                .flatten();
            let reporter: Option<Uuid> = r.try_get("reporterProfileId")?;
            let review: Option<String> = r.try_get("reviewId")?;
            Ok(AdminReport {
                id: r.try_get("id")?,
                kind,
                reason: r.try_get("reason")?,
                detail: r.try_get("detail")?,
                contact_email: r.try_get("contactEmail")?,
                created_at,
                due_by,
                school: SchoolSite {
                    name: r.try_get("name")?,
                    slug: r.try_get("slug")?,
                    website: r.try_get("website")?,
                },
                reporter: reporter.and_then(|id| people.get(&id).cloned()),
                review: review.and_then(|id| reviews.get(&id).cloned()),
            })
        })
        .collect()
}

/// The directory and the award years: `open` is the running year, the ones before it back to the first are ended.
async fn directory_tab(db: &Db, open: i64) -> Result<(Vec<AdminSchool>, AdminAwards), sqlx::Error> {
    let schools = sqlx::query(
        r#"SELECT s."id", s."slug", s."name", s."kind", s."status",
                  (SELECT count(*) FROM "SchoolReview" r WHERE r."schoolId" = s."id") AS reviews,
                  (SELECT count(*) FROM "SchoolReview" r WHERE r."schoolId" = s."id" AND r."status" = 'published') AS published,
                  (SELECT count(*) FROM "SchoolAlias" a WHERE a."schoolId" = s."id") AS aliases
             FROM "School" s ORDER BY s."name", s."id""#,
    )
    .fetch_all(db)
    .await?
    .iter()
    .map(|s| {
        Ok(AdminSchool {
            id: s.try_get("id")?,
            slug: s.try_get("slug")?,
            name: s.try_get("name")?,
            kind: s.try_get("kind")?,
            status: s.try_get("status")?,
            reviews: s.try_get("reviews")?,
            published: s.try_get("published")?,
            aliases: s.try_get("aliases")?,
        })
    })
    .collect::<Result<Vec<_>, sqlx::Error>>()?;
    let done: Vec<(i32, DbTime, String)> =
        sqlx::query_as(r#"SELECT "year", "finalisedAt", "finalisedBy" FROM "SchoolAwardYear""#)
            .fetch_all(db)
            .await?;
    let ended = (AWARD_FIRST_YEAR..open)
        .rev()
        .map(|year| {
            let found = done.iter().find(|d| i64::from(d.0) == year);
            EndedAward {
                year,
                finalised_at: found.map(|d| d.1),
                finalised_by: found.map(|d| d.2.clone()),
            }
        })
        .collect();
    Ok((schools, AdminAwards { open, ended }))
}

pub async fn admin_schools(
    db: &Db,
    tab: SchoolsTab,
    now: DbTime,
) -> Result<SchoolsTabData, ApiError> {
    let mut data = SchoolsTabData {
        counts: school_counts(db, now).await.map_err(db_error)?,
        reviews: Vec::new(),
        reports: Vec::new(),
        schools: Vec::new(),
        proofs: Vec::new(),
        suggestions: Vec::new(),
        awards: None,
    };
    match tab {
        SchoolsTab::Reviews => data.reviews = review_tab(db).await.map_err(db_error)?,
        SchoolsTab::Proofs => data.proofs = proof_tab(db, now).await.map_err(db_error)?,
        SchoolsTab::Reports => data.reports = report_tab(db).await.map_err(db_error)?,
        SchoolsTab::Suggestions => {
            data.suggestions = suggestion_tab(db).await.map_err(db_error)?;
        }
        SchoolsTab::Directory => {
            let open = current_award_year(now) as i64;
            let (schools, awards) = directory_tab(db, open).await.map_err(db_error)?;
            data.schools = schools;
            data.awards = Some(awards);
        }
    }
    Ok(data)
}

// ---------------------------------------------------------------- E12, E13: the support desk

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SupportThreadRow {
    pub id: String,
    pub who: String,
    pub wa_id: Option<String>,
    pub last_inbound_at: Option<DbTime>,
    pub preview: String,
    pub answered: bool,
    pub last_at: Option<DbTime>,
    pub unread: i32,
}

#[derive(Clone, Debug, Serialize)]
pub struct DeskCounts {
    pub inbox: usize,
    pub sent: usize,
}

#[derive(Clone, Serialize)]
pub struct SupportList {
    pub counts: DeskCounts,
    pub rows: Vec<SupportThreadRow>,
    pub open: Option<SupportThreadRow>,
}

/// Desk threads of `ids`, each with its newest kept message and its newest WhatsApp arrival.
const DESK_ROWS: &str = r#"SELECT c."id", c."buyerProfileId", c."lastMessageText", c."lastMessageAt", c."sellerUnread",
       p."displayName", m."senderProfileId", m."body", w."waId", w."createdAt" AS wa_at
  FROM "Conversation" c
  JOIN "Profile" p ON p."id" = c."buyerProfileId"
  LEFT JOIN LATERAL (SELECT "senderProfileId", "body" FROM "Message"
        WHERE "conversationId" = c."id" AND "deletedAt" IS NULL
        ORDER BY "createdAt" DESC, "id" DESC LIMIT 1) m ON true
  LEFT JOIN LATERAL (SELECT "waId", "createdAt" FROM whatsapp_inbound
        WHERE "conversationId" = c."id" ORDER BY "createdAt" DESC, "wamid" DESC LIMIT 1) w ON true
 WHERE c."sellerId" = $1 AND c."id" = ANY($2)
 ORDER BY c."lastMessageAt" DESC, c."id" DESC"#;

/// `listed` false is the thread opened by its address: its preview is the stored last text, and it counts as unanswered.
fn desk_row(r: &PgRow, listed: bool) -> Result<SupportThreadRow, sqlx::Error> {
    let buyer: Uuid = r.try_get("buyerProfileId")?;
    let last_text: Option<String> = r.try_get("lastMessageText")?;
    let sender: Option<Uuid> = r.try_get("senderProfileId")?;
    let preview = if !listed {
        last_text.unwrap_or_default()
    } else if sender.is_some() {
        match r.try_get::<Option<String>, _>("body")? {
            Some(body) if !body.is_empty() => body,
            _ => last_text.unwrap_or_default(),
        }
    } else {
        "Message removed".to_owned()
    };
    Ok(SupportThreadRow {
        id: r.try_get("id")?,
        who: or_else(r.try_get("displayName")?, "Someone"),
        wa_id: r.try_get("waId")?,
        last_inbound_at: r.try_get("wa_at")?,
        preview,
        answered: listed && sender.is_some_and(|s| s != buyer),
        last_at: r.try_get("lastMessageAt")?,
        unread: r.try_get("sellerUnread")?,
    })
}

async fn desk_list(
    db: &Db,
    tab: DeskList,
    inbox: &[String],
    sent: &[String],
    open: Option<&str>,
) -> Result<SupportList, sqlx::Error> {
    let shown = match tab {
        DeskList::Inbox => inbox,
        DeskList::Sent => sent,
    };
    let rows = sqlx::query(DESK_ROWS)
        .bind(SUPPORT_SELLER_ID)
        .bind(shown)
        .fetch_all(db)
        .await?
        .iter()
        .map(|r| desk_row(r, true))
        .collect::<Result<Vec<_>, _>>()?;
    let open = open.filter(|id| !no_such_id(id));
    let mut found = open.and_then(|id| rows.iter().find(|r| r.id == id).cloned());
    // An old or empty thread still opens by its address; another seller's never.
    if found.is_none()
        && let Some(id) = open.filter(|id| !id.is_empty())
    {
        found = sqlx::query(DESK_ROWS)
            .bind(SUPPORT_SELLER_ID)
            .bind(vec![id])
            .fetch_optional(db)
            .await?
            .as_ref()
            .map(|r| desk_row(r, false))
            .transpose()?;
    }
    Ok(SupportList {
        counts: DeskCounts {
            inbox: inbox.len(),
            sent: sent.len(),
        },
        rows,
        open: found,
    })
}

/// Reads only; [`support_open`] is what marks a thread read.
pub async fn support_list(
    db: &Db,
    tab: DeskList,
    open: Option<&str>,
) -> Result<SupportList, ApiError> {
    let (inbox, sent) = tokio::join!(
        desk_thread_ids(db, SUPPORT_SELLER_ID, DeskList::Inbox),
        desk_thread_ids(db, SUPPORT_SELLER_ID, DeskList::Sent),
    );
    let (inbox, sent) = (inbox.map_err(failed)?, sent.map_err(failed)?);
    desk_list(db, tab, &inbox, &sent, open)
        .await
        .map_err(db_error)
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SupportMsg {
    pub id: String,
    pub from_customer: bool,
    pub body: String,
    pub deleted: bool,
    pub created_at: DbTime,
}

#[derive(Clone, Serialize)]
pub struct SupportOpened {
    pub messages: Vec<SupportMsg>,
    pub cleared: i32,
}

/// The unread mark as it was, then the newest 200 messages, oldest first. A message that arrives after the first
/// read is never counted as seen.
async fn desk_messages(db: &Db, id: &str) -> Result<Option<(i32, Vec<SupportMsg>)>, sqlx::Error> {
    let Some((buyer, unread)) = sqlx::query_as::<_, (Uuid, i32)>(
        r#"SELECT "buyerProfileId", "sellerUnread" FROM "Conversation" WHERE "id" = $1 AND "sellerId" = $2"#,
    )
    .bind(id)
    .bind(SUPPORT_SELLER_ID)
    .fetch_optional(db)
    .await?
    else {
        return Ok(None);
    };
    let mut messages = sqlx::query(
        r#"SELECT "id", "body", "createdAt", "senderProfileId", "deletedAt" FROM "Message"
            WHERE "conversationId" = $1 ORDER BY "createdAt" DESC, "id" DESC LIMIT 200"#,
    )
    .bind(id)
    .fetch_all(db)
    .await?
    .iter()
    .map(|m| {
        let deleted = m.try_get::<Option<DbTime>, _>("deletedAt")?.is_some();
        Ok(SupportMsg {
            id: m.try_get("id")?,
            from_customer: m.try_get::<Uuid, _>("senderProfileId")? == buyer,
            body: if deleted {
                String::new()
            } else {
                m.try_get("body")?
            },
            deleted,
            created_at: m.try_get("createdAt")?,
        })
    })
    .collect::<Result<Vec<_>, sqlx::Error>>()?;
    messages.reverse();
    Ok(Some((unread, messages)))
}

/// Takes what was seen off the mark, never more than is there now: two staff who open together do not go below 0.
async fn clear_unread(db: &Db, id: String, seen: i32) -> Result<i32, DbError> {
    db.transaction(move |tx| {
        Box::pin(async move {
            let locked: Option<i32> = sqlx::query_scalar(
                r#"SELECT "sellerUnread" FROM "Conversation" WHERE "id" = $1 FOR UPDATE"#,
            )
            .bind(&id)
            .fetch_optional(&mut **tx)
            .await?;
            let Some(locked) = locked.filter(|n| *n > 0) else {
                return Ok(0);
            };
            let clear = locked.min(seen);
            sqlx::query(
                r#"UPDATE "Conversation" SET "sellerUnread" = "sellerUnread" - $2 WHERE "id" = $1"#,
            )
            .bind(&id)
            .bind(clear)
            .execute(&mut **tx)
            .await?;
            Ok::<_, DbError>(clear)
        })
    })
    .await
}

/// `None` = no such thread of the desk. This is the page's one write.
pub async fn support_open(db: &Db, id: &str) -> Result<Option<SupportOpened>, ApiError> {
    if no_such_id(id) {
        return Ok(None);
    }
    let Some((unread, messages)) = desk_messages(db, id).await.map_err(db_error)? else {
        return Ok(None);
    };
    let cleared = if unread > 0 {
        clear_unread(db, id.to_owned(), unread)
            .await
            .map_err(failed)?
    } else {
        0
    };
    Ok(Some(SupportOpened { messages, cleared }))
}

// ---------------------------------------------------------------- E1 and E6: what the two share

/// `CATEGORY_PAGE_SIZE`; the home page draws `FIRST_PAGE` cards.
const PAGE_SIZE: usize = 24;
const MAX_CATEGORY_PAGE: u32 = 200;
const FIRST_PAGE: usize = 12;
const HOME_TRENDING_TAKE: usize = 12;
const HOME_RAIL_DEPTH: usize = 16;
const CATEGORY_PRICE_LINKS: usize = 8;
const TEACHER_LINKS_MAX: usize = 240;

/// The default sort of `/api/listings`: `rankScore`, then the id, both downwards.
const FEED_ORDER: [ListingOrder; 2] = [
    ListingOrder {
        column: OrderColumn::RankScore,
        descending: true,
    },
    ListingOrder {
        column: OrderColumn::Id,
        descending: true,
    },
];

fn read_failed(error: impl std::fmt::Debug) -> ApiError {
    tracing::error!(?error, "a read of a page failed");
    ApiError::internal()
}

fn text_is(column: Column, value: &str) -> ListingWhere {
    ListingWhere::Is(column, Test::Equals(Scalar::Text(value.to_owned())))
}

fn among(values: &[&str]) -> Vec<Scalar> {
    values
        .iter()
        .map(|v| Scalar::Text((*v).to_owned()))
        .collect()
}

/// `{ verified: true, status: 'active' }`.
fn live_parts() -> Vec<ListingWhere> {
    vec![
        ListingWhere::Is(Column::Verified, Test::Equals(Scalar::Flag(true))),
        text_is(Column::Status, "active"),
    ]
}

/// `IN_APP_ONLY` as a filter value; [`push_in_app_only`] is the same rule as SQL.
fn in_app_only() -> ListingWhere {
    ListingWhere::And(vec![
        ListingWhere::Or(vec![
            ListingWhere::Is(Column::AffiliateUrl, Test::Null),
            text_is(Column::AffiliateUrl, ""),
        ]),
        ListingWhere::Is(Column::SellerId, Test::NotIn(among(&ENO_RUN_SELLER_IDS))),
    ])
}

/// The cards of `rows` as JSON, their titles with the translations of `title_lang`.
async fn cards<R: Borrow<CardRow>>(
    db: &Db,
    rows: &[R],
    title_lang: Option<&str>,
    now: DbTime,
) -> Result<Vec<Value>, ApiError> {
    let cards = rows
        .iter()
        .map(|row| {
            let card: SerializedListingCard =
                serialize_listing_card(row.borrow(), now).map_err(read_failed)?;
            serde_json::to_value(card).map_err(read_failed)
        })
        .collect::<Result<Vec<_>, ApiError>>()?;
    Ok(localize_listing_titles(db, cards, title_lang).await)
}

/// A rail that failed is a page without it.
fn soft<T>(read: Result<Vec<T>, impl std::fmt::Debug>, op: &'static str) -> Vec<T> {
    read.unwrap_or_else(|error| {
        tracing::error!(?error, op, "left out of the page");
        Vec::new()
    })
}

// ---------------------------------------------------------------- E1: home

/// The home page's reads that belong to other units. Each is what the TypeScript function of its name answers.
pub trait HomeReads: Sync {
    type Category: Serialize + Send;
    type Business: Serialize + Send;
    type Rail: Serialize + Send;

    /// `getCategoriesByDemand()`.
    fn categories(&self) -> BoxFuture<'_, Result<Vec<Self::Category>, Error>>;
    /// `topBusinessListings()`.
    fn businesses(&self) -> BoxFuture<'_, Result<Vec<Self::Business>, Error>>;
    /// `trendingRailListings({ excludeIds })`, without translations.
    fn trending(&self, exclude: Vec<String>) -> BoxFuture<'_, Result<Vec<Value>, Error>>;
    /// `homeCategoryRails(titleLang, { excludeIds, perRail })`.
    fn rails<'a>(
        &'a self,
        exclude: Vec<String>,
        title_lang: Option<&'a str>,
        per_rail: usize,
    ) -> BoxFuture<'a, Result<Vec<Self::Rail>, Error>>;
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HomePage<C, B, R> {
    pub at: i64,
    pub categories: Vec<C>,
    pub listings: Vec<Value>,
    pub total: i64,
    pub businesses: Vec<B>,
    pub trending: Vec<Value>,
    pub teachers: Vec<SerializedListingCard>,
    pub category_rails: Vec<R>,
}

/// The count of the feed's own `where`: it ends Show more.
async fn home_total(db: &Db, scope: &ListingScope) -> Result<i64, sqlx::Error> {
    let mut q = sqlx::QueryBuilder::new(
        r#"SELECT count(*) FROM "Listing" l WHERE l."verified" AND l."status" = 'active' AND "#,
    );
    push_in_app_only(&mut q, "l");
    push_scope(&mut q, scope);
    q.build_query_scalar().fetch_one(db).await
}

/// `getData`. `title_lang` is `pageTitleLang` of the page's folder. A failed businesses, trending, shelf or rails read leaves
/// that part empty; every other failure fails the page, so that the last good copy stays.
pub async fn page_home<S, R>(
    db: &Db,
    scope: &EditionScope,
    feed: &FeedWindow<S>,
    reads: &R,
    title_lang: Option<&str>,
    now: DbTime,
) -> Result<HomePage<R::Category, R::Business, R::Rail>, ApiError>
where
    S: FeedSource,
    S::Row: Borrow<CardRow>,
    R: HomeReads,
{
    // Resolved first: a desk that cannot be resolved fails the page, never a fail-soft part.
    let public = scope
        .scoped_listing(None, false)
        .await
        .map_err(scope_error)?;
    let mut parts = live_parts();
    parts.push(in_app_only());
    let first_page = async {
        let opts = FeedOpts {
            shared_seats: HOME_FEED_SEATS.shared_seats,
            goods_seats: HOME_FEED_SEATS.goods_seats,
            teachers: false,
            fresh: false,
        };
        let mut head = feed
            .head(ListingWhere::And(parts), &FEED_ORDER, opts)
            .await
            .map_err(read_failed)?;
        head.truncate(FIRST_PAGE);
        let shown: Vec<String> = head.iter().map(|r| r.borrow().id.clone()).collect();
        let trending = async {
            let mut rows = soft(reads.trending(shown.clone()).await, "home.trending");
            rows.truncate(HOME_TRENDING_TAKE);
            localize_listing_titles(db, rows, title_lang).await
        };
        let (listings, trending, rails) = tokio::join!(
            cards(db, &head, title_lang, now),
            trending,
            reads.rails(shown.clone(), title_lang, HOME_RAIL_DEPTH),
        );
        Ok::<_, ApiError>((listings?, trending, soft(rails, "home.categoryRails")))
    };
    let counted = async {
        let categories = reads.categories().await.map_err(ApiError::from)?;
        let total = home_total(db, &public).await.map_err(db_error)?;
        Ok::<_, ApiError>((categories, total))
    };
    let shelves = async {
        let businesses = soft(reads.businesses().await, "home.businesses");
        let teachers = soft(
            home_teacher_shelf(db, scope, None, now).await,
            "home.teacherShelf",
        );
        (businesses, teachers)
    };
    // Three lanes, and the rails hold their own bound (decision 5).
    let (first_page, counted, (businesses, teachers)) = tokio::join!(first_page, counted, shelves);
    let (listings, trending, category_rails) = first_page?;
    let (categories, total) = counted?;
    Ok(HomePage {
        at: now.millis(),
        categories,
        listings,
        total,
        businesses,
        trending,
        teachers,
        category_rails,
    })
}

// ---------------------------------------------------------------- E6: category

#[derive(Clone, Debug, Default)]
pub struct CategoryPageQuery {
    /// 1 where the address names none.
    pub page: u32,
    pub title_lang: Option<String>,
    /// Price page links are drawn: not in a language folder.
    pub price_links: bool,
}

/// The category's row. The words its chips print (`categoryEntryLabel`) stay in the page.
#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct CategoryHead {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub name_vi: String,
    pub icon: String,
    pub color: String,
    pub description: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryPage {
    pub category: CategoryHead,
    pub live: i64,
    pub page: u32,
    pub last_page: u32,
    pub grid_total: i64,
    pub empty_for_window: bool,
    pub linked_count: i64,
    pub top_subcategories: Vec<TopSubcategory>,
    pub rentals: Option<RentalsFacts>,
    pub listings: Vec<Value>,
    pub other_categories: Vec<CategoryHead>,
    pub district_chips: Vec<DistrictChip>,
    pub city_chips: Vec<DistrictChip>,
    pub job_cities: Vec<JobCity>,
    pub paid_jobs: usize,
    pub teaching_jobs: i64,
    /// With the grid's own rows still in it: the page removes the drawn ones and cuts at `TEACHER_LINKS_MAX`.
    pub more_teachers: Vec<TeacherLink>,
    pub subcat_counts: serde_json::Map<String, Value>,
    /// `{slug, name}` of each price page.
    pub price_pages: Vec<Value>,
}

#[derive(Clone, Debug)]
pub enum CategoryOutcome {
    Page(Box<CategoryPage>),
    PastLast { last_page: u32 },
    NotFound,
}

/// `lastCategoryPage`.
fn last_page_of(total: i64) -> u32 {
    let pages = total.max(0).unsigned_abs().div_ceil(PAGE_SIZE as u64);
    u32::try_from(pages)
        .unwrap_or(MAX_CATEGORY_PAGE)
        .clamp(1, MAX_CATEGORY_PAGE)
}

/// The grid's `where` before the edition's scope, one scope with the params the page gives its client.
fn grid_where(category_id: &str, places: bool, homes: bool) -> ListingWhere {
    let mut parts = vec![text_is(Column::CategoryId, category_id)];
    parts.extend(live_parts());
    if places {
        parts.push(ListingWhere::Or(vec![
            ListingWhere::Is(Column::SubcategorySlug, Test::Null),
            ListingWhere::Is(
                Column::SubcategorySlug,
                Test::NotIn(among(&VEHICLE_RENTAL_SUBCATS)),
            ),
        ]));
    }
    if homes {
        parts.push(ListingWhere::Is(
            Column::SubcategorySlug,
            Test::In(among(&HOME_RENTAL_SUBCATS)),
        ));
    }
    ListingWhere::And(parts)
}

/// The tab counts of a goods category, over the grid's own rows (a goods category is never `rentals`).
async fn subcat_counts(
    db: &Db,
    scope: &EditionScope,
    category_id: &str,
) -> Result<serde_json::Map<String, Value>, ApiError> {
    let scope = scope
        .scoped_listing(None, true)
        .await
        .map_err(scope_error)?;
    let mut q = sqlx::QueryBuilder::new(
        r#"SELECT l."subcategorySlug", count(*) FROM "Listing" l
            WHERE l."verified" AND l."status" = 'active' AND l."subcategorySlug" <> '' AND l."categoryId" = "#,
    );
    q.push_bind(category_id);
    push_scope(&mut q, &scope);
    q.push(" GROUP BY 1 ORDER BY 1");
    let rows: Vec<(String, i64)> = q.build_query_as().fetch_all(db).await.map_err(db_error)?;
    Ok(rows
        .into_iter()
        .map(|(slug, n)| (slug, Value::from(n)))
        .collect())
}

async fn other_categories(db: &Db, id: &str) -> Result<Vec<CategoryHead>, sqlx::Error> {
    let mut rows: Vec<CategoryHead> = sqlx::query_as(
        r#"SELECT "id", "slug", "name", "nameVi", "icon", "color", "description" FROM "Category"
            WHERE "id" <> $1 AND "slug" <> ALL($2) ORDER BY "name", "id""#,
    )
    .bind(id)
    .bind(UNLINKED_CATEGORIES.map(str::to_owned).to_vec())
    .fetch_all(db)
    .await?;
    // `leadFirst` of the page, over the public rank: the sort is stable, so the rest keeps the order of the names.
    rows.sort_by_key(|c| category_lead_rank(&c.slug));
    Ok(rows)
}

/// `/c/<slug>` and its later pages. `departures` answers the stale-noindex count; it is asked only for an empty category.
#[allow(clippy::too_many_arguments)]
pub async fn page_category<S, D>(
    db: &Db,
    scope: &EditionScope,
    feed: &FeedWindow<S>,
    source: &S,
    departures: &D,
    paid: &PaidJobs,
    models: &ModelPages,
    slug: &str,
    q: CategoryPageQuery,
    now: DbTime,
) -> Result<CategoryOutcome, ApiError>
where
    S: FeedSource,
    S::Row: Borrow<CardRow>,
    D: Departures,
    D::Error: std::fmt::Debug + Send,
{
    if no_such_id(slug) || !(1..=MAX_CATEGORY_PAGE).contains(&q.page) {
        return Ok(CategoryOutcome::NotFound);
    }
    let loaded: Result<_, ReadError> = load_category(db, scope, None, slug).await;
    let Some((cat, live)) = loaded.map_err(read_failed)? else {
        return Ok(CategoryOutcome::NotFound);
    };
    let (rentals_page, jobs, teachers) = (
        cat.slug == "rentals",
        cat.slug == "jobs",
        cat.slug == "teachers",
    );
    let goods = is_goods_category(Some(&cat.slug));
    let rentals = if rentals_page && live > 0 {
        rentals_facts(db, scope, None, &cat.id)
            .await
            .map_err(read_failed)?
    } else {
        None
    };
    let homes = rentals
        .as_ref()
        .map(|f| f.homes.total)
        .filter(|total| *total > 0);
    let grid_total = homes.unwrap_or_else(|| rentals.as_ref().map_or(live, |f| f.total));
    let last_page = last_page_of(grid_total);
    if q.page > last_page {
        return Ok(CategoryOutcome::PastLast { last_page });
    }
    let shared_seats = shared_seats_for(None, Some(&cat.slug));
    let cat_id = cat.id.as_str();

    let grid = async {
        let where_ = grid_where(cat_id, rentals.is_some(), homes.is_some());
        let opts = FeedOpts {
            shared_seats,
            goods_seats: false,
            teachers: true,
            fresh: teachers,
        };
        let head = if jobs {
            paid.first_head(
                feed,
                where_.clone(),
                &FEED_ORDER,
                FeedOpts {
                    fresh: false,
                    ..opts
                },
            )
            .await
            .map_err(read_failed)?
        } else {
            feed.head(where_.clone(), &FEED_ORDER, opts)
                .await
                .map_err(read_failed)?
        };
        let rows = if q.page == 1 {
            head.into_iter().take(PAGE_SIZE).collect()
        } else {
            let offset = (q.page as usize - 1) * PAGE_SIZE;
            feed_page_after_head(source, &head, where_, &FEED_ORDER, offset, PAGE_SIZE, true)
                .await
                .map_err(read_failed)?
        };
        cards(db, &rows, q.title_lang.as_deref(), now).await
    };
    let places = async {
        let others = other_categories(db, cat_id).await.map_err(db_error)?;
        let districts = district_chips(db, scope, None, cat_id, rentals_page)
            .await
            .map_err(read_failed)?;
        let cities = rental_city_chips(db, scope, None, cat_id, &cat.slug)
            .await
            .map_err(read_failed)?;
        let job_cities = if jobs && live > 0 {
            job_cities(db, scope, None, cat_id)
                .await
                .map_err(read_failed)?
        } else {
            Vec::new()
        };
        Ok::<_, ApiError>((others, districts, cities, job_cities))
    };
    let words = async {
        let paid_jobs = if jobs {
            paid.ids().await.map_err(read_failed)?.len()
        } else {
            0
        };
        let teaching = if teachers {
            teaching_jobs_count(db, scope, None)
                .await
                .map_err(read_failed)?
        } else {
            0
        };
        let more = if teachers {
            let take = (PAGE_SIZE + TEACHER_LINKS_MAX) as i64;
            teacher_links(db, scope, None, cat_id, take)
                .await
                .map_err(read_failed)?
        } else {
            Vec::new()
        };
        let linked = if rentals.is_none() && live > 0 {
            linked_count(db, scope, None, cat_id)
                .await
                .map_err(read_failed)?
        } else {
            0
        };
        let top = top_subcategories(db, scope, None, cat_id, &cat.slug, live)
            .await
            .map_err(read_failed)?;
        Ok::<_, ApiError>((paid_jobs, teaching, more, linked, top))
    };
    let extras = async {
        let price_pages = if q.page == 1 && goods && q.price_links {
            let wanted = models
                .model_pages_where(|p| p.category_slug == cat.slug, CATEGORY_PRICE_LINKS)
                .await;
            soft(wanted, "category.modelPages")
                .into_iter()
                .map(|p| json!({ "slug": p.slug, "name": p.name }))
                .collect()
        } else {
            Vec::new()
        };
        let counts = if goods {
            subcat_counts(db, scope, cat_id)
                .await
                .unwrap_or_else(|error| {
                    tracing::error!(?error, op = "category.subcatTabs", "left out of the page");
                    serde_json::Map::new()
                })
        } else {
            serde_json::Map::new()
        };
        let empty = stale_below_floor(
            departures,
            text_is(Column::CategoryId, cat_id),
            live,
            MIN_CATEGORY_LISTINGS,
            now.millis(),
            teachers,
        )
        .await
        .map_err(read_failed)?;
        Ok::<_, ApiError>((price_pages, counts, empty))
    };
    // Four lanes (decision 5).
    let (grid, places, words, extras) = tokio::join!(grid, places, words, extras);
    let listings = grid?;
    let (other_categories, district_chips, city_chips, job_cities) = places?;
    let (paid_jobs, teaching_jobs, more_teachers, linked_count, top_subcategories) = words?;
    let (price_pages, subcat_counts, empty_for_window) = extras?;
    let linked_count: i64 = linked_count;
    Ok(CategoryOutcome::Page(Box::new(CategoryPage {
        category: CategoryHead {
            id: cat.id,
            slug: cat.slug,
            name: cat.name,
            name_vi: cat.name_vi,
            icon: cat.icon,
            color: cat.color,
            description: cat.description,
        },
        live,
        page: q.page,
        last_page,
        grid_total,
        empty_for_window,
        linked_count,
        top_subcategories,
        rentals,
        listings,
        other_categories,
        district_chips,
        city_chips,
        job_cities,
        paid_jobs,
        teaching_jobs,
        more_teachers,
        subcat_counts,
        price_pages,
    })))
}

/// The database tests write one database: one at a time.
#[cfg(test)]
static DATABASE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Expected values come from the TypeScript pages run over the same rows (`w/gap-pages-1/oracle`). The database tests
/// need `ENO_FLEET_DB`, the URL `fleetdb` prints.
#[cfg(test)]
mod tests {
    use super::*;
    use eno_base::edition::{Edition, EditionConfig};
    use serde_json::json;

    const SEED: &str = include_str!("../tests/fixtures/gap-pages-1.sql");
    const EXPECTED: &str = include_str!("../tests/fixtures/gap-pages-1.json");

    type Outcome = Result<(), Box<dyn std::error::Error>>;

    /// The value as `JSON.stringify` writes it, read back.
    fn js<T: Serialize + ?Sized>(value: &T) -> Result<Value, serde_json::Error> {
        js_compat::json::parse(&js_compat::json::stringify(value)?)
    }

    fn api(error: ApiError) -> String {
        format!("{error:?}")
    }

    fn expected() -> Result<Value, serde_json::Error> {
        js_compat::json::parse(EXPECTED)
    }

    async fn seed(db: &Db) -> Result<(), DbError> {
        script(db, SEED).await
    }

    async fn script(db: &Db, sql: &'static str) -> Result<(), DbError> {
        db.transaction(move |tx| {
            Box::pin(async move {
                sqlx::raw_sql(sql).execute(&mut **tx).await?;
                Ok(())
            })
        })
        .await
    }

    fn texts(value: &Value) -> Vec<String> {
        value
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect()
    }

    #[test]
    fn handle_candidates_match_the_page() -> Outcome {
        for case in expected()?["handles"].as_array().ok_or("handles")? {
            let raw = case["raw"].as_str().ok_or("raw")?;
            assert_eq!(js(&handle_candidate(raw))?, case["candidate"], "{raw}");
        }
        Ok(())
    }

    #[test]
    fn words_of_the_address_bar() {
        assert_eq!(CountName::parse("users7d"), Some(CountName::Users7d));
        assert_eq!(CountName::parse("Users"), None);
        assert_eq!(CountName::parse("constructor"), None);
        assert_eq!(SchoolsTab::pick(Some("proofs")), SchoolsTab::Proofs);
        assert_eq!(SchoolsTab::pick(Some("x")), SchoolsTab::Reviews);
        assert_eq!(SchoolsTab::pick(None), SchoolsTab::Reviews);
        assert!(no_such_id("a\0"));
    }

    #[test]
    fn a_report_prints_none_of_its_values() -> Outcome {
        let at = DbTime::from_millis(0).ok_or("time")?;
        let secret = || Some("secret".to_owned());
        let row = CaseRow {
            id: "secret".to_owned(),
            reason: "secret".to_owned(),
            detail: secret(),
            severity: secret(),
            status: "secret".to_owned(),
            withdrawn: false,
            appealed: false,
            created_at: at,
            evidence_until: None,
            resolved_by: secret(),
            resolved_at: None,
            decision_note: secret(),
            internal_note: secret(),
            listing_id: secret(),
            prior_confirmed: 0,
            ai: Some(Analysis {
                value: json!({ "summary": "secret" }),
                analyzed_at: at,
            }),
        };
        assert_eq!(format!("{:?}", row.ai), "Some(Analysis)");
        assert_eq!(format!("{row:?}"), "CaseRow");
        Ok(())
    }

    async fn database() -> Result<Db, Box<dyn std::error::Error>> {
        let url = std::env::var("ENO_FLEET_DB")?;
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not a throwaway database"
        );
        let config = eno_db::DbConfig::new(&url)?.role_check(eno_db::RoleCheck::Off);
        let db = Db::connect(&config).await?;
        seed(&db).await?;
        Ok(db)
    }

    /// The edition the pages were recorded with.
    fn edition(db: &Db, desk: &str) -> EditionScope {
        let config = EditionConfig {
            edition: Edition::Marketplace,
            hidden_desk_emails: vec![desk.to_owned()],
            allowed_emails: Vec::new(),
            visa_emails: Vec::new(),
            trip_emails: Vec::new(),
        };
        EditionScope::new(db.clone(), &config)
    }

    /// Changes the tables, reads, and undoes the change before anything can fail.
    async fn while_broken<T>(
        db: &Db,
        change: &'static str,
        undo: &'static str,
        read: impl Future<Output = T>,
    ) -> Result<T, DbError> {
        script(db, change).await?;
        let read = read.await;
        script(db, undo).await?;
        Ok(read)
    }

    #[tokio::test]
    #[ignore = "needs a throwaway database"]
    async fn a_handle_answers_as_its_page() -> Outcome {
        let _alone = DATABASE.lock().await;
        let db = database().await?;
        let scope = edition(&db, "hidden@example.com");
        let want = expected()?;
        let mut kinds = [0; 4];
        for case in want["handles"].as_array().ok_or("handles")? {
            let raw = case["raw"].as_str().ok_or("raw")?;
            let page = &case["page"];
            // The route sends `@name` on to `name` before it asks.
            if page == "redirect" {
                continue;
            }
            let got = page_handle(&db, &scope, raw).await.map_err(api)?;
            let Some(got) = got else {
                assert_eq!(page, &Value::Null, "{raw}");
                kinds[0] += 1;
                continue;
            };
            let got = js(&got)?;
            assert_eq!(got["handle"], case["candidate"], "{raw}");
            if page["shop"].is_null() {
                assert_eq!(got["person"]["displayName"], page["person"], "{raw}");
                assert_eq!(got["seller"], Value::Null, "{raw}");
                assert_eq!(got["ownHandle"], json!(false), "{raw}");
                assert_eq!(got["servesShop"], json!(false), "{raw}");
                kinds[1] += 1;
                continue;
            }
            assert_eq!(got["seller"]["id"], page["shop"], "{raw}");
            assert_eq!(got["person"], Value::Null, "{raw}");
            assert_eq!(got["servesShop"], page["whole"], "{raw}");
            assert_eq!(
                got["ownHandle"],
                json!(!case["row"]["seller"].is_null()),
                "{raw}"
            );
            kinds[if page["whole"] == true { 2 } else { 3 }] += 1;
        }
        assert!(kinds.iter().all(|n| *n > 0), "{kinds:?}");
        // The same shop when no desk is hidden: only the edition keeps it back.
        let open = edition(&db, "nobody@example.com");
        for raw in ["hidden_shop", "hidden_owner"] {
            assert!(
                page_handle(&db, &open, raw).await.map_err(api)?.is_some(),
                "{raw}"
            );
        }
        // A shop with nothing to see is gone; one public listing brings it back, sold too.
        for (status, there) in [("hidden", false), ("sold", true)] {
            sqlx::query(
                r#"UPDATE "Listing" SET "status" = $1, "verified" = true WHERE "id" = 'l10'"#,
            )
            .bind(status)
            .execute(db.one_write())
            .await?;
            let page = page_handle(&db, &scope, "gone_shop").await.map_err(api)?;
            assert_eq!(page.is_some(), there, "{status}");
        }
        Ok(())
    }

    /// The links of the page's wall.
    fn wall(page: &BrandsPage) -> Value {
        page.brands
            .iter()
            .map(|b| {
                let category = b.category.as_ref().map(|c| format!("category={c}&"));
                format!("/?{}brand={}", category.unwrap_or_default(), b.slug)
            })
            .collect()
    }

    #[tokio::test]
    #[ignore = "needs a throwaway database"]
    async fn the_brands_page_with_and_without_what_stands_beside_its_wall() -> Outcome {
        let _alone = DATABASE.lock().await;
        let db = database().await?;
        let scope = edition(&db, "hidden@example.com");
        let want = expected()?;
        let phones = want["phonesSql"].as_str().ok_or("phonesSql")?.to_owned();
        db.transaction(move |tx| {
            Box::pin(async move {
                sqlx::raw_sql(sqlx::AssertSqlSafe(phones))
                    .execute(&mut **tx)
                    .await?;
                Ok::<_, DbError>(())
            })
        })
        .await?;
        let live: Arc<HashMap<String, i64>> = Arc::new(
            want["brandsLive"]
                .as_object()
                .ok_or("brandsLive")?
                .iter()
                .filter_map(|(slug, n)| Some((slug.clone(), n.as_i64()?)))
                .collect(),
        );
        // New each time: the price pages are kept for an hour.
        let read = async || {
            let models = ModelPages::new(db.clone(), scope.clone());
            let live = Arc::clone(&live);
            page_brands(&db, &scope, &models, async { Ok(live) }).await
        };
        let same = |page: BrandsPage, name: &str| {
            assert_eq!(wall(&page), want[name]["links"], "{name}");
            assert_eq!(json!(page.model_pages), want[name]["pages"], "{name}");
        };
        let page = read().await.map_err(api)?;
        for brand in &page.brands {
            assert_eq!(Some(&brand.count), live.get(&brand.slug));
        }
        assert!(!page.model_pages.is_empty());
        same(page, "brandsPage");
        for (name, change, undo) in [
            (
                "brandsBare",
                r#"ALTER TABLE "Category" RENAME COLUMN "slug" TO "slugGone""#,
                r#"ALTER TABLE "Category" RENAME COLUMN "slugGone" TO "slug""#,
            ),
            (
                "brandsWithoutModels",
                r#"ALTER TABLE "Listing" RENAME COLUMN "model" TO "modelGone""#,
                r#"ALTER TABLE "Listing" RENAME COLUMN "modelGone" TO "model""#,
            ),
        ] {
            let page = while_broken(&db, change, undo, read()).await?;
            same(page.map_err(api)?, name);
        }
        // Without the counts there is no page, but for a table that is not there yet.
        let models = ModelPages::new(db.clone(), scope.clone());
        let lost = async { Err(Error::Db(DbError::from(sqlx::Error::PoolTimedOut))) };
        assert!(page_brands(&db, &scope, &models, lost).await.is_err());
        let no_table = while_broken(
            &db,
            r#"ALTER TABLE "Brand" RENAME TO "BrandGone""#,
            r#"ALTER TABLE "BrandGone" RENAME TO "Brand""#,
            read(),
        );
        assert!(no_table.await?.map_err(api)?.brands.is_empty());
        Ok(())
    }

    const CARDS: [(&str, CountName); 9] = [
        ("Identity checks waiting", CountName::Identity),
        ("Business verifications waiting", CountName::Business),
        ("Open reports", CountName::Reports),
        ("Accounts under enforcement", CountName::Enforcement),
        ("Listings awaiting review", CountName::AwaitingListings),
        ("Support messages waiting", CountName::SupportUnread),
        ("New partner shops", CountName::NewPartners),
        ("New listings", CountName::Listings7d),
        ("Accounts in total", CountName::Users),
    ];

    #[tokio::test]
    #[ignore = "needs a throwaway database"]
    async fn counts_and_which_of_them_may_fail() -> Outcome {
        let _alone = DATABASE.lock().await;
        let db = database().await?;
        let scope = edition(&db, "hidden@example.com");
        let want = expected()?;
        let now = DbTime::now();
        let names = CARDS.map(|(_, name)| name);
        // A name asked for twice is answered once.
        let asked: Vec<CountName> = names.into_iter().chain(names).collect();
        let got = admin_counts(&db, &scope, &asked, now, None)
            .await
            .map_err(api)?;
        assert_eq!(got.counts.len(), CARDS.len());
        for ((name, value), (label, expected)) in got.counts.iter().zip(CARDS) {
            assert_eq!(*name, expected);
            let CountValue::Number(n) = value else {
                return Err(label.into());
            };
            assert_eq!(json!(n), want["counts"][label], "{label}");
        }
        let loads = Some(PageLoads { phone: 3, other: 4 });
        let got = admin_counts(&db, &scope, &[CountName::PageLoads], now, loads)
            .await
            .map_err(api)?;
        assert!(
            matches!(got.counts[..], [(CountName::PageLoads, CountValue::PageLoads(l))] if l == loads)
        );

        let one = async |name| {
            let counts = admin_counts(&db, &scope, &[name], now, None)
                .await
                .ok()?
                .counts;
            counts.into_iter().next().map(|(_, value)| value)
        };
        for (key, name, change, undo) in [
            (
                "supportUnread",
                CountName::SupportUnread,
                r#"ALTER TABLE "Conversation" RENAME COLUMN "sellerUnread" TO "gone""#,
                r#"ALTER TABLE "Conversation" RENAME COLUMN "gone" TO "sellerUnread""#,
            ),
            (
                "newPartners",
                CountName::NewPartners,
                r#"ALTER TABLE "Feedback" RENAME TO "FeedbackGone""#,
                r#"ALTER TABLE "FeedbackGone" RENAME TO "Feedback""#,
            ),
            (
                "reports",
                CountName::Reports,
                r#"ALTER TABLE "Report" RENAME TO "ReportGone""#,
                r#"ALTER TABLE "ReportGone" RENAME TO "Report""#,
            ),
        ] {
            let got = match while_broken(&db, change, undo, one(name)).await? {
                None => json!("fails"),
                Some(CountValue::Number(None)) => json!("—"),
                Some(CountValue::Number(Some(n))) => json!(n),
                Some(_) => return Err(key.into()),
            };
            assert_eq!(got, want["countsFailing"][key], "{key}");
        }
        // No desk resolves: nothing about listings is counted, the rest is.
        let nobody = edition(&db, "nobody@example.com");
        for (name, there) in [
            (CountName::AwaitingListings, false),
            (CountName::Listings7d, false),
            (CountName::Users, true),
        ] {
            let got = admin_counts(&db, &nobody, &[name], now, None).await;
            assert_eq!(got.is_ok(), there, "{name:?}");
        }
        Ok(())
    }

    #[tokio::test]
    #[ignore = "needs a throwaway database"]
    async fn a_conversation_has_its_kind() -> Outcome {
        let _alone = DATABASE.lock().await;
        let db = database().await?;
        let want = expected()?;
        let config = Config::new(Vec::new());
        for (id, thread) in want["conversations"].as_object().ok_or("conversations")? {
            let got = admin_conversation(&db, &config, id).await.map_err(api)?;
            assert_eq!(&js(&got)?, thread, "{id}");
        }
        let got = admin_conversation(&db, &config, "a\0").await.map_err(api)?;
        assert!(got.is_none());
        // The desk of the trips owns the listing `l1` when its service is on.
        script(
            &db,
            r#"UPDATE "Profile" SET "email" = 'trips@example.com' WHERE "id" = '00000000-0000-0000-0000-000000000005';
               UPDATE "Listing" SET "externalId" = 'trip-assistance-anchor' WHERE "id" = 'l1'"#,
        )
        .await?;
        let on = Config::new([
            ("ITINERARY_THREADS_ENABLED".to_owned(), "true".to_owned()),
            (
                "TRIP_DESK_OWNER_EMAIL".to_owned(),
                "trips@example.com".to_owned(),
            ),
        ]);
        for (config, kind) in [(&on, "itinerary"), (&config, "listing")] {
            let got = admin_conversation(&db, config, "o1").await.map_err(api)?;
            assert_eq!(got.map(|t| t.kind), Some(kind));
        }
        Ok(())
    }

    /// The parts of other units: who reported whom, and the licence queue.
    #[tokio::test]
    #[ignore = "needs a throwaway database"]
    async fn a_dispute_and_the_licence_count() -> Outcome {
        let _alone = DATABASE.lock().await;
        let db = database().await?;
        let want = expected()?;
        let now = DbTime::now();
        let item = TimelineItem {
            id: "one".to_owned(),
            kind: eno_trust::dispute::ItemKind::Message,
            role: eno_trust::dispute::SenderRole::Reporter,
            body: "b".to_owned(),
            about: None,
            images: Vec::new(),
            at: now,
        };
        for (id, data) in want["disputes"].as_object().ok_or("disputes")? {
            let evidence = async { Ok(vec![item.clone()]) };
            let got = admin_dispute(&db, id, now, evidence)
                .await
                .map_err(api)?
                .ok_or("dispute")?;
            assert_eq!(json!(got.row.id), data["id"]);
            assert_eq!(js(&got.stage)?, data["stage"], "{id}");
            assert_eq!(json!(got.row.prior_confirmed), data["priorConfirmed"]);
            assert_eq!(json!(got.conversation_id), data["conversationId"], "{id}");
            let reporter = got.reporter.map(|r| {
                json!({ "name": r.name, "email": r.email, "trustScore": r.trust_score, "strikes": r.strikes, "sellerId": r.seller_id })
            });
            assert_eq!(json!(reporter), data["reporter"], "{id}");
            let target = got.target.ok_or("target")?;
            let expected = &data["target"];
            assert_eq!(json!(target.name), expected["name"], "{id}");
            assert_eq!(json!(target.trust_score), expected["trustScore"], "{id}");
            assert_eq!(json!(target.trust_tier), expected["trustTier"], "{id}");
            assert_eq!(json!(target.seller_id), expected["sellerId"], "{id}");
            assert_eq!(json!(target.profile_id), expected["profileId"], "{id}");
            assert_eq!(json!(target.is_guest), expected["isGuest"], "{id}");
            let listing = target.listing.map(|l| l.id);
            assert_eq!(json!(listing), expected["listing"]["id"], "{id}");
            assert_eq!(got.timeline.len(), 1);
            assert_eq!(got.timeline[0].id, "one");
        }
        let none = async || Ok(Vec::new());
        for id in ["none", "a\0"] {
            let got = admin_dispute(&db, id, now, none()).await.map_err(api)?;
            assert!(got.is_none(), "{id:?}");
        }
        let lost = async { Err(DbError::from(sqlx::Error::PoolTimedOut)) };
        assert!(admin_dispute(&db, "r1", now, lost).await.is_err());

        let scope = edition(&db, "hidden@example.com");
        let got = admin_counts(&db, &scope, &[CountName::Licence], now, None)
            .await
            .map_err(api)?;
        let [(CountName::Licence, CountValue::Licence(Some(queue)))] = &got.counts[..] else {
            return Err("licence".into());
        };
        let waiting = format!("waiting: {},", want["counts"]["Licence checks waiting"]);
        assert!(format!("{queue:?}").contains(&waiting), "{queue:?}");
        Ok(())
    }

    #[tokio::test]
    #[ignore = "needs a throwaway database"]
    async fn reads_and_the_one_write_match_the_pages() -> Outcome {
        let _alone = DATABASE.lock().await;
        let db = database().await?;
        let want = expected()?;

        assert_eq!(
            js(&admin_partner_leads(&db).await.map_err(api)?)?,
            want["partners"]
        );

        for (id, thread) in want["conversations"].as_object().ok_or("conversations")? {
            assert_eq!(&js(&thread_row(&db, id).await?)?, thread, "{id}");
        }

        let hidden = Some(vec!["sdesk".to_owned()]);
        let scope: ScopeBinds = (None, hidden, Some("ct".to_owned()));
        let since = DbTime::from_millis(DbTime::now().millis() - 7 * DAY_MS).ok_or("time")?;
        for (label, name) in [
            ("Identity checks waiting", CountName::Identity),
            ("Business verifications waiting", CountName::Business),
            ("Open reports", CountName::Reports),
            ("Accounts under enforcement", CountName::Enforcement),
            ("Listings awaiting review", CountName::AwaitingListings),
            ("Support messages waiting", CountName::SupportUnread),
            ("New partner shops", CountName::NewPartners),
        ] {
            let got = count(&db, name, &scope, since).await?;
            assert_eq!(json!(got), want["counts"][label], "{label}");
        }
        // Not drawn as cards: counted by hand from the seed.
        for (name, n) in [
            (CountName::Appeals, 1),
            (CountName::Users, 8),
            (CountName::Users7d, 1),
            (CountName::Listings7d, 4),
        ] {
            assert_eq!(count(&db, name, &scope, since).await?, n, "{name:?}");
        }

        let live: HashMap<String, i64> = want["live"]
            .as_object()
            .ok_or("live")?
            .iter()
            .filter_map(|(slug, n)| Some((slug.clone(), n.as_i64()?)))
            .collect();
        let mut brands = listed(&db, &live).await?;
        let slugs: Vec<String> = brands.iter().map(|b| b.slug.clone()).collect();
        let mut categories = dominant_categories(&db, &scope, &slugs).await?;
        for brand in &mut brands {
            brand.category = categories.remove(&brand.slug);
        }
        assert_eq!(js(&brands)?, want["brands"]);
        // A tie, where TypeScript takes the database's first group: the lower category id wins here.
        sqlx::query(r#"DELETE FROM "Listing" WHERE "id" = 'l13'"#)
            .execute(db.one_write())
            .await?;
        let tie = dominant_categories(&db, &scope, &["anh".to_owned()]).await?;
        assert_eq!(tie.get("anh").map(String::as_str), Some("electronics"));
        seed(&db).await?;

        for case in want["handles"].as_array().ok_or("handles")? {
            if case["shape"] != json!(true) {
                continue;
            }
            let key = case["candidate"].as_str().ok_or("candidate")?;
            let row = handle_row(&db, key).await?;
            let expected = &case["row"];
            let Some(row) = row else {
                assert_eq!(expected, &Value::Null, "{key}");
                continue;
            };
            assert_eq!(json!(row.handle), expected["handle"]);
            assert_eq!(js(&row.own.map(|s| s.0))?, expected["seller"], "{key}");
            assert_eq!(
                js(&row.of_profile.map(|s| s.0))?,
                expected["profile"]["seller"],
                "{key}"
            );
            let person = js(&row.person)?;
            for field in ["displayName", "avatarUrl", "avatarColor", "createdAt"] {
                assert_eq!(person[field], expected["profile"][field], "{key} {field}");
            }
            assert_eq!(
                json!(is_brand_slug(&db, key).await?),
                case["brand"],
                "{key}"
            );
        }

        for (id, data) in want["disputes"].as_object().ok_or("disputes")? {
            let (row, _) = case_row(&db, id).await?.ok_or("report")?;
            let got = js(&row)?;
            for (field, value) in got.as_object().ok_or("row")? {
                if field != "ai" {
                    assert_eq!(value, &data[field], "{id} {field}");
                }
            }
            // The page's own spread of the two parts.
            let ai = row.ai.map(|a| {
                let mut spread = a.value.as_object().cloned().unwrap_or_default();
                spread.insert("analyzedAt".to_owned(), json!(a.analyzed_at));
                Value::Object(spread)
            });
            assert_eq!(js(&ai)?, data["ai"], "{id} ai");
        }
        assert!(case_row(&db, "none").await?.is_none());

        let now = DbTime::now();
        for (tab, expected) in want["schools"].as_object().ok_or("schools")? {
            let tab_name = tab.as_str();
            let got = if tab_name == "directory" {
                let counts = school_counts(&db, now).await?;
                let (schools, awards) = directory_tab(&db, 2026).await?;
                assert_eq!(js(&awards)?, expected["awards"]);
                json!({ "counts": js(&counts)?, "schools": js(&schools)? })
            } else {
                js(&admin_schools(&db, SchoolsTab::pick(Some(tab_name)), now)
                    .await
                    .map_err(api)?)?
            };
            assert_eq!(got["counts"], expected["counts"], "{tab} counts");
            let list = if tab_name == "directory" {
                "schools"
            } else {
                tab_name
            };
            assert_eq!(got[list], expected["data"], "{tab}");
        }
        let (_, awards) = directory_tab(&db, 2029).await?;
        assert_eq!(js(&awards)?, want["awardsLater"]);

        let inbox = texts(&want["deskIds"]["inbox"]);
        let sent = texts(&want["deskIds"]["sent"]);
        for tab in [DeskList::Inbox, DeskList::Sent] {
            let ids = desk_thread_ids(&db, SUPPORT_SELLER_ID, tab).await?;
            let expected = if tab == DeskList::Sent { &sent } else { &inbox };
            assert_eq!(&ids, expected);
        }
        for case in want["support"].as_array().ok_or("support")? {
            seed(&db).await?;
            let tab = if case["tab"] == "sent" {
                DeskList::Sent
            } else {
                DeskList::Inbox
            };
            let at = format!("{} {}", case["tab"], case["t"]);
            let list = support_list(&db, tab, case["t"].as_str())
                .await
                .map_err(api)?;
            assert_eq!(js(&list.counts)?, case["counts"], "{at}");
            assert_eq!(js(&list.rows)?, case["rows"], "{at}");
            assert_eq!(js(&list.open)?, case["open"], "{at}");
            let messages = match &list.open {
                Some(open) => support_open(&db, &open.id)
                    .await
                    .map_err(api)?
                    .map(|o| o.messages)
                    .unwrap_or_default(),
                None => Vec::new(),
            };
            assert_eq!(js(&messages)?, case["messages"], "{at}");
            let left: Vec<(String, i32)> =
                sqlx::query_as(r#"SELECT "id", "sellerUnread" FROM "Conversation""#)
                    .fetch_all(&db)
                    .await?;
            for (id, unread) in left {
                assert_eq!(json!(unread), case["left"][&id], "{at} {id}");
            }
        }

        // Prisma's P2021 is a missing table only: a missing column fails the page. Both are undone before the check.
        let mut answers = Vec::new();
        for (change, undo) in [
            (
                r#"ALTER TABLE "Brand" RENAME COLUMN "iconSlug" TO "iconSlugGone""#,
                r#"ALTER TABLE "Brand" RENAME COLUMN "iconSlugGone" TO "iconSlug""#,
            ),
            (
                r#"ALTER TABLE "Brand" RENAME TO "BrandGone""#,
                r#"ALTER TABLE "BrandGone" RENAME TO "Brand""#,
            ),
        ] {
            script(&db, change).await?;
            let read = listed(&db, &live).await;
            script(&db, undo).await?;
            let error = DbError::from(read.err().ok_or("the read must fail")?);
            answers.push((error.sqlstate(), or_no_table(error).map(|b| b.len()).ok()));
        }
        assert_eq!(
            answers,
            [
                (Some("42703".to_owned()), None),
                (Some("42P01".to_owned()), Some(0)),
            ]
        );

        seed(&db).await?;
        // Another seller's thread neither opens nor is cleared.
        assert!(support_open(&db, "o1").await.map_err(api)?.is_none());
        assert!(support_open(&db, "a\0").await.map_err(api)?.is_none());
        // One message arrived after the read of 2: it stays unread.
        assert_eq!(clear_unread(&db, "d1".to_owned(), 2).await?, 2);
        // Two staff who both saw 3: the second finds 1, then nothing.
        assert_eq!(clear_unread(&db, "d1".to_owned(), 3).await?, 1);
        assert_eq!(clear_unread(&db, "d1".to_owned(), 3).await?, 0);
        Ok(())
    }
}

#[cfg(test)]
#[path = "page_reads_feed_tests.rs"]
mod feed_tests;
