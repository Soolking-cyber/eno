//! `src/app/api/push/subscribe/route.ts`; unit `area:push#1`, note `area-push-1.md`.
//!
//! A browser says where its notices go. An endpoint belongs to one account: the browser that subscribes again takes it to the account it is
//! signed in with now. What the other routes under `/api/push/` share stands here too.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    future::Future,
    net::IpAddr,
    sync::{Arc, OnceLock},
};

use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_base::{acting_account::acting_account_mismatch, errors::unlisted_error};
use eno_core::{
    cx::{Cx, Error},
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::{BoxFuture, Db, DbError, DbTime, cuid};
use eno_guard::{ApiError, ClientIp, Json, code, exports, read_json_within};
use eno_session::admin::{Caller, PhoneCredit, put_set_cookies};
use eno_trust::{push::is_allowed_push_endpoint, trust::record_phone_verified};
use js_compat::value::{to_text, truthy};
use serde_json::{Value, json};
use uuid::Uuid;

/// As much of a body as Next hands over: a longer one is no JSON.
const MAX_BODY: usize = 10 * 1024 * 1024;
const MAX_USER_AGENT: usize = 255;

pub fn routes() -> Router<Cx> {
    for_profile("/api/push/subscribe", subscribe)
}

async fn subscribe(db: Db, me: Uuid, request: Request) -> Result<(), Refusal> {
    // ⛔ First: the browser's question may have stayed open while another account signed in, which never said yes on this device.
    if acting_account_mismatch(request.headers(), Some(me)) {
        return Err(ApiError::new(code!("account_changed"), StatusCode::CONFLICT).into());
    }
    let user_agent = user_agent(request.headers());
    let body = read_body(request).await?;
    let subscription = Subscription::read(&body).ok_or(ApiError::new(
        code!("invalid_subscription"),
        StatusCode::BAD_REQUEST,
    ))?;
    // It goes on if the visitor leaves.
    let own = db.clone();
    db.run_to_end(async move { save(&own, me, &subscription, user_agent).await })
        .await?;
    Ok(())
}

/// Without `Debug`: who has the three can send to the browser.
struct Subscription {
    endpoint: String,
    p256dh: String,
    auth: String,
}

impl Subscription {
    fn read(body: &Value) -> Option<Self> {
        let keys = body.get("keys");
        let key =
            |name: &str| text(keys.and_then(|keys| keys.get(name))).filter(|text| !text.is_empty());
        Some(Self {
            // ⛔ This server calls the address later, so it may only be a push service's.
            endpoint: text(body.get("endpoint")).filter(|url| is_allowed_push_endpoint(url))?,
            p256dh: key("p256dh")?,
            auth: key("auth")?,
        })
    }
}

/// ⛔ Without `EXCLUDED`: Postgres counts it as reading the column, and the service's login may not read the keys.
async fn save(
    db: &Db,
    me: Uuid,
    subscription: &Subscription,
    user_agent: Option<String>,
) -> Result<(), DbError> {
    sqlx::query(
        r#"INSERT INTO "PushSubscription" (id, "profileId", endpoint, p256dh, auth, "userAgent", "createdAt")
           VALUES ($1, $2, $3, $4, $5, $6, $7)
           ON CONFLICT (endpoint) DO UPDATE SET "profileId" = $2, p256dh = $4, auth = $5, "userAgent" = $6"#,
    )
    .bind(cuid())
    .bind(me)
    .bind(&subscription.endpoint)
    .bind(&subscription.p256dh)
    .bind(&subscription.auth)
    .bind(user_agent)
    .bind(DbTime::now())
    .execute(db.one_write())
    .await?;
    Ok(())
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

/// Why a route here does not say `ok`.
pub(super) enum Refusal {
    /// 400 with a text of its own that no list of codes holds.
    InvalidBody,
    Code(ApiError),
    /// Nobody expected it: it is logged, the visitor reads `internal_error`.
    Fault(Error),
}

impl From<ApiError> for Refusal {
    fn from(error: ApiError) -> Self {
        Self::Code(error)
    }
}

impl From<DbError> for Refusal {
    fn from(error: DbError) -> Self {
        Self::Fault(error.into())
    }
}

impl Refusal {
    pub(super) fn answer(self, path: &'static str) -> Response {
        match self {
            Self::InvalidBody => unlisted_error(StatusCode::BAD_REQUEST, "Invalid body"),
            Self::Code(error) => error.into_response(),
            Self::Fault(error) => {
                tracing::error!(op = "route.unhandled", %error, path, method = "POST");
                ApiError::internal().into_response()
            }
        }
    }
}

/// What a phone confirmed after the account was made adds to its trust.
struct Credit(Db);

impl PhoneCredit for Credit {
    fn record_phone_verified(&self, profile: Uuid) -> BoxFuture<'_, Result<(), Error>> {
        Box::pin(async move { record_phone_verified(&self.0, profile).await.map(drop) })
    }
}

pub(super) type Auth = Arc<OnceLock<Result<Option<SupabaseHttp>, String>>>;

/// Who asks. None where the settings name no sign-in service.
pub(super) fn caller(
    cx: &Cx,
    auth: &Auth,
    request: &Request,
    path: &'static str,
) -> Option<Caller> {
    let Ok(Some(http)) = auth.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
        tracing::error!(path, "no sign-in with these settings");
        return None;
    };
    let visitor = request.extensions().get::<ClientIp>();
    let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
    // No sign-in record here: until sign-in moves, only Next writes it.
    Some(Caller::new(cx, http, request.headers(), visitor))
}

