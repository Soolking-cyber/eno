//! `src/lib/auth/carry.ts`; unit `area:auth#2`, note `area-auth-2.md`.

use eno_db::Db;
use eno_db::DbError;
use std::time::Duration;

pub const CARRY_TTL: Duration = Duration::from_secs(1800);

pub fn is_carry_token(s: &str) -> bool {
    todo!()
}

pub fn is_carry_value(s: &str) -> bool {
    todo!()
}

pub fn canonical_carry(value: &str) -> Option<String> {
    todo!()
}

pub async fn put_carry(db: &Db, token: &str, value: &str) -> Result<bool, DbError> {
    todo!()
}

pub async fn read_carry(db: &Db, token: &str) -> Result<Option<String>, DbError> {
    todo!()
}

pub async fn drop_carry(db: &Db, token: &str) -> Result<(), DbError> {
    todo!()
}
