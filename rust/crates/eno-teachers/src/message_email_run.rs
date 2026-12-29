//! `src/lib/teachers/message-email-run.ts`; unit `shared:lib/teachers#4`, note `shared-lib_teachers-4.md`.
//!
//! The send loop of every email about chats, one after the other. ⛔ An entry is claimed before its send. Only a certain refusal gives the
//! claim back; an unclear send keeps it, because a lost email is better than two. What goes wrong with one person never stops the run.
//!
//! ⛔ Await it inside `Db::run_to_end`: a caller that hangs up would otherwise end it between a claim and its email.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use eno_base::unsubscribe_token::UnsubscribeKey;
use eno_core::cx::Error;
use eno_db::DbTime;
use eno_send::mail::{MailMessage, Mailer, OnceOutcome, OnceResult};
use js_compat::url::encode_component;
use uuid::Uuid;

pub use eno_trust::emails_business_verification::RenderedEmail as Rendered;

use crate::job_dms_desk::masked;
use crate::message_emails::quiet_soon;

const GAP: Duration = Duration::from_millis(150);
/// The pause for the rest of a run that met Resend's limit.
const SLOW_GAP: Duration = Duration::from_secs(1);
const UNKNOWN_RETRY: Duration = Duration::from_secs(5);
const RATE_RETRY_MS: f64 = 1000.0;
const MAX_RETRY_WAIT_MS: f64 = 10_000.0;
/// No send starts after this: `eno-cron.sh` waits 900 seconds for the answer.
const RUN_DEADLINE_MS: i64 = 12 * 60 * 1000;
/// So many refused messages in a row are a fault of the email, not of the addresses.
const SYSTEMIC: u32 = 3;
const RATE_LIMIT: &str = "rate_limit_exceeded";

/// The time and the pauses of a run, so that a test does not wait.
pub trait Clock: Send + Sync {
    fn now(&self) -> DbTime;
    fn sleep(&self, time: Duration) -> Pin<Box<dyn Future<Output = ()> + Send + '_>>;
}

#[derive(Clone, Copy, Debug)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> DbTime {
        DbTime::now()
    }

    fn sleep(&self, time: Duration) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        Box::pin(tokio::time::sleep(time))
    }
}

pub trait MessageEmailJob: Sync {
    type Entry: Sync;
    type Claimed: Send + Sync;
    /// Of the cron, for the log.
    fn name(&self) -> &str;
    /// The unsubscribe list its links carry.
    fn list(&self) -> &str;
    /// Starts the idempotency key: another one for each kind of email.
    fn key_prefix(&self) -> &str;
    /// The account, `Profile.id`.
    fn profile_id(&self, e: &Self::Entry) -> Uuid;
    fn address_of(&self, e: &Self::Entry) -> Option<String>;
    fn claim(
        &self,
        e: &Self::Entry,
        at: DbTime,
    ) -> impl Future<Output = Result<Option<Self::Claimed>, Error>> + Send;
    fn release(
        &self,
        e: &Self::Entry,
        at: DbTime,
        claimed: &Self::Claimed,
    ) -> impl Future<Output = Result<(), Error>> + Send;
    fn render(
        &self,
        e: &Self::Entry,
        claimed: &Self::Claimed,
        unsubscribe_url: &str,
    ) -> Result<Rendered, Error>;
}

#[derive(Clone, Debug, Default)]
pub struct MessageEmailRun {
    pub sent: u32,
    pub failed: u32,
    /// Refused because of the message or its address.
    pub invalid: u32,
    /// May have been sent.
    pub unknown: u32,
    pub skipped: u32,
    /// Why it ended early. ⛔ `message_email_result` knows the planned pauses by these words; every other one makes the job red.
    pub stopped: Option<String>,
    /// Entries it did not come to.
    pub left: usize,
}

#[derive(Clone)]
pub struct RunDeps<'a> {
    pub mailer: &'a Mailer,
    /// `None`: no secret is set, and every send fails.
    pub tokens: Option<&'a UnsubscribeKey>,
    pub origin: &'a str,
    pub max_sends: u32,
    pub clock: &'a dyn Clock,
}

/// A claimed entry whose email was handed to Resend.
struct Attempt<C> {
    claimed_at: DbTime,
    claimed: C,
    result: OnceResult,
    /// One of the tries was unclear: the claim is never given back, whatever a later try said.
    uncertain: bool,
    /// Resend's limit was met.
    limited: bool,
}

