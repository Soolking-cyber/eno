//! `src/lib/core/trending-rail.ts`; unit `shared:lib/core#6`, note `shared-lib_core-6.md`.
//!
//! Others also import `TRENDING_ORDER`.

use eno_core::cx::Cx;

use eno_base::listing_where::{ListingOrder, ListingWhere};
use eno_core::cx::Error;
use serde_json::Value;

pub const HOME_TRENDING_TAKE: i64 = 12;

/// Signed from the TypeScript: the note does not name it.
pub async fn diverse_rail_listings(
    cx: &Cx,
    r#where: &ListingWhere,
    order_by: &[ListingOrder],
    pool: usize,
    take: usize,
    exclude_ids: Option<&Value>,
) -> Result<Value, Error> {
    todo!()
}

/// Signed from the TypeScript: the note does not name it.
pub async fn pick_rail_ids(
    cx: &Cx,
    scoped: &Value,
    order_by: &Value,
    pool: f64,
    take: f64,
    exclude_ids: Option<&Value>,
) -> Result<Vec<String>, Error> {
    todo!()
}

/// Signed from the TypeScript: the note does not name it.
pub async fn trending_rail_listings(cx: &Cx, exclude_ids: Option<&Value>) -> Result<Value, Error> {
    todo!()
}
