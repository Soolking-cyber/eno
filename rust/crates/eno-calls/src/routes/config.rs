//! `src/app/api/calls/config/route.ts`; unit `area:calls#1`, note `area-calls-1.md`.
//!
//! Is calling on for me? A phone shows nothing of calls when it is not. Whether one conversation may carry a call is another question, and
//! a call itself stays with Next.
//!
//! ⛔ No limit, on purpose: one for people who are not signed in would count by address, and in Vietnam thousands of phones share one.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    fmt::Display,
    net::IpAddr,
    sync::{Arc, OnceLock},
};

use axum::{
    Router,
    extract::State,
    http::request::Parts,
    response::{IntoResponse, Response},
};
use eno_base::calls_types::CALL_PROTOCOL_VERSION;
use eno_core::{
    cx::{Config, Cx},
    supabase_server_fetch::SupabaseHttp,
};
use eno_guard::{ApiError, ClientIp, Json, only_get};
use eno_session::admin::{Caller, put_set_cookies};
use serde::Serialize;
use uuid::Uuid;

use crate::server_config::{RelayProvider, calls_enabled_for};

/// The relay that Next can make logins for: `cloudflare`, or `none`. This service answers whether calls are on without holding the key.
pub const RELAY_OF_NEXT: &str = "ENO_RS_CALLS_RELAY";
pub const RELAYS: [&str; 2] = ["cloudflare", "none"];

type Auth = OnceLock<Result<Option<SupabaseHttp>, String>>;

pub fn routes() -> Router<Cx> {
    let auth = Arc::new(Auth::new());
    let get = async move |State(cx): State<Cx>, request: Parts| config(&cx, &auth, &request).await;
    Router::new().route("/api/calls/config", only_get(get))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Switch<'a> {
    enabled: bool,
    video: bool,
    protocol_version: u32,
    /// Whom the answer is for. The phone keeps it a minute under this id, so that it is not taken for another account's.
    user_id: Option<&'a str>,
}

async fn config(cx: &Cx, auth: &Auth, request: &Parts) -> Response {
    let Ok(Some(http)) = auth.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
        return unhandled(&"no sign-in with these settings", request);
    };
    let visitor = request.extensions.get::<ClientIp>();
    let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
    // It opens nothing, so the claim is enough, as in TypeScript.
    let caller = Caller::new(cx, http, &request.headers, visitor);
    let mut answer = match switch(cx, caller.profile_id().await).await {
        Ok(switch) => Json(switch).into_response(),
        Err(error) => unhandled(&error, request),
    };
    put_set_cookies(&caller, answer.headers_mut());
    answer
}

/// Nobody signed in: no question to the database, and never a 401, because a chat page asks as it loads.
async fn switch<'a>(cx: &Cx, user_id: Option<&'a str>) -> Result<Switch<'a>, String> {
    let mut switch = Switch {
        enabled: false,
        video: false,
        protocol_version: CALL_PROTOCOL_VERSION,
        user_id,
    };
    if let Some(me) = user_id.filter(|id| !id.is_empty()) {
        // A `sub` that is no uuid is a failure, as in TypeScript.
        let me = Uuid::try_parse(me).map_err(|_| "the account is no uuid".to_owned())?;
        let on = calls_enabled_for(cx, me).await;
        let (admitted, config) = on.map_err(|error| error.to_string())?;
        if admitted && relay_known(&cx.config, config.relay) {
            switch.enabled = true;
            switch.video = config.video;
        }
    }
    Ok(switch)
}

/// Without a relay no call goes through, and the button says so. The relay of our own (`eno`) does not exist yet.
fn relay_known(config: &Config, relay: RelayProvider) -> bool {
    relay == RelayProvider::Cloudflare && config.get(RELAY_OF_NEXT) == Some(relay.as_str())
}

fn unhandled(error: &dyn Display, request: &Parts) -> Response {
    let (path, method) = (request.uri.path(), request.method.as_str());
    tracing::error!(%error, op = "route.unhandled", path, method);
    ApiError::internal().into_response()
}
