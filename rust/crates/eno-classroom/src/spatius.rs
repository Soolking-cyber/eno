//! `src/lib/classroom/spatius.ts`; unit `area:classroom#5`, note `area-classroom-5.md`.
//!
//! The 3D face: it animates the sound we give it and knows nothing else. The browser drives it with a token made here; the account key never
//! leaves the server. ⛔ One token a session, dead shortly after the session's end: every connected minute is billed, an idle one too.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use eno_core::cx::{Config, Cx};
use eno_db::DbTime;
use eno_fetch::{Bounds, Call, Failure, Fetch, Redirects};
use js_compat::text;
use serde::Serialize;
use serde_json::Value;

use crate::constants::LIMITS;

/// The first is the default: Tokyo is the closest to Vietnam.
const REGIONS: [(&str, &str); 2] = [
    ("ap-northeast", "https://console.ap-northeast.spatius.ai"),
    ("us-west", "https://console.us-west.spatius.ai"),
];
/// For the whole call.
const LIMIT: Duration = Duration::from_secs(6);
/// Chosen, TypeScript has none: the answer is one token.
const MOST_BYTES: usize = 1 << 20;
/// A minute under the 24 hours that Spatius allows, in seconds.
const LONGEST: i64 = 24 * 3600 - 60;

#[derive(Clone)]
pub struct SpatiusConfig {
    pub api_key: String,
    pub app_id: String,
    /// The browser is told the same one.
    pub region: &'static str,
    pub console: &'static str,
}

/// Its secret must not reach a log.
impl std::fmt::Debug for SpatiusConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpatiusConfig").finish_non_exhaustive()
    }
}

/// `SPATIUS_API_KEY`, `SPATIUS_APP_ID`, `SPATIUS_REGION`; without them, or with a region nobody knows, every session is voice alone.
#[must_use]
pub fn spatius_config(config: &Config) -> Option<SpatiusConfig> {
    let set = |name| {
        let value = config.get(name).map(text::trim);
        value.filter(|value| !value.is_empty())
    };
    let wanted = set("SPATIUS_REGION").unwrap_or(REGIONS[0].0);
    let (region, console) = REGIONS.into_iter().find(|(name, _)| *name == wanted)?;
    Some(SpatiusConfig {
        api_key: set("SPATIUS_API_KEY")?.to_owned(),
        app_id: set("SPATIUS_APP_ID")?.to_owned(),
        region,
        console,
    })
}

/// When the token of a session dies, in Unix seconds: shortly after the session's hard end.
#[must_use]
pub fn token_expire_at(ends_at: DbTime, now: DbTime) -> i64 {
    let seconds = |time: DbTime| time.millis().div_euclid(1000);
    (seconds(ends_at) + LIMITS.token_grace_seconds).min(seconds(now) + LONGEST)
}

/// `status`: what Spatius answered, 502 for an answer without a token. None: no answer came, or a redirect, which is not followed with the
/// key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("spatius_{}", .status.unwrap_or(0))]
pub struct SpatiusError {
    pub status: Option<u16>,
}

impl From<Failure> for SpatiusError {
    fn from(_: Failure) -> Self {
        Self { status: None }
    }
}

const fn refused(status: u16) -> SpatiusError {
    SpatiusError {
        status: Some(status),
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Wish {
    expire_at: i64,
}

/// One session token.
///
/// # Errors
/// Whatever went wrong: the session goes on as voice alone.
pub async fn mint_session_token(
    cx: &Cx,
    cfg: &SpatiusConfig,
    expire_at: i64,
) -> Result<String, SpatiusError> {
    mint(&cx.fetch, cfg, expire_at).await
}

async fn mint(http: &Fetch, cfg: &SpatiusConfig, expire_at: i64) -> Result<String, SpatiusError> {
    let call = Call::post(format!("{}/v1/console/session-tokens", cfg.console))
        .secret("X-API-Key", &cfg.api_key)
        .json(&Wish { expire_at })
        .redirects(Redirects::Fail);
    let reply = http.send(call, Bounds::new(LIMIT, MOST_BYTES)).await?;
    if !reply.ok() {
        return Err(refused(reply.status()));
    }
    // Also a body that breaks off, or is not here in time.
    let body = reply.json().await.unwrap_or(Value::Null);
    let token = body.get("sessionToken").and_then(Value::as_str);
    let token = token.filter(|token| !token.is_empty());
    token.map(str::to_owned).ok_or(refused(502))
}

#[cfg(test)]
#[path = "spatius_tests.rs"]
mod tests;
