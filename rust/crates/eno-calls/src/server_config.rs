//! `src/lib/calls/server/config.ts`; unit `shared:lib/calls/server#1`, note `shared-lib_calls_server-1.md`.
//!
//! The switch for calls: one row of the database, so that "off" works within a minute and without a new start of the service.
//!
//! ⛔ It fails closed. No row, no table, an unreadable row or a word this build does not know: all of them mean off. Without blocking
//! (the gate `ugc-safety`) calls are off whatever the row says, because Block is the way out of an unwanted caller.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use eno_core::cx::Cx;
use eno_db::{Db, DbError, sqlx};
use eno_trust::user_blocks::{blocking_on, is_staff_profile};
use indexmap::IndexSet;
use serde::Serialize;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallsMode {
    /// Nobody.
    Off,
    /// The team only.
    Staff,
    /// The team and the people of the cohort.
    Beta,
    /// Everybody the rules of `server_eligibility` admit.
    All,
}

impl CallsMode {
    fn read(word: &str) -> Option<Self> {
        Some(match word {
            "off" => Self::Off,
            "staff" => Self::Staff,
            "beta" => Self::Beta,
            "all" => Self::All,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RelayProvider {
    Cloudflare,
    Eno,
}

impl RelayProvider {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Cloudflare => "cloudflare",
            Self::Eno => "eno",
        }
    }

    fn read(word: &str) -> Option<Self> {
        [Self::Cloudflare, Self::Eno]
            .into_iter()
            .find(|provider| provider.as_str() == word)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallsConfig {
    pub mode: CallsMode,
    /// Ids of accounts, in small letters and in the order of the row: `PUT /api/admin/calls` writes them back.
    pub cohort: IndexSet<String>,
    pub video: bool,
    pub relay: RelayProvider,
    /// The database answered, with a row or without one. ⛔ While it is false no call starts, but none is hung up either: a database that
    /// does not answer is not the owner switching calls off.
    pub read_ok: bool,
}

/// `mode`, `cohort`, `video`, `relay`.
type Row = (String, Option<Vec<Option<String>>>, Option<bool>, String);

impl CallsConfig {
    fn off(read_ok: bool) -> Self {
        Self {
            mode: CallsMode::Off,
            cohort: IndexSet::new(),
            video: false,
            relay: RelayProvider::Cloudflare,
            read_ok,
        }
    }

    fn from_row(row: Option<Row>) -> Self {
        let known = row.and_then(|(mode, cohort, video, relay)| {
            Some(Self {
                mode: CallsMode::read(&mode)?,
                cohort: cohort.into_iter().flatten().flatten().collect(),
                video: video == Some(true),
                relay: RelayProvider::read(&relay)?,
                read_ok: true,
            })
        });
        known.unwrap_or_else(|| Self::off(true))
    }

    /// Whether the switch lets this person use calls. Whom they may call where is the next question, for `server_eligibility`.
    pub(crate) fn admits(&self, person: Uuid, is_staff: bool) -> bool {
        match self.mode {
            CallsMode::Off => false,
            CallsMode::Staff => is_staff,
            CallsMode::Beta => is_staff || self.cohort.contains(&person.to_string()),
            CallsMode::All => true,
        }
    }
}

/// How long the process trusts what it read. Every heartbeat judges its call again, so "off" ends a call within one beat and this.
const TRUSTED: Duration = Duration::from_secs(30);

static KEPT: Mutex<Option<(Instant, Arc<CallsConfig>)>> = Mutex::new(None);

/// The switch may leave "off" only while the sweep runs: it is what ends a call nobody beats for any more, and its last run must not be
/// older than this. Whoever sets the mode checks it.
pub const SWEEP_FRESH_S: i64 = 300;

/// ⛔ "all" stays shut until an identity check records the year of birth. Until then a verified minor would pass as an adult. Whoever sets
/// the mode checks it.
pub const MODE_ALL_OPEN: bool = false;

/// Never fails: see [`CallsConfig::read_ok`].
pub async fn read_calls_config(db: &Db) -> Arc<CallsConfig> {
    let now = Instant::now();
    let kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner).clone();
    if let Some((at, config)) = kept
        && now.duration_since(at) < TRUSTED
    {
        return config;
    }
    let row = sqlx::query_as::<_, Row>(
        "SELECT mode, cohort::text[] AS cohort, video, relay FROM public.call_config WHERE id = 1",
    )
    .fetch_optional(db)
    .await;
    let config = Arc::new(match row.map_err(DbError::from) {
        Ok(row) => CallsConfig::from_row(row),
        // No table: the calls have not come to this database yet. As good as an answer, because then there is no call either.
        Err(error) if error.sqlstate().as_deref() == Some("42P01") => CallsConfig::off(true),
        Err(error) => {
            tracing::error!(%error, op = "calls.config");
            CallsConfig::off(false)
        }
    });
    *KEPT.lock().unwrap_or_else(PoisonError::into_inner) = Some((now, Arc::clone(&config)));
    config
}

/// For whoever must act on the row as it is now: the sweep, the second look at a live call, the admin who has just changed it.
pub fn reset_calls_config_cache() {
    *KEPT.lock().unwrap_or_else(PoisonError::into_inner) = None;
}

/// The switch for one person.
///
/// # Errors
/// The database's, for the question whether the person is of the team.
pub async fn calls_enabled_for(cx: &Cx, person: Uuid) -> Result<(bool, Arc<CallsConfig>), DbError> {
    let config = read_calls_config(&cx.db).await;
    if config.mode == CallsMode::Off || !blocking_on(&cx.config) {
        return Ok((false, config));
    }
    let is_staff = config.mode != CallsMode::All && is_staff_profile(cx, person).await?;
    Ok((config.admits(person, is_staff), config))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn an_unknown_row_is_off() {
        let row = |mode: &str, relay: &str| Some((mode.to_owned(), None, None, relay.to_owned()));
        let off = CallsConfig::off(true);
        for row in [
            None,
            row("everyone", "cloudflare"),
            row("all", "twilio"),
            row("All", "eno"),
            row("", ""),
        ] {
            assert_eq!(CallsConfig::from_row(row), off);
        }
        let id = "00000000-0000-4000-8000-00000000000a".to_owned();
        let cohort = Some(vec![None, Some(id.clone())]);
        let read = CallsConfig::from_row(Some(("beta".into(), cohort, Some(true), "eno".into())));
        assert_eq!(read.cohort, IndexSet::from([id.clone()]));
        assert!(read.video && read.read_ok && read.relay == RelayProvider::Eno);
        assert!(read.admits(id.to_uppercase().parse().unwrap(), false));
        assert!(read.admits(Uuid::nil(), true) && !read.admits(Uuid::nil(), false));
    }
}
