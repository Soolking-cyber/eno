//! The checkout of the Universal Commerce Protocol for the one thing eno.vn sells itself, an ad on a listing: `/api/ucp/checkout-sessions`. A
//! session is a quote. It is paid on a page of eno.vn, by somebody who is signed in, and that step stays with Next.
//!
//! Behind a switch of its own, `ENO_RS_UCP_CHECKOUT=on`; without it the addresses are not here and `eno-route.sh on` refuses their groups. Both
//! apps keep the sessions, the keys of the calls and the budgets in the same rows, so what one began the other goes on with.

use std::sync::Arc;

use axum::Router;
use eno_ads::bank_config::bank_config;
use eno_base::edition::EditionConfig;
use eno_bridge::Bridge;
use eno_core::cx::{Config, Cx};
use eno_db::Db;
use eno_fetch::Fetch;

const SWITCH: &str = "ENO_RS_UCP_CHECKOUT";
const NEEDED: [&str; 3] = [
    "HIDDEN_DESK_OWNER_EMAILS",
    "NEXT_PUBLIC_APP_URL",
    "NEXT_PUBLIC_ENO_EDITION",
];
/// Each as the Next container has it: absent there, absent here. Of the account only whether it is set up is told.
const AS_NEXT: [&str; 7] = [
    "ADS_BANK_ACCOUNT",
    "ADS_BANK_ACCOUNT_NAME",
    "ADS_BANK_BIN",
    "MARKETPLACE_ALLOWED_OWNER_EMAILS",
    "NEXT_PUBLIC_APP_REVIEW_GATES",
    "TRIP_DESK_OWNER_EMAIL",
    "VISA_SHOP_OWNER_EMAIL",
];

pub struct UcpCheckout {
    config: Arc<Config>,
}

/// `None` while the switch is off.
///
/// # Errors
/// A setting is missing or cannot be used. The error names it, never a value.
pub fn ucp_checkout(var: impl Fn(&str) -> Option<String>) -> Result<Option<UcpCheckout>, String> {
    match var(SWITCH).as_deref() {
        None | Some("" | "off") => return Ok(None),
        Some("on") => {}
        Some(_) => return Err(format!("{SWITCH} is `on` or `off`")),
    }
    let mut values = Vec::new();
    for name in NEEDED {
        let value = var(name).filter(|value| !value.is_empty());
        let value = value.ok_or_else(|| format!("{name} is not set"))?;
        values.push((name.to_owned(), value));
    }
    if EditionConfig::from_env(&var)?.hidden_desk_emails.is_empty() {
        return Err("HIDDEN_DESK_OWNER_EMAILS names nobody".to_owned());
    }
    for name in AS_NEXT {
        match var(name) {
            Some(value) => values.push((name.to_owned(), value)),
            None => tracing::warn!(name, "not set: right only if Next has none either"),
        }
    }
    if bank_config(&var).is_none() {
        tracing::warn!(
            "no account for ads: a checkout names no way to pay, right only if Next has none either"
        );
    }
    let config = Arc::new(Config::new(values));
    Ok(Some(UcpCheckout { config }))
}

/// [`ucp_checkout`], where a mistake in the settings is an error in the log.
pub(crate) fn or_none(var: impl Fn(&str) -> Option<String>) -> Option<UcpCheckout> {
    ucp_checkout(var).unwrap_or_else(|error| {
        tracing::error!(%error, "the checkout of UCP is not mounted");
        None
    })
}

/// What all checkouts together may hold of the pool, so that a crowd of platforms leaves the rest to everybody else.
const PLACES: usize = 2;

impl UcpCheckout {
    /// # Errors
    /// The client that reads the profile of a platform cannot be made.
    pub(crate) fn routes(self, db: &Db) -> Result<Router, String> {
        use eno_agents::routes::{
            ucp_checkout_sessions, ucp_checkout_sessions_id, ucp_checkout_sessions_id_cancel,
            ucp_checkout_sessions_id_complete,
        };

        let cx = Cx {
            db: db.with_share(PLACES),
            fetch: Fetch::public()?,
            // Nothing here changes a page or asks who is signed in, so Next is never asked for anything.
            bridge: Bridge::new("http://127.0.0.1:3001", &"not-set".repeat(5))?,
            storage: None,
            config: self.config,
        };
        Ok(Router::new()
            .merge(ucp_checkout_sessions::routes())
            .merge(ucp_checkout_sessions_id::routes())
            .merge(ucp_checkout_sessions_id_cancel::routes())
            .merge(ucp_checkout_sessions_id_complete::routes())
            .with_state(cx))
    }
}
