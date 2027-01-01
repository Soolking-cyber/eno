//! `src/lib/calls/server/relay.ts`; unit `shared:lib/calls/server#1`, note `shared-lib_calls_server-1.md`.
//!
//! The relay that carries sound and picture of a call: the two phones never learn each other's address. Each person gets a login of their
//! own when they join. It outlives the longest call and is taken back when the call ends.
//!
//! ⛔ No token, login or password goes into a log, only the status of an answer.
#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use eno_core::cx::{Config, Cx};
use eno_db::DbTime;
use eno_fetch::{Bounds, Call, Failure};
use js_compat::text::trim;
use js_compat::url::encode_component;
use serde_json::{Value, json};

use crate::sdp_guard::Relays;
use crate::server_config::RelayProvider;

/// The two hours a call may last, and time to ring and to spare. A login that ends sooner would cut the call.
const LOGIN_LIVES_S: u32 = 2 * 3600 + 15 * 60;
const BOUNDS: Bounds = Bounds::new(Duration::from_secs(4), 64 * 1024);

/// Where Cloudflare makes and takes back logins.
const CLOUDFLARE: &str = "https://rtc.live.cloudflare.com/v1/turn/keys";
/// Another address for that, on this machine. The server sets it itself where every outside service is a stand-in.
pub const RELAY_API: &str = "ENO_RS_CALLS_RELAY_API";

/// The settings of the relay, as the Next container has them.
pub const RELAY_SETTINGS: [&str; 4] = [
    "CF_TURN_KEY_ID",
    "CF_TURN_KEY_API_TOKEN",
    "CALLS_RELAY_EXTRA_RANGES",
    "ENO_TURN_RELAY_IPS",
];

#[cfg(not(test))]
fn api(config: &Config) -> &str {
    config.get(RELAY_API).unwrap_or(CLOUDFLARE)
}
#[cfg(test)]
use tests::api;

/// A login for the relay.
#[derive(Clone, PartialEq)]
pub struct RelayGrant {
    pub provider: RelayProvider,
    /// `{ urls, username, credential }`, for the phone's `RTCPeerConnection`.
    pub ice_servers: Vec<Value>,
    /// What the login is taken back by. Never shown to a phone.
    pub handle: String,
    /// Milliseconds since 1970.
    pub expires_at: f64,
}

/// Its servers come with a password, which must not reach a log.
impl std::fmt::Debug for RelayGrant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RelayGrant").finish_non_exhaustive()
    }
}

/// The addresses Cloudflare publishes (cloudflare.com/ips-v4), and the block its relay really sends from. ⛔ That one, the last, is not
/// published: it was measured, and without it every call fails. If calls connect nowhere and the log has
/// `calls.relay.candidates_dropped`, measure again and add the block to `CALLS_RELAY_EXTRA_RANGES`.
const CLOUDFLARE_IPV4_RANGES: [&str; 16] = [
    "173.245.48.0/20",
    "103.21.244.0/22",
    "103.22.200.0/22",
    "103.31.4.0/22",
    "141.101.64.0/18",
    "108.162.192.0/18",
    "190.93.240.0/20",
    "188.114.96.0/20",
    "197.234.240.0/22",
    "198.41.128.0/17",
    "162.158.0.0/15",
    "104.16.0.0/13",
    "104.24.0.0/14",
    "172.64.0.0/13",
    "131.0.72.0/22",
    "104.30.0.0/16",
];

/// The addresses a candidate of such a call may carry. An entry of the settings that is no address, or too wide, counts for nothing.
#[must_use]
pub fn relay_allow_list(cx: &Cx, provider: RelayProvider) -> Relays {
    Relays::new(allowed(&cx.config, provider))
}

fn allowed(config: &Config, provider: RelayProvider) -> Vec<&str> {
    let list = |name| {
        let entries = config.get(name).unwrap_or_default().split(',').map(trim);
        entries.filter(|entry| !entry.is_empty())
    };
    let mut entries = match provider {
        RelayProvider::Cloudflare => CLOUDFLARE_IPV4_RANGES.to_vec(),
        RelayProvider::Eno => list("ENO_TURN_RELAY_IPS").collect(),
    };
    entries.extend(list("CALLS_RELAY_EXTRA_RANGES"));
    entries
}

/// Whether this server can make logins for the relay. Without that no call goes through it, and the button says so.
#[must_use]
pub fn relay_configured(cx: &Cx, provider: RelayProvider) -> bool {
    key(&cx.config, provider).is_some()
}

/// The id of the key and its token. The relay of our own (`Eno`) does not exist yet.
fn key(config: &Config, provider: RelayProvider) -> Option<(&str, &str)> {
    match provider {
        RelayProvider::Cloudflare => Some((
            config.get("CF_TURN_KEY_ID")?,
            config.get("CF_TURN_KEY_API_TOKEN")?,
        )),
        RelayProvider::Eno => None,
    }
}

