//! `src/app/api/cron/reply-reminders/route.ts`; unit `area:cron-reply-reminders#1`, note `area-cron-reply-reminders-1.md`.
//!
//! Every 30 minutes, two emails. Sellers hear of an unread message about any listing but a teacher's, an hour and a day after it; ⛔ never
//! the shops that eno's own team answers. Then teachers who opened a message and wrote nothing back, once ([`crate::read_unanswered`]).
//!
//! ⛔ Somebody due both gets one: the second claim finds the person's row moved on, and a later run carries it. Do not read the rows again
//! between the lists. `list=messages` is one switch over every email about chats.
//!
//! Where it differs from TypeScript: HEAD is a 405 and starts nothing (decision 4).

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{HashMap, HashSet};
use std::future::Future;

use axum::Router;
use axum::extract::{RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use eno_base::admin_macros::{Locale2, pick_locale};
use eno_base::edition::Edition;
use eno_base::log::{ErrorInfo, log_error};
use eno_base::site_identity::{SiteCfg, site_origin};
use eno_base::unsubscribe_token::UnsubscribeKey;
use eno_core::cx::{Cx, Error};
use eno_db::{Db, DbError, DbTime, sqlx};
use eno_guard::{ApiError, Json, cron_allowed, only_get, without_head};
use eno_messages::partner_inbox::partner_inbox_sellers;
use eno_send::emails_layout::EmailLang;
use eno_send::mail::{Mailer, mail_enabled};
use js_compat::{text, url::Query};
use serde::Serialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::emails_reply_reminder::{render_read_unanswered, render_seller_messages};
use crate::message_email_run::{
    MessageEmailJob, MessageEmailRun, Rendered, RunDeps, SystemClock, send_message_emails,
};
use crate::message_emails::{
    Audience, Claimed, EmailState, MAX_SENDS_PER_RUN, PlannedEmail, RunTotals, Stage, ThreadLedger,
    Times, claim_message_email, load_emails_last_24h, load_unread_threads, message_email_result,
    plan_message_emails, quiet_soon, release_message_email,
};
use crate::read_unanswered::{
    DueRead, PlannedReadEmail, claim_read_email, load_read_threads, plan_read_emails,
};

const PATH: &str = "/api/cron/reply-reminders";
const LIST: &str = "messages";

/// `readDryRun(url, true)`. `None` is a 400 and nothing runs: whoever typed "dry" never gets a real run.
fn read_dry_run(query: &str) -> Option<bool> {
    let mut dry = false;
    // The `&` keeps a second `?` as part of the first name, as `new URL` does; the parser would drop it.
    for (name, value) in Query::parse(&format!("&{query}")).iter() {
        let name = name.to_ascii_lowercase();
        if !name.contains("dry") {
            continue;
        }
        if !matches!(name.as_str(), "dry" | "dryrun" | "dry_run" | "dry-run") {
            return None;
        }
        match text::trim(value).to_ascii_lowercase().as_str() {
            "0" | "false" | "no" => {}
            "1" | "true" | "yes" => dry = true,
            _ => return None,
        }
    }
    Some(dry)
}

/// What both emails need besides their plan.
struct Desk {
    cx: Cx,
    origin: String,
    /// Address and stored language of everybody in a plan.
    people: HashMap<Uuid, (Option<String>, Option<String>)>,
}

impl Desk {
    fn address(&self, person: Uuid) -> Option<String> {
        self.people.get(&person)?.0.clone()
    }

    fn lang(&self, person: Uuid) -> EmailLang {
        let locale = self.people.get(&person).and_then(|p| p.1.as_deref());
        match pick_locale(locale) {
            Locale2::Vi => EmailLang::Vi,
            Locale2::En => EmailLang::En,
        }
    }
}

struct Sellers<'a>(&'a Desk);

