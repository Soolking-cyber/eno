//! `src/lib/storefront-gone.ts`; unit `shared:lib#55`, note `shared-lib-55.md`.
//!
//! A shop without an owner that had listings and has none left a visitor can open is gone: an emptied import. The shop of a person never
//! is, nor one that never had a listing (the support desk). It comes back by itself with its next public listing. This is a fact about the
//! shop, so no query here looks at the edition's scope.

#![warn(unused, clippy::all, clippy::todo)]

use eno_base::listing_where::{Column, ListingWhere, Scalar, Test};
use eno_db::{Db, DbError};
use uuid::Uuid;

/// The statuses whose page answers. `sold` has a page of its own, which links the shop.
pub const PUBLIC_LISTING_STATUSES: [&str; 2] = ["active", "sold"];

/// Can a visitor open this listing? The same question as [`public_listing_where`], of a row in hand.
#[must_use]
pub fn is_public_listing(verified: bool, status: &str) -> bool {
    verified && PUBLIC_LISTING_STATUSES.contains(&status)
}

/// `publicListingWhere()`
#[must_use]
pub fn public_listing_where() -> ListingWhere {
    let statuses = PUBLIC_LISTING_STATUSES.map(|status| Scalar::Text(status.to_owned()));
    ListingWhere::And(vec![
        ListingWhere::Is(Column::Verified, Test::Equals(Scalar::Flag(true))),
        ListingWhere::Is(Column::Status, Test::In(statuses.to_vec())),
    ])
}

/// The rule itself.
#[must_use]
pub fn storefront_is_gone(owned: bool, has_public: bool, has_any: bool) -> bool {
    !owned && has_any && !has_public
}

/// Is the shop gone? `known_public`: how many public listings of it the caller has seen already. With an owner or one of those nothing is
/// asked.
///
/// # Errors
/// The database's.
pub async fn is_storefront_gone(
    db: &Db,
    seller_id: &str,
    owner_id: Option<Uuid>,
    known_public: u64,
) -> Result<bool, DbError> {
    if owner_id.is_some() || known_public > 0 {
        return Ok(false);
    }
    let public: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM "Listing" WHERE "sellerId" = $1 AND verified AND status = ANY($2))"#,
    )
    .bind(seller_id)
    .bind(&PUBLIC_LISTING_STATUSES[..])
    .fetch_one(db)
    .await?;
    if public {
        return Ok(false);
    }
    let any: bool =
        sqlx::query_scalar(r#"SELECT EXISTS (SELECT 1 FROM "Listing" WHERE "sellerId" = $1)"#)
            .bind(seller_id)
            .fetch_one(db)
            .await?;
    Ok(storefront_is_gone(false, false, any))
}

/// `liveStorefrontWhere()`: the condition that a shop is not gone, for a query in which `s` is its row of `"Seller"`. A literal, for
/// `concat!`, because a query is one fixed text.
#[macro_export]
macro_rules! live_storefront_sql {
    () => {
        r#"(s."ownerId" IS NOT NULL
            OR EXISTS (SELECT 1 FROM "Listing" public_l WHERE public_l."sellerId" = s.id AND public_l.verified AND public_l.status IN ('active', 'sold'))
            OR NOT EXISTS (SELECT 1 FROM "Listing" any_l WHERE any_l."sellerId" = s.id))"#
    };
}

#[cfg(test)]
#[path = "storefront_gone_tests.rs"]
mod tests;
