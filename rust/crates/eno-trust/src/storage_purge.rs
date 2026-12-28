//! `src/lib/core/storage-purge.ts`; unit `shared:lib/core#6`, note `shared-lib_core-6.md`.

use eno_core::cx::Cx;

use eno_core::cx::Error;
use serde_json::Value;

/// Signed from the TypeScript: the note does not name it.
pub async fn is_still_referenced(cx: &Cx, url: &str) -> Result<bool, Error> {
    todo!()
}

/// Signed from the TypeScript: the note does not name it.
pub async fn purge_storage_objects(cx: &Cx, urls: &[String]) -> Result<Value, Error> {
    todo!()
}
