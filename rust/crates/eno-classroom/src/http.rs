//! `src/lib/classroom/http.ts`; unit `area:classroom#2`, note `area-classroom-2.md`.

use eno_core::cx::Cx;

use axum::http::HeaderMap;
use eno_core::cx::Error;
use indexmap::IndexMap;
use serde_json::Value;

/// Signed from the TypeScript: the note does not name it.
pub async fn read_capped(
    cx: &Cx,
    req: &HeaderMap,
    max: f64,
) -> Result<IndexMap<String, Value>, Error> {
    todo!()
}
