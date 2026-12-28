//! `src/app/api/listings/resolve-seller.ts`; unit `shared:app/api/listings#2`, note `shared-app_api_listings-2.md`.
//!
//! The storefront a signed-in poster's listing belongs to, with the one-number-one-account claim rules. The guest branch of TypeScript is not
//! here: both callers have refused a request without a session, and Rust asks who the caller is once (decision 2).
//! ⛔ Every new `Seller` gets `initialSellerTrust`: the column's default is the old 100.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use eno_core::cx::Cx;
use eno_db::{Db, DbError, DbTime, cuid, float15};
use eno_session::admin::Caller;
use eno_trust::compliance_seller_publish_gate::{Match, SellerClaimData, claim_guest_storefront};
use eno_trust::trust::{SellerTrust, initial_seller_trust};
use sqlx::{FromRow, Row, postgres::PgRow};
use uuid::Uuid;

/// The name of a storefront whose poster gave none.
const DEFAULT_NAME: &str = "eno.vn seller";

/// Every scalar column of `"Seller"`.
#[derive(Clone)]
pub struct Seller {
    pub id: String,
    pub owner_id: Option<Uuid>,
    pub claimed_at: Option<DbTime>,
    pub avatar_url: Option<String>,
    pub name: String,
    pub avatar_color: String,
    pub rating: f64,
    pub review_count: i32,
    pub verified: bool,
    pub verified_seller: bool,
    pub official_partner: bool,
    pub banner_url: Option<String>,
    pub banner_mobile_url: Option<String>,
    pub affiliate_discount_code: Option<String>,
    pub affiliate_discount_percent: Option<i32>,
    pub trust_score: i32,
    pub trust_tier: String,
    pub member_since: DbTime,
    pub response_rate: i32,
    pub response_time: String,
    pub response_metric_at: Option<DbTime>,
    pub location: Option<String>,
    pub bio: Option<String>,
    pub phone: Option<String>,
    pub legal_name: Option<String>,
    pub legal_address: Option<String>,
    pub id_number: Option<String>,
    pub tax_code: Option<String>,
    pub identity_updated_at: Option<DbTime>,
    pub tax_checked_at: Option<DbTime>,
    pub tax_registered_name: Option<String>,
    pub tax_active: Option<bool>,
    pub verified_identity_hash: Option<String>,
    pub verified_at: Option<DbTime>,
    pub verified_until: Option<DbTime>,
    pub verified_by: Option<String>,
}

/// It holds a person's phone and legal identity: only the id may reach a log.
impl std::fmt::Debug for Seller {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Seller")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl FromRow<'_, PgRow> for Seller {
    fn from_row(row: &PgRow) -> sqlx::Result<Self> {
        Ok(Self {
            id: row.try_get("id")?,
            owner_id: row.try_get("ownerId")?,
            claimed_at: row.try_get("claimedAt")?,
            avatar_url: row.try_get("avatarUrl")?,
            name: row.try_get("name")?,
            avatar_color: row.try_get("avatarColor")?,
            rating: float15(row.try_get("rating")?),
            review_count: row.try_get("reviewCount")?,
            verified: row.try_get("verified")?,
            verified_seller: row.try_get("verifiedSeller")?,
            official_partner: row.try_get("officialPartner")?,
            banner_url: row.try_get("bannerUrl")?,
            banner_mobile_url: row.try_get("bannerMobileUrl")?,
            affiliate_discount_code: row.try_get("affiliateDiscountCode")?,
            affiliate_discount_percent: row.try_get("affiliateDiscountPercent")?,
            trust_score: row.try_get("trustScore")?,
            trust_tier: row.try_get("trustTier")?,
            member_since: row.try_get("memberSince")?,
            response_rate: row.try_get("responseRate")?,
            response_time: row.try_get("responseTime")?,
            response_metric_at: row.try_get("responseMetricAt")?,
            location: row.try_get("location")?,
            bio: row.try_get("bio")?,
            phone: row.try_get("phone")?,
            legal_name: row.try_get("legalName")?,
            legal_address: row.try_get("legalAddress")?,
            id_number: row.try_get("idNumber")?,
            tax_code: row.try_get("taxCode")?,
            identity_updated_at: row.try_get("identityUpdatedAt")?,
            tax_checked_at: row.try_get("taxCheckedAt")?,
            tax_registered_name: row.try_get("taxRegisteredName")?,
            tax_active: row.try_get("taxActive")?,
            verified_identity_hash: row.try_get("verifiedIdentityHash")?,
            verified_at: row.try_get("verifiedAt")?,
            verified_until: row.try_get("verifiedUntil")?,
            verified_by: row.try_get("verifiedBy")?,
        })
    }
}

