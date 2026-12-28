//! `src/lib/teachers/search-visibility.ts`; unit `area:teachers#3`, note `area-teachers-3.md`.

use eno_db::Db;
use eno_db::DbError;
use uuid::Uuid;

pub async fn set_teacher_search_hidden(
    db: &Db,
    profile: Uuid,
    hidden: bool,
) -> Result<Option<bool>, DbError> {
    todo!()
}

pub fn consent_covers_tiktok(d: bool, ts: Option<u64>) -> bool {
    todo!()
}
