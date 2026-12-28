//! `src/lib/listing-owner.ts`; unit `area:listings#4`, note `area-listings-4.md`.
//!
//! May this person change this listing? The TypeScript reads the caller itself; here the route does, with
//! `get_current_profile` (not `get_current_profile_id`: the TypeScript makes a missing profile and writes the heartbeat there), and
//! hands in the id. Read then act, no lock, as in TypeScript.

#![warn(unused, clippy::all, clippy::todo)]

use eno_db::Db;
use eno_db::DbError;
use eno_db::sqlx;
use serde::Deserialize;
use serde::Serialize;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OwnerCheckErrorCode {
    #[serde(rename = "auth_required")]
    AuthRequired,
    #[serde(rename = "no_storefront")]
    NoStorefront,
    #[serde(rename = "not_found")]
    NotFound,
    #[serde(rename = "forbidden")]
    Forbidden,
}

impl OwnerCheckErrorCode {
    /// The word on the wire.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AuthRequired => "auth_required",
            Self::NoStorefront => "no_storefront",
            Self::NotFound => "not_found",
            Self::Forbidden => "forbidden",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum OwnerCheck {
    Ok {
        seller_id: String,
        profile_id: Uuid,
    },
    /// The route answers `{"error": error}` with `status`.
    Refused {
        status: u16,
        error: OwnerCheckErrorCode,
    },
}

fn refused(status: u16, error: OwnerCheckErrorCode) -> OwnerCheck {
    OwnerCheck::Refused { status, error }
}

/// `profile_id` is `None` for a visitor who is not signed in.
pub async fn check_listing_owner(
    db: &Db,
    profile_id: Option<Uuid>,
    listing_id: &str,
) -> Result<OwnerCheck, DbError> {
    let Some(profile_id) = profile_id else {
        return Ok(refused(401, OwnerCheckErrorCode::AuthRequired));
    };
    let seller: Option<(String,)> =
        sqlx::query_as(r#"SELECT "id" FROM "Seller" WHERE "ownerId" = $1"#)
            .bind(profile_id)
            .fetch_optional(db)
            .await?;
    let Some((seller_id,)) = seller else {
        return Ok(refused(403, OwnerCheckErrorCode::NoStorefront));
    };
    let listing: Option<(String, String)> =
        sqlx::query_as(r#"SELECT "sellerId", "status" FROM "Listing" WHERE "id" = $1"#)
            .bind(listing_id)
            .fetch_optional(db)
            .await?;
    // A removed listing is not found, whoever owns it.
    Ok(match listing {
        None => refused(404, OwnerCheckErrorCode::NotFound),
        Some((_, status)) if status == "removed" => refused(404, OwnerCheckErrorCode::NotFound),
        Some((owner, _)) if owner != seller_id => refused(403, OwnerCheckErrorCode::Forbidden),
        Some(_) => OwnerCheck::Ok {
            seller_id,
            profile_id,
        },
    })
}

#[cfg(test)]
#[path = "listing_owner_tests.rs"]
mod tests;
