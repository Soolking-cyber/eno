//! `src/lib/core/publish-listings.ts`; unit `shared:lib/core#5`, note `shared-lib_core-5.md`.
//!
//! The one publish of listings that exist: the admin's "Publish", the approval of a licence, and the photo check's own release.
//!
//! - Rows whose licence is not cleared, and rows held for a photo, are left out first and counted. A release publishes only the latter.
//! - A row whose owner has not proved who they are is parked (`identityHold`): it goes live the moment they do.
//! - Both writes carry every condition again, so that an edit, a report or a hold that lands after the reads is not published over.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::listing_removed::LISTING_REMOVED;
use eno_base::review_seat_accounts::{BadAlias, not_a_review_seats_listing_filter};
use eno_core::cx::{Cx, Error};
use eno_core::edition_scope::EditionScope;
use eno_db::{DbError, DbTime};
use serde::Serialize;
use sqlx::{Postgres, QueryBuilder};

use crate::ai_guard::PhotoCheckLane as Lane;
use crate::licence_check::LicenceError;
use crate::licence_stamp::{LICENCE_HELD_NOTE, push_licence_cleared};
use crate::listing_photo_hold::PHOTO_HELD_NOTE;

// The recording answers these five by a listing's id, so the tests do too. ⚠️ `photo_held_ids` and `photo_pass_soon` have no body yet
// (shared:lib#27).
#[cfg(test)]
use tests::neighbours::{
    licence_blocked_ids, partition_by_identity_gate, photo_held_ids, photo_pass_soon, settle_holds,
};
#[cfg(not(test))]
use {
    crate::compliance_seller_publish_gate::{partition_by_identity_gate, settle_holds},
    crate::licence_check::licence_blocked_ids,
    crate::listing_photo_hooks::{photo_held_ids, photo_pass_soon},
};

/// The states of a report that keep a listing from an approval or a release: open, or upheld.
pub const OPEN_CASE: [&str; 2] = ["open", "confirmed"];
/// The states of an owner whose listings the enforcement has pulled.
pub const OWNER_PULLED: [&str; 2] = ["held", "suspended"];

/// Who publishes, and with it the conditions of the write (`onlyIf` and `photoRelease` of the TypeScript).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PublishMode<'a> {
    /// The admin's own call: no further condition.
    Admin,
    /// Only a row the licence check holds, without an open report, of an owner in good standing.
    LicenceApprove,
    /// Only a row held for a photo whose `images` are still those that were checked, on the same terms.
    PhotoRelease { checked_images: &'a str },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishCounts {
    pub affected: u64,
    pub held: u64,
    /// Waiting for their owner's identity since before this call.
    pub already_held: u64,
    pub licence_check: u64,
    pub photo_check: u64,
}

/// `desk`: the sellers of eno's own services desk, whose licences nobody checks. Call it inside `Db::run_to_end`.
///
/// # Errors
/// Those of its reads and writes. The publish may have happened when the parking fails.
pub async fn publish_listings(
    ctx: &Cx,
    scope: &EditionScope,
    ids: &[String],
    desk: &[String],
    mode: PublishMode<'_>,
) -> Result<PublishCounts, Error> {
    let db = &ctx.db;
    let release = matches!(mode, PublishMode::PhotoRelease { .. });
    let blocked = licence_blocked_ids(db, scope, ids, Some(desk))
        .await
        .map_err(|error| match error {
            LicenceError::Db(error) => Error::Db(error),
            other => Error::Other(format!("licence check: {other:?}")),
        })?;
    let photo_held = if release {
        Default::default()
    } else {
        photo_held_ids(db, ids).await?
    };
    let open = |id: &&String| !blocked.contains(*id) && !photo_held.contains(*id);
    let eligible: Vec<String> = ids.iter().filter(open).cloned().collect();
    let (allowed, gated) = partition_by_identity_gate(ctx, &eligible, DbTime::now()).await?;

    let mut counts = PublishCounts {
        licence_check: blocked.len() as u64,
        photo_check: photo_held.len() as u64,
        ..PublishCounts::default()
    };
    if !allowed.is_empty() {
        let mut publish = publish_query(&allowed, desk, mode)?;
        counts.affected = if release {
            // An enforcement hold that commits now is waited for and read by the publish.
            let published = db.transaction::<_, DbError, _>(move |tx| {
                Box::pin(async move {
                    sqlx::query(
                        r#"SELECT 1 FROM "Profile" p JOIN "Seller" s ON s."ownerId" = p.id JOIN "Listing" l ON l."sellerId" = s.id
                           WHERE l.id = ANY($1::text[]) FOR SHARE OF p"#,
                    )
                    .bind(&allowed)
                    .execute(&mut **tx)
                    .await?;
                    Ok(publish.build().execute(&mut **tx).await?.rows_affected())
                })
            });
            published.await?
        } else {
            let done = publish.build().execute(db.one_write()).await;
            done.map_err(DbError::from)?.rows_affected()
        };
    }
    if !gated.is_empty() {
        // Before the parking: afterwards a row parked here and one parked long ago look the same.
        let before: Vec<(bool, bool)> = sqlx::query_as(
            r#"SELECT verified, "identityHold" FROM "Listing" WHERE id = ANY($1) AND status <> $2"#,
        )
        .bind(&gated)
        .bind(LISTING_REMOVED)
        .fetch_all(db)
        .await
        .map_err(DbError::from)?;
        let count =
            |wanted: fn(&&(bool, bool)) -> bool| before.iter().filter(wanted).count() as u64;
        counts.already_held = count(|(verified, hold)| !verified && *hold);
        let parked: Vec<String> = park_query(&gated, desk, mode)?
            .build_query_scalar()
            .fetch_all(db.one_write())
            .await
            .map_err(DbError::from)?;
        let released = if parked.is_empty() {
            0
        } else {
            settle_holds(ctx, &parked, None).await as u64
        };
        counts.held = (parked.len() as u64).saturating_sub(released);
        // A row that was live stays as it is and counts as asked.
        counts.affected += count(|(verified, _)| *verified) + released;
    }
    if !release {
        photo_pass_soon(ctx, eligible, Lane::Sweep);
    }
    Ok(counts)
}