/// `POST` for `route({ auth: 'profile' })`: the auth server is asked, so a session that was ended is refused at once, and the account has its
/// row, which what is saved here points to. `work` answers `{"ok":true}` or refuses.
pub(super) fn for_profile<F, W>(path: &'static str, work: W) -> Router<Cx>
where
    W: Fn(Db, Uuid, Request) -> F + Clone + Send + Sync + 'static,
    F: Future<Output = Result<(), Refusal>> + Send + 'static,
{
    let auth = Auth::default();
    let post = move |State(cx): State<Cx>, request: Request| {
        let (auth, work) = (auth.clone(), work.clone());
        async move {
            // `createSupabaseServer()` throws.
            let Some(caller) = caller(&cx, &auth, &request, path) else {
                return ApiError::internal().into_response();
            };
            let caller = caller.with_credit(Arc::new(Credit(cx.db.clone())));
            // Before the body is read.
            let done = match caller.profile().await {
                Ok(Some(profile)) => work(cx.db.clone(), profile.id, request).await,
                Ok(None) => Err(ApiError::auth_required().into()),
                Err(error) => Err(Refusal::Fault(error)),
            };
            let mut answer = match done {
                Ok(()) => Json(json!({ "ok": true })).into_response(),
                Err(refusal) => refusal.answer(path),
            };
            put_set_cookies(&caller, answer.headers_mut());
            answer
        }
    };
    Router::new().route(path, exports().post(post).done())
}

/// `await req.json()`, whatever the content type. A bare `null` is refused too.
pub(super) async fn read_body(request: Request) -> Result<Value, Refusal> {
    let body = read_json_within(request, MAX_BODY).await;
    body.ok()
        .filter(|body| !body.is_null())
        .ok_or(Refusal::InvalidBody)
}

/// `String(value || '')`. None for an object whose `toString` JSON has replaced, and a
/// NUL, which Postgres takes in no text.
pub(super) fn text(value: Option<&Value>) -> Option<String> {
    if value.is_some_and(has_no_text) {
        return None;
    }
    let text = if truthy(value) {
        to_text(value)
    } else {
        String::new()
    };
    (!text.contains('\0')).then_some(text)
}

fn has_no_text(value: &Value) -> bool {
    match value {
        Value::Array(items) => items.iter().any(has_no_text),
        Value::Object(fields) => fields.contains_key("toString"),
        _ => false,
    }
}

#[cfg(test)]
#[path = "push_tests.rs"]
mod tests;
