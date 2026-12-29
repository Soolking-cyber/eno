//! `src/lib/fb-import/available.ts`; unit `area:fb-import#1`, note `area-fb-import-1.md`.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use eno_auth::{facebook::FacebookProbe, facebook_connect::FacebookConnect};
use eno_core::cx::Cx;

use crate::fb_import_worker_auth::worker_secret;

/// Whether the import is switched on: its worker and Connect Facebook are configured, and Facebook sign-in is on. The auth server is asked
/// last, and only for an import that is configured.
pub async fn fb_import_on(cx: &Cx, probe: &FacebookProbe) -> bool {
    worker_secret(&cx.config).is_some()
        && FacebookConnect::new(&cx.config, cx.fetch.clone()).configured()
        && probe.enabled().await
}