macro_rules! columns {
    () => {
        r#"id, "ownerId", "claimedAt", "avatarUrl", name, "avatarColor", rating, "reviewCount", verified, "verifiedSeller", "officialPartner",
 "bannerUrl", "bannerMobileUrl", "affiliateDiscountCode", "affiliateDiscountPercent", "trustScore", "trustTier", "memberSince",
 "responseRate", "responseTime", "responseMetricAt", location, bio, phone, "legalName", "legalAddress", "idNumber", "taxCode",
 "identityUpdatedAt", "taxCheckedAt", "taxRegisteredName", "taxActive", "verifiedIdentityHash", "verifiedAt", "verifiedUntil", "verifiedBy""#
    };
}

#[derive(Debug)]
pub enum SellerError {
    /// 409 `{"error":"phone_taken"}`.
    PhoneTaken,
    /// 409 `{"error":"verify_phone_to_claim"}`.
    VerifyPhoneToClaim,
    Db(DbError),
    /// `findUniqueOrThrow` after a claim found no row.
    Gone,
}

impl SellerError {
    /// The code of a 409; `None` is a failure.
    #[must_use]
    pub fn code(&self) -> Option<&'static str> {
        match self {
            Self::PhoneTaken => Some("phone_taken"),
            Self::VerifyPhoneToClaim => Some("verify_phone_to_claim"),
            Self::Db(_) | Self::Gone => None,
        }
    }
}

impl From<DbError> for SellerError {
    fn from(error: DbError) -> Self {
        Self::Db(error)
    }
}

/// What other units' files answer.
trait World {
    async fn phone_taken(&self, phone: &str, me: Uuid) -> Result<bool, DbError>;
    async fn verified_phone(&self) -> Option<String>;
    /// `claimGuestStorefront({ match: { id }, ownerId })`, its `claimed`.
    async fn claim(&self, seller: &str, me: Uuid) -> Result<bool, DbError>;
    async fn trust(&self, me: Uuid) -> Result<SellerTrust, DbError>;
}

struct Service<'a> {
    cx: &'a Cx,
    /// Who is asking, for the one question only the auth server answers.
    caller: &'a Caller,
}

impl World for Service<'_> {
    async fn phone_taken(&self, phone: &str, me: Uuid) -> Result<bool, DbError> {
        eno_core::phone_unique::phone_taken_by_other(&self.cx.db, phone, Some(me)).await
    }

    async fn verified_phone(&self) -> Option<String> {
        self.caller.verified_phone().await
    }

    async fn claim(&self, seller: &str, me: Uuid) -> Result<bool, DbError> {
        let data = SellerClaimData::default();
        let done = claim_guest_storefront(self.cx, Match::Id(seller), me, data, None).await?;
        Ok(done.claimed)
    }

    async fn trust(&self, me: Uuid) -> Result<SellerTrust, DbError> {
        initial_seller_trust(&self.cx.db, Some(me)).await
    }
}

async fn by_owner(db: &Db, me: Uuid) -> Result<Option<Seller>, DbError> {
    const SQL: &str = concat!(
        "SELECT ",
        columns!(),
        r#" FROM "Seller" WHERE "ownerId" = $1"#
    );
    Ok(sqlx::query_as(SQL).bind(me).fetch_optional(db).await?)
}

