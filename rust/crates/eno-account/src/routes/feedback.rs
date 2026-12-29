//! `src/app/api/feedback/route.ts`; unit `area:feedback#1`, note `area-feedback-1.md`.
//!
//! `POST`: feedback, a technical problem or a reported answer of eno AI, from the Help sheet, the Help Center and the app. Anybody may send
//! one, so its limit refuses when the database fails. `PATCH {id, status}`: an admin resolves or reopens one in Admin › Feedback.
//!
//! Not the shared `route()` wrapper in TypeScript: a 429 has no `Retry-After`, the refusal of an admin action is a small `forbidden`, and a
//! number passes where a text belongs.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    future::Future,
    net::IpAddr,
    sync::{Arc, OnceLock},
};

use axum::{
    Extension, Router,
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_core::{cx::Cx, supabase_server_fetch::SupabaseHttp};
use eno_db::{Db, DbError, DbTime, cuid};
use eno_guard::{
    ApiError, BodyFault, ClientIp, JSON_BODY_CAP, Json, Limit, RateLimiter, bare_500, error_text,
    exports, read_json_within,
};
use eno_session::admin::Caller;
use js_compat::{
    text::{trim, utf16_len, utf16_truncate},
    value::{to_text, truthy},
};
use serde_json::{Value, json};

const PATH: &str = "/api/feedback";
/// For each account, or for each address as it is (not its /64) where nobody is signed in: one office must not lock itself out.
const PER_SENDER: Limit = Limit {
    bucket: "feedback",
    max: 8,
    window_sec: 3600,
    strict: true,
};
const KINDS: [&str; 4] = ["feedback", "technical", "other", "ai"];
/// In UTF-16 units, as the next three.
const MIN_MESSAGE: usize = 2;
const MAX_MESSAGE: usize = 4000;
const MAX_EMAIL: usize = 200;
const MAX_URL: usize = 500;
const MAX_USER_AGENT: usize = 400;

/// The answer of [`Who`].
#[derive(Clone, Default)]
struct Told<T> {
    who: T,
    /// To set with whatever is answered: asking may refresh or end a session.
    cookies: Vec<HeaderValue>,
}

/// It may name a person and hold a session.
impl<T> std::fmt::Debug for Told<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Told").finish_non_exhaustive()
    }
}

/// Two questions of `lib/admin.ts`, for the tests to answer them. `ip`: the visitor's address, or a word where nobody knows it.
trait Who: Clone + Send + Sync + 'static {
    /// `getCurrentProfileId()`: the `sub` of a token checked here, of the `Authorization` header before the cookies. None where
    /// TypeScript catches an error.
    fn profile_id(
        &self,
        cx: &Cx,
        headers: &HeaderMap,
        ip: &str,
    ) -> impl Future<Output = Told<Option<String>>> + Send;

    /// Whether `getAdmin()` names somebody: it asks the auth server, and for the cookies only. A token in a header opens no admin action.
    fn admin(
        &self,
        cx: &Cx,
        headers: &HeaderMap,
        ip: &str,
    ) -> impl Future<Output = Told<bool>> + Send;
}

/// Who stands behind the session or the token of a request.
#[derive(Clone, Default)]
struct Session(Arc<OnceLock<Result<Option<SupabaseHttp>, String>>>);

impl Session {
    /// None without a sign-in service: then nobody is signed in, and nobody is an admin.
    fn caller(&self, cx: &Cx, headers: &HeaderMap, ip: &str) -> Option<Caller> {
        let Ok(Some(http)) = self.0.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
            tracing::error!("[feedback] no sign-in with these settings");
            return None;
        };
        // No sign-in record here: until sign-in moves, only Next writes it.
        Some(Caller::new(cx, http, headers, ip.parse::<IpAddr>().ok()))
    }
}

impl Who for Session {
    async fn profile_id(&self, cx: &Cx, headers: &HeaderMap, ip: &str) -> Told<Option<String>> {
        let Some(caller) = self.caller(cx, headers, ip) else {
            return Told::default();
        };
        let who = caller.profile_id().await.map(str::to_owned);
        Told {
            who,
            cookies: caller.take_set_cookies(),
        }
    }

    async fn admin(&self, cx: &Cx, headers: &HeaderMap, ip: &str) -> Told<bool> {
        let Some(caller) = self.caller(cx, headers, ip) else {
            return Told::default();
        };
        let who = caller.admin().await.is_some();
        Told {
            who,
            cookies: caller.take_set_cookies(),
        }
    }
}