impl MessageEmailJob for Sellers<'_> {
    type Entry = PlannedEmail;
    type Claimed = Claimed;

    fn name(&self) -> &str {
        "reply-reminders:sellers"
    }
    fn list(&self) -> &str {
        LIST
    }
    fn key_prefix(&self) -> &str {
        "reply-reminders/seller"
    }
    fn profile_id(&self, email: &PlannedEmail) -> Uuid {
        email.person
    }
    fn address_of(&self, email: &PlannedEmail) -> Option<String> {
        self.0.address(email.person)
    }
    async fn claim(&self, email: &PlannedEmail, at: DbTime) -> Result<Option<Claimed>, Error> {
        Ok(claim_message_email(&self.0.cx, email, at).await?)
    }
    async fn release(
        &self,
        email: &PlannedEmail,
        at: DbTime,
        claimed: &Claimed,
    ) -> Result<(), Error> {
        let applied = claimed.applied.iter();
        let applied: Vec<_> = applied
            .map(|thread| (thread.conversation_id.clone(), thread.prev.clone()))
            .collect();
        let prev = email.prev_last_email_at;
        Ok(release_message_email(&self.0.cx.db, email.person, prev, at, &applied).await?)
    }
    fn render(
        &self,
        email: &PlannedEmail,
        claimed: &Claimed,
        unsubscribe_url: &str,
    ) -> Result<Rendered, Error> {
        let [first, second, _] = claimed.counts;
        let (lang, site) = (self.0.lang(email.person), Edition::Marketplace.site_name());
        Ok(render_seller_messages(
            first,
            second,
            lang,
            &self.0.origin,
            unsubscribe_url,
            site,
        ))
    }
}

struct Teachers<'a>(&'a Desk);

impl MessageEmailJob for Teachers<'_> {
    type Entry = PlannedReadEmail;
    type Claimed = Vec<DueRead>;

    fn name(&self) -> &str {
        "reply-reminders:teachers"
    }
    fn list(&self) -> &str {
        LIST
    }
    fn key_prefix(&self) -> &str {
        "reply-reminders/teacher"
    }
    fn profile_id(&self, email: &PlannedReadEmail) -> Uuid {
        email.person
    }
    fn address_of(&self, email: &PlannedReadEmail) -> Option<String> {
        self.0.address(email.person)
    }
    async fn claim(
        &self,
        email: &PlannedReadEmail,
        at: DbTime,
    ) -> Result<Option<Vec<DueRead>>, Error> {
        Ok(claim_read_email(&self.0.cx, email, at).await?)
    }
    async fn release(
        &self,
        email: &PlannedReadEmail,
        at: DbTime,
        claimed: &Vec<DueRead>,
    ) -> Result<(), Error> {
        let applied = claimed.iter();
        let applied: Vec<_> = applied
            .map(|thread| (thread.conversation_id.clone(), thread.prev.clone()))
            .collect();
        let prev = email.prev_last_email_at;
        Ok(release_message_email(&self.0.cx.db, email.person, prev, at, &applied).await?)
    }
    fn render(
        &self,
        _: &PlannedReadEmail,
        claimed: &Vec<DueRead>,
        unsubscribe_url: &str,
    ) -> Result<Rendered, Error> {
        let site = Edition::Marketplace.site_name();
        Ok(render_read_unanswered(
            claimed.len(),
            &self.0.origin,
            unsubscribe_url,
            site,
        ))
    }
}

/// The loop that sends one list. The tests have one that sends nothing.
trait Post: Sync {
    fn send<J: MessageEmailJob>(
        &self,
        plan: &[J::Entry],
        job: &J,
        started_at: DbTime,
    ) -> impl Future<Output = MessageEmailRun> + Send;
}

/// The mails and links of this service.
struct Resend {
    mailer: Mailer,
    tokens: Option<UnsubscribeKey>,
    origin: String,
}

impl Resend {
    fn of(cx: &Cx) -> Self {
        Self {
            mailer: Mailer::of(cx),
            tokens: UnsubscribeKey::from_env(|name| cx.config.get(name)),
            origin: origin(cx),
        }
    }
}

