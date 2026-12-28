//! `src/lib/teachers/message-email-run.ts`; unit `shared:lib/teachers#4`, note `shared-lib_teachers-4.md`.
//!
//! Others also import `ORIGIN`.

use eno_db::DbTime;
use eno_send::mail::Mailer;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct UnsubscribeTokens {}

/// Its methods belong to the unit.
pub trait Clock: Send + Sync {}

#[derive(Clone, Debug)]
pub struct Rendered {
    pub subject: String,
    pub html: String,
    pub text: String,
}

pub trait MessageEmailJob: Sync {
    type Entry: Sync;
    type Claimed: Send + Sync;
    fn profile_id<'a>(&self, e: &'a Self::Entry) -> &'a str;
}

#[derive(Clone, Debug)]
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
    pub tokens: &'a UnsubscribeTokens,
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
