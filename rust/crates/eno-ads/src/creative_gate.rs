//! `src/lib/ads/creative-gate.ts`; unit `shared:lib/ads#2`, note `shared-lib_ads-2.md`.
//!
//! A shop's own ads (creatives) are in a private test: only an admin may price, book or submit one until the switch is on. Ads for a
//! listing never ask here.
#![warn(unused, clippy::all, clippy::todo)]

use std::borrow::Cow;

use eno_core::cx::{Config, Cx};
use eno_db::{DbError, sqlx};
use eno_session::admin::AdminEmails;
use js_compat::text;

use crate::book::Refusal;

pub const CREATIVE_ADS_NOT_OPEN: Refusal = Refusal {
    status: 403,
    code: "creative_ads_not_open",
    message: Cow::Borrowed("Your own ads open soon; listing ads are on sale now."),
};

pub const CREATIVE_ADS_TESTING_NOTE: &str =
    "Your own ads are in a private test; sales open to every shop after that test.";

/// `ADS_CREATIVE_OPEN` is "1", and nothing else that sounds like yes.
#[must_use]
pub fn creative_ads_open(config: &Config) -> bool {
    config
        .get("ADS_CREATIVE_OPEN")
        .is_some_and(|value| text::trim(value) == "1")
}

/// May this person use creative ads now? Nobody named, or a person without a row or an address, may not.
///
/// # Errors
/// Those of the database, also for an id that is no UUID: never a guess.
pub async fn creative_ads_allowed(cx: &Cx, profile_id: Option<&str>) -> Result<bool, DbError> {
    if creative_ads_open(&cx.config) {
        return Ok(true);
    }
    let Some(id) = profile_id.filter(|id| !id.is_empty()) else {
        return Ok(false);
    };
    // Postgres reads the id, as it does for Prisma.
    let email: Option<Option<String>> =
        sqlx::query_scalar(r#"SELECT email FROM "Profile" WHERE id = $1::text::uuid"#)
            .bind(id)
            .fetch_optional(&cx.db)
            .await?;
    Ok(AdminEmails::from_config(&cx.config).contains(email.flatten().as_deref()))
}
