//! `src/lib/fb-import/worker-auth.ts`; unit `area:fb-import#1`, note `area-fb-import-1.md`.

use axum::http::HeaderMap;
use eno_guard::Secret;

pub fn worker_authorized(secret: Option<&Secret>, h: &HeaderMap) -> bool {
    todo!()
}
