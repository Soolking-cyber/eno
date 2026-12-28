//! `src/app/api/cron/daily-reminders/route.ts`; unit `area:cron-daily-reminders#1`, note `area-cron-daily-reminders-1.md`.
//!
//! 09:00 in Vietnam. Sellers whose listings nobody has confirmed for three days are asked once a day whether they are still there, and then
//! the nightly passes of other units run, one after the other. A pass that fails is logged and stands in the answer as nothing done.
//!
//! Where it differs from TypeScript: HEAD is a 405 (decision 4), four sellers at a time and not twenty, stale listings are read by `id`
//! (decision 5), and a run the service's stop cuts short ends between two steps with a 500.
#![warn(unused, clippy::all, clippy::todo)]

use std::future::Future;
use std::sync::{Arc, OnceLock};

use axum::extract::{RawQuery, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Router};
use eno_base::admin_macros::{Locale2, pick_locale};
use eno_base::edition::EditionConfig;
use eno_base::stale::STALE_DAYS;
use eno_base::teachers_constants::TEACHER_LISTING_TYPE;
use eno_core::cx::{Cx, Error};
use eno_core::edition_scope::EditionScope;
use eno_core::ranking::recompute_rank_score_all_active;
use eno_db::{BoxFuture, Db, DbError, DbTime, cuid};
use eno_guard::{ApiError, Json, cron_allowed, only_get, without_head};
use eno_listings::apply_by_notice::send_apply_by_notices;
use eno_listings::job_post_expiry::expire_away_job_posts;
use eno_listings::listing_analytics::rollup_listing_daily_stats;
use eno_listings::response_rate::recompute_response_rates;
use eno_messages::deal_request_reminders::{Push, send_deal_request_reminders};
use eno_teachers::check_in::send_teacher_check_ins;
use eno_trust::dispute::sweep_windows;
use eno_trust::push::{PushDelivery, PushInput, PushPayload, PushText, send_push_to_profile};
use eno_trust::trust::run_trust_maintenance;
use js_compat::text;
use serde::Serialize;
use tokio::task::JoinSet;
use uuid::Uuid;

const PATH: &str = "/api/cron/daily-reminders";
const DAY_MS: i64 = 86_400_000;
/// Nobody is reminded twice within this time, so a second run on the same day tells nobody twice.
const REMIND_EVERY_MS: i64 = 20 * 60 * 60 * 1000;
/// Sellers of one run.
const MAX_SELLERS: usize = 1000;
const MAX_LISTINGS: i64 = 50_000;
/// Half the places of the pool.
const AT_ONCE: usize = 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
struct Told {
    notified: u32,
    pushed: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
struct Reminded {
    reminded: u32,
    pushed: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
struct ApplyBy {
    notified: u32,
    due: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
struct Trust {
    recomputed: u32,
    scanned: u32,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Report {
    ok: bool,
    sellers_with_stale: usize,
    skipped: usize,
    notified: u32,
    pushed: u32,
    trust: Trust,
    response_rates: u64,
    job_posts_expired: usize,
    reranked: u64,
    stat_rows: u64,
    dispute_nudges: u32,
    teacher_check_ins: Told,
    deal_request_reminders: Reminded,
    apply_by_notices: ApplyBy,
}

type Done<T> = Result<T, Error>;

/// What the run asks of other files; the tests stand in for them.
trait Work: Send + Sync + 'static {
    fn push(&self, to: Uuid, input: PushInput) -> impl Future<Output = Done<u32>> + Send;
    fn teacher_check_ins(&self) -> impl Future<Output = Done<Told>> + Send;
    fn deal_request_reminders(&self) -> impl Future<Output = Done<Reminded>> + Send;
    fn apply_by_notices(&self) -> impl Future<Output = Done<ApplyBy>> + Send;
    fn response_rates(&self) -> impl Future<Output = Done<u64>> + Send;
    fn trust(&self) -> impl Future<Output = Done<Trust>> + Send;
    fn expire_job_posts(&self) -> impl Future<Output = Done<usize>> + Send;
    fn rerank(&self) -> impl Future<Output = Done<u64>> + Send;
    fn daily_stats(&self) -> impl Future<Output = Done<u64>> + Send;
    fn dispute_windows(&self) -> impl Future<Output = Done<u32>> + Send;
}

/// The one [`EditionScope`] of the route, made in the first run: [`Cx`] has no place for it.
type Scope = Arc<OnceLock<EditionScope>>;

struct Site {
    cx: Cx,
    scope: Scope,
}

impl Site {
    fn scope(&self) -> Done<&EditionScope> {
        if let Some(scope) = self.scope.get() {
            return Ok(scope);
        }
        let edition = EditionConfig::from_env(|name| self.cx.config.get(name).map(str::to_owned))
            .map_err(Error::Other)?;
        Ok(self
            .scope
            .get_or_init(|| EditionScope::new(self.cx.db.clone(), &edition)))
    }
}

impl Work for Site {
    async fn push(&self, to: Uuid, input: PushInput) -> Done<u32> {
        Ok(send_push_to_profile(&self.cx, to, input, &PushDelivery::default()).await?)
    }

