//! `src/lib/response-rate.ts`; unit `area:cron-daily-reminders#1`, note `area-cron-daily-reminders-1.md`.

use eno_db::Db;
use eno_db::DbError;

pub async fn recompute_response_rates(db: &Db) -> Result<u64, DbError> {
    todo!()
}
