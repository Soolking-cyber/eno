//! `src/lib/sign-in-record.ts`; unit `shared:lib#52`, note `shared-lib-52.md`.
//!
//! The log the law asks for (Decree 333/2026, Art 16.6): which address an account signed in and out from.
//!
//! ⛔ Nothing may call this before sign-in itself moves. Until then the TypeScript keeps the record, and Rust reaches it through
//! `/api/internal/session` (decision 45). The login of this service has no grant on `sign_in_record` nor on the schema `auth`
//! (decision 38), so every statement here is refused. A grant without a row rule would be worse: the sweep would find no rows and answer 0.
//!
//! ⛔ It never blocks or fails a request, and erasing an account leaves its rows here on purpose.

#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashSet;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use eno_base::log::{ErrorInfo, log_error};
use eno_db::Db;
use eno_db::DbError;
use eno_db::DbTime;
use js_compat::date::time_clip;
use serde::Serialize;
use serde_json::Value;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::cx::Config;

/// After a failed write no sign-in is written for so long.
const PAUSE_MS: i64 = 60_000;
const NOTED_MAX: usize = 20_000;
/// Longer than one write may take, so that a slow database is a failure we see.
const WRITE_LIMIT: Duration = Duration::from_secs(15);

/// The session a verified token names. The id stays as it is written: it is also the key of what was noted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionRef {
    pub session_id: String,
    pub profile_id: String,
    /// `None` for a time no `Date` holds or Postgres does not read back; the write then fails.
    pub signed_in_at: Option<DbTime>,
}

/// The form 8-4-4-4-12 only, in any case.
fn is_uuid(text: &str) -> bool {
    text.len() == 36
        && text.bytes().enumerate().all(|(at, byte)| match at {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        })
}

/// Its time is the earliest step of the sign-in in `amr`, which a refresh keeps; `iat` only where there is none.
#[must_use]
pub fn session_of(claims: &Value, now: DbTime) -> Option<SessionRef> {
    let id = |name| {
        let id = claims.get(name).and_then(Value::as_str);
        id.filter(|id| is_uuid(id)).map(str::to_owned)
    };
    let time = |v: Option<&Value>| v.and_then(Value::as_f64).filter(|t| *t > 0.0);
    let steps = claims.get("amr").and_then(Value::as_array);
    let first = steps
        .into_iter()
        .flatten()
        .filter_map(|step| time(step.get("timestamp")))
        .reduce(f64::min);
    let signed_in_at = match first.or_else(|| time(claims.get("iat"))) {
        Some(seconds) => date(seconds * 1000.0),
        None => DbTime::from_millis(now.millis().div_euclid(1000) * 1000),
    };
    Some(SessionRef {
        session_id: id("session_id")?,
        profile_id: id("sub")?,
        signed_in_at,
    })
}

/// Up to the year 9999: JavaScript writes a later one with a sign, which Postgres refuses.
fn date(millis: f64) -> Option<DbTime> {
    let millis = time_clip(millis);
    // Within 8.64e15, so the conversion is exact.
    #[expect(clippy::cast_possible_truncation)]
    millis
        .is_finite()
        .then_some(millis as i64)
        .and_then(DbTime::from_millis)
}

/// The visitor's address out of [`eno_guard::ClientIp`], or `None` when the request could not prove one ("off-edge", "anon").
#[must_use]
pub fn address_of(client_ip: &str) -> Option<IpAddr> {
    client_ip.parse().ok()
}

#[derive(Debug)]
enum WriteError {
    Date,
    TooSlow,
    Db(DbError),
}

impl std::fmt::Display for WriteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Date => f.write_str("Invalid Date"),
            Self::TooSlow => f.write_str("the write took too long"),
            Self::Db(error) => error.fmt(f),
        }
    }
}

// The auth server's own time of the sign-in where the session is still there, the token's otherwise.
const SIGN_IN: &str = "INSERT INTO public.sign_in_record (session_id, profile_id, signed_in_at, first_seen_ip)
     VALUES ($1::uuid, $2::uuid, COALESCE((SELECT s.created_at FROM auth.sessions s WHERE s.id = $1::uuid), $3::timestamptz), $4::inet)
     ON CONFLICT (session_id) DO NOTHING";

