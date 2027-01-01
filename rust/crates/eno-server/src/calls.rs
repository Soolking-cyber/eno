//! A call between two people, from the ringing on: who calls, the answer, the signals of the phones, the end. Beginning one is a route of the
//! conversation.
//!
//! Mounted with the routes of [`crate::own_reads`], and only with the key of the relay: an answer makes a login there, and whatever ends a call
//! takes the logins back. Without the key `eno-route.sh on` refuses the groups. The routes keep nothing of a call in memory, so Next and this
//! service can work on the same call; of the switch each remembers the last 30 seconds for itself.

use std::sync::Arc;

use axum::Router;
use eno_calls::{
    routes::{
        id, id_accept, id_decline, id_end, id_heartbeat, id_signal, id_state, id_telemetry, ringing,
    },
    server_relay::{RELAY_API, RELAY_SETTINGS},
};
use eno_core::cx::{Config, Cx};
use eno_fetch::{Fetch, HangUp};

const FAKE: &str = "ENO_RS_FAKE_SERVICES";

pub(crate) struct Relay {
    /// Those of the other routes and the key. No other route gets to see it.
    config: Arc<Config>,
    /// A stand-in on this machine, which the client for the outside refuses.
    here: Option<Fetch>,
}

/// The error names the setting, never a value.
fn relay(
    var: impl Fn(&str) -> Option<String>,
    mut settings: Vec<(String, String)>,
) -> Result<Relay, String> {
    let set = |name: &str| var(name).filter(|value| !value.is_empty());
    for name in &RELAY_SETTINGS[..2] {
        set(name).ok_or_else(|| format!("{name} is not set"))?;
    }
    for name in &RELAY_SETTINGS[2..] {
        if set(name).is_none() {
            tracing::warn!(name, "not set: right only if Next has none either");
        }
    }
    settings.extend(
        RELAY_SETTINGS
            .iter()
            .filter_map(|name| Some(((*name).to_owned(), set(name)?))),
    );
    let here = set(FAKE)
        .map(|base| {
            settings.push((RELAY_API.to_owned(), base.clone()));
            Fetch::inside(HangUp::Fails, &[&base])
        })
        .transpose()?;
    let config = Arc::new(Config::new(settings));
    Ok(Relay { config, here })
}

/// [`relay`] with the settings of the other routes too, where one that is missing is an error in the log.
pub(crate) fn relay_or_none(
    var: impl Fn(&str) -> Option<String>,
    others: &[(String, String)],
) -> Option<Relay> {
    relay(var, others.to_vec())
        .inspect_err(|error| tracing::error!(%error, "the routes of a call are not mounted"))
        .ok()
}

pub(crate) fn routes(relay: Relay, cx: &Cx) -> Router {
    let cx = Cx {
        config: relay.config,
        fetch: relay.here.unwrap_or_else(|| cx.fetch.clone()),
        ..cx.clone()
    };
    Router::new()
        .merge(ringing::routes())
        .merge(id::routes())
        .merge(id_state::routes())
        .merge(id_accept::routes())
        .merge(id_decline::routes())
        .merge(id_end::routes())
        .merge(id_heartbeat::routes())
        .merge(id_signal::routes())
        .merge(id_telemetry::routes())
        .with_state(cx)
}
