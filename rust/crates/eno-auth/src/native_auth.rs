//! `src/lib/native-auth.ts`; unit `area:page-_lang_#1`, note `area-page-_lang_-1.md`.

use axum::http::HeaderMap;
use serde::de::DeserializeOwned;
use url::Url;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct BadAppUrl {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct AuthConfig {}

pub fn session_origin(
    headers: &HeaderMap,
    url: &Url,
    cfg: &AuthConfig,
) -> Result<String, BadAppUrl> {
    todo!()
}

pub fn read_tx<T: DeserializeOwned>(headers: &HeaderMap, name: &str) -> Option<T> {
    todo!()
}

pub const NATIVE_OAUTH_REDIRECT: &str = "enovn://auth-callback";