    async fn teacher_check_ins(&self) -> Done<Told> {
        let count = send_teacher_check_ins(&self.cx.db, DbTime::now()).await?;
        Ok(Told {
            notified: count.notified,
            pushed: count.pushed,
        })
    }

    async fn deal_request_reminders(&self) -> Done<Reminded> {
        let push = ToDevices(self.cx.clone());
        let count = send_deal_request_reminders(&self.cx, &push, DbTime::now()).await;
        Ok(Reminded {
            reminded: count.reminded,
            pushed: count.pushed,
        })
    }

    async fn apply_by_notices(&self) -> Done<ApplyBy> {
        let scope = self.scope()?.scoped_listing(None, false).await;
        let scope = scope.map_err(|error| Error::Other(error.to_string()))?;
        let result = send_apply_by_notices(&self.cx.db, &scope, DbTime::now()).await?;
        Ok(ApplyBy {
            notified: result.notified,
            due: result.due,
        })
    }

    async fn response_rates(&self) -> Done<u64> {
        Ok(recompute_response_rates(&self.cx.db).await?)
    }

    async fn trust(&self) -> Done<Trust> {
        let (recomputed, scanned) = run_trust_maintenance(&self.cx).await?;
        Ok(Trust {
            recomputed,
            scanned,
        })
    }

    async fn expire_job_posts(&self) -> Done<usize> {
        let ids = expire_away_job_posts(&self.cx, DbTime::now()).await?;
        Ok(ids.len())
    }

    async fn rerank(&self) -> Done<u64> {
        recompute_rank_score_all_active(&self.cx.db)
            .await
            .map_err(|error| Error::Other(error.to_string()))
    }

    async fn daily_stats(&self) -> Done<u64> {
        Ok(rollup_listing_daily_stats(&self.cx.db).await?)
    }