/// Claims one entry and sends its email. `None`: the claim was lost. After an error nothing was sent.
async fn attempt<J: MessageEmailJob>(
    entry: &J::Entry,
    job: &J,
    to: String,
    token: &str,
    deps: &RunDeps<'_>,
) -> Result<Option<Attempt<J::Claimed>>, Error> {
    let claimed_at = deps.clock.now();
    let Some(claimed) = job.claim(entry, claimed_at).await? else {
        return Ok(None);
    };
    let (origin, list, token) = (deps.origin, job.list(), encode_component(token));
    let page = format!("{origin}/unsubscribe?token={token}&list={list}");
    let mail = match job.render(entry, &claimed, &page) {
        Ok(mail) => mail,
        Err(error) => {
            job.release(entry, claimed_at, &claimed).await?;
            return Err(error);
        }
    };
    let one_click = format!("<{origin}/api/unsubscribe?token={token}&list={list}>");
    let headers = [
        ("List-Unsubscribe", one_click.as_str()),
        ("List-Unsubscribe-Post", "List-Unsubscribe=One-Click"),
    ];
    let message = MailMessage {
        to,
        subject: mail.subject,
        html: mail.html,
        text: Some(mail.text),
        headers: headers
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .into(),
        ..MailMessage::default()
    };
    // One claim, one key: Resend takes a repeated try for the same email.
    let (prefix, person) = (job.key_prefix(), job.profile_id(entry));
    let key = format!("{prefix}/{person}/{}", claimed_at.millis());

    let mut result = deps.mailer.send_once(&message, &key, false).await;
    let limited =
        result.outcome == OnceOutcome::Refused && result.name.as_deref() == Some(RATE_LIMIT);
    if limited {
        let wait = result.retry_after_ms.unwrap_or(RATE_RETRY_MS);
        let wait = Duration::from_secs_f64(wait.min(MAX_RETRY_WAIT_MS) / 1000.0);
        deps.clock.sleep(wait).await;
        result = deps.mailer.send_once(&message, &key, false).await;
    }
    let uncertain = result.outcome == OnceOutcome::Unknown;
    if uncertain {
        deps.clock.sleep(UNKNOWN_RETRY).await;
        result = deps.mailer.send_once(&message, &key, true).await;
    }
    Ok(Some(Attempt {
        claimed_at,
        claimed,
        result,
        uncertain,
        limited,
    }))
}

pub async fn send_message_emails<J: MessageEmailJob>(
    plan: &[J::Entry],
    job: &J,
    started_at: DbTime,
    deps: &RunDeps<'_>,
) -> MessageEmailRun {
    let mut run = MessageEmailRun::default();
    let mut gap = GAP;
    // ⚠️ As in TypeScript only a sent email ends the row, not one that was skipped, failed or unclear.
    let mut refused_in_a_row = 0;
    let name = job.name();
    for (i, entry) in plan.iter().enumerate() {
        let now = deps.clock.now().millis();
        let pause = if now - started_at.millis() > RUN_DEADLINE_MS {
            Some("deadline")
        } else if quiet_soon(now) {
            Some("quiet")
        } else if run.sent + run.unknown >= deps.max_sends {
            // A refused send uses none of the quota that sign-in mails share.
            Some("ceiling")
        } else {
            None
        };
        if let Some(why) = pause {
            run.stopped = Some(why.to_owned());
            run.left = plan.len() - i;
            break;
        }
        let Some(to) = job.address_of(entry).filter(|to| !to.is_empty()) else {
            run.skipped += 1;
            continue;
        };
        let person = job.profile_id(entry);
        // Before the claim. Without the secret nothing can be sent: that must show, so it is no skip.
        let token = deps.tokens.and_then(|key| key.mint(&person.to_string()));
        let Some(token) = token else {
            run.failed += 1;
            continue;
        };
        // ⛔ The first digits of the id in the log, never an address.
        match attempt(entry, job, to, &token, deps).await {
            Ok(None) => {
                run.skipped += 1;
                continue;
            }
            Err(error) => {
                run.failed += 1;
                tracing::error!(person = %masked(person), %error, "[{name}] recipient failed — run continues");
            }
            Ok(Some(done)) => {
                if done.limited {
                    gap = SLOW_GAP;
                }
                let error = done.result.name.as_deref();
                let refused = done.result.outcome == OnceOutcome::Refused && !done.uncertain;
                if done.result.outcome == OnceOutcome::Sent {
                    run.sent += 1;
                    refused_in_a_row = 0;
                } else if refused && (done.result.stop_run || error == Some(RATE_LIMIT)) {
                    run.failed += 1;
                    run.stopped = Some(error.unwrap_or("refused").to_owned());
                    run.left = plan.len() - i - 1;
                    let released = job.release(entry, done.claimed_at, &done.claimed).await;
                    if let Err(error) = released {
                        tracing::error!(person = %masked(person), %error, "[{name}] release failed — claim parked");
                    }
                    break;
                } else if refused {
                    run.invalid += 1;
                    refused_in_a_row += 1;
                    if refused_in_a_row >= SYSTEMIC {
                        run.stopped = Some("refused_systemic".to_owned());
                        run.left = plan.len() - i - 1;
                        // If this fails the claim stays, as those of the two before.
                        let _ = job.release(entry, done.claimed_at, &done.claimed).await;
                        break;
                    }
                    tracing::error!(person = %masked(person), error, "[{name}] refused for this message — claim parked");
                } else {
                    run.unknown += 1;
                    tracing::error!(person = %masked(person), error, "[{name}] unclear send — claim kept");
                }
            }
        }
        deps.clock.sleep(gap).await;
    }
    run
}

#[cfg(test)]
#[path = "message_email_run_tests.rs"]
pub(crate) mod tests;
