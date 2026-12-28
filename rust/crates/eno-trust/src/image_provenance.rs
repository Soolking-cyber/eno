//! `src/lib/image-provenance.ts`; unit `shared:lib#21`, note `shared-lib-21.md`.
//!
//! Stolen photos: a new listing whose photos are mostly those of another seller's live listing is hidden, with a report for the admins and a
//! notice to its seller. An admin can undo it, and trust is not touched.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::image_hash_url::{hash_from_url, hex_to_bits};
use eno_base::teachers_constants::TEACHER_LISTING_TYPE;
use eno_core::{cx::Cx, listing_surfaces::refresh_listing_surfaces};
use eno_db::sqlx::{self, FromRow};
use eno_db::{Db, DbError, DbTime, cuid};
use indexmap::{IndexMap, IndexSet};
use serde_json::Value;
use uuid::Uuid;

/// Bits. Tighter than the rule for one listing, so that two stock photos of one product stay apart.
const CROSS_THRESHOLD: f64 = 8.0;

/// Indexes the photos of a listing and hides it when it uses another seller's. To run after the answer, for every listing that is new or
/// has new photos. A failure is logged and leaves the listing as it is.
pub async fn index_and_check_provenance(cx: &Cx, listing_id: &str) {
    match check(&cx.db, listing_id).await {
        Ok(None) => {}
        Ok(Some(held)) => {
            let ids = vec![listing_id.to_owned()];
            refresh_listing_surfaces(cx, ids, "imageProvenance", true, held.teacher);
            let Held {
                shared,
                photos,
                original,
                ..
            } = held;
            tracing::warn!(
                "[image-provenance] auto-held {listing_id} (reused {shared}/{photos} from {original})"
            );
        }
        Err(Stop::Removed) => tracing::warn!(
            "[image-provenance] {listing_id} was removed during the check — hold skipped"
        ),
        Err(Stop::Db(error)) => {
            tracing::error!(listing_id, %error, "[image-provenance] failed (fail-open)");
        }
    }
}

#[derive(Debug)]
struct Held {
    shared: usize,
    photos: usize,
    original: String,
    teacher: bool,
}

#[derive(Debug)]
enum Stop {
    /// Somebody removed the listing meanwhile. It must not come back as `hidden`.
    Removed,
    Db(DbError),
}

impl From<DbError> for Stop {
    fn from(error: DbError) -> Self {
        Self::Db(error)
    }
}

impl From<sqlx::Error> for Stop {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(error.into())
    }
}

#[derive(FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Listing {
    id: String,
    images: Option<String>,
    status: String,
    seller_id: String,
    listing_type: String,
    owner_id: Option<Uuid>,
}

