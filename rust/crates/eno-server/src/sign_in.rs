//! Steps of a sign-in that make no session: what an app asks before and during one (`/api/auth/…`), and the tokens of apps and agents that a
//! person connected (`/api/oauth/authorize`, `/api/v1/oauth/…`, `/api/agent/identity…`). A session itself, and the pages, stay with Next.
//!
//! Two switches, `ENO_RS_SIGN_IN_HELPERS=on` and `ENO_RS_SIGN_IN_TOKENS=on`; without one its addresses are not here and `eno-route.sh on`
//! refuses their groups. ⛔ No secret of the site: only keys derived from them, each for one purpose (infra/vn-node/rs/eno-rs-keys.py). What
//! begins at one server ends at the other, because the rows, the keys and the cookies are the same.

use std::sync::Arc;

use axum::Router;
use eno_auth::handoff::{HANDOFF_PAIR_KEY, Handoff};
use eno_bridge::Bridge;
use eno_core::{
    cx::{Config, Cx},
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::Db;
use eno_fetch::Fetch;
use eno_oauth::oauth::{ACCESS_KEY, GRANT_KEY, OAuth};

const HELPERS: &str = "ENO_RS_SIGN_IN_HELPERS";
const TOKENS: &str = "ENO_RS_SIGN_IN_TOKENS";
const NEXT: &str = "ENO_NEXT_URL";
const NEXT_SECRET: &str = "ENO_INTERNAL_SECRET";
const SITE: [&str; 3] = [
    "NEXT_PUBLIC_APP_URL",
    "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY",
    "NEXT_PUBLIC_SUPABASE_URL",
];
/// Each as the Next container has it: absent there, absent here. Never the private key of Apple's sign-in: no step here signs with it.
const HELPERS_AS_NEXT: [&str; 2] = ["APPLE_SIWA_BUNDLE_ID", "NEXT_PUBLIC_APPLE_SIGNIN"];
const TOKENS_AS_NEXT: [&str; 1] = ["SUPABASE_INTERNAL_FETCH"];

pub struct SignIn {
    helpers: Option<Arc<Config>>,
    tokens: Option<(Bridge, Arc<Config>)>,
}

type Var<'a> = &'a dyn Fn(&str) -> Option<String>;

fn is_on(var: Var, switch: &str) -> Result<bool, String> {
    match var(switch).as_deref() {
        None | Some("" | "off") => Ok(false),
        Some("on") => Ok(true),
        Some(_) => Err(format!("{switch} is `on` or `off`")),
    }
}

fn needed(var: Var, name: &str) -> Result<String, String> {
    let value = var(name).filter(|value| !value.is_empty());
    value.ok_or_else(|| format!("{name} is not set"))
}

fn config(var: Var, all: &[&str], as_next: &[&str]) -> Result<Arc<Config>, String> {
    let mut values = Vec::new();
    for name in all {
        values.push(((*name).to_owned(), needed(var, name)?));
    }
    for name in as_next {
        match var(name) {
            Some(value) => values.push(((*name).to_owned(), value)),
            None => tracing::warn!(name, "not set: right only if Next has none either"),
        }
    }
    Ok(Arc::new(Config::new(values)))
}

/// `None` while the switch is off.
///
/// # Errors
/// A setting is missing or cannot be used. The error names it, never a value.
pub fn sign_in_helpers(
    var: impl Fn(&str) -> Option<String>,
) -> Result<Option<Arc<Config>>, String> {
    if !is_on(&var, HELPERS)? {
        return Ok(None);
    }
    let [app, key, server] = SITE;
    let config = config(
        &var,
        &[app, key, server, HANDOFF_PAIR_KEY],
        &HELPERS_AS_NEXT,
    )?;
    if !Handoff::is_key(&config) {
        return Err(format!("{HANDOFF_PAIR_KEY} is no key"));
    }
    Ok(Some(config))
}

/// As [`sign_in_helpers`].
///
/// # Errors
/// As there.
pub fn sign_in_tokens(
    var: impl Fn(&str) -> Option<String>,
) -> Result<Option<(Bridge, Arc<Config>)>, String> {
    if !is_on(&var, TOKENS)? {
        return Ok(None);
    }
    let [app, key, server] = SITE;
    let all = [app, key, server, ACCESS_KEY, GRANT_KEY];
    let config = config(&var, &all, &TOKENS_AS_NEXT)?;
    OAuth::from_config(&config)?;
    SupabaseHttp::new(&config)?.ok_or("the auth server is not set")?;
    let bridge = Bridge::new(&needed(&var, NEXT)?, &needed(&var, NEXT_SECRET)?)?;
    Ok(Some((bridge, config)))
}

/// Both, where a mistake in the settings of one is an error in the log and leaves the other alone.
pub(crate) fn or_none(var: impl Fn(&str) -> Option<String>) -> SignIn {
    let told = |error: &String| tracing::error!(%error, "steps of a sign-in are not mounted");
    SignIn {
        helpers: sign_in_helpers(&var).inspect_err(told).unwrap_or_default(),
        tokens: sign_in_tokens(&var).inspect_err(told).unwrap_or_default(),
    }
}

impl SignIn {
    /// # Errors
    /// The client for outside services cannot be made.
    pub(crate) fn routes(self, db: &Db) -> Result<Router, String> {
        use eno_auth::routes::{
            apple_nonce, carry, carry_take, handoff_claim, handoff_consent, handoff_open,
            handoff_redeem, handoff_url, native_config,
        };
        use eno_partner::routes::{
            agent_identity, agent_identity_claim, agent_identity_claim_complete,
            agent_identity_claim_lookup, oauth_authorize, v1_oauth_revoke, v1_oauth_token,
        };

        let cx = |bridge, config| {
            Ok::<_, String>(Cx {
                db: db.clone(),
                fetch: Fetch::public()?,
                bridge,
                storage: None,
                config,
            })
        };
        let mut routes = Router::new();
        if let Some(config) = self.helpers {
            // None of these asks who is signed in, so Next is never asked for anything.
            let nobody = Bridge::new("http://127.0.0.1:3001", &"not-set".repeat(5))?;
            let helpers = Router::new()
                .merge(apple_nonce::routes())
                .merge(carry::routes())
                .merge(carry_take::routes())
                .merge(handoff_claim::routes())
                .merge(handoff_consent::routes())
                .merge(handoff_open::routes())
                .merge(handoff_redeem::routes())
                .merge(handoff_url::routes())
                .merge(native_config::routes());
            routes = routes.merge(helpers.with_state(cx(nobody, config)?));
        }
        if let Some((bridge, config)) = self.tokens {
            let tokens = Router::new()
                .merge(agent_identity::routes())
                .merge(agent_identity_claim::routes())
                .merge(agent_identity_claim_complete::routes())
                .merge(agent_identity_claim_lookup::routes())
                .merge(oauth_authorize::routes())
                .merge(v1_oauth_revoke::routes())
                .merge(v1_oauth_token::routes());
            routes = routes.merge(tokens.with_state(cx(bridge, config)?));
        }
        Ok(routes)
    }
}
