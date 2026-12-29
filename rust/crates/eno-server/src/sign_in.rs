//! What an app asks before and during a sign-in (`/api/auth/…`): steps that make no session. A session itself, the pages, and the tokens of apps
//! and agents stay with Next.
//!
//! Behind a switch of its own, `ENO_RS_SIGN_IN_HELPERS=on`; without it the addresses are not here and `eno-route.sh on` refuses their groups.
//! ⛔ No secret of the site: only a key derived from one, for the pairs of a hand-off (infra/vn-node/rs/eno-rs-keys.py). What begins at one
//! server ends at the other, because the rows, the key and the cookies are the same.

use std::sync::Arc;

use axum::Router;
use eno_auth::handoff::{HANDOFF_PAIR_KEY, Handoff};
use eno_bridge::Bridge;
use eno_core::cx::{Config, Cx};
use eno_db::Db;
use eno_fetch::Fetch;

const SWITCH: &str = "ENO_RS_SIGN_IN_HELPERS";
const NEEDED: [&str; 4] = [
    "NEXT_PUBLIC_APP_URL",
    "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY",
    "NEXT_PUBLIC_SUPABASE_URL",
    HANDOFF_PAIR_KEY,
];
/// Each as the Next container has it: absent there, absent here. Never the private key of Apple's sign-in: no step here signs with it.
const AS_NEXT: [&str; 2] = ["APPLE_SIWA_BUNDLE_ID", "NEXT_PUBLIC_APPLE_SIGNIN"];

pub struct SignInHelpers {
    config: Arc<Config>,
}

/// `None` while the switch is off.
///
/// # Errors
/// A setting is missing or cannot be used. The error names it, never a value.
pub fn sign_in_helpers(
    var: impl Fn(&str) -> Option<String>,
) -> Result<Option<SignInHelpers>, String> {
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
    for name in AS_NEXT {
        match var(name) {
            Some(value) => values.push((name.to_owned(), value)),
            None => tracing::warn!(name, "not set: right only if Next has none either"),
        }
    }
    let config = Arc::new(Config::new(values));
    if !Handoff::is_key(&config) {
        return Err(format!("{HANDOFF_PAIR_KEY} is no key"));
    }
    Ok(Some(SignInHelpers { config }))
}

/// [`sign_in_helpers`], where a mistake in the settings is an error in the log.
pub(crate) fn or_none(var: impl Fn(&str) -> Option<String>) -> Option<SignInHelpers> {
    sign_in_helpers(var).unwrap_or_else(|error| {
        tracing::error!(%error, "the steps of a sign-in are not mounted");
        None
    })
}

impl SignInHelpers {
    /// # Errors
    /// The client for outside services cannot be made. None of these routes uses it.
    pub(crate) fn routes(self, db: &Db) -> Result<Router, String> {
        use eno_auth::routes::{
            apple_nonce, carry, carry_take, handoff_claim, handoff_consent, handoff_open,
            handoff_redeem, handoff_url, native_config,
        };

        let cx = Cx {
            db: db.clone(),
            fetch: Fetch::public()?,
            // None of these asks who is signed in, so Next is never asked for anything.
            bridge: Bridge::new("http://127.0.0.1:3001", &"not-set".repeat(5))?,
            storage: None,
            config: self.config,
        };
        Ok(Router::new()
            .merge(apple_nonce::routes())
            .merge(carry::routes())
            .merge(carry_take::routes())
            .merge(handoff_claim::routes())
            .merge(handoff_consent::routes())
            .merge(handoff_open::routes())
            .merge(handoff_redeem::routes())
            .merge(handoff_url::routes())
            .merge(native_config::routes())
            .with_state(cx))
    }
}