async fn check(db: &Db, listing_id: &str) -> Result<Option<Held>, Stop> {
    let listing: Option<Listing> = sqlx::query_as(
        r#"SELECT l."id", l."images", l."status", l."sellerId", l."listingType", s."ownerId"
             FROM "Listing" l LEFT JOIN "Seller" s ON s."id" = l."sellerId"
            WHERE l."id" = $1"#,
    )
    .bind(listing_id)
    .fetch_optional(db)
    .await?;
    let Some(listing) = listing.filter(|l| l.status == "active") else {
        return Ok(None);
    };
    let photos = photo_bits(listing.images.as_deref());
    if photos.is_empty() {
        return Ok(None);
    }

    // For each other listing, how many of these photos it has.
    let mut shared: IndexMap<String, usize> = IndexMap::new();
    for bits in &photos {
        let found = listings_with(db, &listing.seller_id, bits).await?;
        // Once for each photo, however often the other listing shows it.
        for id in found.into_iter().collect::<IndexSet<_>>() {
            *shared.entry(id).or_default() += 1;
        }
    }

    // Two statements of their own, as in TypeScript: the index stays also when the hold below fails.
    sqlx::query(r#"DELETE FROM "ListingImageHash" WHERE "listingId" = $1"#)
        .bind(&listing.id)
        .execute(db.one_write())
        .await?;
    sqlx::query(
        r#"INSERT INTO "ListingImageHash" ("listingId", "sellerId", "hash")
           SELECT $1, $2, bits::bit(64) FROM unnest($3::text[]) AS bits"#,
    )
    .bind(&listing.id)
    .bind(&listing.seller_id)
    .bind(photos.iter().map(String::as_str).collect::<Vec<_>>())
    .execute(db.one_write())
    .await?;

    // The first of those with the most.
    let most = shared
        .into_iter()
        .reduce(|a, b| if b.1 > a.1 { b } else { a });
    let Some((original, best)) = most.filter(|(_, n)| *n >= 2 && n * 2 > photos.len()) else {
        return Ok(None);
    };
    let held = Held {
        shared: best,
        photos: photos.len(),
        original,
        teacher: listing.listing_type == TEACHER_LISTING_TYPE,
    };
    hold(db, listing, &held).await?;
    Ok(Some(held))
}

/// The hashes in the addresses of the photos, each once, as the text of `bit(64)`.
fn photo_bits(images: Option<&str>) -> IndexSet<String> {
    let Some(Ok(Value::Array(urls))) = images.map(js_compat::json::parse) else {
        return IndexSet::new();
    };
    let hashes = urls
        .iter()
        .filter_map(Value::as_str)
        .filter_map(hash_from_url);
    hashes.map(|hash| hex_to_bits(&hash)).collect()
}

/// The three nearest photos of other sellers' live listings. ⛔ A listing imported from Facebook is never the original: nothing shows that
/// its goods are the importer's, so the real owner who posts later must not be hidden for it.
async fn listings_with(db: &Db, seller_id: &str, bits: &str) -> Result<Vec<String>, DbError> {
    let ids = sqlx::query_scalar(
        r#"SELECT lih."listingId"
             FROM "ListingImageHash" lih JOIN "Listing" li ON li."id" = lih."listingId"
            WHERE lih."sellerId" <> $1
              AND li."status" = 'active' AND li."verified" = true
              AND (li."externalId" IS NULL OR li."externalId" NOT LIKE 'fb:%')
              AND (lih."hash" <~> ($2::text)::bit(64)) <= $3
            ORDER BY lih."hash" <~> ($2::text)::bit(64), lih."id"
            LIMIT 3"#,
    )
    .bind(seller_id)
    .bind(bits)
    .bind(CROSS_THRESHOLD)
    .fetch_all(db)
    .await?;
    Ok(ids)
}

/// Hides the listing, files the report, tells the seller: all of it or nothing.
async fn hold(db: &Db, listing: Listing, held: &Held) -> Result<(), Stop> {
    let detail = format!(
        "Cross-app image match: reuses {}/{} photos from another seller's listing {} (possible stolen listing).",
        held.shared, held.photos, held.original
    );
    db.transaction(move |tx| {
        Box::pin(async move {
            let hidden = sqlx::query(
                r#"UPDATE "Listing" SET "status" = 'hidden', "verified" = false, "identityHold" = false, "updatedAt" = $2
                    WHERE "id" = $1 AND "status" <> 'removed'"#,
            )
            .bind(&listing.id)
            .bind(DbTime::now())
            .execute(&mut **tx)
            .await?;
            if hidden.rows_affected() == 0 {
                return Err(Stop::Removed);
            }
            sqlx::query(
                r#"INSERT INTO "Report" ("id", "listingId", "targetSellerId", "targetProfileId", "reason", "detail", "status", "internalNote", "createdAt")
                   VALUES ($1, $2, $3, $4, 'stolen_photos', $5, 'open', $6, $7)"#,
            )
            .bind(cuid())
            .bind(&listing.id)
            .bind(&listing.seller_id)
            .bind(listing.owner_id)
            .bind(&detail)
            .bind("Auto-hidden by cross-app image provenance. Confirm if the photos were stolen, or dismiss + un-hide if this seller legitimately owns/reuses them (reseller/stock).")
            .bind(DbTime::now())
            .execute(&mut **tx)
            .await?;
            if let Some(owner) = listing.owner_id {
                sqlx::query(
                    r#"INSERT INTO "Notification" ("id", "recipientId", "type", "title", "body", "url", "read", "createdAt")
                       VALUES ($1, $2, 'system', 'Listing held for review', $3, $4, false, $5)"#,
                )
                .bind(cuid())
                .bind(owner)
                .bind("Your listing was hidden pending review because its photos match another seller's listing. If these are your own photos, our team will restore it.")
                .bind(format!("/listings/{}", listing.id))
                .bind(DbTime::now())
                .execute(&mut **tx)
                .await?;
            }
            // A hold for a missing photo ends with this one: a real photo added later must not publish what is held here.
            sqlx::query(
                r#"UPDATE "Listing" SET "verificationNotes" = NULL, "updatedAt" = $2
                    WHERE "id" = $1 AND "verificationNotes" = 'photo:held'"#,
            )
            .bind(&listing.id)
            .bind(DbTime::now())
            .execute(&mut **tx)
            .await?;
            Ok(())
        })
    })
    .await
}

#[cfg(test)]
#[path = "image_provenance_tests.rs"]
mod tests;
