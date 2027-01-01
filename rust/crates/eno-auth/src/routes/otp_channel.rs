//! `src/app/api/auth/otp-channel/route.ts`.
//!
//! `GET ?phone=`: the app that got the last code for this number, for ten minutes, and the apps that can get one at all. The sign-in form asks once
//! when it opens, without a number. Who sends the codes is `send-sms`, which stays in Next while signing in by phone is off (decision 58).
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_base::phone::normalize_phone_for_routing;
use eno_core::cx::{Config, Cx};
use eno_guard::{Json, Limit, RateLimiter, exports};
use js_compat::url::Query;
use serde_json::{Value, json};

use super::handoff_claim::visitor;

/// Refuses when the database fails: the answer says which app a number has.
const PER_ADDRESS: Limit = Limit {
    bucket: "otp-channel-read",
    max: 30,
    window_sec: 600,
    strict: true,
};
/// The apps for which Next has keys, with commas between them, or `none`. Their names alone, so that no key has to come here.
pub const OTP_CHANNELS: &str = "ENO_RS_OTP_CHANNELS";
const KNOWN: [&str; 3] = ["telegram", "whatsapp", "zalo"];

/// None when the setting is missing or names something else.
#[must_use]
pub fn configured(config: &Config) -> Option<Value> {
    let list = config.get(OTP_CHANNELS)?.trim();
    let named: Vec<&str> = if list == "none" {
        Vec::new()
    } else {
        list.split(',').map(str::trim).collect()
    };
    let good = |name: &&str| KNOWN.contains(name);
    let has = |name: &&str| ((*name).to_owned(), Value::from(named.contains(name)));
    named
        .iter()
        .all(good)
        .then(|| Value::Object(KNOWN.iter().map(has).collect()))
}

pub fn routes() -> Router<Cx> {
    Router::new().route("/api/auth/otp-channel", exports().get(otp_channel).done())
}

async fn otp_channel(State(cx): State<Cx>, request: Request) -> Response {
    if !cx.db.check(&PER_ADDRESS, &visitor(&request)).await.allowed {
        // Without the list: whoever asks so often is not the form.
        let nothing = Json(json!({ "channel": null }));
        return (StatusCode::TOO_MANY_REQUESTS, nothing).into_response();
    }
    let query = Query::parse(request.uri().query().unwrap_or_default());
    let phone = normalize_phone_for_routing(query.get("phone").unwrap_or_default());
    let channel = if phone.len() < 10 {
        None
    } else {
        let kept = cx.db.kv().get::<Value>(&format!("otp-ch:{phone}")).await;
        // The form says something that is true for every app then.
        kept.unwrap_or_else(|error| {
            tracing::warn!(%error, "the app of the last code was not read");
            None
        })
    };
    let configured = configured(&cx.config);
    Json(json!({ "channel": channel, "configured": configured })).into_response()
}
