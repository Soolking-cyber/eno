//! `src/lib/fb-import/worker-auth.ts`; unit `area:fb-import#1`, note `area-fb-import-1.md`.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use axum::http::HeaderMap;
use eno_core::cx::Config;
use eno_guard::{Secret, cron_allowed};
use js_compat::text::trim;

/// The one credential the worker holds. `None`: the worker's routes don't exist.
pub(crate) fn worker_secret(config: &Config) -> Option<Secret> {
    Secret::new(trim(config.get("FB_IMPORT_WORKER_TOKEN")?))
}

/// `Authorization: Bearer <FB_IMPORT_WORKER_TOKEN>`, compared in constant time.
#[must_use]
pub fn worker_authorized(config: &Config, headers: &HeaderMap) -> bool {
    cron_allowed(worker_secret(config).as_ref(), headers)
}
