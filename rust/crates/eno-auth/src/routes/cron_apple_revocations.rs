//! `src/app/api/cron/apple-revocations/route.ts`; unit `area:cron-apple-revocations#1`, note `area-cron-apple-revocations-1.md`.
//!
//! Every day at 09:15 UTC: asks Apple whether it still accepts both of our clients, and tries again to revoke the tokens an erasure could
//! not. The timer goes red on anything but 200, and that is the alarm: a fault of ours is a 500, Apple being down is not.
//!
//! ⛔ Once either client id is set, everything it needs must be there: the key, the token table, the right to read GoTrue's tables. Each
//! reader on the sign-in path says "cannot tell" and goes on without a word, so only this run shows what was lost. With neither id set
//! nobody can have signed in with Apple, and the run is quiet.
//!
//! Where it differs from TypeScript: HEAD is a 405 (decision 4). With a client id set, an RSA key ends the run as an Ed25519 one
//! does, before any row is touched; TypeScript signs with it, Apple refuses, and every due row counts an attempt or is given up.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    fmt::Display,
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};

use axum::{
    Router,
    extract::{RawQuery, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use eno_base::{apple_signin::AppleFlag, log::ErrorInfo};
use eno_core::cx::{Cx, Error};
use eno_db::{Db, DbError, DbTime};
use eno_guard::{ApiError, Json, cron_allowed, only_get, without_head};
use js_compat::text;
use serde::Serialize;
use serde_json::{Map, Value, json};

/// In a test the line is kept instead of printed.
#[cfg(test)]
use crate::apple_siwa::tests::{log_error, log_warn};
use crate::apple_siwa::{
    APPLE_REVOKE_GIVE_UP_MS, Apple, AppleConfig, AppleTokenRow, AuthTableRead, AuthTablesProbe,
    Dropped, Orphans, ProbeResult, SettleOpts, SettleOutcome, SettleTarget, Settled, UnfitKey,
    drop_stale_queued, due_revocations, oldest_queued_ms, probe_auth_tables, token_table_present,
};
#[cfg(not(test))]
use eno_base::log::{log_error, log_warn};

const PATH: &str = "/api/cron/apple-revocations";
/// ⛔ After this no new unit starts: what is left stays queued for the next day. A slow Apple would otherwise hold a connection and a lock
/// for half an hour. What runs already ends within its own limits, about five minutes in all; the timer waits fifteen.
const RUN_BUDGET: Duration = Duration::from_secs(120);
const SWEEP_BUDGET: Duration = Duration::from_secs(60);
/// Accounts looked up in one run.
const SWEEP_LIMIT: i64 = 50;
/// Units, not rows.
const DUE_LIMIT: i64 = 100;
const DAY_MS: f64 = 86_400_000.0;
/// While Apple cannot be reached, a row that has waited this long turns the run red: days before it is dropped, so that somebody can still
/// mend the way to Apple.
const STALL_ALERT_MS: f64 = 3.0 * DAY_MS;
#[allow(clippy::cast_precision_loss)]
const GIVE_UP_MS: f64 = APPLE_REVOKE_GIVE_UP_MS as f64;

/// Apple, the database and the clock. A test answers for them.
trait Outside: Send + Sync {
    fn now(&self) -> Instant;
    fn is_stopping(&self) -> bool;
    fn services_id(&self) -> Option<&str>;
    fn bundle_id(&self) -> Option<&str>;
    fn probe(
        &self,
        client: Option<&str>,
    ) -> impl Future<Output = Result<ProbeResult, UnfitKey>> + Send;
    fn auth_tables(&self) -> impl Future<Output = AuthTablesProbe> + Send;
    fn table_present(&self) -> impl Future<Output = Result<bool, DbError>> + Send;
    fn queue_orphans(
        &self,
        limit: i64,
        deadline: Instant,
    ) -> impl Future<Output = Result<Orphans, DbError>> + Send;
    fn oldest_queued_ms(&self) -> impl Future<Output = Result<Option<f64>, DbError>> + Send;
    fn drop_stale(&self, max_age_ms: i64) -> impl Future<Output = Vec<Dropped>> + Send;
    fn due(&self, limit: i64) -> impl Future<Output = Result<Vec<AppleTokenRow>, DbError>> + Send;
    fn settle(
        &self,
        unit: SettleTarget,
        opts: SettleOpts,
    ) -> impl Future<Output = Result<Vec<SettleOutcome>, DbError>> + Send;
}

struct Live {
    db: Db,
    apple: Apple,
}

impl Outside for Live {
    fn now(&self) -> Instant {
        Instant::now()
    }

    fn is_stopping(&self) -> bool {
        self.db.is_stopping()
    }

    fn services_id(&self) -> Option<&str> {
        self.apple.services_id()
    }

    fn bundle_id(&self) -> Option<&str> {
        self.apple.bundle_id()
    }

    async fn probe(&self, client: Option<&str>) -> Result<ProbeResult, UnfitKey> {
        self.apple.probe_client(client).await
    }

    async fn auth_tables(&self) -> AuthTablesProbe {
        probe_auth_tables(&self.db).await
    }

    async fn table_present(&self) -> Result<bool, DbError> {
        token_table_present(&self.db).await
    }

    async fn queue_orphans(&self, limit: i64, deadline: Instant) -> Result<Orphans, DbError> {
        let sweep = self
            .apple
            .queue_orphaned_tokens(&self.db, limit, Some(deadline));
        sweep.await
    }

    async fn oldest_queued_ms(&self) -> Result<Option<f64>, DbError> {
        oldest_queued_ms(&self.db).await
    }

    async fn drop_stale(&self, max_age_ms: i64) -> Vec<Dropped> {
        drop_stale_queued(&self.db, max_age_ms).await
    }

    async fn due(&self, limit: i64) -> Result<Vec<AppleTokenRow>, DbError> {
        due_revocations(&self.db, limit).await
    }

    async fn settle(
        &self,
        unit: SettleTarget,
        opts: SettleOpts,
    ) -> Result<Vec<SettleOutcome>, DbError> {
        self.apple.settle_queued_tokens(&self.db, unit, opts).await
    }
}

// ── The answer: `eno-cron.sh` keeps its first 200 bytes ──

#[derive(Clone, Copy, Serialize)]
struct Probe {
    services: ProbeResult,
    bundle: ProbeResult,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Skip {
    NoTable,
    AppleUnreachable,
    IdentitiesUnreadable,
}

/// Rows, except `failed`, where a sweep that failed counts one.
#[derive(Clone, Copy, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Counts {
    orphaned: u64,
    due: usize,
    revoked: usize,
    manual: usize,
    retried: usize,
    dropped: usize,
    deferred: usize,
    gave_up: usize,
    failed: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Report {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    skipped: Option<Skip>,
    probe: Probe,
    auth_tables: AuthTablesProbe,
    #[serde(flatten)]
    counts: Counts,
    checked_at: DbTime,
}

impl IntoResponse for Report {
    fn into_response(self) -> Response {
        let status = if self.ok {
            StatusCode::OK
        } else {
            StatusCode::INTERNAL_SERVER_ERROR
        };
        (status, Json(self)).into_response()
    }
}

// ── The log ──

fn warn(event: &str, context: Value) {
    let context = match context {
        Value::Object(context) => context,
        _ => Map::new(),
    };
    log_warn(event, context);
}

fn failed(error: &dyn Display, context: &[(&str, &str)]) {
    let error = ErrorInfo {
        name: Some("Error".to_owned()),
        message: error.to_string(),
        stack: None,
    };
    let context = context
        .iter()
        .map(|(name, value)| ((*name).to_owned(), Value::from(*value)));
    log_error(error, context.collect());
}

/// The account's bare id is all a later "eno is still in my Apple Account" can be matched on. Never the token, never the Apple ID.
fn gave_up(context: Value) {
    warn("[auth] apple_revoke_gave_up", context);
}

// ── The run ──

/// The units of the due rows, in the order they came: both clients of an account share one authorization at Apple.
fn units(rows: Vec<AppleTokenRow>) -> Vec<SettleTarget> {
    let mut units: Vec<SettleTarget> = Vec::new();
    for row in rows {
        let same = |unit: &&mut SettleTarget| {
            unit.user_id == row.user_id && unit.apple_sub == row.apple_sub
        };
        match units.iter_mut().find(same) {
            Some(unit) => unit.client_ids.push(row.client_id),
            None => units.push(SettleTarget {
                user_id: row.user_id,
                apple_sub: row.apple_sub,
                client_ids: vec![row.client_id],
            }),
        }
    }
    units
}

/// Settles the due rows, unit by unit. A unit the database fails stays queued and does not stop the others.
async fn settle_due(
    outside: &impl Outside,
    started: Instant,
    refused: &[String],
    counts: &mut Counts,
) -> Result<(), DbError> {
    let rows = outside.due(DUE_LIMIT).await?;
    counts.due = rows.len();
    for unit in units(rows) {
        let late = outside.now().duration_since(started) > RUN_BUDGET;
        if late || outside.is_stopping() {
            counts.deferred += unit.client_ids.len();
            continue;
        }
        let (user, size) = (unit.user_id, unit.client_ids.len());
        let opts = SettleOpts {
            live_check: true,
            refused_clients: refused.to_vec(),
            give_up_after_ms: Some(APPLE_REVOKE_GIVE_UP_MS),
            deadline: None,
        };
        let outcomes = match outside.settle(unit, opts).await {
            Ok(outcomes) => outcomes,
            Err(error) => {
                counts.failed += size;
                failed(&error, &[("op", "apple-revocations.settle")]);
                continue;
            }
        };
        for SettleOutcome { client_id, outcome } in outcomes {
            match outcome {
                Settled::Revoked => counts.revoked += 1,
                Settled::Manual => counts.manual += 1,
                Settled::Retried { .. } => counts.retried += 1,
                Settled::Dropped => counts.dropped += 1,
                Settled::Deferred => counts.deferred += 1,
                Settled::Skipped => {}
                Settled::GaveUp { error, attempts } => {
                    counts.gave_up += 1;
                    gave_up(
                        json!({ "user": user, "client": client_id, "attempts": attempts, "error": error }),
                    );
                }
            }
        }
    }
    Ok(())
}

/// For a day without settles: how long the queue has waited, and an end to what waited 14 days. ⛔ A server that lost its way to Apple for
/// good would otherwise skip every day, green, and keep the tokens past what was promised. False when somebody must look.
async fn watch_the_queue(outside: &impl Outside, counts: &mut Counts) -> bool {
    let oldest = match outside.oldest_queued_ms().await {
        Ok(Some(oldest)) => oldest,
        Ok(None) => return true,
        Err(error) => {
            // Not the same as an empty queue.
            let context = json!({ "code": error.sqlstate() });
            warn("[auth] apple_queue_age_unreadable", context);
            return false;
        }
    };
    if oldest <= STALL_ALERT_MS {
        return true;
    }
    #[allow(clippy::cast_possible_truncation)]
    let days = (oldest / DAY_MS).floor() as i64;
    warn("[auth] apple_revocation_stalled", json!({ "days": days }));
    if oldest > GIVE_UP_MS {
        for row in outside.drop_stale(APPLE_REVOKE_GIVE_UP_MS).await {
            counts.gave_up += 1;
            gave_up(
                json!({ "user": row.user_id, "client": row.client_id, "attempts": row.attempts, "reason": "stalled" }),
            );
        }
    }
    false
}

/// # Errors
/// Only what nothing can go on without: a key that can sign, whether the token table is there, and which rows are due.
async fn run(outside: &impl Outside) -> Result<Report, Error> {
    let started = outside.now();
    let (services, bundle) = (outside.services_id(), outside.bundle_id());
    let unfit = |error: UnfitKey| Error::Other(error.to_string());
    let probe = Probe {
        services: outside.probe(services).await.map_err(unfit)?,
        bundle: outside.probe(bundle).await.map_err(unfit)?,
    };
    let configured = services.is_some() || bundle.is_some();
    let mut healthy = true;
    let mut refused = Vec::new();
    if configured {
        for (name, id, word) in [
            ("services", services, probe.services),
            ("bundle", bundle, probe.bundle),
        ] {
            if matches!(word, ProbeResult::Ok | ProbeResult::Unreachable) {
                continue;
            }
            healthy = false;
            if word == ProbeResult::InvalidClient {
                refused.extend(id.map(str::to_owned));
            }
            let context = json!({ "client": name, "probe": word });
            warn("[auth] apple_client_invalid", context);
        }
    }

    let auth_tables = outside.auth_tables().await;
    // `users` is only reported: the sweep asks GoTrue itself where the table is hidden.
    let identities_unreadable = configured && auth_tables.identities != AuthTableRead::Readable;
    if configured {
        for (table, read) in [
            ("flowState", auth_tables.flow_state),
            ("identities", auth_tables.identities),
        ] {
            if read != AuthTableRead::Readable {
                healthy = false;
                let context = json!({ "table": table, "error": auth_tables.error });
                warn("[auth] apple_auth_table_unreadable", context);
            }
        }
    }

    let mut counts = Counts::default();
    let report = |ok: bool, skipped: Option<Skip>, counts: Counts| Report {
        ok,
        skipped,
        probe,
        auth_tables,
        counts,
        checked_at: DbTime::now(),
    };

    if !outside.table_present().await? {
        // The timer may be on before the table is made. With a client configured every sign-in would lose its token.
        let context = if configured {
            json!({ "configured": true })
        } else {
            json!({})
        };
        warn("[auth] apple_token_table_missing", context);
        return Ok(report(healthy && !configured, Some(Skip::NoTable), counts));
    }

    // Before the due rows are read, so that what it queues is due in the same run.
    match outside
        .queue_orphans(SWEEP_LIMIT, started + SWEEP_BUDGET)
        .await
    {
        Ok(orphans) => {
            counts.orphaned = orphans.queued;
            if orphans.unconfirmed > 0 {
                let context = json!({ "count": orphans.unconfirmed });
                warn("[auth] apple_orphan_unconfirmed", context);
            }
        }
        Err(error) => {
            counts.failed += 1;
            failed(&error, &[("op", "apple-revocations.orphans")]);
        }
    }

    let unreachable = [probe.services, probe.bundle].contains(&ProbeResult::Unreachable);
    let apple_down = configured && unreachable;
    // ⛔ No settles today. With Apple down each would only time out. Without the identities nobody can see that a living account holds the
    // Apple ID, and its authorization would be revoked.
    if apple_down || identities_unreadable {
        let skip = if apple_down {
            let context = json!({ "services": probe.services, "bundle": probe.bundle });
            warn("[auth] apple_unreachable", context);
            Skip::AppleUnreachable
        } else {
            Skip::IdentitiesUnreadable
        };
        healthy &= watch_the_queue(outside, &mut counts).await;
        return Ok(report(healthy && counts.failed == 0, Some(skip), counts));
    }

    settle_due(outside, started, &refused, &mut counts).await?;
    let ok = healthy && counts.gave_up == 0 && counts.failed == 0;
    Ok(report(ok, None, counts))
}

/// ⛔ The run ends even when the timer hangs up: between Apple's yes and the commit it would leave a row that looks dead tomorrow.
async fn to_its_end(db: &Db, outside: impl Outside + 'static) -> Result<Response, ApiError> {
    let report = db.run_to_end(async move { run(&outside).await }).await;
    let report = report.map_err(|error| {
        failed(
            &error,
            &[("op", "route.unhandled"), ("path", PATH), ("method", "GET")],
        );
        ApiError::internal()
    })?;
    Ok(report.into_response())
}

/// `readDryRun(url, false)` of `route()`: this job has no dry run, so whoever asks for one is refused and nothing runs.
fn asks_for_dry_run(query: &str) -> bool {
    // The `?` is the one `parse_query` drops: a second one is part of the first name, as it is for `new URL`.
    js_compat::url::parse_query(&format!("?{query}"))
        .iter()
        .any(|(name, value)| {
            let name = name.to_ascii_lowercase();
            let value = text::trim(value).to_ascii_lowercase();
            let known = matches!(name.as_str(), "dry" | "dryrun" | "dry_run" | "dry-run");
            name.contains("dry") && !(known && matches!(value.as_str(), "0" | "false" | "no"))
        })
}

/// HEAD is a 405 and starts nothing: Next would run the whole job for it (decision 4).
pub fn routes() -> Router<Cx> {
    let kept = Arc::<OnceLock<Apple>>::default();
    let get = async move |State(cx): State<Cx>, RawQuery(query): RawQuery, headers: HeaderMap| {
        if !cron_allowed(cx.config.secret("CRON_SECRET").as_ref(), &headers) {
            return Err(ApiError::not_cron());
        }
        if asks_for_dry_run(query.as_deref().unwrap_or_default()) {
            return Err(ApiError::bad_request());
        }
        let apple = kept.get_or_init(|| {
            // Only the native routes ask for the flag: tokens kept before it changed must still be revoked.
            let flag = AppleFlag::parse(cx.config.get("NEXT_PUBLIC_APPLE_SIGNIN"));
            Apple::new(AppleConfig::new(&cx.config, &flag), cx.fetch.clone())
        });
        let live = Live {
            db: cx.db.clone(),
            apple: apple.clone(),
        };
        to_its_end(&cx.db, live).await
    };
    without_head(Router::new().route(PATH, only_get(get)))
}

#[cfg(test)]
#[path = "cron_apple_revocations_tests.rs"]
mod tests;