impl Post for Resend {
    async fn send<J: MessageEmailJob>(
        &self,
        plan: &[J::Entry],
        job: &J,
        started_at: DbTime,
    ) -> MessageEmailRun {
        let deps = RunDeps {
            mailer: &self.mailer,
            tokens: self.tokens.as_ref(),
            origin: &self.origin,
            max_sends: MAX_SENDS_PER_RUN,
            clock: &SystemClock,
        };
        send_message_emails(plan, job, started_at, &deps).await
    }
}

fn origin(cx: &Cx) -> String {
    site_origin(&SiteCfg::new(cx.config.get("NEXT_PUBLIC_APP_URL"))).to_owned()
}

/// `eno-cron.sh` prints only its first 200 bytes.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DryRun {
    ok: bool,
    dry_run: bool,
    /// Threads.
    unread: usize,
    /// People, here and in `teachers`.
    sellers: usize,
    /// Threads at that stage.
    first: usize,
    second: usize,
    /// Threads read and left, those not due as well.
    read: usize,
    teachers: usize,
    quiet: bool,
    tokens: bool,
}

type StateRow = (Uuid, Option<DbTime>, Option<DbTime>);

async fn states(db: &Db, people: &[Uuid]) -> Result<HashMap<Uuid, EmailState>, DbError> {
    let rows: Vec<StateRow> = sqlx::query_as(
        r#"SELECT "profileId", "lastEmailAt", "optedOutAt" FROM public."TeacherMessageEmailState" WHERE "profileId" = ANY($1)"#,
    )
    .bind(people)
    .fetch_all(db)
    .await?;
    let state = |(person, last_email_at, opted_out_at)| {
        let state = EmailState {
            last_email_at,
            opted_out_at,
        };
        (person, state)
    };
    Ok(rows.into_iter().map(state).collect())
}

async fn ledger(db: &Db, threads: &[String]) -> Result<HashMap<String, ThreadLedger>, DbError> {
    let rows: Vec<(String, DbTime, String)> = sqlx::query_as(
        r#"SELECT "conversationId", "emailedAt", kind FROM public."TeacherMessageEmailThread" WHERE "conversationId" = ANY($1)"#,
    )
    .bind(threads)
    .fetch_all(db)
    .await?;
    let row = |(id, emailed_at, kind)| (id, ThreadLedger { emailed_at, kind });
    Ok(rows.into_iter().map(row).collect())
}

/// The status and the body.
type Answer = (StatusCode, Value);

