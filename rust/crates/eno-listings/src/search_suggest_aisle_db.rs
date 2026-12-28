//! `src/app/api/search/suggest/aisle-db.ts`; unit `area:search#1`, note `area-search-1.md`.

use std::sync::Arc;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Semaphore {}

#[derive(Clone, Debug)]
pub struct Entities {
    pub aisle: Arc<Semaphore>,
}
