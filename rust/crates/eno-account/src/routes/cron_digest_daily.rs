//! `src/app/api/cron/digest-daily/route.ts`; unit `area:cron-digest-daily#1`, note `area-cron-digest-daily-1.md`.
//!
//! 08:45 in Vietnam. Today's share of those who agreed to the digest gets it, at most 90 a day ([`eno_base::digest_schedule`]).
//!
//! ⛔ One request for up to 100 emails, never one for each person: the limit of Resend is shared with the sign-in mails. ⛔ A repeated
//! request keeps its key, so Resend sends it once; the key stands for the site, the day in Vietnam and the ids of the batch. A second run
//! on the same day is a person's decision: with other cards Resend answers 409, which counts as failed.
//!
//! ⛔ Never to a partner, nor to an address of our own domains. ⛔ A run with any failure is a 500, and so is a day on which people are
//! left out for want of room: `eno-cron.sh` turns red on it, and somebody looks.
//!
//! `?trial=<address of an admin>` sends this week's email to that one address and never touches the list.
//!
//! Where it differs from TypeScript: HEAD is a 405 (decision 4), the address of a trial is compared without wildcards, the key of a trial
//! ends in a cuid, and when the service stops no further batch starts: those people count as failed, with the error `service_stop`.
#![warn(unused, clippy::all, clippy::todo)]

use std::future::Future;
use std::time::Duration;

