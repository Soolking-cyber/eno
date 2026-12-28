//! `src/lib/compliance/identity-holds.ts`; unit `shared:lib/compliance#1`, note `shared-lib_compliance-1.md`.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::edition::EditionConfig;
use eno_base::review_seat_accounts::not_a_review_seats_listing_filter;
use eno_core::cx::{Cx, Error};
use eno_core::edition_scope::EditionScope;
use eno_core::listing_surfaces::refresh_listing_surfaces;
use eno_db::sqlx::{self, Postgres, QueryBuilder};
use eno_db::{DbError, DbTime};
use uuid::Uuid;

use crate::ai_guard::PhotoCheckLane;
use crate::licence_check::{LicenceError, licence_blocked_ids};
use crate::licence_stamp::push_licence_cleared;
use crate::listing_photo_hold::not_photo_held_sql;
use crate::listing_photo_hooks::photo_pass_soon;

/// The edition's filters, from the settings of this process.
pub(crate) fn edition_scope(ctx: &Cx) -> Result<EditionScope, Error> {
    EditionConfig::from_env(|name| ctx.config.get(name).map(str::to_owned))
        .map(|config| EditionScope::new(ctx.db.clone(), &config))
        .map_err(Error::Other)
}

pub(crate) fn licence_error(error: LicenceError) -> Error {
    match error {
        LicenceError::Db(error) => Error::Db(error),
        LicenceError::Scope(error) => Error::Other(error.to_string()),
        LicenceError::DeskUnresolved => Error::Other("the desk is unresolved".to_owned()),
    }
}

/// The listings that waited for their owner's identity go public, but for those another mark still holds back. Answers how many.
pub async fn release_identity_holds(ctx: &Cx, owner: Uuid) -> Result<u64, Error> {
    let held: Vec<String> = sqlx::query_scalar(
        r#"SELECT l.id FROM "Listing" l JOIN "Seller" s ON s.id = l."sellerId"
            WHERE s."ownerId" = $1 AND l."identityHold" ORDER BY l.id"#,
    )
    .bind(owner)
    .fetch_all(&ctx.db)
    .await
    .map_err(DbError::from)?;
    if held.is_empty() {
        return Ok(0);
    }
    let scope = edition_scope(ctx)?;
    let desk = scope
        .desk_seller_ids()
        .await
        .map_err(|error| Error::Other(error.to_string()))?;
    let blocked = licence_blocked_ids(&ctx.db, &scope, &held, Some(&desk))
        .await
        .map_err(licence_error)?;
    let ids: Vec<String> = held
        .into_iter()
        .filter(|id| !blocked.contains(id))
        .collect();
    if ids.is_empty() {
        return Ok(0);
    }
    let seats = not_a_review_seats_listing_filter("l.").map_err(bad_alias)?;
    let photos = not_photo_held_sql("l.").map_err(bad_alias)?;
    let mut write = QueryBuilder::<Postgres>::new(
        r#"UPDATE "Listing" l SET verified = true, "identityHold" = false, "verificationNotes" = NULL, "updatedAt" = "#,
    );
    write.push_bind(DbTime::now());
    write.push(" WHERE l.id = ANY(").push_bind(&ids);
    write.push(r#"::text[]) AND l."identityHold" AND ("#);
    push_licence_cleared(&mut write, "l.", &desk);
    write.push(") AND ").push(seats).push(" AND ").push(photos);
    let done = write
        .build()
        .execute(ctx.db.one_write())
        .await
        .map_err(DbError::from)?;
    refresh_public_surfaces(ctx, ids.clone());
    photo_pass_soon(ctx, ids, PhotoCheckLane::Sweep);
    Ok(done.rows_affected())
}

pub(crate) fn bad_alias(error: eno_base::review_seat_accounts::BadAlias) -> Error {
    Error::Other(error.to_string())
}

pub fn refresh_public_surfaces(ctx: &Cx, ids: Vec<String>) {
    refresh_listing_surfaces(ctx, ids, "identityHolds", false, false);
}