/// A login for one person. `None`: there is no relay now, and so no call.
pub async fn mint_relay_credential(
    cx: &Cx,
    provider: RelayProvider,
    now: DbTime,
) -> Option<RelayGrant> {
    let (id, token) = key(&cx.config, provider)?;
    let (api, id) = (api(&cx.config), encode_component(id));
    let call = Call::post(format!("{api}/{id}/credentials/generate-ice-servers"))
        .bearer(token)
        .json(&json!({ "ttl": LOGIN_LIVES_S }));
    let provider_name = provider.as_str();
    let answer = async {
        let reply = cx.fetch.send(call, BOUNDS).await?;
        if !reply.ok() {
            let status = reply.status();
            tracing::warn!(
                op = "calls.relay.mint_failed",
                provider = provider_name,
                status
            );
            return Ok(None);
        }
        reply.json().await.map(Some)
    };
    let answer = answer.await.unwrap_or_else(|error: Failure| {
        tracing::error!(%error, op = "calls.relay.mint", provider = provider_name);
        None
    })?;
    let Some((ice_servers, handle)) = servers_from(&answer) else {
        tracing::warn!(op = "calls.relay.mint_unusable", provider = provider_name);
        return None;
    };
    #[allow(clippy::cast_precision_loss)] // Milliseconds since 1970 are far below 2^53.
    let expires_at = now.millis() as f64 + f64::from(LOGIN_LIVES_S) * 1000.0;
    Some(RelayGrant {
        provider,
        ice_servers,
        handle,
        expires_at,
    })
}

/// The servers of Cloudflare's answer that a phone behind a relay can use, and the login they share. `None` if there is none, or if any
/// entry has another shape than expected.
fn servers_from(answer: &Value) -> Option<(Vec<Value>, String)> {
    let mut servers = Vec::new();
    let mut handle: Option<&str> = None;
    for server in answer.as_object()?.get("iceServers")?.as_array()? {
        let server = server.as_object()?;
        let urls: Vec<&str> = match server.get("urls")? {
            Value::String(url) => vec![url],
            Value::Array(urls) => urls.iter().map(Value::as_str).collect::<Option<_>>()?,
            _ => return None,
        };
        // Absent and empty are the same, any other type is not.
        let text = |name| match server.get(name) {
            None => Some(""),
            Some(text) => text.as_str(),
        };
        let (username, credential) = (text("username")?, text("credential")?);
        let urls: Vec<&str> = urls.into_iter().filter(|url| usable(url)).collect();
        // Without a login it only tells a phone its own address, which is of no use here.
        if username.is_empty() || credential.is_empty() || urls.is_empty() {
            continue;
        }
        // One login for each grant: the one that can be taken back.
        if *handle.get_or_insert(username) != username {
            continue;
        }
        servers.push(json!({ "urls": urls, "username": username, "credential": credential }));
    }
    Some((servers, handle?.to_owned()))
}

/// `turn:` or `turns:`, and not on port 53, which browsers block.
fn usable(url: &str) -> bool {
    let scheme = url.split(':').next().unwrap_or_default();
    let is_turn = scheme.len() < url.len()
        && ["turn", "turns"]
            .iter()
            .any(|turn| scheme.eq_ignore_ascii_case(turn));
    let mut fifty_three = url.match_indices(":53");
    is_turn
        && !fifty_three.any(|(at, found)| {
            matches!(
                url.as_bytes().get(at + found.len()),
                None | Some(b'?' | b'/')
            )
        })
}

/// Takes a login back before its time is over. Never fails: if it does not work, the login ends by itself.
pub async fn revoke_relay_credential(cx: &Cx, provider: RelayProvider, handle: Option<&str>) {
    let Some(handle) = handle.filter(|handle| !handle.is_empty()) else {
        return;
    };
    let Some((id, token)) = key(&cx.config, provider) else {
        return;
    };
    let api = api(&cx.config);
    let (id, handle) = (encode_component(id), encode_component(handle));
    let call = Call::post(format!("{api}/{id}/credentials/{handle}/revoke")).bearer(token);
    let provider = provider.as_str();
    match cx.fetch.send(call, BOUNDS).await {
        Ok(reply) if reply.ok() || reply.status() == 404 => {}
        Ok(reply) => {
            let status = reply.status();
            tracing::warn!(op = "calls.relay.revoke_failed", provider, status);
        }
        Err(error) => tracing::error!(%error, op = "calls.relay.revoke", provider),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "server_relay_tests.rs"]
pub(crate) mod tests;
