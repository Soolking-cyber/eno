//! `src/lib/apply-by-notice.ts`; unit `area:cron-daily-reminders#1`, note `area-cron-daily-reminders-1.md`.

use eno_core::cx::Error;
use eno_core::edition_scope::ListingScope;
use eno_db::Db;
use time::OffsetDateTime;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct NoticeRow {}

#[derive(Clone, Debug)]
pub struct Counted {
    pub notified: u32,
    pub pushed: u32,
}

#[derive(Clone, Debug)]
pub struct ApplyByResult {
    pub notified: u32,
    pub due: u32,
}

pub async fn send_apply_by_notices(
    db: &Db,
    scope: &ListingScope,
    now: OffsetDateTime,
) -> Result<ApplyByResult, Error> {
    todo!()
}

pub fn past_apply_by(row: &NoticeRow, today: &str) -> Option<String> {
    todo!()
}