pub fn routes() -> Router<Cx> {
    routes_for(Session::default())
}

/// Only what a visitor sends: the admin's side stays with Next.
pub fn posts() -> Router<Cx> {
    let who = Session::default();
    let post = async move |State(cx): State<Cx>,
                           Extension(ip): Extension<ClientIp>,
                           request: Request| { sent(who, cx, ip, request).await };
    Router::new().route(PATH, exports().post(post).done())
}

async fn sent<W: Who>(who: W, cx: Cx, ClientIp(ip): ClientIp, request: Request) -> Response {
    let db = cx.db.clone();
    to_end(&db, async move {
        let told = who.profile_id(&cx, &request.headers().clone(), &ip).await;
        let sender = told.who.filter(|id| !id.is_empty());
        with_cookies(told.cookies, submit(&cx.db, sender, &ip, request).await)
    })
    .await
}

fn routes_for<W: Who>(who: W) -> Router<Cx> {
    let of_post = who.clone();
    let post =
        async move |State(cx): State<Cx>, Extension(ip): Extension<ClientIp>, request: Request| {
            sent(of_post, cx, ip, request).await
        };
    let patch = move |State(cx): State<Cx>,
                      Extension(ClientIp(ip)): Extension<ClientIp>,
                      request: Request| {
        let who = who.clone();
        async move {
            let db = cx.db.clone();
            to_end(&db, async move {
                let told = who.admin(&cx, &request.headers().clone(), &ip).await;
                // Before the body is read.
                let answer = if told.who {
                    change(&cx.db, request).await
                } else {
                    error_text(StatusCode::FORBIDDEN, "forbidden")
                };
                with_cookies(told.cookies, answer)
            })
            .await
        }
    };
    Router::new().route(PATH, exports().post(post).patch(patch).done())
}

/// The whole answer as in Next: a visitor who leaves changes nothing of it.
async fn to_end(db: &Db, work: impl Future<Output = Response> + Send + 'static) -> Response {
    let done = db.run_to_end(async move { Ok::<_, DbError>(work.await) });
    done.await.unwrap_or_else(|error| {
        tracing::error!(%error, "[feedback] the request was lost");
        bare_500()
    })
}

fn with_cookies(cookies: Vec<HeaderValue>, mut answer: Response) -> Response {
    for cookie in cookies {
        answer.headers_mut().append(header::SET_COOKIE, cookie);
    }
    answer
}

fn done(status: StatusCode) -> Response {
    (status, Json(json!({ "ok": true }))).into_response()
}

fn save_failed() -> Response {
    error_text(StatusCode::SERVICE_UNAVAILABLE, "save_failed")
}

