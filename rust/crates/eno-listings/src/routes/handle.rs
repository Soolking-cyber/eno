//! `src/app/api/handle/route.ts`; unit `area:handle#1`, note `area-handle-1.md`.
//!
//! `POST {handle, target}`: claim or change the public @handle of the caller's own profile or shop, by their live session
//! (scripts/rust-login-shop.sql). No id is ever taken from the body.
//! [`Who`] and [`ByCaller`] serve both route files of the unit.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    future::Future,
    sync::{Arc, OnceLock},
};

use axum::{
    Extension, Router,
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_base::handle_format::HandleError;
use eno_core::{
    cx::{Cx, Error},
    handle::wanted_handle,
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::{Db, DbError, sqlx};
use eno_guard::{ApiError, ClientIp, Json, Limit, code, enforce, exports, read_bytes};
use eno_session::admin::{Caller, Own};
use js_compat::value::{to_text, truthy};
use serde::Serialize;
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::storefront::shop_share_url;

/// Fails closed: renames churn a public namespace.
const PER_PROFILE: Limit = Limit {
    bucket: "handle-claim",
    max: 6,
    window_sec: 3600,
    strict: true,
};
/// The largest body that is read.
const MAX_BODY: usize = 10 * 1024 * 1024;

/// The answer of [`Who`].
#[derive(Clone, Default)]
pub(super) struct Told<T> {
    pub who: T,
    /// To set with whatever is answered: asking may refresh or end a session.
    pub cookies: Vec<HeaderValue>,
}

/// It may name a person and hold a session.
impl<T> std::fmt::Debug for Told<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Told").finish_non_exhaustive()
    }
}

/// Two questions of `lib/admin.ts`: [`ByCaller`] answers them, a test may do it itself. `ip`: the visitor's address, or a word where nobody
/// knows it.
pub(super) trait Who: Clone + Send + Sync + 'static {
    /// `getCurrentProfileId()`: the `sub` of a token checked here.
    fn profile_id(
        &self,
        cx: &Cx,
        headers: &HeaderMap,
        ip: &str,
    ) -> impl Future<Output = Told<Option<String>>> + Send;

    /// Whether Next must refresh the session, and with it do the whole request. Asks nobody.
    fn ends_soon(&self, cx: &Cx, headers: &HeaderMap, ip: &str) -> bool;

    /// Who `getCurrentProfile()` names, and the session they ask with: asks the auth server, and the row is made if it is missing. An error is
    /// TypeScript's throw.
    fn own(
        &self,
        cx: &Cx,
        headers: &HeaderMap,
        ip: &str,
    ) -> impl Future<Output = Told<Result<Option<Own>, Error>>> + Send;
}

/// A [`Caller`] for each request; what they share is the client of the auth server.
#[derive(Clone, Default)]
pub(super) struct ByCaller(Arc<OnceLock<Result<Option<SupabaseHttp>, String>>>);

impl ByCaller {
    /// None: `createSupabaseServer()` throws with these settings.
    fn caller(&self, cx: &Cx, headers: &HeaderMap, ip: &str) -> Option<Caller> {
        let http = self.0.get_or_init(|| SupabaseHttp::new(&cx.config));
        let http = http.as_ref().ok()?.as_ref()?;
        // No sign-in record here: until sign-in moves, only Next writes it.
        Some(Caller::new(cx, http, headers, ip.parse().ok()))
    }
}

impl Who for ByCaller {
    async fn profile_id(&self, cx: &Cx, headers: &HeaderMap, ip: &str) -> Told<Option<String>> {
        // `currentClaims()` catches the throw: a guest.
        let Some(caller) = self.caller(cx, headers, ip) else {
            return Told::default();
        };
        let who = caller.profile_id().await.map(str::to_owned);
        Told {
            who,
            cookies: caller.take_set_cookies(),
        }
    }

    fn ends_soon(&self, cx: &Cx, headers: &HeaderMap, ip: &str) -> bool {
        let caller = self.caller(cx, headers, ip);
        caller.is_some_and(|caller| caller.needs_a_refresh())
    }

    async fn own(
        &self,
        cx: &Cx,
        headers: &HeaderMap,
        ip: &str,
    ) -> Told<Result<Option<Own>, Error>> {
        let Some(caller) = self.caller(cx, headers, ip) else {
            let error = Error::Other("no sign-in with these settings".to_owned());
            return Told {
                who: Err(error),
                cookies: Vec::new(),
            };
        };
        let who = match caller.account().await {
            Ok(Some(account)) => Ok(Some(Own {
                id: account.id,
                session: caller.session_id().await,
            })),
            Ok(None) => Ok(None),
            Err(error) => Err(error),
        };
        Told {
            who,
            cookies: caller.take_set_cookies(),
        }
    }
}

/// `to_next` hands the request on.
pub fn routes(to_next: fn() -> Response) -> Router<Cx> {
    routes_for(ByCaller::default(), to_next)
}