use axum::Router;
use axum::extract::{RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use eno_base::digest_schedule::{
    DigestDayPlan, ict_day, ict_day_label, is_own_domain_email, plan_digest_day,
};
use eno_base::edition::{Edition, EditionConfig};
use eno_base::log::{ErrorInfo, log_error};
use eno_base::unsubscribe_token::UnsubscribeKey;
use eno_core::cx::{Cx, Error};
use eno_core::edition_scope::{EditionScope, RequestMemo};
use eno_db::{Db, DbError, DbTime, cuid};
use eno_guard::{ApiError, Json, cron_allowed, only_get, without_head};
use eno_send::mail::{BatchResult, MailMessage, Mailer};
use eno_session::admin::AdminEmails;
use eno_teachers::schools_ask::{SCHOOLS_ASK_EMAILS_PER_DAY, schools_ask_emails_today};
use js_compat::text::{is_space, to_lower_case, trim};
use js_compat::url::Query;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::digest::{DigestContent, get_digest_content, render_weekly_digest};

const PATH: &str = "/api/cron/digest-daily";
/// People of one run.
const MAX_RECIPIENTS: i64 = 5000;
/// Emails in one request, Resend's own limit.
const BATCH: usize = 100;
const BATCH_GAP: Duration = Duration::from_secs(1);
/// The waits before the second and the third try, when Resend names none.
const RETRY_DELAYS_MS: [f64; 2] = [2000.0, 6000.0];
const MAX_RETRY_WAIT_MS: f64 = 10_000.0;
/// No batch starts after this: `eno-cron.sh` waits 900 seconds for the answer.
const RUN_DEADLINE_MS: i64 = 12 * 60 * 1000;

/// One of the list, or the admin of a trial.
#[derive(Clone, Default, sqlx::FromRow)]
#[sqlx(rename_all = "camelCase", default)]
struct Person {
    id: String,
    email: String,
    display_name: Option<String>,
    /// Only what old emails carry: a profile made since `scripts/unsubscribe-token-ddl.mjs` has none.
    unsubscribe_token: Option<String>,
    official_partner: bool,
}

/// What a run needs besides the database.
trait World: Send + Sync {
    fn now(&self) -> DbTime;
    fn sleep(&self, time: Duration) -> impl Future<Output = ()> + Send;
    fn mail_enabled(&self) -> bool;
    /// The signed token that stops the mails to this account.
    fn token(&self, profile: &str) -> Option<String>;
    fn send(&self, messages: &[MailMessage], key: &str)
    -> impl Future<Output = BatchResult> + Send;
    fn plan(&self, people: &[Person], now: DbTime, reserved: i64) -> DigestDayPlan<Person> {
        plan_digest_day(people, |p| &p.id, now.millis(), reserved as f64)
    }
}

struct Live {
    mailer: Mailer,
    key: Option<UnsubscribeKey>,
}

impl World for Live {
    fn now(&self) -> DbTime {
        DbTime::now()
    }
    async fn sleep(&self, time: Duration) {
        tokio::time::sleep(time).await;
    }
    fn mail_enabled(&self) -> bool {
        self.mailer.enabled()
    }
    fn token(&self, profile: &str) -> Option<String> {
        self.key.as_ref()?.mint(profile)
    }
    async fn send(&self, messages: &[MailMessage], key: &str) -> BatchResult {
        self.mailer.send_batch(messages, key).await
    }
}

const fn site() -> Edition {
    Edition::Marketplace
}

fn origin(cx: &Cx) -> String {
    let set = cx.config.get("NEXT_PUBLIC_APP_URL").map(str::to_owned);
    set.unwrap_or_else(|| format!("https://{}", site().site_name()))
}

/// `readDryRun(url, false)`: this job has no dry run, so a request for one is refused and nothing is sent.
fn asks_for_dry_run(query: &Query) -> bool {
    query.iter().any(|(name, value)| {
        let name = name.to_ascii_lowercase();
        let known = matches!(name.as_str(), "dry" | "dryrun" | "dry_run" | "dry-run");
        let value = trim(value).to_ascii_lowercase();
        name.contains("dry") && !(known && matches!(value.as_str(), "0" | "false" | "no"))
    })
}

/// `/^[^\s@]+@[^\s@]+\.[^\s@]+$/`: refuses what Resend would refuse in every run.
fn is_plausible_email(email: &str) -> bool {
    let Some((local, domain)) = email.split_once('@') else {
        return false;
    };
    let inner_dot = |(at, c): (usize, char)| c == '.' && at > 0 && at + 1 < domain.len();
    !local.is_empty()
        && !domain.contains('@')
        && !email.contains(is_space)
        && domain.char_indices().any(inner_dot)
}

/// The admin's own profile, so that the greeting and the link to stop the mails are theirs.
async fn profile_of(db: &Db, email: &str) -> Result<Option<Person>, DbError> {
    Ok(sqlx::query_as(
        r#"SELECT p.id::text AS id, p."displayName", p."unsubscribeToken"
             FROM public."Profile" p WHERE lower(p.email) = lower($1) ORDER BY p.id LIMIT 1"#,
    )
    .bind(email)
    .fetch_optional(db)
    .await?)
}

/// In a fixed order: each batch, and so its key, is the same in a second run.
async fn recipients(db: &Db) -> Result<Vec<Person>, DbError> {
    Ok(sqlx::query_as(
        r#"SELECT p.id::text AS id, p.email, p."displayName", p."unsubscribeToken",
                  coalesce(s."officialPartner", false) AS "officialPartner"
             FROM public."Profile" p LEFT JOIN public."Seller" s ON s."ownerId" = p.id
            WHERE p."weeklyDigestOptIn" AND p.email IS NOT NULL
            ORDER BY p.id LIMIT $1"#,
    )
    .bind(MAX_RECIPIENTS)
    .fetch_all(db)
    .await?)
}

/// This week's email for `person`, to `to`. Without a secret to sign with, the stored token stands in the link: a link that works matters
/// more than a signed one.
fn message(
    world: &impl World,
    content: &DigestContent,
    origin: &str,
    person: &Person,
    to: &str,
) -> Result<MailMessage, Error> {
    let stored = || person.unsubscribe_token.clone();
    let token = if person.id.is_empty() {
        None
    } else {
        world.token(&person.id).or_else(stored)
    };
    let token = token.filter(|token| !token.is_empty());
    let unsubscribe_url = token.as_ref().map_or_else(
        || format!("{origin}/unsubscribe"),
        |token| format!("{origin}/unsubscribe?token={token}"),
    );
    let name = person.display_name.as_deref();
    let site_name = site().site_name();
    let mail = render_weekly_digest(content, origin, &unsubscribe_url, name, site_name)
        .map_err(|error| Error::Other(error.to_string()))?;
    // One click in the mail program posts there (RFC 8058).
    let headers = token.map(|token| {
        [
            (
                "List-Unsubscribe",
                format!("<{origin}/api/unsubscribe?token={token}>"),
            ),
            (
                "List-Unsubscribe-Post",
                "List-Unsubscribe=One-Click".to_owned(),
            ),
        ]
    });
    let headers = headers.into_iter().flatten();
    Ok(MailMessage {
        to: to.to_owned(),
        subject: mail.subject,
        html: mail.html,
        text: Some(mail.text),
        headers: headers
            .map(|(name, value)| (name.to_owned(), value))
            .collect(),
        ..MailMessage::default()
    })
}

fn batch_key(today: &str, people: &[Person]) -> String {
    use std::fmt::Write as _;
    let ids: Vec<&str> = people.iter().map(|p| p.id.as_str()).collect();
    let mut key = format!("weekly-digest:{}:{today}:", site().site_name());
    for byte in Sha256::digest(ids.join(",")).iter().take(16) {
        let _ = write!(key, "{byte:02x}");
    }
    key
}

/// As `setTimeout` takes it: whole milliseconds.
fn retry_wait(asked_ms: Option<f64>, otherwise_ms: f64) -> Duration {
    let ms = asked_ms.unwrap_or(otherwise_ms).min(MAX_RETRY_WAIT_MS);
    // From 0 to 10,000 here.
    Duration::from_millis(ms.max(0.0) as u64)
}

#[derive(Debug, Default)]
struct Tally {
    sent: usize,
    failed: usize,
    retried: usize,
    /// Each once, in the order they came.
    errors: Vec<String>,
}

impl Tally {
    fn error(&mut self, error: String) {
        if !error.is_empty() && !self.errors.contains(&error) {
            self.errors.push(error);
        }
    }
}

async fn send_all(
    db: &Db,
    world: &impl World,
    content: &DigestContent,
    origin: &str,
    due: &[Person],
    today: &str,
) -> Result<Tally, Error> {
    let started = world.now();
    let mut tally = Tally::default();
    for (i, chunk) in due.chunks(BATCH).enumerate() {
        let late = world.now().millis() - started.millis() > RUN_DEADLINE_MS;
        if late || db.is_stopping() {
            tally.failed += due.len() - i * BATCH;
            tally.error(if late { "deadline" } else { "service_stop" }.to_owned());
            break;
        }
        if i > 0 {
            world.sleep(BATCH_GAP).await;
        }
        let messages: Result<Vec<_>, _> = chunk
            .iter()
            .map(|p| message(world, content, origin, p, &p.email))
            .collect();
        let messages = messages?;
        let key = batch_key(today, chunk);
        let mut result = world.send(&messages, &key).await;
        for delay in RETRY_DELAYS_MS {
            if !result.retryable || db.is_stopping() {
                break;
            }
            tally.retried += 1;
            world.sleep(retry_wait(result.retry_after_ms, delay)).await;
            result = world.send(&messages, &key).await;
        }
        tally.error(result.error.unwrap_or_default());
        let accepted = result.ok.iter().filter(|ok| **ok).count();
        tally.sent += accepted;
        tally.failed += chunk.len().saturating_sub(accepted);
    }
    Ok(tally)
}

fn log(error: &impl std::fmt::Display, context: &[(&str, &str)]) {
    let error = ErrorInfo {
        name: None,
        message: error.to_string(),
        stack: None,
    };
    let context = context.iter();
    let context = context.map(|(name, value)| ((*name).to_owned(), Value::from(*value)));
    log_error(error, Map::from_iter(context));
}

/// The body, and whether the answer is a 200.
type Answer = (bool, Value);

/// The entries of `parts` in their order.
fn body(parts: impl IntoIterator<Item = Value>) -> Value {
    let mut all = Map::new();
    for part in parts {
        if let Value::Object(part) = part {
            all.extend(part);
        }
    }
    all.into()
}

async fn send_trial(
    cx: &Cx,
    world: &impl World,
    content: &DigestContent,
    to: &str,
    counts: Value,
) -> Result<Answer, Error> {
    let person = profile_of(&cx.db, to).await?.unwrap_or_default();
    let mut message = message(world, content, &origin(cx), &person, to)?;
    message.subject = format!("[Trial] {}", message.subject);
    // A key of its own each time: a second trial after a change is no repetition.
    let key = format!("weekly-digest-trial:{}:{}", site().site_name(), cuid());
    let result = world.send(&[message], &key).await;
    let sent = result.ok.first() == Some(&true);
    let said = json!({ "ok": sent, "trial": true, "sent": sent, "error": result.error });
    Ok((sent, body([said, counts])))
}

/// `trial`: the address of an admin, in small letters.
async fn run(cx: &Cx, world: &impl World, trial: Option<&str>) -> Result<Answer, Error> {
    let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned))
        .map_err(Error::Other)?;
    let scope = EditionScope::new(cx.db.clone(), &edition);
    let content = get_digest_content(&cx.db, &scope, Some(&RequestMemo::new()), world.now())
        .await
        .map_err(|error| Error::Other(error.to_string()))?;
    let counts =
        json!({ "apartments": content.apartments.len(), "teachers": content.teachers.len() });
    if content.apartments.is_empty() && content.teachers.is_empty() {
        let said = json!({ "ok": true, "skipped": "no_content" });
        return Ok((true, body([said, counts])));
    }
    if !world.mail_enabled() {
        let said = json!({ "ok": true, "mail": "disabled" });
        return Ok((true, body([said, counts])));
    }
    if let Some(to) = trial {
        return send_trial(cx, world, &content, to, counts).await;
    }

    let recipients = recipients(&cx.db).await?;
    let read = recipients.len();
    let (plausible, invalid): (Vec<_>, Vec<_>) = recipients
        .into_iter()
        .partition(|p| is_plausible_email(&p.email));
    let (partners, others): (Vec<_>, Vec<_>) =
        plausible.into_iter().partition(|p| p.official_partner);
    let (ours, eligible): (Vec<_>, Vec<_>) = others
        .into_iter()
        .partition(|p| is_own_domain_email(&p.email));
    let list = json!({
        "recipients": read,
        "eligible": eligible.len(),
        "excludedPartner": partners.len(),
        "excludedOwnDomain": ours.len(),
        "skippedInvalid": invalid.len(),
    });

    let now = world.now();
    // The mails to teachers about schools, sent just before, come out of the same quota. If they cannot be counted, as many as there can be.
    let reserved = schools_ask_emails_today(cx, now).await;
    let reserved = reserved.unwrap_or_else(|error| {
        log(&error, &[("op", "digest.schools-ask-reserve")]);
        SCHOOLS_ASK_EMAILS_PER_DAY
    });
    let (cycle_days, slot, due, skipped_over_capacity, over_capacity) =
        match world.plan(&eligible, now, reserved) {
            DigestDayPlan::NotStarted { starts_on } => {
                let said = json!({ "ok": true, "skipped": "not_started", "startsOn": starts_on });
                return Ok((true, body([said, list, counts])));
            }
            DigestDayPlan::Started {
                cycle_days,
                slot,
                due,
                skipped_over_capacity,
                over_capacity,
            } => (cycle_days, slot, due, skipped_over_capacity, over_capacity),
        };
    let today = ict_day_label(ict_day(now.millis()));
    let tally = send_all(&cx.db, world, &content, &origin(cx), &due, &today).await?;
    let ok = tally.failed == 0;
    let day = json!({
        "truncated": i64::try_from(read) == Ok(MAX_RECIPIENTS),
        "day": today,
        "cycleDays": cycle_days,
        "slot": slot,
        "due": due.len(),
        "skippedOverCapacity": skipped_over_capacity,
        "overCapacity": over_capacity,
        "sent": tally.sent,
        "failed": tally.failed,
        "retried": tally.retried,
        "errors": tally.errors,
    });
    let body = body([json!({ "ok": ok }), list, day, counts]);
    Ok((ok && !over_capacity, body))
}

