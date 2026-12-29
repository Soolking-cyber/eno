//! What the admin pages read and names no person: two numbers of partners, the list of brands, how much of the interface is translated.
//!
//! Whether somebody is an admin is asked of the auth server on every request, never of what this process remembers; and what comes out of
//! tables of people is counted by functions that look at the session themselves (scripts/rust-login-admin.sql). The other routes under
//! `/api/admin` stay with Next, and so do the changes at these addresses.
//!
//! They want the settings of [`crate::own_reads`], and are not mounted without them.

use axum::{Router, middleware::map_response};
use eno_db::Db;

use crate::own_reads::{OwnReads, kept_by_nobody, with_settings};

pub struct AdminReads(OwnReads);

/// The error names the setting, never a value.
pub fn admin_reads(var: impl Fn(&str) -> Option<String>) -> Result<AdminReads, String> {
    // The probe of i18n-health translates as /api/translate does.
    with_settings(var, &crate::SETTINGS).map(AdminReads)
}

/// [`admin_reads`], where a setting that is missing is an error in the log.
pub(crate) fn or_none(var: impl Fn(&str) -> Option<String>) -> Option<AdminReads> {
    admin_reads(var)
        .inspect_err(
            |error| tracing::error!(%error, "the reads of the admin pages are not mounted"),
        )
        .ok()
}

impl AdminReads {
    pub(crate) fn routes(self, db: &Db) -> Router {
        use eno_admin::routes::{brands, i18n_health, partner_inbox, partners};

        Router::new()
            .merge(partner_inbox::routes())
            .merge(partners::reads())
            .merge(brands::reads())
            .merge(i18n_health::routes())
            .layer(map_response(kept_by_nobody))
            .with_state(self.0.cx(db))
    }
}
