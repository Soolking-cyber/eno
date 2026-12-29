//! `src/app/api/concierge/config/route.ts`; unit `area:concierge#1`, note `area-concierge-1.md`.
//!
//! `GET`: may this account open the voice guide now, and the face to draw. Not limited: the page asks once, and again when its tab returns.
//!
//! Also here, for the other routes of `/api/concierge`: who asks, how a request ends, and the fields of a body.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    net::IpAddr,
    sync::{Arc, OnceLock},
};

use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderMap, HeaderName, Uri, header},
    response::{IntoResponse, Response},
};
use eno_base::app_review_gates::is_native_app_ua;
use eno_classroom::session_voice::SessionVoice;
use eno_core::{
    cx::{Cx, Error},
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::{BoxFuture, Db, DbTime};
use eno_guard::{ApiError, ClientIp, Json, Limit, code, enforce, only_get, read_json_within};
use eno_session::admin::{Caller, PhoneCredit, put_set_cookies};
use eno_trust::trust::record_phone_verified;
use js_compat::url::Query;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{
    config::concierge_open_for,
    i18n_index::{spoken_language, warm_language_lists},
    start::{concierge_face, warm_opening},
};

/// `voice` is the process's: the opening made here is found by the start.
pub fn routes(voice: SessionVoice) -> Router<Cx> {
    let auth = Auth::default();
    let get = async move |State(cx): State<Cx>, request: Request| {
        let visit = Visit::new(&cx, &auth, &request);
        let answer = get(&cx, &visit, &voice, request).await;
        visit.answer(answer)
    };
    Router::new().route("/api/concierge/config", only_get(get))
}

async fn get(
    cx: &Cx,
    visit: &Visit,
    voice: &SessionVoice,
    request: Request,
) -> Result<Response, ApiError> {
    let ua = user_agent(request.headers());
    let lang = spoken_language(asked(request.uri(), "lang").as_deref());
    drop(request);
    let me = visit.caller()?.profile_id().await;
    let me = me
        .filter(|id| !id.is_empty())
        .ok_or(ApiError::auth_required())?;
    let open = concierge_open_for(cx, me, ua.as_deref(), false).await;
    if open {
        // ⛔ Never for an app: there nobody has agreed yet when this is asked. The start makes it.
        if !is_native_app_ua(ua.as_deref()) {
            warm_opening(voice, lang);
        }
        warm_language_lists();
    }
    let face = open.then(concierge_face);
    let answer = Json(json!({ "open": open, "face": face }));
    Ok((NOT_KEPT, answer).into_response())
}

// ── Who asks and how a request ends ──

pub(super) const NOT_KEPT: [(HeaderName, &str); 1] = [(header::CACHE_CONTROL, "private, no-store")];

pub(super) type Auth = Arc<OnceLock<Result<Option<SupabaseHttp>, String>>>;

/// What a phone confirmed after the account was made adds to its trust.
struct Credit(Db);

impl PhoneCredit for Credit {
    fn record_phone_verified(&self, profile: Uuid) -> BoxFuture<'_, Result<(), Error>> {
        Box::pin(async move { record_phone_verified(&self.0, profile).await.map(drop) })
    }
}

/// `route()` around one request.
pub(super) struct Visit {
    db: Db,
    /// None without a sign-in service, where TypeScript throws.
    caller: Option<Caller>,
}

impl Visit {
    pub fn new(cx: &Cx, auth: &Auth, request: &Request) -> Self {
        let http = auth.get_or_init(|| SupabaseHttp::new(&cx.config));
        let caller = http.as_ref().ok().and_then(Option::as_ref).map(|http| {
            let visitor = request.extensions().get::<ClientIp>();
            let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
            Caller::new(cx, http, request.headers(), visitor)
                .with_credit(Arc::new(Credit(cx.db.clone())))
        });
        Self {
            db: cx.db.clone(),
            caller,
        }
    }

    pub fn caller(&self) -> Result<&Caller, ApiError> {
        let caller = self.caller.as_ref();
        caller.ok_or_else(|| Error::Other("no sign-in with these settings".to_owned()).into())
    }

    /// `auth: 'profile'` and then the limit, both before the body is read.
    pub async fn member(&self, limit: Option<&Limit>) -> Result<Uuid, ApiError> {
        let profile = self.caller()?.profile().await?;
        let id = profile.ok_or(ApiError::auth_required())?.id;
        if let Some(limit) = limit {
            enforce(&self.db, limit, &id.to_string()).await?;
        }
        Ok(id)
    }

    /// The answer with the caller's cookies, on a refusal too.
    pub fn answer(self, answer: Result<Response, ApiError>) -> Response {
        let mut answer = answer.unwrap_or_else(IntoResponse::into_response);
        if let Some(caller) = &self.caller {
            put_set_cookies(caller, answer.headers_mut());
        }
        answer
    }
}

/// ⛔ The switch is asked with it: an app built before the guide stays out. So bytes that are no text do not lose the rest.
pub(super) fn user_agent(headers: &HeaderMap) -> Option<String> {
    let value = headers.get(header::USER_AGENT)?;
    Some(String::from_utf8_lossy(value.as_bytes()).into_owned())
}

/// The first value of a name in the address.
pub(super) fn asked(uri: &Uri, name: &str) -> Option<String> {
    let query = Query::parse(uri.query().unwrap_or_default());
    query.get(name).map(str::to_owned)
}

pub(super) fn now_ms() -> i64 {
    DbTime::now().millis()
}

// ── The body ──

/// The body as `parse` reads it; whatever is wrong with it is a bad request.
pub(super) async fn body_of<T>(
    request: Request,
    most: usize,
    parse: impl FnOnce(&Value) -> Option<T>,
) -> Result<T, ApiError> {
    let body = read_json_within(request, most).await;
    let body = body.map_err(|fault| fault.or(code!("bad_request")))?;
    parse(&body).ok_or(ApiError::bad_request())
}

/// `z.string().max(max)`, which counts code points.
pub(super) fn text<'a>(of: &'a Value, name: &str, max: usize) -> Option<&'a str> {
    let text = of.get(name)?.as_str()?;
    (text.chars().count() <= max).then_some(text)
}

#[cfg(test)]
#[path = "concierge_tests.rs"]
mod tests;
