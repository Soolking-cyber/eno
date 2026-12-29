//! `src/app/api/cron/teacher-schools-ask/route.ts`; unit `area:cron-teacher-schools-ask#1`, note `area-cron-teacher-schools-ask-1.md`.
//!
//! The daily run of the schools ask: mails still owed first, then new chat messages, each followed by its mail. Who, what and the mail
//! budget: [`crate::schools_ask`].
//!
//! ⛔ One teacher's error never stops the run: it is counted, and the unit goes red (500) at the end. The answer stays under 200 bytes
//! (`eno-cron.sh` prints no more) and names no one.
//!
//! Where it differs from TypeScript: HEAD is a 405 (decision 4), and a run that the service's stop cuts short is a 500.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::future::Future;

use axum::Router;
use axum::extract::{RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use eno_base::edition::{Edition, EditionConfig};
use eno_base::log::{ErrorInfo, log_error};
use eno_core::cx::{Cx, Error};
use eno_db::DbTime;
use eno_guard::{ApiError, Json, cron_allowed, only_get, without_head};
use eno_listings::rental_check_desk::rental_operator_email;
use eno_session::admin::AdminEmails;
use js_compat::text::{to_lower_case, trim};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::job_dms_desk::{jobs_operator_email, resolve_jobs_operator_profile_id};
use crate::job_dms_run::is_quiet;
use crate::schools_ask::{
    AskOutcome, Candidate, EmailOutcome, SCHOOLS_ASK_EMAILS_PER_DAY, SCHOOLS_ASK_PER_RUN,
    SchoolStats, email_schools_ask, in_email_window, school_stats, schools_ask_candidates,
    schools_ask_emails_owed, schools_ask_emails_today, schools_ask_ready, send_schools_ask_message,
};

const PATH: &str = "/api/cron/teacher-schools-ask";

/// `readDryRun(url, true)`. `None` is a 400 and nothing runs: whoever typed "dry" never gets a real run.
fn read_dry_run(query: &str) -> Option<bool> {
    let mut dry = false;
    // The `?` is the one `parse_query` drops: a second one is part of the first name, as it is for `new URL`.
    for (name, value) in js_compat::url::parse_query(&format!("?{query}")) {
        let name = name.to_ascii_lowercase();
        if !name.contains("dry") {
            continue;
        }
        if !matches!(name.as_str(), "dry" | "dryrun" | "dry_run" | "dry-run") {
            return None;
        }
        match trim(&value).to_ascii_lowercase().as_str() {
            "0" | "false" | "no" => {}
            "1" | "true" | "yes" => dry = true,
            _ => return None,
        }
    }
    Some(dry)
}

/// The addresses no ask and no mail goes to: this service's admins and desk operators.
fn excluded_emails(cx: &Cx) -> Result<Vec<String>, Error> {
    let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned))
        .map_err(Error::Other)?;
    let mut excluded = AdminEmails::from_config(&cx.config).0;
    excluded.extend(edition.hidden_desk_emails);
    excluded.push(rental_operator_email());
    excluded.push(jobs_operator_email(&cx.config));
    excluded.retain(|email| !email.is_empty());
    Ok(excluded.iter().map(|email| to_lower_case(email)).collect())
}

/// What a run asks of the clock, the database and the mail service.
trait World: Sync {
    fn now(&self) -> DbTime;
    fn is_stopping(&self) -> bool;
    fn ready(&self) -> impl Future<Output = Result<bool, Error>> + Send;
    fn candidates(
        &self,
        now: DbTime,
        excluded: &[String],
    ) -> impl Future<Output = Result<Vec<Candidate>, Error>> + Send;
    fn owed(
        &self,
        excluded: &[String],
    ) -> impl Future<Output = Result<Vec<Candidate>, Error>> + Send;
    fn operator(&self) -> impl Future<Output = Result<Option<Uuid>, Error>> + Send;
    fn stats(&self) -> impl Future<Output = Result<SchoolStats, Error>> + Send;
    fn emails_today(&self, now: DbTime) -> impl Future<Output = Result<i64, Error>> + Send;
    fn ask(
        &self,
        teacher: &Candidate,
        operator: Uuid,
        stats: SchoolStats,
    ) -> impl Future<Output = Result<AskOutcome, Error>> + Send;
    fn email(
        &self,
        teacher: &Candidate,
        stats: SchoolStats,
    ) -> impl Future<Output = Result<EmailOutcome, Error>> + Send;
}

