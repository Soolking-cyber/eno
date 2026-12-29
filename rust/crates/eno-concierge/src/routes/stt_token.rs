//! `src/app/api/concierge/stt-token/route.ts`; unit `area:concierge#1`, note `area-concierge-1.md`.
//!
//! `POST { session, lang? }`: a Soniox key for the window's live listening, a minute to open it with, the stream cut at the session's end.
//! `GET ?session=`: may the session still be heard? After any refusal of the key the window listens the old way.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_base::log::log_warn;
use eno_classroom::{
    limits::AgeBand,
    soniox::{SonioxConfig, SttSettings, mint_stt_key, soniox_config, stt_settings_for},
};
use eno_core::cx::{Config, Cx};
use eno_guard::{ApiError, ErrorCode, JSON_BODY_CAP, Json, Limit, RateLimiter, code, exports};
use serde::Serialize;
use serde_json::Map;

use super::{
    config::{Auth, NOT_KEPT, Visit, asked, body_of, now_ms, text, user_agent},
    end::SESSION_MAX,
};
use crate::{
    config::{Session, concierge_open_for, live_session},
    i18n_index::{SpokenLanguage, spoken_language},
};

pub(super) const KEYS: Limit = Limit {
    bucket: "concierge-stt-token",
    max: 30,
    window_sec: 3600,
    strict: true,
};
/// A dropped connection may ask again, a script may not ask dozens.
pub(super) const KEYS_OF_A_SESSION: Limit = Limit {
    bucket: "concierge-stt-session",
    max: 6,
    window_sec: 3600,
    strict: true,
};
pub(super) const CHECKS: Limit = Limit {
    bucket: "concierge-stt-check",
    max: 120,
    window_sec: 3600,
    strict: false,
};
/// The longest code of a language in a body.
pub(super) const LANG_MAX: usize = 12;
const KEY_SECONDS: f64 = 60.0;

pub fn routes() -> Router<Cx> {
    routes_with(soniox_config)
}

/// With another reading of Soniox's settings, for a test.
pub(super) fn routes_with(
    soniox: impl Fn(&Config) -> Option<SonioxConfig> + Send + Sync + 'static,
) -> Router<Cx> {
    let (auth, soniox) = (Auth::default(), Arc::new(soniox));
    let post_auth = Arc::clone(&auth);
    let post = async move |State(cx): State<Cx>, request: Request| {
        let visit = Visit::new(&cx, &post_auth, &request);
        let answer = post(&cx, &visit, &*soniox, request).await;
        visit.answer(answer)
    };
    let get = async move |State(cx): State<Cx>, request: Request| {
        let visit = Visit::new(&cx, &auth, &request);
        let answer = get(&cx, &visit, request).await;
        visit.answer(answer)
    };
    let both = exports().post(post).get(get).done();
    Router::new().route("/api/concierge/stt-token", both)
}

/// The caller's session while the guide is open to them, as every turn asks it too.
pub(super) async fn heard(
    cx: &Cx,
    id: Option<&str>,
    me: &str,
    ua: Option<&str>,
) -> Result<Session, ApiError> {
    let session = live_session(cx, id, me, now_ms()).await;
    let session = session.ok_or(ApiError::new(code!("session_over"), StatusCode::CONFLICT))?;
    if concierge_open_for(cx, me, ua, false).await {
        Ok(session)
    } else {
        Err(ApiError::new(code!("forbidden"), StatusCode::FORBIDDEN))
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Grant {
    api_key: String,
    url: &'static str,
    model: String,
    settings: SttSettings,
    language_hints: Vec<&'static str>,
}

/// The app's language, which the guide speaks, and the two that anybody may speak.
fn language_hints(lang: SpokenLanguage) -> Vec<&'static str> {
    let mut hints = vec![lang.code()];
    hints.extend(["en", "vi"].into_iter().filter(|l| *l != lang.code()));
    hints
}

async fn post(
    cx: &Cx,
    visit: &Visit,
    soniox: &(impl Fn(&Config) -> Option<SonioxConfig> + Sync),
    request: Request,
) -> Result<Response, ApiError> {
    const UNAVAILABLE: ErrorCode = code!("speech_unavailable");
    let unavailable = ApiError::new(UNAVAILABLE, StatusCode::SERVICE_UNAVAILABLE);
    let ua = user_agent(request.headers());
    let me = visit.member(Some(&KEYS)).await?.to_string();
    let (id, lang) = body_of(request, JSON_BODY_CAP, |body| {
        let id = text(body, "session", SESSION_MAX)?.to_owned();
        let lang = match body.get("lang") {
            None => None,
            Some(_) => Some(text(body, "lang", LANG_MAX)?),
        };
        Some((id, spoken_language(lang)))
    })
    .await?;
    let session = heard(cx, Some(&id), &me, ua.as_deref()).await?;
    let cfg = soniox(&cx.config).ok_or(unavailable)?;
    if !cx.db.check(&KEYS_OF_A_SESSION, &session.id).await.allowed {
        return Err(unavailable);
    }
    #[allow(clippy::cast_precision_loss)]
    let left = (session.deadline - now_ms()) as f64 / 1000.0;
    let key = mint_stt_key(cx, &cfg, KEY_SECONDS, left).await;
    let api_key = key.map_err(|error| {
        let ctx = Map::from_iter([("status".to_owned(), error.status.into())]);
        log_warn("[concierge] soniox key failed", ctx);
        unavailable
    })?;
    let grant = Grant {
        api_key,
        url: cfg.ws,
        model: cfg.model,
        settings: stt_settings_for(AgeBand::Adult),
        language_hints: language_hints(lang),
    };
    Ok((NOT_KEPT, Json(grant)).into_response())
}

async fn get(cx: &Cx, visit: &Visit, request: Request) -> Result<Response, ApiError> {
    let ua = user_agent(request.headers());
    let id = asked(request.uri(), "session");
    drop(request);
    let me = visit.member(Some(&CHECKS)).await?.to_string();
    heard(cx, id.as_deref(), &me, ua.as_deref()).await?;
    Ok((StatusCode::NO_CONTENT, NOT_KEPT).into_response())
}
