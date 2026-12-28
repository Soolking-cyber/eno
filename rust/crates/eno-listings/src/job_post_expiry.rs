//! `src/lib/job-post-expiry.ts`; unit `area:cron-daily-reminders#1`, note `area-cron-daily-reminders-1.md`.

use eno_core::cx::Error;
use eno_db::Db;
use time::OffsetDateTime;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct ListingHooks {}

pub async fn expire_away_job_posts(
    db: &Db,
    hooks: &ListingHooks,
    now: OffsetDateTime,
) -> Result<Vec<String>, Error> {
    todo!()
}