pub(super) fn routes_for<W: Who>(who: W, to_next: fn() -> Response) -> Router<Cx> {
    let post = move |State(cx): State<Cx>,
                     Extension(ClientIp(ip)): Extension<ClientIp>,
                     request: Request| {
        let who = who.clone();
        async move {
            let headers = request.headers().clone();
            if who.ends_soon(&cx, &headers, &ip) {
                return to_next();
            }
            let told = who.own(&cx, &headers, &ip).await;
            let answer = match told.who {
                Ok(Some(me)) => claim(&cx, me, request)
                    .await
                    .unwrap_or_else(IntoResponse::into_response),
                Ok(None) => ApiError::auth_required().into_response(),
                Err(error) => ApiError::from(error).into_response(),
            };
            with_cookies(told.cookies, answer)
        }
    };
    Router::new().route("/api/handle", exports().post(post).done())
}

pub(super) fn with_cookies(cookies: Vec<HeaderValue>, mut answer: Response) -> Response {
    for cookie in cookies {
        answer.headers_mut().append(header::SET_COOKIE, cookie);
    }
    answer
}

/// The limiter of `route()`, which `next dev` alone skips.
pub(super) async fn limited(cx: &Cx, limit: &Limit, key: &str) -> Result<(), ApiError> {
    if cx.config.get("NODE_ENV") == Some("development") {
        return Ok(());
    }
    enforce(&cx.db, limit, key).await
}

/// What `route()` does with a throw of the database's.
pub(super) fn thrown(error: DbError) -> ApiError {
    Error::from(error).into()
}

/// Whether `String(value)` throws: an own `toString` of parsed JSON is no function, here or anywhere in an array.
fn unprintable(value: &Value) -> bool {
    match value {
        Value::Object(map) => map.contains_key("toString"),
        Value::Array(items) => items.iter().any(unprintable),
        _ => false,
    }
}

/// `String(value || '')`; None where it throws.
fn text_or_empty(value: Option<&Value>) -> Option<String> {
    match value {
        Some(found) if truthy(value) => (!unprintable(found)).then(|| to_text(value)),
        _ => Some(String::new()),
    }
}

#[derive(Serialize)]
struct Claimed {
    handle: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<String>,
}

async fn claim(cx: &Cx, me: Own, request: Request) -> Result<Response, ApiError> {
    limited(cx, &PER_PROFILE, &me.id.to_string()).await?;
    // Whatever cannot be read is `{}`.
    let body = match read_bytes(request, MAX_BODY).await {
        Ok(bytes) => js_compat::json::parse_bytes(&bytes).ok(),
        Err(_) => None,
    };
    let body = body.unwrap_or_else(|| Value::Object(Map::new()));
    // `null.handle` is a TypeError.
    if body.is_null() {
        tracing::error!("[handle] the body is null");
        return Err(ApiError::internal());
    }
    let Some(raw) = text_or_empty(body.get("handle")) else {
        tracing::error!("[handle] the handle of the body has no text");
        return Err(ApiError::internal());
    };
    let shop = body.get("target").and_then(Value::as_str) == Some("seller");
    // Asked before the name is looked at.
    if shop && !has_shop(&cx.db, me.id).await.map_err(thrown)? {
        return Err(no_shop());
    }
    let claimed = wanted_handle(&raw).map_err(refused)?;
    let (db, wanted) = (cx.db.clone(), claimed.clone());
    let done = cx
        .db
        .run_to_end(async move {
            let done = sqlx::query_scalar("SELECT public.own_handle_claim($1, $2, $3, $4)");
            let done = done.bind(me.id).bind(me.session).bind(shop).bind(wanted);
            Ok::<_, DbError>(done.fetch_one(db.one_write()).await?)
        })
        .await;
    let done: Option<String> = done.map_err(|error| refused(error.into()))?;
    match done.as_deref() {
        Some("claimed") => {}
        Some("no_shop") => return Err(no_shop()),
        Some(_) => return Err(refused(HandleError::Taken)),
        None => return Err(ApiError::auth_required()),
    }
    // The handle is saved by now: a failed look for the link must not turn that into a 500.
    let url = if shop {
        shop_share_url(cx, &claimed).await.ok()
    } else {
        None
    };
    let url = url.filter(|url| !url.is_empty());
    Ok(Json(Claimed {
        handle: claimed,
        url,
    })
    .into_response())
}

async fn has_shop(db: &Db, profile: Uuid) -> Result<bool, DbError> {
    let has = sqlx::query_scalar(r#"SELECT EXISTS (SELECT 1 FROM "Seller" WHERE "ownerId" = $1)"#);
    Ok(has.bind(profile).fetch_one(db).await?)
}

const fn no_shop() -> ApiError {
    ApiError::new(code!("no_shop"), StatusCode::BAD_REQUEST)
}

/// `claimHandle`'s throw, by its message.
fn refused(error: HandleError) -> ApiError {
    match error {
        HandleError::Taken => ApiError::new(code!("taken"), StatusCode::CONFLICT),
        HandleError::Invalid => ApiError::new(code!("invalid"), StatusCode::BAD_REQUEST),
        HandleError::Reserved => ApiError::new(code!("reserved"), StatusCode::BAD_REQUEST),
        HandleError::Db(error) => {
            tracing::error!(%error, "[handle] claim failed");
            ApiError::new(code!("failed"), StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
#[path = "handle_tests.rs"]
mod tests;
