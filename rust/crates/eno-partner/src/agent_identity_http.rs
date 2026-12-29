//! `src/app/api/agent/identity/http.ts`; unit `area:agent#1`, note `area-agent-1.md`.
//!
//! What the four routes under `/api/agent/identity` share: two that an agent calls (JSON), two behind the forms of `/oauth/agent`, which
//! always lead back to that page. The rules of the ceremony are in `eno_oauth::agent_auth`.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    borrow::Cow,
    future::Future,
    net::IpAddr,
    sync::{Arc, OnceLock},
};

use axum::{
    extract::{Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::MethodRouter,
};
use eno_bridge::Who;
use eno_core::cx::{Cx, Error};
use eno_db::{DbError, Window};
use eno_guard::{ClientIp, Json, bare_500, exports, read_bytes, read_json_within};
use eno_oauth::oauth_grant::{Grants, NotEligible, Person, Verified, VerifiedPerson};
use js_compat::url::stringify_query;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::routes::oauth_authorize::{Form, MAX_BODY, Service, renewed, same_origin};

/// The ceremony. A test may put recorded answers in its place.
#[cfg(not(test))]
pub(crate) use eno_oauth::agent_auth;
#[cfg(test)]
pub(crate) use replay as agent_auth;

/// Of a request to the two routes for agents.
const BODY_CAP: usize = 4 * 1024;
const CROSS_SITE: &str = "Cross-site request refused.\n\nYêu cầu từ trang khác bị từ chối.";

// ── For agents ──

pub(crate) fn agent_json<T: Serialize>(status: StatusCode, body: T) -> Response {
    (status, [(header::CACHE_CONTROL, "no-store")], Json(body)).into_response()
}

/// `{ error, message }`, as auth.md has it: not the errors of the rest of the API.
pub(crate) fn agent_error(status: StatusCode, error: &str, message: &str) -> Response {
    agent_json(status, json!({ "error": error, "message": message }))
}

pub(crate) async fn agent_options() -> Response {
    let headers = [
        (header::ALLOW, "POST, OPTIONS"),
        (header::CACHE_CONTROL, "no-store"),
    ];
    (StatusCode::NO_CONTENT, headers).into_response()
}

/// The object an agent sent, or the refusal. The limit counts by the full address, and before the body is read.
pub(crate) async fn small_object(
    cx: &Cx,
    request: Request,
    limit: (&'static str, i32),
    too_many: &str,
) -> Result<Map<String, Value>, Response> {
    let ip = request.extensions().get::<ClientIp>();
    let ip = ip.map_or_else(|| Arc::from("off-edge"), |ClientIp(ip)| ip.clone());
    let db = cx.db.clone();
    // Counted also when the agent leaves.
    let counted = cx.db.run_to_end(async move {
        let (name, most) = limit;
        Ok::<_, DbError>(db.rate_limit(name, &ip, most, Window::hours(1)).await)
    });
    if let Ok(limit) = counted.await
        && !limit.success
    {
        let refusal = agent_error(StatusCode::TOO_MANY_REQUESTS, "rate_limited", too_many);
        let later = [(header::RETRY_AFTER, limit.reset_sec.to_string())];
        return Err((later, refusal).into_response());
    }
    match read_json_within(request, BODY_CAP).await {
        Ok(Value::Object(body)) => Ok(body),
        _ => Err(agent_error(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "Send a JSON object, at most 4 KB.",
        )),
    }
}

pub(crate) fn now() -> i64 {
    OffsetDateTime::now_utc().unix_timestamp()
}

// ── For the page ──

/// Where the page is led: it shows a problem, the request a code found, or how it was answered.
pub(crate) enum Back {
    /// Without a state the page asks for a sign-in.
    SignIn,
    Problem(&'static str),
    Ticket(String),
    Done(Cow<'static, str>),
}

impl From<NotEligible> for Back {
    fn from(reason: NotEligible) -> Self {
        Self::Problem(match reason {
            NotEligible::NoShop => "no_shop",
            NotEligible::NotBusiness => "not_business",
            NotEligible::Restricted => "restricted",
        })
    }
}

impl IntoResponse for Back {
    /// ⛔ The address is a path: one with a host could name the container's own, behind nginx.
    fn into_response(self) -> Response {
        let state = match &self {
            Self::SignIn => None,
            Self::Problem(problem) => Some(("e", *problem)),
            Self::Ticket(ticket) => Some(("ticket", &**ticket)),
            Self::Done(answer) => Some(("done", &**answer)),
        };
        let page = agent_auth::VERIFICATION_PATH;
        let to = match state {
            None => page.to_owned(),
            Some(state) => format!("{page}?{}", stringify_query(&[state])),
        };
        let headers = [
            (header::LOCATION, &*to),
            (header::CACHE_CONTROL, "no-store"),
            (header::REFERRER_POLICY, "no-referrer"),
        ];
        (StatusCode::SEE_OTHER, headers).into_response()
    }
}

/// What differs between the two forms before their own work starts.
#[derive(Clone, Copy)]
pub(crate) struct Desk {
    /// Of one person: name, presses, window.
    pub(crate) limit: (&'static str, i32, Window),
    /// The problem shown for a form nobody can read.
    pub(crate) unreadable: &'static str,
    /// Names a failure in the log.
    pub(crate) op: &'static str,
}

/// A form of ours, sent by a person whom the auth server confirmed.
pub(crate) struct Press {
    pub(crate) cx: Cx,
    pub(crate) grants: Grants,
    pub(crate) profile_id: Uuid,
    email: String,
    pub(crate) form: Form,
    /// In seconds, one value for the whole request.
    pub(crate) now: i64,
}

impl Press {
    /// Agents are found by it: an agent names its person by email only.
    pub(crate) fn email_hash(&self) -> String {
        let hash = agent_auth::email_hash(&self.email);
        hash.as_str().unwrap_or_default().to_owned()
    }
}

/// An attempt to connect that waits for its person: the `OpenAttempt` of `agent-auth.ts`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OpenAttempt {
    pub(crate) reg_id: String,
    pub(crate) n: i64,
    requested_at: i64,
}

/// The route of a form. ⛔ Every check on this request, and in this order: our own page, the person, their confirmed email, the limit.
pub(crate) fn form_route<F, Done>(desk: Desk, act: F) -> MethodRouter<Cx>
where
    F: Fn(Press) -> Done + Clone + Send + Sync + 'static,
    Done: Future<Output = Result<Back, Error>> + Send + 'static,
{
    let service = Arc::new(OnceLock::new());
    let post = async move |State(cx): State<Cx>, request: Request| match service
        .get_or_init(|| Service::new(&cx))
    {
        Ok(service) => pressed(cx, service.clone(), desk, act, request).await,
        Err(error) => {
            tracing::error!(error, "no agent can be connected with these settings");
            bare_500()
        }
    };
    exports().post(post).done()
}

async fn pressed<F, Done>(
    cx: Cx,
    service: Service,
    desk: Desk,
    act: F,
    request: Request,
) -> Response
where
    F: FnOnce(Press) -> Done + Send + 'static,
    Done: Future<Output = Result<Back, Error>> + Send + 'static,
{
    if !same_origin(request.headers(), &service.origin) {
        let kind = [(header::CONTENT_TYPE, "text/plain; charset=utf-8")];
        return (StatusCode::FORBIDDEN, kind, CROSS_SITE).into_response();
    }
    let headers = request.headers().clone();
    let visitor = request.extensions().get::<ClientIp>();
    let visitor = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
    let body = read_bytes(request, MAX_BODY).await.ok();
    let kind = headers.get(header::CONTENT_TYPE);
    let form = body.and_then(|body| Form::read(kind?.as_bytes(), &body));
    // ⛔ To its end, also when the person closes the page: otherwise a ticket is spent and nothing was answered.
    let db = cx.db.clone();
    let answer = db.run_to_end(async move {
        let (person, set_cookies) = person(&cx, &service, &headers, visitor).await;
        let back = async {
            let Some(person) = person else {
                return Ok(Back::SignIn);
            };
            let Some(email) = person.email.filter(|email| !email.is_empty()) else {
                return Ok(Back::Problem("email"));
            };
            let (name, most, window) = desk.limit;
            let key = person.profile_id.to_string();
            if !cx.db.rate_limit(name, &key, most, window).await.success {
                return Ok(Back::Problem("tries"));
            }
            let Some(form) = form else {
                return Ok(Back::Problem(desk.unreadable));
            };
            act(Press {
                cx,
                grants: service.grants,
                profile_id: person.profile_id,
                email,
                form,
                now: now(),
            })
            .await
        };
        let back = back.await.unwrap_or_else(|error| failed(&error, desk.op));
        let mut answer = back.into_response();
        for cookie in set_cookies {
            answer.headers_mut().append(header::SET_COOKIE, cookie);
        }
        Ok::<_, DbError>(answer)
    });
    let answer = answer.await;
    answer.unwrap_or_else(|error| failed(&error.into(), desk.op).into_response())
}

pub(crate) fn failed(error: &Error, op: &'static str) -> Back {
    tracing::error!(%error, op, "a person could not answer an agent");
    Back::Problem("unavailable")
}

/// `verifiedPerson()`, and the cookies that go on whatever is answered.
async fn person(
    cx: &Cx,
    service: &Service,
    headers: &HeaderMap,
    visitor: Option<IpAddr>,
) -> (Option<Person>, Vec<header::HeaderValue>) {
    match service.auth.verified_person(headers).await {
        Verified::Person(person) => return (Some(person), Vec::new()),
        Verified::Nobody => return (None, Vec::new()),
        Verified::Expired => {}
    }
    let Some(reply) = renewed(cx, headers, visitor).await else {
        return (None, Vec::new());
    };
    if !matches!(reply.who, Who::SignedIn(_)) {
        return (None, reply.set_cookies);
    }
    // Next names the person but not the email, so the auth server is asked with the new session. Of two cookies with one name the last
    // counts, and an empty one, which is how Next deletes, as none.
    let mut fresh = headers.clone();
    for cookie in &reply.set_cookies {
        let pair = cookie.as_bytes().split(|byte| *byte == b';').next();
        if let Some(Ok(pair)) = pair.map(header::HeaderValue::from_bytes) {
            fresh.append(header::COOKIE, pair);
        }
    }
    let person = match service.auth.verified_person(&fresh).await {
        Verified::Person(person) => Some(person),
        Verified::Nobody | Verified::Expired => None,
    };
    (person, reply.set_cookies)
}

/// `eno_oauth::agent_auth`, or in its place what `oracle/route.ts` recorded: then every call must be the recorded one.
#[cfg(test)]
pub(crate) mod replay {
    use std::{cell::RefCell, collections::VecDeque};

    use eno_oauth::agent_auth as real;
    pub(crate) use eno_oauth::agent_auth::{
        CLAIM_PATH, CODE_TRIES_PER_PROFILE, IDENTITY_PATH, IDENTITY_RATE_PER_IP, VERIFICATION_PATH,
    };

    use super::*;

    #[derive(Clone, Debug, Deserialize)]
    pub(crate) struct Call {
        name: String,
        args: Value,
        #[serde(default)]
        result: Value,
        #[serde(default)]
        failed: bool,
    }

    // A test runs on one thread, and so does all that it starts.
    thread_local! {
        static CALLS: RefCell<Option<VecDeque<Call>>> = const { RefCell::new(None) };
        static WRONG: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }

    pub(crate) fn expect(calls: &[Call]) {
        CALLS.set(Some(calls.iter().cloned().collect()));
    }

    /// What was asked and not recorded, or recorded and not asked.
    pub(crate) fn wrong() -> Vec<String> {
        let left = CALLS.take().unwrap_or_default();
        let left = left.iter().map(|call| format!("not asked: {call:?}"));
        WRONG.take().into_iter().chain(left).collect()
    }

    /// None where nothing is recorded: the real function answers.
    fn recorded(name: &str, mut args: Value) -> Option<Result<Value, Error>> {
        let call = CALLS.with_borrow_mut(|calls| calls.as_mut().map(VecDeque::pop_front))?;
        for arg in args.as_array_mut().into_iter().flatten() {
            let near = |at: f64| (at - now() as f64).abs() < 5.0;
            if arg.as_f64().is_some_and(near) {
                *arg = "NOW".into();
            }
        }
        let text = |args: &Value| js_compat::json::stringify(args).unwrap_or_default();
        let right = |call: &Call| call.name == name && text(&call.args) == text(&args);
        Some(match call {
            Some(call) if right(&call) && !call.failed => Ok(call.result),
            Some(call) if right(&call) => Err(Error::Other("recorded".to_owned())),
            call => {
                WRONG.with_borrow_mut(|all| all.push(format!("{name}({args}), not {call:?}")));
                Err(Error::Other("not recorded".to_owned()))
            }
        })
    }

    fn some(value: Value) -> Option<Value> {
        Some(value).filter(|value| !value.is_null())
    }

    fn text(value: Value) -> Option<String> {
        value.as_str().map(str::to_owned)
    }

    pub(crate) fn normalise_email(raw: &Value) -> Option<String> {
        match recorded("normaliseEmail", json!([raw])) {
            Some(answer) => answer.ok().and_then(text),
            None => real::normalise_email(raw),
        }
    }

    pub(crate) fn email_hash(email: &str) -> Value {
        match recorded("emailHash", json!([email])) {
            Some(answer) => answer.unwrap_or_default(),
            None => real::email_hash(email),
        }
    }

    pub(crate) async fn register_service_auth(
        cx: &Cx,
        email: &str,
        now: f64,
    ) -> Result<Option<Value>, Error> {
        match recorded("registerServiceAuth", json!([email, now])) {
            Some(answer) => answer.map(some),
            None => real::register_service_auth(cx, email, now).await,
        }
    }

    pub(crate) async fn reissue_attempt(
        cx: &Cx,
        claim_token: &Value,
        email: &Value,
        now: f64,
    ) -> Result<Value, Error> {
        match recorded("reissueAttempt", json!([claim_token, email, now])) {
            Some(answer) => answer,
            None => real::reissue_attempt(cx, claim_token, email, now).await,
        }
    }

    pub(crate) async fn lookup_by_code(
        cx: &Cx,
        hash: &str,
        code: &Value,
        now: f64,
    ) -> Result<Option<Value>, Error> {
        match recorded("lookupByCode", json!([hash, code, now])) {
            Some(answer) => answer.map(some),
            None => real::lookup_by_code(cx, hash, code, now).await,
        }
    }

    pub(crate) async fn open_attempt(
        cx: &Cx,
        reg_id: &str,
        n: f64,
        hash: &str,
        now: f64,
    ) -> Result<Option<Value>, Error> {
        match recorded("openAttempt", json!([reg_id, n, hash, now])) {
            Some(answer) => answer.map(some),
            None => real::open_attempt(cx, reg_id, n, hash, now).await,
        }
    }

    pub(crate) async fn answer_of(cx: &Cx, reg_id: &str) -> Result<Option<String>, Error> {
        match recorded("answerOf", json!([reg_id])) {
            Some(answer) => answer.map(text),
            None => real::answer_of(cx, reg_id).await,
        }
    }

    pub(crate) async fn complete_claim(
        cx: &Cx,
        attempt: &Value,
        profile_id: &str,
        seller_id: &str,
    ) -> Result<bool, Error> {
        // TypeScript is told the time; here the database has it.
        let args = json!([attempt, profile_id, seller_id, now()]);
        match recorded("completeClaim", args) {
            Some(answer) => answer.map(|won| won == true),
            None => real::complete_claim(cx, attempt, profile_id, seller_id).await,
        }
    }

    pub(crate) async fn deny_claim(cx: &Cx, attempt: &Value) -> Result<bool, Error> {
        match recorded("denyClaim", json!([attempt])) {
            Some(answer) => answer.map(|won| won == true),
            None => real::deny_claim(cx, attempt).await,
        }
    }
}

#[cfg(test)]
#[path = "agent_identity_tests.rs"]
mod tests;