/// Drops the marks of every hold: a public row is nobody's.
fn publish_query(
    ids: &[String],
    desk: &[String],
    mode: PublishMode<'_>,
) -> Result<QueryBuilder<Postgres>, Error> {
    let mut q = QueryBuilder::new(
        r#"UPDATE "Listing" l SET verified = true, "identityHold" = false, "verificationNotes" = NULL, "updatedAt" = "#,
    );
    q.push_bind(DbTime::now());
    push_conditions(&mut q, ids, desk, mode)?;
    Ok(q)
}

/// Keeps the mark of a licence, and takes that of a photo off a released row: the identity gate has it now.
fn park_query(
    ids: &[String],
    desk: &[String],
    mode: PublishMode<'_>,
) -> Result<QueryBuilder<Postgres>, Error> {
    let mut q =
        QueryBuilder::new(r#"UPDATE "Listing" l SET "identityHold" = true, "updatedAt" = "#);
    q.push_bind(DbTime::now());
    if let PublishMode::PhotoRelease { .. } = mode {
        q.push(r#", "verificationNotes" = NULL"#);
    }
    push_conditions(&mut q, ids, desk, mode)?;
    q.push(r#" AND NOT l.verified AND NOT l."identityHold" RETURNING l.id"#);
    Ok(q)
}

fn push_conditions(
    q: &mut QueryBuilder<Postgres>,
    ids: &[String],
    desk: &[String],
    mode: PublishMode<'_>,
) -> Result<(), Error> {
    q.push(" WHERE l.id = ANY(")
        .push_bind(ids.to_vec())
        .push(") AND l.status <> ")
        .push_bind(LISTING_REMOVED)
        .push(" AND (");
    push_licence_cleared(q, "l", desk);
    let no_seat = not_a_review_seats_listing_filter("l.")
        .map_err(|error: BadAlias| Error::Other(error.to_string()))?;
    q.push(") AND ").push(no_seat);
    let note = match mode {
        PublishMode::Admin => None,
        PublishMode::LicenceApprove => Some(LICENCE_HELD_NOTE),
        PublishMode::PhotoRelease { .. } => Some(PHOTO_HELD_NOTE),
    };
    match note {
        // Any other note is not the photo's, so the photo's own condition is in it.
        Some(note) => q.push(r#" AND l."verificationNotes" = "#).push_bind(note),
        None => q
            .push(r#" AND l."verificationNotes" IS DISTINCT FROM "#)
            .push_bind(PHOTO_HELD_NOTE),
    };
    if let PublishMode::PhotoRelease { checked_images } = mode {
        q.push(" AND l.images = ")
            .push_bind(checked_images.to_owned());
    }
    if mode != PublishMode::Admin {
        q.push(r#" AND NOT EXISTS (SELECT 1 FROM "Report" r WHERE r."listingId" = l.id AND r.status = ANY("#)
            .push_bind(OPEN_CASE.map(str::to_owned).to_vec())
            .push(
                r#")) AND EXISTS (SELECT 1 FROM "Seller" s LEFT JOIN "Profile" p ON p.id = s."ownerId"
 WHERE s.id = l."sellerId" AND s."trustTier" <> 'restricted' AND (s."ownerId" IS NULL OR p."enforcementState" <> ALL("#,
            )
            .push_bind(OWNER_PULLED.map(str::to_owned).to_vec())
            .push(")))");
    }
    Ok(())
}

#[cfg(test)]
#[path = "publish_listings_tests.rs"]
mod tests;
