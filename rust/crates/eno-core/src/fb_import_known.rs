//! `src/lib/fb-import/known.ts`; unit `shared:lib/fb-import#1`, note `shared-lib_fb-import-1.md`.

use eno_db::Db;
use eno_db::DbError;
use serde::Deserialize;
use serde::Serialize;
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedListing {
    pub fb_item_id: String,
    pub id: String,
    pub title: String,
    pub title_vi: Option<String>,
    pub status: String,
}

pub async fn listings_from_facebook(
    db: &Db,
    profile_id: Uuid,
) -> Result<Vec<ImportedListing>, DbError> {
    todo!()
}

pub const FB_EXTERNAL_PREFIX: &str = "fb:";