async fn by_phone(db: &Db, phone: &str) -> Result<Option<Seller>, DbError> {
    const SQL: &str = concat!("SELECT ", columns!(), r#" FROM "Seller" WHERE phone = $1"#);
    Ok(sqlx::query_as(SQL).bind(phone).fetch_optional(db).await?)
}

async fn by_id(db: &Db, id: &str) -> Result<Option<Seller>, DbError> {
    const SQL: &str = concat!("SELECT ", columns!(), r#" FROM "Seller" WHERE id = $1"#);
    Ok(sqlx::query_as(SQL).bind(id).fetch_optional(db).await?)
}

async fn set_phone(db: &Db, id: &str, phone: &str) -> Result<Seller, DbError> {
    const SQL: &str = concat!(
        r#"UPDATE "Seller" SET phone = $1 WHERE id = $2 RETURNING "#,
        columns!()
    );
    Ok(sqlx::query_as(SQL)
        .bind(phone)
        .bind(id)
        .fetch_one(db.one_write())
        .await?)
}

async fn create(
    db: &Db,
    world: &impl World,
    me: Uuid,
    name: &str,
    phone: Option<&str>,
) -> Result<Seller, DbError> {
    const SQL: &str = concat!(
        r#"INSERT INTO "Seller" (id, name, phone, "ownerId", "verifiedSeller", rating, "reviewCount", "responseRate", "trustScore",
 "trustTier", "memberSince") VALUES ($1, $2, $3, $4, false, 0, 0, 100, $5, $6, $7) RETURNING "#,
        columns!()
    );
    let trust = world.trust(me).await?;
    let name = if name.is_empty() { DEFAULT_NAME } else { name };
    Ok(sqlx::query_as(SQL)
        .bind(cuid())
        .bind(name)
        .bind(phone)
        .bind(me)
        .bind(trust.trust_score)
        .bind(trust.trust_tier)
        // Prisma writes `@default(now())` itself, in UTC.
        .bind(DbTime::now())
        .fetch_one(db.one_write())
        .await?)
}

async fn resolve(
    db: &Db,
    world: &impl World,
    me: Uuid,
    phone: &str,
    name: &str,
) -> Result<Seller, SellerError> {
    if let Some(owned) = by_owner(db, me).await? {
        // Set or change the number of their storefront, but never to one of another account.
        if phone.is_empty() || owned.phone.as_deref() == Some(phone) {
            return Ok(owned);
        }
        if world.phone_taken(phone, me).await? {
            return Err(SellerError::PhoneTaken);
        }
        // Any failure is a lost race for the number: never post with the old one.
        return set_phone(db, &owned.id, phone).await.map_err(|error| {
            tracing::warn!(%error, "[resolve-seller] the phone was not saved");
            SellerError::PhoneTaken
        });
    }
    if !phone.is_empty() && world.phone_taken(phone, me).await? {
        return Err(SellerError::PhoneTaken);
    }
    match by_phone(db, phone).await? {
        Some(guest) if guest.owner_id.is_none() => {
            // ⚠️ Claim only on a number the auth server has confirmed: `phone` is typed into the post.
            let verified = world.verified_phone().await.filter(|v| !v.is_empty());
            if verified.is_none() || verified != guest.phone {
                // No second, empty storefront: it would take their one slot for good.
                return Err(SellerError::VerifyPhoneToClaim);
            }
            if world.claim(&guest.id, me).await? {
                return by_id(db, &guest.id).await?.ok_or(SellerError::Gone);
            }
            // A lost race may have been won by this same account.
            match by_owner(db, me).await? {
                Some(owned) => Ok(owned),
                None => Ok(create(db, world, me, name, None).await?),
            }
        }
        _ => Ok(create(db, world, me, name, Some(phone)).await?),
    }
}

/// `resolveSellerForPost` for a signed-in poster.
///
/// # Errors
/// A claim rule refused the post ([`SellerError::code`]), or a read or write failed.
pub async fn resolve_seller_for_post(
    cx: &Cx,
    me: Uuid,
    phone: &str,
    name: &str,
    caller: &Caller,
) -> Result<Seller, SellerError> {
    resolve(&cx.db, &Service { cx, caller }, me, phone, name).await
}

#[cfg(test)]
mod tests;