async fn submit(db: &Db, sender: Option<String>, ip: &str, request: Request) -> Response {
    // Charged before the body is looked at.
    let key = sender.as_deref().unwrap_or(ip);
    if !db.check(&PER_SENDER, key).await.allowed {
        return error_text(StatusCode::TOO_MANY_REQUESTS, "rate_limited");
    }
    let user_agent = user_agent(request.headers());
    let body = read_json_within(request, JSON_BODY_CAP).await;
    let report = body.map_err(Refused::from);
    let report = match report.and_then(|body| Report::read(&body)) {
        Ok(report) => report,
        Err(refused) => return refused.into_response(),
    };
    match save(db, &report, user_agent.as_deref(), sender).await {
        Ok(()) => done(StatusCode::CREATED),
        Err(error) => {
            tracing::error!(%error, "[feedback] create failed");
            save_failed()
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Refused {
    BadBody,
    TooLarge,
    Empty,
    NoId,
}

impl From<BodyFault> for Refused {
    fn from(fault: BodyFault) -> Self {
        match fault {
            BodyFault::TooLarge => Self::TooLarge,
            _ => Self::BadBody,
        }
    }
}

impl IntoResponse for Refused {
    fn into_response(self) -> Response {
        let code = match self {
            Self::TooLarge => return ApiError::too_large().into_response(),
            Self::BadBody => "bad_body",
            Self::Empty => "empty",
            Self::NoId => "no_id",
        };
        error_text(StatusCode::BAD_REQUEST, code)
    }
}

/// Without `Debug`: a stranger's words and address.
struct Report {
    kind: &'static str,
    message: String,
    email: Option<String>,
    url: Option<String>,
}

impl Report {
    /// Nothing is checked but the message: a person reads the rest. A body that is no object has no fields.
    fn read(body: &Value) -> Result<Self, Refused> {
        let message = field(body, "message", MAX_MESSAGE)?.unwrap_or_default();
        if utf16_len(&message) < MIN_MESSAGE {
            return Err(Refused::Empty);
        }
        let kind = body.get("kind").and_then(Value::as_str);
        let kind = KINDS.into_iter().find(|known| Some(*known) == kind);
        Ok(Self {
            kind: kind.unwrap_or("feedback"),
            message,
            email: field(body, "email", MAX_EMAIL)?,
            url: field(body, "url", MAX_URL)?,
        })
    }
}

/// `body[name] ? String(body[name]).trim().slice(0, most) : null`
fn field(body: &Value, name: &str, most: usize) -> Result<Option<String>, Refused> {
    let text = string(body.get(name))?;
    Ok(text.map(|text| utf16_truncate(trim(&text), most)))
}

/// `value ? String(value) : null`
fn string(value: Option<&Value>) -> Result<Option<String>, Refused> {
    if value.is_some_and(has_no_text) {
        return Err(Refused::BadBody);
    }
    Ok(truthy(value).then(|| to_text(value)))
}

/// `String()` throws on an object whose `toString` JSON has replaced (DECISIONS-2 27).
fn has_no_text(value: &Value) -> bool {
    match value {
        Value::Array(items) => items.iter().any(has_no_text),
        Value::Object(fields) => fields.contains_key("toString"),
        _ => false,
    }
}

/// The first `User-Agent`, cut. JavaScript reads a header as Latin-1: each byte is one character.
fn user_agent(headers: &HeaderMap) -> Option<String> {
    let value = headers.get(header::USER_AGENT)?.as_bytes().iter();
    let text: String = value
        .copied()
        .map(char::from)
        .take(MAX_USER_AGENT)
        .collect();
    Some(text).filter(|text| !text.is_empty())
}

/// `sender` is cast by the database: an id that is no uuid fails there, as in TypeScript.
async fn save(
    db: &Db,
    report: &Report,
    user_agent: Option<&str>,
    sender: Option<String>,
) -> Result<(), DbError> {
    sqlx::query(
        r#"INSERT INTO "Feedback" (id, kind, message, email, "profileId", url, "userAgent", status, "createdAt")
           VALUES ($1, $2, $3, $4, $5::text::uuid, $6, $7, 'open', $8)"#,
    )
    .bind(cuid())
    .bind(report.kind)
    .bind(&report.message)
    .bind(&report.email)
    .bind(sender)
    .bind(&report.url)
    .bind(user_agent)
    .bind(DbTime::now())
    .execute(db.one_write())
    .await?;
    Ok(())
}

/// The part of `PATCH` behind the gate.
async fn change(db: &Db, request: Request) -> Response {
    let body = read_json_within(request, JSON_BODY_CAP).await;
    let id = body.map_err(Refused::from).and_then(|body| {
        let id = string(body.get("id"))?.filter(|id| !id.is_empty());
        // Anything but `resolved` reopens.
        let resolved = body.get("status").and_then(Value::as_str) == Some("resolved");
        Ok((id.ok_or(Refused::NoId)?, resolved))
    });
    let (id, resolved) = match id {
        Ok(asked) => asked,
        Err(refused) => return refused.into_response(),
    };
    let status = if resolved { "resolved" } else { "open" };
    match set_status(db, &id, status).await {
        Ok(true) => done(StatusCode::OK),
        // No such row: the answer of a failure, as in TypeScript.
        Ok(false) => save_failed(),
        Err(error) => {
            tracing::error!(%error, "[feedback] update failed");
            save_failed()
        }
    }
}

/// Whether there is such a row, of whatever kind.
async fn set_status(db: &Db, id: &str, status: &str) -> Result<bool, DbError> {
    let moved = sqlx::query(r#"UPDATE "Feedback" SET status = $2 WHERE id = $1"#)
        .bind(id)
        .bind(status)
        .execute(db.one_write())
        .await?;
    Ok(moved.rows_affected() > 0)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "feedback_tests.rs"]
mod tests;
