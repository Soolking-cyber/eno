//! `src/lib/fb-import/publish.ts`; unit `area:fb-import#1`, note `area-fb-import-1.md`.

use axum::http::HeaderMap;
use eno_core::cx::Cx;
use eno_db::DbError;
use eno_session::admin::Caller;
use uuid::Uuid;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct AfterTask {}

#[derive(Clone, Debug)]
pub struct ConfirmedPlace {
    pub province: String,
    pub ward: String,
    pub lat: Option<f64>,
    pub lng: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PublishResult {
    Ok {
        listing_id: String,
    },
    Refused {
        code: String,
        detail: Option<String>,
    },
}

pub async fn publish_import_item(
    cx: &Cx,
    profile: Uuid,
    item: &str,
    phone: &str,
    name: &str,
    req: &Caller,
    headers: &HeaderMap,
    place: &ConfirmedPlace,
) -> Result<(PublishResult, Vec<AfterTask>), DbError> {
    todo!()
}