fn answer(done: Result<Answer, Error>) -> Response {
    match done {
        Ok((true, body)) => Json(body).into_response(),
        Ok((false, body)) => (StatusCode::INTERNAL_SERVER_ERROR, Json(body)).into_response(),
        Err(error) => {
            // What `route()` does with an error nobody caught.
            let context = [("op", "route.unhandled"), ("path", PATH), ("method", "GET")];
            log(&error, &context);
            ApiError::internal().into_response()
        }
    }
}

/// Everything after the check of the secret. `query`: without its `?`.
async fn serve<W: World + 'static>(cx: Cx, world: W, query: &str) -> Response {
    // The `?` is the one `Query::parse` drops: a second one is part of the first name, as it is for `new URL`.
    let query = Query::parse(&format!("?{query}"));
    if asks_for_dry_run(&query) {
        return ApiError::bad_request().into_response();
    }
    let trial = query
        .get("trial")
        .map(|address| to_lower_case(trim(address)));
    // ⛔ Refused before anything is read: a wrong address never falls through to the list.
    if trial.is_some() && !AdminEmails::from_config(&cx.config).contains(trial.as_deref()) {
        let refusal = json!({ "ok": false, "error": "trial_address_not_allowed" });
        return (StatusCode::BAD_REQUEST, Json(refusal)).into_response();
    }
    let db = cx.db.clone();
    // A caller that hangs up (curl after 900 s) does not stop the run between two batches.
    let done = db.run_to_end(async move { run(&cx, &world, trial.as_deref()).await });
    answer(done.await)
}

async fn send_digest(
    State(cx): State<Cx>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Response {
    if !cron_allowed(cx.config.secret("CRON_SECRET").as_ref(), &headers) {
        return ApiError::not_cron().into_response();
    }
    let world = Live {
        mailer: Mailer::of(&cx),
        key: UnsubscribeKey::from_env(|name| cx.config.get(name)),
    };
    serve(cx, world, query.as_deref().unwrap_or_default()).await
}

/// HEAD is a 405 and starts nothing: Next would send the emails for it (decision 4).
pub fn routes() -> Router<Cx> {
    without_head(Router::new().route(PATH, only_get(send_digest)))
}

#[cfg(test)]
#[path = "cron_digest_daily_tests.rs"]
mod tests;
