//! `src/lib/core/read-capped.ts`; unit `shared:lib/core#5`, note `shared-lib_core-5.md`.
//!
//! For an address someone else chose: the body is counted while it arrives, so a server that lies about its length is cut off at the cap.
//! Another function than the one of `mcp_read_capped`, which reads the body of a request.
//!
//! Dropping a [`Reply`] closes its connection and cannot fail, so the `op` that TypeScript logs a failed cancel under is gone.

#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use axum::body::Bytes;
use eno_fetch::{Failure, Reply};
use js_compat::number;

use crate::mcp_read_capped::header_text;

/// The time given with the call is the limit; no silence within it is too long.
const NO_IDLE_LIMIT: Duration = Duration::from_secs(24 * 60 * 60);

/// The whole body, or `None` when it has more than `max` bytes or there is none. An empty body is `Some`.
///
/// # Errors
/// When the connection broke or the time of the call was over.
pub async fn read_capped(mut res: Reply, max: usize) -> Result<Option<Bytes>, Failure> {
    // No number, no refusal: the bytes are counted in any case.
    let declared = header_text(res.headers(), "content-length")
        .map_or(0.0, |length| number::from_text(&length));
    if declared > max as f64 || has_no_body(&res) {
        return Ok(None);
    }
    let mut body = Vec::new();
    loop {
        match res.chunk(NO_IDLE_LIMIT).await {
            Ok(None) => return Ok(Some(body.into())),
            Ok(Some(chunk)) if chunk.len() <= max - body.len() => body.extend_from_slice(&chunk),
            // The call may have named the same bound.
            Ok(Some(_)) | Err(Failure::TooLarge) => return Ok(None),
            Err(error) => return Err(error),
        }
    }
}

/// The first `max` bytes of the body, for a page of which only the head matters. `None` only when there is no body.
///
/// ⚠️ Name `max` as the bound of the call as well: this is what stops the reading. A larger bound gives the same bytes but reads up to it, a
/// smaller one gives fewer.
///
/// # Errors
/// As [`read_capped`].
pub async fn read_prefix(res: Reply, max: usize) -> Result<Option<Bytes>, Failure> {
    if has_no_body(&res) {
        return Ok(None);
    }
    let mut body = res.first_bytes().await?;
    body.truncate(max);
    Ok(Some(body.into()))
}

/// The answers for which `response.body` is null.
fn has_no_body(res: &Reply) -> bool {
    matches!(res.status(), 101 | 204 | 205 | 304)
}

#[cfg(test)]
#[path = "read_capped_tests.rs"]
mod tests;