struct Live {
    cx: Cx,
    /// `NEXT_PUBLIC_APP_URL`, else the site's own address.
    origin: String,
}

impl Live {
    fn of(cx: Cx) -> Self {
        let origin = cx.config.get("NEXT_PUBLIC_APP_URL").map_or_else(
            || format!("https://{}", Edition::Marketplace.site_name()),
            str::to_owned,
        );
        Self { cx, origin }
    }
}

impl World for Live {
    fn now(&self) -> DbTime {
        DbTime::now()
    }
    fn is_stopping(&self) -> bool {
        self.cx.db.is_stopping()
    }
    async fn ready(&self) -> Result<bool, Error> {
        schools_ask_ready(&self.cx).await
    }
    async fn candidates(&self, now: DbTime, excluded: &[String]) -> Result<Vec<Candidate>, Error> {
        schools_ask_candidates(&self.cx, now, excluded).await
    }
    async fn owed(&self, excluded: &[String]) -> Result<Vec<Candidate>, Error> {
        schools_ask_emails_owed(&self.cx, excluded).await
    }
    async fn operator(&self) -> Result<Option<Uuid>, Error> {
        Ok(resolve_jobs_operator_profile_id(&self.cx.db, &self.cx.config).await?)
    }
    async fn stats(&self) -> Result<SchoolStats, Error> {
        school_stats(&self.cx).await
    }
    async fn emails_today(&self, now: DbTime) -> Result<i64, Error> {
        schools_ask_emails_today(&self.cx, now).await
    }
    async fn ask(
        &self,
        teacher: &Candidate,
        operator: Uuid,
        stats: SchoolStats,
    ) -> Result<AskOutcome, Error> {
        send_schools_ask_message(&self.cx, teacher, operator, stats, &self.origin).await
    }
    async fn email(&self, teacher: &Candidate, stats: SchoolStats) -> Result<EmailOutcome, Error> {
        email_schools_ask(&self.cx, teacher, stats, &self.origin).await
    }
}

/// The mails of one run: what is left of the day's budget, shared by the owed mails and the new ones.
struct Mails {
    budget: i64,
    stopped: bool,
    sent: u64,
    failed: u64,
}

impl Mails {
    /// ⛔ An error stays in here: a mail that failed never counts as a failed ask.
    async fn send(&mut self, world: &impl World, teacher: &Candidate, stats: SchoolStats) {
        if self.stopped || self.budget <= 0 || !in_email_window(world.now()) {
            return;
        }
        match world.email(teacher, stats).await {
            Ok(EmailOutcome::Sent | EmailOutcome::Unknown) => {
                self.sent += 1;
                self.budget -= 1;
            }
            Ok(EmailOutcome::Stop) => self.stopped = true,
            Ok(EmailOutcome::Refused) => self.failed += 1,
            Ok(EmailOutcome::Skipped) => {}
            Err(error) => {
                self.failed += 1;
                tracing::error!(%error, "[schools-ask] email");
            }
        }
    }
}

/// The status and the body.
type Answer = (StatusCode, Value);