// The row of the sign-in may not be there yet. The latest sign-out stands: after one that failed the person is still signed in.
const SIGN_OUT: &str = "INSERT INTO public.sign_in_record (session_id, profile_id, signed_in_at, first_seen_ip, signed_out_at, sign_out_ip)
     VALUES ($1::uuid, $2::uuid, COALESCE((SELECT s.created_at FROM auth.sessions s WHERE s.id = $1::uuid), $3::timestamptz), $4::inet, now(), $4::inet)
     ON CONFLICT (session_id) DO UPDATE SET signed_out_at = now(), sign_out_ip = EXCLUDED.sign_out_ip
       WHERE sign_in_record.profile_id = EXCLUDED.profile_id";

async fn write(
    db: &Db,
    sql: &'static str,
    s: &SessionRef,
    ip: Option<IpAddr>,
) -> Result<(), WriteError> {
    let signed_in_at = s.signed_in_at.ok_or(WriteError::Date)?;
    let insert = sqlx::query(sql)
        .bind(&s.session_id)
        .bind(&s.profile_id)
        .bind(signed_in_at.as_utc())
        .bind(ip.map(|ip| ip.to_string()))
        .execute(db.one_write());
    match tokio::time::timeout(WRITE_LIMIT, insert).await {
        Ok(done) => done.map(|_| ()).map_err(|e| WriteError::Db(e.into())),
        Err(_) => Err(WriteError::TooSlow),
    }
}

/// What this process has written or is writing. A repeated write changes nothing, so forgetting is harmless.
#[derive(Debug, Default)]
struct Noted {
    sessions: HashSet<String>,
    paused_until: i64,
}

impl Noted {
    /// Whether the caller is to write this session. Several requests come at once with a page; one of them writes.
    fn claim(&mut self, session: &str, now: i64) -> bool {
        if now < self.paused_until || self.sessions.contains(session) {
            return false;
        }
        if self.sessions.len() >= NOTED_MAX {
            self.sessions.clear();
        }
        self.sessions.insert(session.to_owned())
    }
}

/// One for the process; clones share what was noted.
#[derive(Clone)]
pub struct SignInRecord {
    db: Db,
    on: bool,
    noted: Arc<Mutex<Noted>>,
}

impl std::fmt::Debug for SignInRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SignInRecord")
    }
}

impl SignInRecord {
    /// `SIGN_IN_RECORD=0` is the emergency stop. The sweep and the export do not look at it.
    #[must_use]
    pub fn new(db: Db, config: &Config) -> Self {
        Self {
            db,
            on: config.get("SIGN_IN_RECORD") != Some("0"),
            noted: Arc::default(),
        }
    }

    fn noted(&self) -> MutexGuard<'_, Noted> {
        self.noted.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// For every request with a verified token. Without an address the next request may have one.
    pub fn note_session(&self, claims: &Value, ip: Option<IpAddr>) {
        let now = DbTime::now();
        if !self.on {
            return;
        }
        let (Some(session), Some(ip)) = (session_of(claims, now), ip) else {
            return;
        };
        if !self.noted().claim(&session.session_id, now.millis()) {
            return;
        }
        let this = self.clone();
        self.spawn(async move {
            if let Err(error) = write(&this.db, SIGN_IN, &session, Some(ip)).await {
                this.noted().sessions.remove(&session.session_id);
                this.pause(&error, "sign-in-record.signIn");
            }
        });
    }

    /// The person signed out here, or deleted the account. Written also during a pause.
    pub fn note_sign_out(&self, claims: &Value, ip: Option<IpAddr>) {
        if !self.on {
            return;
        }
        let Some(session) = session_of(claims, DbTime::now()) else {
            return;
        };
        let this = self.clone();
        self.spawn(async move {
            if let Err(error) = write(&this.db, SIGN_OUT, &session, ip).await {
                this.pause(&error, "sign-in-record.signOut");
            }
        });
    }

    fn spawn(&self, work: impl Future<Output = ()> + Send + 'static) {
        // Never reached: a write ends by itself before.
        let limit = WRITE_LIMIT * 2;
        self.db.spawn_tracked("sign-in record", limit, work);
    }