    async fn dispute_windows(&self) -> Done<u32> {
        Ok(sweep_windows(&self.cx, DbTime::now()).await?)
    }
}

/// `sendPushToProfile` for the reminders of [`send_deal_request_reminders`].
struct ToDevices(Cx);

impl Push for ToDevices {
    fn send_to_profile(
        &self,
        profile: Uuid,
        payload: PushPayload,
    ) -> BoxFuture<'_, Result<u32, Error>> {
        let input = PushInput {
            title: PushText::Plain(payload.title),
            body: payload.body.map(PushText::Plain),
            url: payload.url,
            tag: payload.tag,
            badge: payload.badge,
            silent: payload.silent,
            ring: payload.ring,
        };
        Box::pin(async move {
            Ok(send_push_to_profile(&self.0, profile, input, &PushDelivery::default()).await?)
        })
    }
}

/// A seller who gets a reminder, and how many listings wait.
struct Target {
    id: Uuid,
    locale: Option<String>,
    count: i64,
}

/// The title and the text. The row in the bell is always English, the push speaks the seller's language.
fn words(l: Locale2, count: i64) -> (String, &'static str) {
    let title = match (l, count) {
        (Locale2::En, 1) => "⏰ Confirm your listing is still available".to_owned(),
        (Locale2::En, n) => format!("⏰ Confirm {n} listings are still available"),
        (Locale2::Vi, 1) => "⏰ Xác nhận tin của bạn vẫn còn".to_owned(),
        (Locale2::Vi, n) => format!("⏰ Xác nhận {n} tin vẫn còn"),
    };
    let body = match l {
        Locale2::En => "Tap to refresh availability — fresh listings rise back to the top.",
        Locale2::Vi => "Chạm để cập nhật tình trạng — tin vừa cập nhật sẽ lên đầu.",
    };
    (title, body)
}

/// The row in the bell, then the push. The row stays when the push fails.
async fn remind(db: &Db, work: &impl Work, target: &Target) -> Done<u32> {
    let (title, body) = words(Locale2::En, target.count);
    sqlx::query(
        r#"INSERT INTO "Notification" (id, "recipientId", type, title, body, read, "createdAt")
           VALUES ($1, $2, 'reminder', $3, $4, false, $5)"#,
    )
    .bind(cuid())
    .bind(target.id)
    .bind(title)
    .bind(body)
    .bind(DbTime::now())
    .execute(db.one_write())
    .await
    .map_err(DbError::from)?;
    let (title, body) = words(pick_locale(target.locale.as_deref()), target.count);
    let input = PushInput {
        title: PushText::Plain(title),
        body: Some(PushText::Plain(body.to_owned())),
        url: Some("/dashboard/availability".to_owned()),
        tag: Some("eno-availability".to_owned()),
        badge: None,
        silent: None,
        ring: None,
    };
    work.push(target.id, input).await
}

fn before(now: DbTime, ms: i64) -> DbTime {
    DbTime::from_millis(now.millis().saturating_sub(ms)).unwrap_or(now)
}

/// Every owner of a stale live listing, with the number of them. A teacher's profile is never one (teachers have a check-in of their own),
/// nor a partner's row that we keep ourselves.
async fn stale_owners(db: &Db, now: DbTime) -> Result<Vec<(Uuid, i64)>, DbError> {
    Ok(sqlx::query_as(
        r#"SELECT "ownerId", count(*) FROM (
             SELECT l.id, s."ownerId" FROM "Listing" l JOIN "Seller" s ON s.id = l."sellerId"
              WHERE l.verified AND l.status = 'active' AND l."listingType" <> $1 AND s."ownerId" IS NOT NULL
                AND NOT EXISTS (SELECT 1 FROM "PartnerPurchaseLink" k WHERE k."listingId" = l.id)
                AND (l."availabilityConfirmedAt" < $2 OR (l."availabilityConfirmedAt" IS NULL AND l."postedAt" < $2))
              ORDER BY l.id LIMIT $3
           ) stale GROUP BY "ownerId" ORDER BY min(id)"#,
    )
    .bind(TEACHER_LISTING_TYPE)
    .bind(before(now, STALE_DAYS * DAY_MS))
    .bind(MAX_LISTINGS)
    .fetch_all(db)
    .await?)
}

/// Those who want reminders, and whether they had one just now.
async fn who_wants(
    db: &Db,
    owners: &[Uuid],
    now: DbTime,
) -> Result<Vec<(Uuid, Option<String>, bool)>, DbError> {
    Ok(sqlx::query_as(
        r#"SELECT p.id, p.locale, EXISTS (SELECT 1 FROM "Notification" n
                    WHERE n."recipientId" = p.id AND n.type = 'reminder' AND n."createdAt" > $2)
             FROM "Profile" p WHERE p.id = ANY($1) AND p."dailyReminderOptIn" ORDER BY p.id"#,
    )
    .bind(owners)
    .bind(before(now, REMIND_EVERY_MS))
    .fetch_all(db)
    .await?)
}

#[derive(Debug, Default, PartialEq)]
struct Stale {
    owners: usize,
    skipped: usize,
    told: Told,
}

async fn remind_stale<W: Work>(db: &Db, work: &Arc<W>, now: DbTime) -> Done<Stale> {
    let stale = stale_owners(db, now).await?;
    let mut done = Stale {
        owners: stale.len(),
        ..Stale::default()
    };
    if stale.is_empty() {
        return Ok(done);
    }
    let asked = &stale[..stale.len().min(MAX_SELLERS)];
    let owners: Vec<Uuid> = asked.iter().map(|(id, _)| *id).collect();
    let counts: std::collections::HashMap<Uuid, i64> = asked.iter().copied().collect();
    let mut running = JoinSet::new();
    for (id, locale, recently) in who_wants(db, &owners, now).await? {
        if recently {
            done.skipped += 1;
            continue;
        }
        if running.len() >= AT_ONCE {
            add(&mut done.told, running.join_next().await);
        }
        if db.is_stopping() {
            break;
        }
        let count = counts.get(&id).copied().unwrap_or_default();
        let target = Target { id, locale, count };
        let (db, work) = (db.clone(), work.clone());
        running.spawn(async move {
            match remind(&db, &*work, &target).await {
                Ok(sent) => Some(sent),
                Err(error) => {
                    tracing::error!(profile = %target.id, %error, "[cron] reminder failed for");
                    None
                }
            }
        });
    }
    while !running.is_empty() {
        add(&mut done.told, running.join_next().await);
    }
    Ok(done)
}

