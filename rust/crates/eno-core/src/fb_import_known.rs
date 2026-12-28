//! `src/lib/fb-import/known.ts`; unit `shared:lib/fb-import#1`, note `shared-lib_fb-import-1.md`.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use eno_db::{Db, DbError, sqlx};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const FB_EXTERNAL_PREFIX: &str = "fb:";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedListing {
    pub fb_item_id: String,
    pub id: String,
    pub title: String,
    pub title_vi: Option<String>,
    pub status: String,
}

/// What this seller already imported from Facebook, newest first: their own storefront, any status.
pub async fn listings_from_facebook(
    db: &Db,
    profile_id: Uuid,
) -> Result<Vec<ImportedListing>, DbError> {
    let rows: Vec<(String, String, String, Option<String>, String)> = sqlx::query_as(
        r#"SELECT l.id, l."externalId", l.title, l."titleVi", l.status
           FROM "Listing" l JOIN "Seller" s ON s.id = l."sellerId"
           WHERE s."ownerId" = $1 AND l."externalId" LIKE 'fb:%'
           ORDER BY l."createdAt" DESC, l.id DESC"#,
    )
    .bind(profile_id)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, external, title, title_vi, status)| ImportedListing {
            fb_item_id: external
                .strip_prefix(FB_EXTERNAL_PREFIX)
                .unwrap_or(&external)
                .to_owned(),
            id,
            title,
            title_vi,
            status,
        })
        .collect())
}
