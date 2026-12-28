//! `src/lib/core/dashboard.ts`; unit `area:dashboard#1`, note `area-dashboard-1.md`.
//!
//! What the owner of an account sees of it. ⛔ For the owner alone: it holds the legal name and the tax code, which
//! no public answer may show.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::{
    listing_removed::LISTING_REMOVED,
    stale::{in_availability_review, is_stale, listed_at},
    tax_lookup::{TaxFacts, TaxVerdict, tax_verdict},
    types::SerializedListing,
};
use eno_core::{
    cx::{Cx, Error},
    edition_scope::RequestMemo,
};
use eno_db::{Db, DbError, DbTime};
use eno_listings::serialize::{LISTING_COLUMNS, LISTING_FROM, ListingRow, serialize_listing};
use eno_session::admin::Profile;
use eno_trust::unread::conversation_unread;
use serde::Serialize;
use sqlx::QueryBuilder;

/// The account without its listings: what the rail of every page reads.
#[derive(Clone, Serialize)]
pub struct DashSummary {
    pub tier: Tier,
    pub profile: ProfileFields,
    /// None: no shop.
    pub seller: Option<SellerFields>,
}

/// The same, with every listing and the numbers counted from them. It can be large.
#[derive(Clone, Serialize)]
pub struct DashFull {
    #[serde(flatten)]
    pub summary: DashSummary,
    pub stats: Stats,
    pub listings: Vec<SerializedListing>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Tier {
    Business,
    Individual,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileFields {
    pub display_name: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub avatar_url: Option<String>,
    pub avatar_color: String,
    pub business_name: Option<String>,
    pub trust_score: i32,
    pub trust_tier: String,
    pub availability_skips: i32,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SellerFields {
    pub id: String,
    pub name: String,
    pub handle: Option<String>,
    pub verified_seller: bool,
    /// As stored: only a partner may sign in with a password, and the settings ask this.
    pub official_partner: bool,
    pub trust_score: i32,
    pub trust_tier: String,
    pub response_rate: i32,
    pub bio: Option<String>,
    pub location: Option<String>,
    pub phone: Option<String>,
    pub avatar_url: Option<String>,
    pub banner_url: Option<String>,
    pub legal_name: Option<String>,
    pub legal_address: Option<String>,
    /// Whether one is on file. ⛔ Never the number: the browser keeps this answer.
    pub has_id_number: bool,
    pub tax_code: Option<String>,
    /// Worked out at each reading, so that a corrected legal name counts at once.
    pub tax_verdict: TaxVerdict,
    pub tax_registered_name: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stats {
    pub total_views: i64,
    pub total_leads: i64,
    pub active_count: usize,
    pub sold_count: usize,
    pub hidden_count: usize,
    /// On the site, but not passed by the check.
    pub held_count: usize,
    /// Active, and nobody has said for three days that it is still there.
    pub stale_count: usize,
    pub saves: i64,
    /// The number on the badge of the messages.
    pub unread_messages: i64,
}

/// They name a person: not for a log.
macro_rules! debug_prints_nothing {
    ($($name:ident),*) => {$(
        impl std::fmt::Debug for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.debug_struct(stringify!($name)).finish_non_exhaustive()
            }
        }
    )*};
}
debug_prints_nothing!(DashSummary, DashFull, ProfileFields, SellerFields);

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct SellerRow {
    id: String,
    name: String,
    handle: Option<String>,
    verified_seller: bool,
    official_partner: bool,
    trust_score: i32,
    trust_tier: String,
    response_rate: i32,
    bio: Option<String>,
    location: Option<String>,
    phone: Option<String>,
    avatar_url: Option<String>,
    banner_url: Option<String>,
    legal_name: Option<String>,
    legal_address: Option<String>,
    id_number: Option<String>,
    tax_code: Option<String>,
    tax_checked_at: Option<DbTime>,
    tax_registered_name: Option<String>,
    tax_active: Option<bool>,
}

/// `?view=summary`
///
/// # Errors
/// The database's.
pub async fn dashboard_summary_core(db: &Db, p: &Profile) -> Result<DashSummary, DbError> {
    let seller = seller_of(db, p).await?;
    Ok(summary(p, seller, DbTime::now()))
}

/// `include_support_desk`: the caller is an admin, whose badge counts the threads of the support desk too.
///
/// # Errors
/// The database's, and a listing whose pictures are no list.
pub async fn dashboard_stats_core(
    ctx: &Cx,
    memo: Option<&RequestMemo>,
    p: &Profile,
    include_support_desk: bool,
) -> Result<DashFull, Error> {
    let seller = seller_of(&ctx.db, p).await?;
    let rows = match &seller {
        Some(seller) => listings_of(&ctx.db, &seller.id).await?,
        None => Vec::new(),
    };
    let unread = conversation_unread(ctx, memo, p.id, include_support_desk)
        .await
        .map_err(other)?;
    let now = DbTime::now();
    let listings: Result<Vec<_>, _> = rows.iter().map(|l| serialize_listing(l, now)).collect();
    Ok(DashFull {
        summary: summary(p, seller, now),
        stats: stats(&rows, unread, now),
        listings: listings.map_err(other)?,
    })
}

fn other(error: impl std::fmt::Display) -> Error {
    Error::Other(error.to_string())
}

async fn seller_of(db: &Db, p: &Profile) -> Result<Option<SellerRow>, DbError> {
    Ok(sqlx::query_as(
        r#"SELECT s.id, s.name, h.handle, s."verifiedSeller", s."officialPartner", s."trustScore", s."trustTier", s."responseRate", s.bio,
             s.location, s.phone, s."avatarUrl", s."bannerUrl", s."legalName", s."legalAddress", s."idNumber", s."taxCode", s."taxCheckedAt",
             s."taxRegisteredName", s."taxActive"
           FROM "Seller" s LEFT JOIN "Handle" h ON h."sellerId" = s.id WHERE s."ownerId" = $1"#,
    )
    .bind(p.id)
    .fetch_optional(db)
    .await?)
}

/// Every listing but the removed ones, the newest first.
async fn listings_of(db: &Db, seller: &str) -> Result<Vec<ListingRow>, DbError> {
    let mut q = QueryBuilder::new(format!(
        r#"SELECT {LISTING_COLUMNS} FROM {LISTING_FROM} WHERE l."sellerId" = "#
    ));
    q.push_bind(seller).push(" AND l.status <> ");
    q.push_bind(LISTING_REMOVED)
        .push(r#" ORDER BY l."postedAt" DESC, l.id"#);
    let mut rows: Vec<ListingRow> = q.build_query_as().fetch_all(db).await?;
    for row in &mut rows {
        // TypeScript does not read the owner here, so no listing says that the shop is a business.
        row.owner = None;
    }
    Ok(rows)
}

fn stats(rows: &[ListingRow], unread_messages: i64, now: DbTime) -> Stats {
    let count = |wanted: &dyn Fn(&ListingRow) -> bool| rows.iter().filter(|l| wanted(l)).count();
    let sum = |of: fn(&ListingRow) -> i32| rows.iter().map(|l| i64::from(of(l))).sum();
    let active = |l: &ListingRow| l.status == "active";
    let stale = |l: &ListingRow| {
        let listed = listed_at(l.posted_at, Some(l.created_at), Some(&l.listing_type));
        let confirmed = l.availability_confirmed_at.map(DbTime::millis);
        in_availability_review(Some(&l.listing_type))
            && is_stale(confirmed, listed.millis(), now.millis())
    };
    Stats {
        total_views: sum(|l| l.views),
        total_leads: sum(|l| l.contact_count),
        active_count: count(&active),
        sold_count: count(&|l| l.status == "sold"),
        hidden_count: count(&|l| l.status == "hidden"),
        held_count: count(&|l| active(l) && !l.verified),
        stale_count: count(&|l| active(l) && stale(l)),
        saves: sum(|l| l.saved_count),
        unread_messages,
    }
}

fn summary(p: &Profile, seller: Option<SellerRow>, now: DbTime) -> DashSummary {
    let business = p.account_type.as_deref() == Some("business");
    DashSummary {
        tier: if business {
            Tier::Business
        } else {
            Tier::Individual
        },
        profile: ProfileFields {
            display_name: p.display_name.clone(),
            email: p.email.clone(),
            phone: p.phone.clone(),
            avatar_url: p.avatar_url.clone(),
            avatar_color: p.avatar_color.clone(),
            business_name: p.business_name.clone(),
            trust_score: p.trust_score,
            trust_tier: p.trust_tier.clone(),
            availability_skips: p.availability_skips,
        },
        seller: seller.map(|seller| seller_fields(seller, now)),
    }
}

#[allow(clippy::cast_precision_loss)]
fn seller_fields(s: SellerRow, now: DbTime) -> SellerFields {
    let facts = TaxFacts {
        tax_code: s.tax_code.as_deref(),
        checked_at_ms: s.tax_checked_at.map(|at| at.millis() as f64),
        registered_name: s.tax_registered_name.as_deref(),
        active: s.tax_active,
        legal_name: s.legal_name.as_deref(),
        name: &s.name,
    };
    let tax_verdict = tax_verdict(&facts, now.millis() as f64);
    SellerFields {
        id: s.id,
        name: s.name,
        handle: s.handle,
        verified_seller: s.verified_seller,
        official_partner: s.official_partner,
        trust_score: s.trust_score,
        trust_tier: s.trust_tier,
        response_rate: s.response_rate,
        bio: s.bio,
        location: s.location,
        phone: s.phone,
        avatar_url: s.avatar_url,
        banner_url: s.banner_url,
        legal_name: s.legal_name,
        legal_address: s.legal_address,
        has_id_number: s.id_number.is_some_and(|number| !number.is_empty()),
        tax_code: s.tax_code,
        tax_verdict,
        tax_registered_name: s.tax_registered_name,
    }
}