/// The questions go out one after the other, where TypeScript asks several at once: a job may hold few of the pool's places (decision 5).
async fn run(cx: Cx, post: &impl Post, now: DbTime, dry_run: bool) -> Result<Answer, DbError> {
    let (db, now_ms) = (&cx.db, now.millis());
    let skip = partner_inbox_sellers(db).await?;
    let skip: Vec<String> = skip.into_iter().map(|shop| shop.id).collect();
    let unread = load_unread_threads(&cx, Audience::Seller, &skip).await?;
    let read = load_read_threads(&cx, now_ms).await?;
    let mut seen = HashSet::new();
    let waiting = unread.iter().map(|thread| thread.person);
    let mut people: Vec<Uuid> = waiting
        .chain(read.iter().map(|thread| thread.person))
        .collect();
    people.retain(|person| seen.insert(*person));
    let (states, ledger, times) = if people.is_empty() {
        (HashMap::new(), HashMap::new(), Times::new())
    } else {
        let threads: Vec<String> = unread.iter().map(|t| t.conversation_id.clone()).collect();
        (
            states(db, &people).await?,
            ledger(db, &threads).await?,
            load_emails_last_24h(db, &people, now_ms).await?,
        )
    };
    let sellers = plan_message_emails(&unread, &ledger, &states, &times, now_ms, Audience::Seller);
    let teachers = plan_read_emails(&read, &states, &times, now_ms);

    if dry_run {
        let due = || sellers.iter().flat_map(|email| &email.due);
        let at = |stage| due().filter(|thread| thread.stage == stage).count();
        let body = json!(DryRun {
            ok: true,
            dry_run: true,
            unread: unread.len(),
            sellers: sellers.len(),
            first: at(Stage::First),
            second: at(Stage::Second),
            read: read.len(),
            teachers: teachers.len(),
            quiet: quiet_soon(now_ms),
            tokens: UnsubscribeKey::from_env(|name| cx.config.get(name)).is_some(),
        });
        return Ok((StatusCode::OK, body));
    }

    let ids = sellers.iter().map(|email| email.person);
    let ids: Vec<Uuid> = ids
        .chain(teachers.iter().map(|email| email.person))
        .collect();
    let people: Vec<(Uuid, Option<String>, Option<String>)> =
        sqlx::query_as(r#"SELECT id, email, locale FROM public."Profile" WHERE id = ANY($1)"#)
            .bind(ids)
            .fetch_all(db)
            .await?;
    let people = people.into_iter();
    let desk = Desk {
        origin: origin(&cx),
        people: people
            .map(|(id, email, locale)| (id, (email, locale)))
            .collect(),
        cx,
    };
    let first = post.send(&sellers, &Sellers(&desk), now).await;
    // ⛔ What stops the first list (the quota, the quiet hours, the deadline) stops the second too.
    let second = if first.stopped.is_some() {
        None
    } else {
        Some(post.send(&teachers, &Teachers(&desk), now).await)
    };
    let body = message_email_result(&both(
        sellers.len(),
        teachers.len(),
        &first,
        second.as_ref(),
    ));
    let status = if body.ok {
        StatusCode::OK
    } else {
        StatusCode::INTERNAL_SERVER_ERROR
    };
    Ok((status, json!(body)))
}

/// The two lists as one run. No `second`: it was not begun, and all of its people are left.
fn both(
    sellers: usize,
    teachers: usize,
    first: &MessageEmailRun,
    second: Option<&MessageEmailRun>,
) -> RunTotals {
    let sum = |count: fn(&MessageEmailRun) -> u32| count(first) + second.map_or(0, count);
    let stopped = first.stopped.as_ref();
    RunTotals {
        teachers: sellers + teachers,
        sent: sum(|run| run.sent),
        failed: sum(|run| run.failed),
        invalid: sum(|run| run.invalid),
        unknown: sum(|run| run.unknown),
        skipped: sum(|run| run.skipped),
        stopped: stopped
            .or_else(|| second.and_then(|run| run.stopped.as_ref()))
            .cloned(),
        left: second.map_or(first.left + teachers, |run| run.left),
    }
}

/// What `route()` does with an error nobody caught: the log gets the cause, the timer `internal_error`.
fn unhandled(error: &DbError) -> ApiError {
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

async fn remind(
    State(cx): State<Cx>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    if !cron_allowed(cx.config.secret("CRON_SECRET").as_ref(), &headers) {
        return Err(ApiError::not_cron());
    }
    let dry_run =
        read_dry_run(query.as_deref().unwrap_or_default()).ok_or_else(ApiError::bad_request)?;
    if !dry_run && !mail_enabled(&cx) {
        return Ok(Json(json!({ "ok": true, "mail": "disabled" })).into_response());
    }
    // ⛔ A caller that hangs up must not end the run between a claim and its email. Nor may it lose the line about an error.
    let db = cx.db.clone();
    let work = async move {
        let post = Resend::of(&cx);
        let answer = run(cx, &post, DbTime::now(), dry_run).await;
        Ok(answer.map_err(|error| unhandled(&error)))
    };
    let answer = db.run_to_end(work).await;
    let (status, body) = answer.map_err(|error: DbError| unhandled(&error))??;
    Ok((status, Json(body)).into_response())
}

/// HEAD is a 405 and tells nobody anything: Next would run the whole job for it.
pub fn routes() -> Router<Cx> {
    without_head(Router::new().route(PATH, only_get(remind)))
}

#[cfg(test)]
#[path = "cron_reply_reminders_tests.rs"]
mod tests;