/// `None`: the service stops, and teachers are left who were not looked at.
async fn run(world: &impl World, excluded: Excluded, dry: bool) -> Result<Option<Answer>, Error> {
    let ok = |body| Ok(Some((StatusCode::OK, body)));
    if !world.ready().await? {
        return ok(json!({ "ok": true, "skipped": "no_table" }));
    }
    let now = world.now();
    let excluded = excluded?;
    let candidates = world.candidates(now, &excluded).await?;
    let eligible = candidates.len();
    if dry {
        let owed = world.owed(&excluded).await?.len();
        let with_email = candidates.iter().filter(|teacher| teacher.email_ok).count();
        return ok(json!({
            "ok": true, "dryRun": true, "eligible": eligible, "withEmail": with_email, "owed": owed,
            "wouldAsk": eligible.min(SCHOOLS_ASK_PER_RUN),
        }));
    }
    if is_quiet(now.millis()) {
        return ok(json!({ "ok": true, "stopped": "quiet" }));
    }
    let Some(operator) = world.operator().await? else {
        return ok(json!({ "ok": false, "error": "no_operator" }));
    };
    let stats = world.stats().await?;
    let budget = if in_email_window(now) {
        (SCHOOLS_ASK_EMAILS_PER_DAY - world.emails_today(now).await?).max(0)
    } else {
        0
    };
    let mut mails = Mails {
        budget,
        stopped: false,
        sent: 0,
        failed: 0,
    };
    let (mut asked, mut held, mut failed) = (0_usize, 0_usize, 0_usize);
    let cut_short = |asked, held, failed, emailed| {
        tracing::warn!(
            asked,
            held,
            failed,
            emailed,
            "[schools-ask] cut short by a stop"
        );
    };
    for teacher in world.owed(&excluded).await? {
        if world.is_stopping() {
            cut_short(asked, held, failed, mails.sent);
            return Ok(None);
        }
        mails.send(world, &teacher, stats).await;
    }
    for teacher in candidates.iter().take(SCHOOLS_ASK_PER_RUN) {
        if world.is_stopping() {
            cut_short(asked, held, failed, mails.sent);
            return Ok(None);
        }
        if is_quiet(world.now().millis()) {
            break;
        }
        match world.ask(teacher, operator, stats).await {
            Ok(AskOutcome::Held) => held += 1,
            Ok(AskOutcome::Sent) => {
                asked += 1;
                mails.send(world, teacher, stats).await;
            }
            Err(error) => {
                failed += 1;
                tracing::error!(%error, "[schools-ask] ask");
            }
        }
    }
    let left = eligible.saturating_sub(asked + held + failed);
    let body = json!({
        "ok": failed == 0, "asked": asked, "held": held, "failed": failed,
        "emailed": mails.sent, "emailFailed": mails.failed, "left": left,
    });
    let status = if failed > 0 {
        StatusCode::INTERNAL_SERVER_ERROR
    } else {
        StatusCode::OK
    };
    Ok(Some((status, body)))
}

/// Read before the run, and looked at where TypeScript reads it: after the table is found.
type Excluded = Result<Vec<String>, Error>;

/// What `route()` does with an error nobody caught: the log gets the cause, the timer `internal_error`.
fn unhandled(error: &Error) -> ApiError {
    let error = ErrorInfo {
        name: None,
        message: error.to_string(),
        stack: None,
    };
    let context = [("op", "route.unhandled"), ("path", PATH), ("method", "GET")];
    let context = context.map(|(name, value)| (name.to_owned(), Value::from(value)));
    log_error(error, Map::from_iter(context));
    ApiError::internal()
}

fn respond(answer: Result<Option<Answer>, Error>) -> Result<Response, ApiError> {
    match answer.map_err(|error| unhandled(&error))? {
        Some((status, body)) => Ok((status, Json(body)).into_response()),
        None => Err(ApiError::internal()),
    }
}

async fn teacher_schools_ask(
    State(cx): State<Cx>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    if !cron_allowed(cx.config.secret("CRON_SECRET").as_ref(), &headers) {
        return Err(ApiError::not_cron());
    }
    let dry =
        read_dry_run(query.as_deref().unwrap_or_default()).ok_or_else(ApiError::bad_request)?;
    let db = cx.db.clone();
    let excluded = excluded_emails(&cx);
    let world = Live::of(cx);
    // A caller that hangs up (curl after 900 s) does not stop the run between a claim and its mail.
    let work = async move { Ok::<_, Error>(respond(run(&world, excluded, dry).await)) };
    db.run_to_end(work)
        .await
        .map_err(|error| unhandled(&error))?
}

/// HEAD is a 405 and starts nothing: Next would send the messages and mails for it (decision 4).
pub fn routes() -> Router<Cx> {
    without_head(Router::new().route(PATH, only_get(teacher_schools_ask)))
}

#[cfg(test)]
#[path = "cron_teacher_schools_ask_tests.rs"]
mod tests;
