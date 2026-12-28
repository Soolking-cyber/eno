//! `src/lib/teachers/message-email-run.ts`; unit `shared:lib/teachers#4`, note `shared-lib_teachers-4.md`.
//!
//! Others also import `ORIGIN`.

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use eno_base::unsubscribe_token::UnsubscribeKey;
use eno_core::cx::Error;
use eno_db::DbTime;
use eno_send::mail::Mailer;
use uuid::Uuid;

pub use eno_trust::emails_business_verification::RenderedEmail as Rendered;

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
    pub invalid: u32,
    pub unknown: u32,
    pub skipped: u32,
    pub stopped: Option<String>,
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

pub async fn send_message_emails<J: MessageEmailJob>(
    plan: &[J::Entry],
    job: &J,
    started_at: DbTime,
    deps: &RunDeps<'_>,
) -> MessageEmailRun {
    todo!()
}
