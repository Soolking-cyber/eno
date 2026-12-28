//! `src/lib/tiktok-events.ts`; unit `area:teachers#3`, note `area-teachers-3.md`.

use axum::http::HeaderMap;
use serde::Deserialize;
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TikTokUser {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub apple_linked: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub external_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_ip: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_agent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub consent: Option<bool>,
}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct TikTokIds {}

pub fn tiktok_consent(h: &HeaderMap, now_ms: i64) -> bool {
    todo!()
}

pub fn tiktok_user(h: &HeaderMap, ids: TikTokIds, now_ms: i64) -> TikTokUser {
    todo!()
}

/// Signed from the TypeScript: the note does not name it.
pub fn tiktok_events_configured() -> bool {
    todo!()
}