fn add(told: &mut Told, ended: Option<Result<Option<u32>, tokio::task::JoinError>>) {
    match ended {
        Some(Ok(Some(sent))) => {
            told.notified += 1;
            told.pushed += sent;
        }
        Some(Err(error)) => tracing::error!(%error, "[cron] reminder failed"),
        Some(Ok(None)) | None => {}
    }
}

/// One pass, in a task of its own, so that a panic ends this pass alone, as an exception does there. An error only when the service is
/// stopping: then neither this pass nor a later one starts.
async fn pass<T, F>(db: &Db, name: &str, work: F) -> Done<T>
where
    T: Default + Send + 'static,
    F: Future<Output = Done<T>> + Send + 'static,
{
    if db.is_stopping() {
        return Err(Error::Other(format!("stopped before {name}")));
    }
    Ok(db.run_to_end(work).await.unwrap_or_else(|error| {
        tracing::error!(%error, "[cron] {name}");
        T::default()
    }))
}

/// The whole run. `now` is the clock of the reminders; each pass reads its own.
///
/// # Errors
/// When the stale listings or their owners cannot be read: no pass has run then. When the service is stopping.
async fn run<W: Work>(db: &Db, work: Arc<W>, now: DbTime) -> Done<Report> {
    macro_rules! pass {
        ($name:literal, $method:ident) => {{
            let work = work.clone();
            pass(db, $name, async move { work.$method().await }).await?
        }};
    }
    let stale = remind_stale(db, &work, now).await?;
    let teacher_check_ins = pass!("teacher check-ins", teacher_check_ins);
    let deal_request_reminders = pass!("deal-request reminders", deal_request_reminders);
    let apply_by_notices = pass!("apply-by notices", apply_by_notices);
    // Before trust, which reads them.
    let response_rates = pass!("response rates", response_rates);
    let trust = pass!("trust maintenance", trust);
    // Before the ranks, which then leave these posts out.
    let job_posts_expired = pass!("job post expiry", expire_job_posts);
    let reranked = pass!("rank re-decay", rerank);
    let stat_rows = pass!("daily stat rollup", daily_stats);
    let dispute_nudges = pass!("dispute window sweep", dispute_windows);
    Ok(Report {
        ok: true,
        sellers_with_stale: stale.owners,
        skipped: stale.skipped,
        notified: stale.told.notified,
        pushed: stale.told.pushed,
        trust,
        response_rates,
        job_posts_expired,
        reranked,
        stat_rows,
        dispute_nudges,
        teacher_check_ins,
        deal_request_reminders,
        apply_by_notices,
    })
}

/// `readDryRun(url, false)` of `route()`: this job has no dry run, so whoever asks for one is refused and nothing runs.
fn asks_for_dry_run(query: &str) -> bool {
    // `parse_query` takes one `?` off the front; a second one belongs to the first name, as in `new URL(url).searchParams`.
    js_compat::url::parse_query(&format!("?{query}"))
        .iter()
        .any(|(name, value)| {
            let name = name.to_ascii_lowercase();
            let value = text::trim(value).to_ascii_lowercase();
            let known = matches!(name.as_str(), "dry" | "dryrun" | "dry_run" | "dry-run");
            name.contains("dry") && !(known && matches!(value.as_str(), "0" | "false" | "no"))
        })
}

async fn get(
    State(cx): State<Cx>,
    Extension(scope): Extension<Scope>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Response {
    if !cron_allowed(cx.config.secret("CRON_SECRET").as_ref(), &headers) {
        return ApiError::not_cron().into_response();
    }
    if asks_for_dry_run(query.as_deref().unwrap_or_default()) {
        return ApiError::bad_request().into_response();
    }
    let db = cx.db.clone();
    let work = Arc::new(Site { cx, scope });
    answer(db, work, DbTime::now()).await
}

/// A caller that gives up does not stop the run.
async fn answer<W: Work>(db: Db, work: Arc<W>, now: DbTime) -> Response {
    let own = db.clone();
    let done = db.run_to_end(async move { run(&own, work, now).await });
    match done.await {
        Ok(report) => Json(report).into_response(),
        Err(error) => ApiError::from(error).into_response(),
    }
}

pub fn routes() -> Router<Cx> {
    without_head(
        Router::new()
            .route(PATH, only_get(get))
            .layer(Extension(Scope::default())),
    )
}

#[cfg(test)]
#[path = "cron_daily_reminders_tests.rs"]
mod tests;
