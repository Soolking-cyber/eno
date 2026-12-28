//! `src/lib/brand-category.ts`; unit `area:search#1`, note `area-search-1.md`.

use eno_core::cx::Error;
use eno_db::Db;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Scope {}

pub async fn dominant_category(
    db: &Db,
    scope: &Scope,
    brand: &str,
) -> Result<Option<String>, Error> {
    todo!()
}

/// The note gives no type for `brand`, `model`.
#[derive(Clone, Debug)]
pub struct ModelHit {
    pub brand: Option<String>,
    pub model: Option<String>,
    pub category: Option<String>,
}
