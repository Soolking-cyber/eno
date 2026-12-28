//! `src/app/api/cron/teacher-message-emails/route.ts`; unit `area:cron-teacher-message-emails#1`, note `area-cron-teacher-message-emails-1.md`.
//!
//! Every half hour: one email to each teacher somebody's unread message waits for. Who and when: [`crate::message_emails`]. How it is sent,
//! one after the other and each claimed before its send: [`crate::message_email_run`].
//!
//! `?dryRun=1` answers what a run would send now, in numbers. It claims nothing and sends nothing.
//!
//! The answer stays under 200 bytes (`eno-cron.sh` prints no more), and anything that went wrong is a 500, so that the unit fails. A
//! planned pause, and an email that may or may not have gone out, are none.
//!
//! Where it differs from TypeScript: HEAD is a 405 (decision 4), and there is no other edition (decision 18).

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashMap;

use axum::Router;
use axum::extract::{RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use eno_base::edition::Edition;
use eno_base::log::{ErrorInfo, log_error};
use eno_base::unsubscribe_token::UnsubscribeKey;
use eno_core::cx::{Cx, Error};
use eno_db::sqlx::{self, FromRow};
use eno_db::{Db, DbError, DbTime};
use eno_guard::{ApiError, Json, cron_allowed, only_get, without_head};
use eno_send::mail::Mailer;
use indexmap::IndexSet;
use js_compat::text::trim;
use serde::Serialize;
use serde_json::{Map, json};
use uuid::Uuid;

use crate::emails_teacher_messages::{TeacherMessagesInput, render_teacher_messages};
use crate::message_email_run::{
    Clock, MessageEmailJob, MessageEmailRun, Rendered, RunDeps, SystemClock, send_message_emails,
};
use crate::message_emails::{
    Audience, Claimed, EmailState, MAX_SENDS_PER_RUN, PlannedEmail, RunTotals, Stage, ThreadLedger,
    claim_message_email, load_emails_last_24h, load_unread_threads, message_email_result,
    plan_message_emails, quiet_soon, release_message_email,
};

const PATH: &str = "/api/cron/teacher-message-emails";

/// `readDryRun(url, true)`: a parameter with "dry" in its name that is not understood is a 400, and nothing runs. Who typed "dry" never
/// gets a real run.
fn read_dry_run(query: &str) -> Result<bool, ApiError> {
    let mut dry = false;
    // The `?` is the one `parse_query` drops: a second one is part of the first name, as it is for `new URL`.
    for (name, value) in js_compat::url::parse_query(&format!("?{query}")) {
        let name = name.to_ascii_lowercase();
        if !name.contains("dry") {
            continue;
        }
        let known = matches!(name.as_str(), "dry" | "dryrun" | "dry_run" | "dry-run");
        match trim(&value).to_ascii_lowercase().as_str() {
            "0" | "false" | "no" if known => {}
            "1" | "true" | "yes" if known => dry = true,
            _ => return Err(ApiError::bad_request()),
        }
    }
    Ok(dry)
}

/// The rows of these people in `TeacherMessageEmailState`.
pub(crate) async fn load_email_states(
    db: &Db,
    people: &[Uuid],
) -> Result<HashMap<Uuid, EmailState>, DbError> {
    let rows: Vec<(Uuid, Option<DbTime>, Option<DbTime>)> = sqlx::query_as(
        r#"SELECT "profileId", "lastEmailAt", "optedOutAt" FROM public."TeacherMessageEmailState" WHERE "profileId" = ANY($1)"#,
    )
    .bind(people)
    .fetch_all(db)
    .await?;
    let rows = rows
        .into_iter()
        .map(|(person, last_email_at, opted_out_at)| {
            let state = EmailState {
                last_email_at,
                opted_out_at,
            };
            (person, state)
        });
    Ok(rows.collect())
}

/// The rows of these threads in `TeacherMessageEmailThread`.
pub(crate) async fn load_thread_ledger(
    db: &Db,
    threads: &[&str],
) -> Result<HashMap<String, ThreadLedger>, DbError> {
    let rows: Vec<(String, DbTime, String)> = sqlx::query_as(
        r#"SELECT "conversationId", "emailedAt", kind FROM public."TeacherMessageEmailThread" WHERE "conversationId" = ANY($1)"#,
    )
    .bind(threads)
    .fetch_all(db)
    .await?;
    let rows = rows
        .into_iter()
        .map(|(id, emailed_at, kind)| (id, ThreadLedger { emailed_at, kind }));
    Ok(rows.collect())
}

#[derive(Default)]
struct Plan {
    /// Also those that are not due.
    unread_threads: usize,
    emails: Vec<PlannedEmail>,
}

async fn read_plan(cx: &Cx, now: i64) -> Result<Plan, DbError> {
    let threads = load_unread_threads(cx, Audience::Teacher, &[]).await?;
    if threads.is_empty() {
        return Ok(Plan::default());
    }
    let people: IndexSet<Uuid> = threads.iter().map(|thread| thread.person).collect();
    let people: Vec<Uuid> = people.into_iter().collect();
    let ids: Vec<&str> = threads.iter().map(|t| t.conversation_id.as_str()).collect();
    let (states, ledger, times) = tokio::try_join!(
        load_email_states(&cx.db, &people),
        load_thread_ledger(&cx.db, &ids),
        load_emails_last_24h(&cx.db, &people, now),
    )?;
    Ok(Plan {
        unread_threads: threads.len(),
        emails: plan_message_emails(&threads, &ledger, &states, &times, now, Audience::Teacher),
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DryRun {
    ok: bool,
    dry_run: bool,
    unread_threads: usize,
    teachers: usize,
    /// Threads due at each stage.
    first: usize,
    second: usize,
    third: usize,
    /// The quiet hours, in which nobody is due.
    quiet: bool,
    /// Whether the secret of the unsubscribe links is set. Without it every send fails.
    tokens: bool,
}

impl DryRun {
    fn of(plan: &Plan, now: i64, tokens: bool) -> Self {
        let due = |stage: Stage| {
            let due = plan.emails.iter().flat_map(|email| &email.due);
            due.filter(|thread| thread.stage == stage).count()
        };
        Self {
            ok: true,
            dry_run: true,
            unread_threads: plan.unread_threads,
            teachers: plan.emails.len(),
            first: due(Stage::First),
            second: due(Stage::Second),
            third: due(Stage::Third),
            quiet: quiet_soon(now),
            tokens,
        }
    }
}

#[derive(FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Recipient {
    profile_id: Uuid,
    full_name: String,
    private_email: Option<String>,
    profile_email: Option<String>,
}

/// Whoever has no teacher's profile any more has no address either.
async fn load_recipients(
    db: &Db,
    plan: &[PlannedEmail],
) -> Result<HashMap<Uuid, Recipient>, DbError> {
    if plan.is_empty() {
        return Ok(HashMap::new());
    }
    let people: Vec<Uuid> = plan.iter().map(|email| email.person).collect();
    let rows: Vec<Recipient> = sqlx::query_as(
        r#"SELECT t."profileId", t."fullName", o.email AS "privateEmail", p.email AS "profileEmail"
             FROM public."TeacherProfile" t
             JOIN public."Profile" p ON p.id = t."profileId"
             LEFT JOIN public."TeacherPrivate" o ON o."teacherProfileId" = t.id
            WHERE t."profileId" = ANY($1)"#,
    )
    .bind(people)
    .fetch_all(db)
    .await?;
    Ok(rows.into_iter().map(|row| (row.profile_id, row)).collect())
}

struct TeacherMessageJob<'a> {
    cx: &'a Cx,
    recipients: HashMap<Uuid, Recipient>,
    origin: &'a str,
}

impl MessageEmailJob for TeacherMessageJob<'_> {
    type Entry = PlannedEmail;
    type Claimed = Claimed;

    fn name(&self) -> &str {
        "teacher-message-emails"
    }

    fn list(&self) -> &str {
        "teacher-messages"
    }

    fn key_prefix(&self) -> &str {
        "teacher-messages"
    }

    fn profile_id(&self, e: &PlannedEmail) -> Uuid {
        e.person
    }

    /// The account's own address first: the teacher's is a copy of it from the last time the profile was saved.
    fn address_of(&self, e: &PlannedEmail) -> Option<String> {
        let recipient = self.recipients.get(&e.person)?;
        [&recipient.profile_email, &recipient.private_email]
            .into_iter()
            .flatten()
            .find(|email| !email.is_empty())
            .cloned()
    }

    async fn claim(&self, e: &PlannedEmail, at: DbTime) -> Result<Option<Claimed>, Error> {
        Ok(claim_message_email(self.cx, e, at).await?)
    }

    async fn release(&self, e: &PlannedEmail, at: DbTime, claimed: &Claimed) -> Result<(), Error> {
        let applied = claimed.applied.iter();
        let applied: Vec<_> = applied
            .map(|thread| (thread.conversation_id.clone(), thread.prev.clone()))
            .collect();
        let prev = e.prev_last_email_at;
        Ok(release_message_email(&self.cx.db, e.person, prev, at, &applied).await?)
    }

    /// ⛔ The numbers of the claim, never the plan's: a thread that was read since is not counted.
    fn render(
        &self,
        e: &PlannedEmail,
        claimed: &Claimed,
        unsubscribe_url: &str,
    ) -> Result<Rendered, Error> {
        let recipient = self.recipients.get(&e.person);
        Ok(render_teacher_messages(&TeacherMessagesInput {
            counts: claimed.counts,
            unread_threads: claimed.unread_threads,
            origin: self.origin,
            unsubscribe_url,
            recipient_name: recipient.map(|recipient| recipient.full_name.as_str()),
            site_name: Edition::Marketplace.site_name(),
        }))
    }
}

fn answer(teachers: usize, run: MessageEmailRun) -> Response {
    let result = message_email_result(&RunTotals {
        teachers,
        sent: run.sent,
        failed: run.failed,
        invalid: run.invalid,
        unknown: run.unknown,
        skipped: run.skipped,
        stopped: run.stopped,
        left: run.left,
    });
    let status = if result.ok {
        StatusCode::OK
    } else {
        StatusCode::INTERNAL_SERVER_ERROR
    };
    (status, Json(result)).into_response()
}

/// What a run needs besides the database.
struct Post {
    mailer: Mailer,
    tokens: Option<UnsubscribeKey>,
    origin: String,
}

impl Post {
    fn of(cx: &Cx) -> Self {
        let origin = cx.config.get("NEXT_PUBLIC_APP_URL").map_or_else(
            || format!("https://{}", Edition::Marketplace.site_name()),
            str::to_owned,
        );
        Self {
            mailer: Mailer::of(cx),
            tokens: UnsubscribeKey::from_env(|name| cx.config.get(name)),
            origin,
        }
    }
}

async fn run(cx: &Cx, post: &Post, dry_run: bool, clock: &dyn Clock) -> Result<Response, Error> {
    // Before the reads: the twelve minutes of a run count from here.
    let started_at = clock.now();
    let now = started_at.millis();
    let plan = read_plan(cx, now).await?;
    if dry_run {
        return Ok(Json(DryRun::of(&plan, now, post.tokens.is_some())).into_response());
    }
    let job = TeacherMessageJob {
        cx,
        recipients: load_recipients(&cx.db, &plan.emails).await?,
        origin: &post.origin,
    };
    let deps = RunDeps {
        mailer: &post.mailer,
        tokens: post.tokens.as_ref(),
        origin: &post.origin,
        max_sends: MAX_SENDS_PER_RUN,
        clock,
    };
    let done = send_message_emails(&plan.emails, &job, started_at, &deps).await;
    Ok(answer(plan.emails.len(), done))
}

/// What `route()` does with an error nobody caught: the log gets the cause, the caller `internal_error`.
fn unhandled(error: &Error) -> ApiError {
    let error = ErrorInfo {
        name: None,
        message: error.to_string(),
        stack: None,
    };
    let context = [("op", "route.unhandled"), ("path", PATH), ("method", "GET")];
    let context = context.map(|(name, value)| (name.to_owned(), value.into()));
    log_error(error, Map::from_iter(context));
    ApiError::internal()
}

async fn teacher_message_emails(
    State(cx): State<Cx>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    if !cron_allowed(cx.config.secret("CRON_SECRET").as_ref(), &headers) {
        return Err(ApiError::not_cron());
    }
    let dry_run = read_dry_run(query.as_deref().unwrap_or_default())?;
    let post = Post::of(&cx);
    if !dry_run && !post.mailer.enabled() {
        return Ok(Json(json!({ "ok": true, "mail": "disabled" })).into_response());
    }
    let own = cx.clone();
    // A caller that hangs up (curl after 900 s) does not stop the run between a claim and its email.
    cx.db
        .run_to_end(async move { run(&own, &post, dry_run, &SystemClock).await })
        .await
        .map_err(|error: Error| unhandled(&error))
}

/// HEAD is a 405 and starts nothing: Next would send the emails for it (decision 4).
pub fn routes() -> Router<Cx> {
    without_head(Router::new().route(PATH, only_get(teacher_message_emails)))
}

#[cfg(test)]
#[path = "cron_teacher_message_emails_tests.rs"]
mod tests;
