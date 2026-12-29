//! `src/app/api/concierge/start/route.ts`; unit `area:concierge#1`, note `area-concierge-1.md`.
//!
//! `POST`: the Start tap. The switch read fresh, the day's caps, a session, the face to draw and the opening line with its voice.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_base::log::{ErrorInfo, log_error};
use eno_classroom::{llm_openai::open_ai_config, session_voice::SessionVoice};
use eno_core::cx::Cx;
use eno_guard::{ApiError, Json, Limit, code, exports};
use serde::Serialize;
use serde_json::{Map, Value};

use super::config::{Auth, NOT_KEPT, Visit, asked, now_ms, user_agent};
use crate::{
    brain::warm_concierge_brain,
    config::{Cap, concierge_open_for, start_session},
    guide_assets::GuideFace,
    i18n_index::spoken_language,
    start::{concierge_face, opening_audio, opening_line},
};

pub(super) const LIMIT: Limit = Limit {
    bucket: "concierge-start",
    max: 20,
    window_sec: 3600,
    strict: true,
};

/// `voice` is the process's, as in `config`.
pub fn routes(voice: SessionVoice) -> Router<Cx> {
    let auth = Auth::default();
    let post = async move |State(cx): State<Cx>, request: Request| {
        let visit = Visit::new(&cx, &auth, &request);
        let answer = post(&cx, &visit, &voice, request).await;
        visit.answer(answer)
    };
    Router::new().route("/api/concierge/start", exports().post(post).done())
}

#[derive(Serialize)]
struct Opening {
    text: &'static str,
    audio: Option<String>,
}

#[derive(Serialize)]
struct Started {
    session: String,
    deadline: i64,
    face: &'static GuideFace,
    opening: Opening,
}

async fn post(
    cx: &Cx,
    visit: &Visit,
    voice: &SessionVoice,
    request: Request,
) -> Result<Response, ApiError> {
    let ua = user_agent(request.headers());
    let lang = spoken_language(asked(request.uri(), "lang").as_deref());
    drop(request);
    let me = visit.member(Some(&LIMIT)).await?.to_string();
    if !concierge_open_for(cx, &me, ua.as_deref(), true).await {
        return Err(ApiError::new(code!("forbidden"), StatusCode::FORBIDDEN));
    }
    let started = start_session(cx, &me, now_ms()).await.map_err(|error| {
        let info = ErrorInfo {
            name: Some("Error".to_owned()),
            message: error.to_string(),
            stack: None,
        };
        let op = Value::from("concierge.start");
        log_error(info, Map::from_iter([("op".to_owned(), op)]));
        ApiError::new(code!("not_configured"), StatusCode::SERVICE_UNAVAILABLE)
    })?;
    // The account's day is used up, or the whole site's: the window says which.
    let session = started.map_err(|cap| {
        let code = match cap {
            Cap::Site => code!("guide_busy"),
            Cap::Account => code!("limit_reached"),
        };
        ApiError::new(code, StatusCode::TOO_MANY_REQUESTS)
    })?;
    // Opened meanwhile, so that the first answer does not wait for it.
    warm_concierge_brain(open_ai_config(&cx.config, &cx.fetch));
    let started = Started {
        session: session.id,
        deadline: session.deadline,
        face: concierge_face(),
        opening: Opening {
            text: opening_line(lang),
            audio: opening_audio(cx, voice, lang).await,
        },
    };
    Ok((NOT_KEPT, Json(started)).into_response())
}
