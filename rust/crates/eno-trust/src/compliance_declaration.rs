//! `src/lib/compliance/declaration.ts`; unit `area:seller#1`, note `area-seller-1.md`.

use eno_db::DbTime;

#[derive(Clone, Debug)]
pub struct Affirmed {
    pub version: String,
    pub hash: String,
    pub declared_at: DbTime,
    pub ip: Option<String>,
}

pub fn declaration_hash(id: &str) -> Option<String> {
    todo!()
}