    fn pause(&self, error: &WriteError, op: &str) {
        self.noted().paused_until = DbTime::now().millis() + PAUSE_MS;
        let error = ErrorInfo {
            name: None,
            message: error.to_string(),
            stack: None,
        };
        log_error(error, [("op".to_owned(), op.into())].into_iter().collect());
    }
}

/// Once a day: stamps the sessions the auth server no longer holds, then deletes what was stamped more than 400 days ago (12 months and
/// one of slack). Counted from that stamp, never from a sign-out, which may have failed. The number deleted.
///
/// # Errors
/// Also when the table is missing: that must never look like an empty day.
pub async fn sweep_sign_in_records(db: &Db) -> Result<u64, DbError> {
    sqlx::query(
        "UPDATE public.sign_in_record r SET ended_seen_at = now()
         WHERE r.ended_seen_at IS NULL AND NOT EXISTS (SELECT 1 FROM auth.sessions s WHERE s.id = r.session_id)",
    )
    .execute(db.one_write())
    .await?;
    let deleted = sqlx::query(
        "DELETE FROM public.sign_in_record WHERE ended_seen_at < now() - interval '400 days'",
    )
    .execute(db.one_write())
    .await?;
    Ok(deleted.rows_affected())
}

/// A person's own records, for the export of their data.
#[derive(Clone, PartialEq, Serialize)]
pub struct SignInExport {
    pub sessions: Vec<SignInSession>,
    /// The auth server's own log, times only. `None` when it cannot be read here, which the export says.
    pub log: Option<Vec<SignInLogEntry>>,
}

#[derive(Clone, PartialEq, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct SignInSession {
    #[sqlx(try_from = "OffsetDateTime")]
    pub signed_in_at: DbTime,
    #[sqlx(try_from = "OffsetDateTime")]
    pub first_seen_at: DbTime,
    pub ip: Option<String>,
    #[serde(serialize_with = "in_millis")]
    pub signed_out_at: Option<OffsetDateTime>,
    pub sign_out_ip: Option<String>,
    #[serde(serialize_with = "in_millis")]
    pub ended_seen_at: Option<OffsetDateTime>,
}

#[derive(Clone, PartialEq, Serialize, sqlx::FromRow)]
pub struct SignInLogEntry {
    /// "login", "logout", or "user_signedup" for the first sign-in of an account.
    pub action: String,
    #[sqlx(try_from = "OffsetDateTime")]
    pub at: DbTime,
}

fn in_millis<S: serde::Serializer>(
    time: &Option<OffsetDateTime>,
    to: S,
) -> Result<S::Ok, S::Error> {
    time.map(DbTime::from).serialize(to)
}

// Addresses of a person: never in a log line.
impl std::fmt::Debug for SignInExport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SignInExport")
    }
}

/// `sessions` is empty before the table exists.
///
/// # Errors
/// When the table is there and cannot be read.
pub async fn sign_in_export_of(db: &Db, profile: Uuid) -> Result<SignInExport, DbError> {
    let sessions = sqlx::query_as(
        "SELECT signed_in_at, first_seen_at, host(first_seen_ip) AS ip, signed_out_at, host(sign_out_ip) AS sign_out_ip, ended_seen_at
         FROM public.sign_in_record WHERE profile_id = $1 ORDER BY signed_in_at, session_id",
    )
    .bind(profile)
    .fetch_all(db)
    .await
    .map_err(DbError::from);
    let sessions = match sessions {
        Err(error) if error.sqlstate().as_deref() == Some("42P01") => Vec::new(),
        sessions => sessions?,
    };
    let log = sqlx::query_as(
        "SELECT payload->>'action' AS action, created_at AS at FROM auth.audit_log_entries
         WHERE payload->>'actor_id' = $1 AND payload->>'action' IN ('login','logout','user_signedup') ORDER BY created_at, id",
    )
    .bind(profile.to_string())
    .fetch_all(db)
    .await
    .ok();
    Ok(SignInExport { sessions, log })
}

#[cfg(test)]
#[path = "sign_in_record_tests.rs"]
mod tests;
