//! `src/app/api/cron/teacher-match-emails/route.ts`; unit `area:cron-teacher-match-emails#1`, note `area-cron-teacher-match-emails-1.md`.
//!
//! Emails each teacher who asked for it the new jobs found for them. No timer: the owner's /teachers skill starts it after the owner
//! approved the day's plan. Who gets what: [`crate::match_emails`], the rule the plan was made with.
//!
//! ⛔ Never the same match twice. The rows are claimed (`emailedAt`) before the send, by an UPDATE that carries the whole rule again and the
//! consent the plan saw. Sent keeps the claim. Refused gives it back: nothing went out. Unclear is asked once more under the same key and
//! then keeps the claim: at worst a match is lost, never mailed twice. The same holds for a crash or an error after the claim.
//!
//! ⛔ One after the other, with a pause: Resend's limit is shared with the sign-in mails.
//!
//! The answer stays under 200 bytes (`eno-cron.sh` prints no more), and a refused send or an early end is a 500, so that the unit fails.
//!
//! Where it differs from TypeScript: HEAD is a 405 (decision 4), and when the service stops the run ends before the next teacher, with
//! `"stopped":"service_stop"`.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashMap;
use std::future::Future;
use std::time::Duration;

use axum::Router;
use axum::extract::{RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use eno_base::edition::Edition;
use eno_base::log::{ErrorInfo, log_error};
use eno_base::unsubscribe_token::UnsubscribeKey;
use eno_core::cx::{Cx, Error};
use eno_db::sqlx::{self, QueryBuilder};
use eno_db::{Db, DbError, DbTime};
use eno_guard::{ApiError, Json, cron_allowed, only_get, without_head};
use eno_send::mail::{MailMessage, Mailer, OnceOutcome, OnceResult};
use js_compat::order::compare_utf16;
use js_compat::text::trim;
use js_compat::url::encode_component;
use serde_json::{Map, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::emails_teacher_matches::{TeacherMatchesInput, render_teacher_matches};
use crate::match_emails::{
    PendingMatchRow, RunCounts, load_cooling, load_pending_match_rows, match_email_job,
    match_email_result, plan_match_emails, push_mailable_teacher, push_mailable_where,
};
use crate::match_io::EmailTeacherRow;

const PATH: &str = "/api/cron/teacher-match-emails";
const GAP: Duration = Duration::from_millis(150);
/// The pause for the rest of a run that met the limit.
const SLOW_GAP: Duration = Duration::from_secs(1);
const UNKNOWN_RETRY: Duration = Duration::from_secs(5);
const RATE_RETRY_MS: f64 = 1000.0;
const MAX_RETRY_WAIT_MS: f64 = 10_000.0;
/// No send starts after this: `eno-cron.sh` waits 900 seconds for the answer.
const RUN_DEADLINE_MS: i64 = 12 * 60 * 1000;

/// `readDryRun(url, false)`: this job has no dry run, so a request for one is refused and nothing is sent.
fn asks_for_dry_run(query: &str) -> bool {
    // The `?` is the one `parse_query` drops: a second one is part of the first name, as it is for `new URL`.
    js_compat::url::parse_query(&format!("?{query}"))
        .iter()
        .any(|(name, value)| {
            let name = name.to_ascii_lowercase();
            let known = matches!(name.as_str(), "dry" | "dryrun" | "dry_run" | "dry-run");
            let value = trim(value).to_ascii_lowercase();
            name.contains("dry") && !(known && matches!(value.as_str(), "0" | "false" | "no"))
        })
}

/// What a run needs besides the database.
trait World: Sync {
    fn now(&self) -> DbTime;
    fn sleep(&self, time: Duration) -> impl Future<Output = ()> + Send;
    /// The token that stops the mails to this account.
    fn token(&self, profile: Uuid) -> Option<String>;
    fn send(
        &self,
        message: &MailMessage,
        key: &str,
        after_unknown: bool,
    ) -> impl Future<Output = OnceResult> + Send;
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
    fn token(&self, profile: Uuid) -> Option<String> {
        self.key.as_ref()?.mint(&profile.to_string())
    }
    async fn send(&self, message: &MailMessage, key: &str, after_unknown: bool) -> OnceResult {
        self.mailer.send_once(message, key, after_unknown).await
    }
}

/// The recipients, read again now: the consent and the profile must still hold.
async fn load_recipients(
    db: &Db,
    ids: Vec<String>,
) -> Result<HashMap<String, EmailTeacherRow>, DbError> {
    type Row = (String, String, Uuid, Option<String>, Option<String>);
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let mut q = QueryBuilder::new(
        r#"SELECT t.id, t."fullName", t."profileId", o.email, p.email
             FROM public."TeacherProfile" t
             JOIN public."Profile" p ON p.id = t."profileId"
             LEFT JOIN public."TeacherPrivate" o ON o."teacherProfileId" = t.id
            WHERE t.id = ANY("#,
    );
    q.push_bind(ids).push(") AND ");
    push_mailable_teacher(&mut q);
    let rows: Vec<Row> = q.build_query_as().fetch_all(db).await?;
    let rows = rows.into_iter().map(
        |(id, full_name, profile_id, private_email, profile_email)| {
            let row = EmailTeacherRow {
                id: id.clone(),
                full_name,
                profile_id,
                private_email,
                profile_email,
            };
            (id, row)
        },
    );
    Ok(rows.collect())
}

/// The matches of one email, while this run holds them.
struct Claim<'a> {
    ids: &'a [String],
    at: DbTime,
}

impl Claim<'_> {
    /// How many rows it took. ⛔ `emailedAt IS NULL` stands in the UPDATE itself, so that of two runs at the same moment one takes a row.
    async fn take(&self, db: &Db, start: DbTime, consent: DbTime) -> Result<u64, DbError> {
        let mut q = QueryBuilder::new(r#"UPDATE public."TeacherJobMatch" m SET "emailedAt" = "#);
        q.push_bind(self.at)
            .push(" WHERE m.id = ANY(")
            .push_bind(self.ids)
            .push(") AND ");
        push_mailable_where(&mut q, start, Some(consent));
        Ok(q.build().execute(db.one_write()).await?.rows_affected())
    }

    async fn release(&self, db: &Db) -> Result<(), DbError> {
        sqlx::query(
            r#"UPDATE public."TeacherJobMatch" SET "emailedAt" = NULL WHERE id = ANY($1) AND "emailedAt" = $2"#,
        )
        .bind(self.ids)
        .bind(self.at)
        .execute(db.one_write())
        .await?;
        Ok(())
    }
}

/// One key for all tries of one email in one run. ⚠️ Not of the matches alone: a later run that mails released rows would meet the old key
/// with another body, which Resend refuses in a way that reads as unclear.
fn idempotency_key(start: DbTime, teacher: &str, match_ids: &[String]) -> String {
    use std::fmt::Write as _;
    let mut ids: Vec<&str> = match_ids.iter().map(String::as_str).collect();
    ids.sort_by(|a, b| compare_utf16(a, b));
    let mut key = format!("teacher-matches/{}/{teacher}/", start.millis());
    for byte in Sha256::digest(ids.join(",")) {
        let _ = write!(key, "{byte:02x}");
    }
    key
}

fn message(
    to: &str,
    teacher: &EmailTeacherRow,
    matches: &[PendingMatchRow],
    origin: &str,
    token: &str,
) -> Result<MailMessage, Error> {
    let jobs: Result<Vec<_>, _> = matches.iter().map(|m| match_email_job(m, origin)).collect();
    let jobs = jobs.map_err(|error| Error::Other(error.to_string()))?;
    let query = format!("token={}&list=teacher-matches", encode_component(token));
    let mail = render_teacher_matches(&TeacherMatchesInput {
        jobs: &jobs,
        origin,
        unsubscribe_url: &format!("{origin}/unsubscribe?{query}"),
        recipient_name: Some(&teacher.full_name),
        site_name: Edition::Marketplace.site_name(),
    });
    // One click in the mail program posts there (RFC 8058).
    let one_click = format!("<{origin}/api/unsubscribe?{query}>");
    Ok(MailMessage {
        to: to.to_owned(),
        subject: mail.subject,
        html: mail.html,
        text: Some(mail.text),
        headers: vec![
            ("List-Unsubscribe".to_owned(), one_click),
            (
                "List-Unsubscribe-Post".to_owned(),
                "List-Unsubscribe=One-Click".to_owned(),
            ),
        ],
        ..MailMessage::default()
    })
}

/// As `setTimeout` takes it: whole milliseconds.
fn retry_wait(asked_ms: Option<f64>) -> Duration {
    let ms = asked_ms.unwrap_or(RATE_RETRY_MS).min(MAX_RETRY_WAIT_MS);
    // From 0 to 10,000 here.
    Duration::from_millis(ms.max(0.0) as u64)
}

/// At most three tries under one key: after a limit once more, after an unclear answer once more.
async fn deliver(
    world: &impl World,
    message: &MailMessage,
    key: &str,
    gap: &mut Duration,
) -> OnceResult {
    let mut r = world.send(message, key, false).await;
    if r.outcome == OnceOutcome::Refused && r.name.as_deref() == Some("rate_limit_exceeded") {
        *gap = SLOW_GAP;
        world.sleep(retry_wait(r.retry_after_ms)).await;
        r = world.send(message, key, false).await;
    }
    if r.outcome == OnceOutcome::Unknown {
        world.sleep(UNKNOWN_RETRY).await;
        r = world.send(message, key, true).await;
    }
    r
}

async fn run(db: &Db, world: &impl World, origin: &str) -> Result<RunCounts, Error> {
    let start = world.now();
    // The cooldown first: the read leaves those teachers out before its limit.
    let cooling = load_cooling(db, start).await?;
    let rows = load_pending_match_rows(db, start, &cooling).await?;
    let teachers = plan_match_emails(rows, &cooling).teachers;
    let ids = teachers.iter().map(|t| t.teacher_profile_id.clone());
    let recipients = load_recipients(db, ids.collect()).await?;

    let mut n = RunCounts {
        teachers: teachers.len(),
        ..RunCounts::default()
    };
    let mut gap = GAP;
    for (i, planned) in teachers.iter().enumerate() {
        let late = world.now().millis() - start.millis() > RUN_DEADLINE_MS;
        if late || db.is_stopping() {
            n.stopped = Some(if late { "deadline" } else { "service_stop" }.to_owned());
            n.left = teachers.len() - i;
            break;
        }
        let recipient = recipients
            .get(&planned.teacher_profile_id)
            .and_then(|teacher| {
                let mut emails = [&teacher.private_email, &teacher.profile_email]
                    .into_iter()
                    .flatten();
                let to = emails.find(|email| !email.is_empty())?;
                // Before the claim, so that no row is claimed for an email that cannot be written.
                Some((teacher, to, world.token(teacher.profile_id)?))
            });
        let consent = planned
            .matches
            .first()
            .and_then(|m| m.match_email_opt_in_at);
        let (Some((teacher, to, token)), Some(consent)) = (recipient, consent) else {
            n.skipped += 1;
            continue;
        };

        let match_ids: Vec<String> = planned.matches.iter().map(|m| m.id.clone()).collect();
        let claim = Claim {
            ids: &match_ids,
            at: world.now(),
        };
        let taken = claim.take(db, start, consent).await?;
        if usize::try_from(taken) != Ok(match_ids.len()) {
            // Another run was there, or the rule no longer holds for a row.
            claim.release(db).await?;
            n.skipped += 1;
            continue;
        }

        let message = message(to, teacher, &planned.matches, origin, &token)?;
        let key = idempotency_key(start, &planned.teacher_profile_id, &match_ids);
        let r = deliver(world, &message, &key, &mut gap).await;
        match r.outcome {
            OnceOutcome::Sent => n.sent += 1,
            OnceOutcome::Refused => {
                n.failed += 1;
                claim.release(db).await?;
                if r.stop_run {
                    n.stopped = Some(r.name.unwrap_or_else(|| "refused".to_owned()));
                    n.left = teachers.len() - i - 1;
                    break;
                }
            }
            OnceOutcome::Unknown => {
                n.unknown += 1;
                // ⛔ Ids only, never the address: for a look in Resend's log.
                let about = json!({ "teacherProfileId": planned.teacher_profile_id, "matchIds": match_ids, "error": r.name });
                tracing::error!("[teacher-match-emails] unclear send — claim kept {about}");
            }
        }
        world.sleep(gap).await;
    }
    Ok(n)
}

fn answer(n: RunCounts) -> Response {
    // Not whether the body has `stopped`: an empty name is none, there and here.
    let stopped = n.stopped.as_deref().is_some_and(|why| !why.is_empty());
    let status = if n.failed > 0 || stopped {
        StatusCode::INTERNAL_SERVER_ERROR
    } else {
        StatusCode::OK
    };
    (status, Json(match_email_result(n))).into_response()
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

async fn send_match_emails(
    State(cx): State<Cx>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    if !cron_allowed(cx.config.secret("CRON_SECRET").as_ref(), &headers) {
        return Err(ApiError::not_cron());
    }
    if asks_for_dry_run(query.as_deref().unwrap_or_default()) {
        return Err(ApiError::bad_request());
    }
    let mailer = Mailer::of(&cx);
    if !mailer.enabled() {
        return Ok(Json(json!({ "ok": true, "mail": "disabled" })).into_response());
    }
    let key = UnsubscribeKey::from_env(|name| cx.config.get(name));
    let origin = cx.config.get("NEXT_PUBLIC_APP_URL").map_or_else(
        || format!("https://{}", Edition::Marketplace.site_name()),
        str::to_owned,
    );
    let db = cx.db.clone();
    // A caller that hangs up (curl after 900 s) does not stop the run between a claim and its email.
    let counts = cx
        .db
        .run_to_end(async move { run(&db, &Live { mailer, key }, &origin).await })
        .await;
    counts.map(answer).map_err(|error| unhandled(&error))
}

/// HEAD is a 405 and starts nothing: Next would send the emails for it (decision 4).
pub fn routes() -> Router<Cx> {
    without_head(Router::new().route(PATH, only_get(send_match_emails)))
}

#[cfg(test)]
#[path = "cron_teacher_match_emails_tests.rs"]
mod tests;
