//! `src/app/api/classroom/me/route.ts`; unit `area:classroom#1`, note `area-classroom-1.md`.
//!
//! The classroom of the account that is signed in: its teacher side and the learners it owns. What the routes of the unit share stands
//! here too.

#![warn(unused, clippy::all, clippy::todo)]

use std::{
    future::Future,
    pin::Pin,
    sync::{Arc, OnceLock},
};

use axum::{
    Router,
    extract::{Path, Request, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_base::log::{ErrorInfo, log_error};
use eno_core::{
    cx::{Cx, Error},
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::{BoxFuture, Db, DbError, DbTime, sqlx};
use eno_guard::{
    ApiError, BodyFault, ClientIp, ErrorCode, Json, Limit, code, enforce, error_text, only_get,
    read_bytes,
};
use eno_session::admin::{Account, Caller, PhoneCredit, Profile, put_set_cookies};
use eno_trust::trust::record_phone_verified;
use js_compat::{text::utf16_len, url::Query};
use serde::Serialize;
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::me::classroom_me;

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/classroom/me");
    let get = door.profile(None, async |asked: Asked| {
        let own = classroom_me(&asked.cx, asked.me.id, DbTime::now()).await?;
        Ok(no_store(StatusCode::OK, own))
    });
    Router::new().route(door.path, only_get(get))
}

pub(super) const HOUR: i32 = 3600;
pub(super) const DAY: i32 = 24 * HOUR;

/// The limit of a route. A limiter that is down lets the request pass.
pub(super) const fn plain(bucket: &'static str, max: i32, window_sec: i32) -> Limit {
    Limit {
        bucket,
        max,
        window_sec,
        strict: false,
    }
}

/// A limit asked inside a handler. A limiter that is down refuses.
pub(super) const fn strict(bucket: &'static str, max: i32, window_sec: i32) -> Limit {
    Limit {
        bucket,
        max,
        window_sec,
        strict: true,
    }
}

/// `NextResponse.json(value, { status, headers: { 'cache-control': 'private, no-store' } })`
pub(super) fn no_store(status: StatusCode, value: impl Serialize) -> Response {
    never_kept((status, Json(value)).into_response())
}

pub(super) fn never_kept(mut answer: Response) -> Response {
    let rule = HeaderValue::from_static("private, no-store");
    answer.headers_mut().insert(header::CACHE_CONTROL, rule);
    answer
}

pub(super) const fn bad_request() -> ApiError {
    ApiError::bad_request()
}

pub(super) const fn not_found(code: ErrorCode) -> ApiError {
    ApiError::new(code, StatusCode::NOT_FOUND)
}

pub(super) const fn conflict(code: ErrorCode) -> ApiError {
    ApiError::new(code, StatusCode::CONFLICT)
}

/// An id is a text of at most this many UTF-16 units where a route asks for its length.
pub(super) const ID_MAX: usize = 64;

pub(super) fn too_long(id: &str) -> bool {
    utf16_len(id) > ID_MAX
}

/// Postgres takes no NUL, so no row holds one: such an id is unknown (DECISIONS-2 27).
pub(super) fn has_nul(text: &str) -> bool {
    text.contains('\0')
}

/// Prisma's `update` and `delete`: a row that is not there is an error.
pub(super) fn one_row(done: &sqlx::postgres::PgQueryResult) -> Result<(), DbError> {
    if done.rows_affected() == 0 {
        return Err(sqlx::Error::RowNotFound.into());
    }
    Ok(())
}

/// The raw body of at most `most` bytes. An empty one is given back as it is.
pub(super) async fn bytes_of(request: Request, most: usize) -> Result<axum::body::Bytes, ApiError> {
    let body = read_bytes(request, most).await;
    body.map_err(|fault: BodyFault| fault.or(code!("bad_request")))
}

/// Why a route of this unit does not answer as asked.
#[derive(Debug)]
pub(super) enum Refusal {
    Code(ApiError),
    /// 400 with a code that is only known at run time.
    Text(&'static str),
    /// Nobody expected it: it is logged, the visitor reads `internal_error`.
    Fault(Error),
}

impl From<ApiError> for Refusal {
    fn from(error: ApiError) -> Self {
        Self::Code(error)
    }
}

impl From<Error> for Refusal {
    fn from(error: Error) -> Self {
        Self::Fault(error)
    }
}

impl From<DbError> for Refusal {
    fn from(error: DbError) -> Self {
        Self::Fault(error.into())
    }
}

impl From<sqlx::Error> for Refusal {
    fn from(error: sqlx::Error) -> Self {
        DbError::from(error).into()
    }
}

/// What a phone confirmed after the account was made adds to its trust.
struct Credit(Db);

impl PhoneCredit for Credit {
    fn record_phone_verified(&self, profile: Uuid) -> BoxFuture<'_, Result<(), Error>> {
        Box::pin(async move { record_phone_verified(&self.0, profile).await.map(drop) })
    }
}

/// A request whose visitor is known and within the limit. `P`: what was read of the visitor's row.
pub(super) struct Asked<P = Profile> {
    pub cx: Cx,
    pub me: P,
    pub caller: Arc<Caller>,
    pub request: Request,
}

impl<P> Asked<P> {
    pub(super) async fn param(&mut self) -> Option<String> {
        param(&mut self.request).await
    }

    pub(super) fn query(&self) -> Query {
        // The `&` keeps a second `?` as part of the first name, as `new URL` does; the parser would drop it.
        Query::parse(&format!(
            "&{}",
            self.request.uri().query().unwrap_or_default()
        ))
    }
}

/// The one name in the path. None: no id of ours.
pub(super) async fn param(request: &mut Request) -> Option<String> {
    use axum::RequestExt;
    let Ok(Path(id)) = request.extract_parts::<Path<String>>().await else {
        return None;
    };
    (!has_nul(&id)).then_some(id)
}

/// What a door reads of the visitor's row.
pub(super) trait Known: Send + Sized + 'static {
    fn of(caller: &Caller) -> BoxFuture<'_, Result<Option<Self>, Error>>;
    fn id(&self) -> Uuid;
}

impl Known for Profile {
    fn of(caller: &Caller) -> BoxFuture<'_, Result<Option<Self>, Error>> {
        Box::pin(caller.profile())
    }
    fn id(&self) -> Uuid {
        self.id
    }
}

impl Known for Account {
    fn of(caller: &Caller) -> BoxFuture<'_, Result<Option<Self>, Error>> {
        Box::pin(caller.account())
    }
    fn id(&self) -> Uuid {
        self.id
    }
}

type Answering = Pin<Box<dyn Future<Output = Response> + Send>>;
type Done = Result<Response, Refusal>;

/// `route()` for one address: who asks, then the limit, then the work.
#[derive(Clone)]
pub(super) struct Door {
    pub path: &'static str,
    auth: Arc<OnceLock<Result<Option<SupabaseHttp>, String>>>,
}

impl Door {
    pub(super) fn new(path: &'static str) -> Self {
        Self {
            path,
            auth: Arc::default(),
        }
    }

    /// None where the settings name no sign-in service.
    fn caller(&self, cx: &Cx, request: &Request) -> Option<Caller> {
        let http = self.auth.get_or_init(|| SupabaseHttp::new(&cx.config));
        let http = http.as_ref().ok()?.as_ref()?;
        let visitor = request.extensions().get::<ClientIp>();
        let visitor = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
        // No sign-in record here: until sign-in moves, only Next writes it.
        let caller = Caller::new(cx, http, request.headers(), visitor);
        Some(caller.with_credit(Arc::new(Credit(cx.db.clone()))))
    }

    /// `auth: 'profile'`: the auth server is asked, and the account has its row.
    pub(super) fn profile<F, W>(
        &self,
        limit: Option<&'static Limit>,
        work: W,
    ) -> impl Fn(State<Cx>, Request) -> Answering + Clone + Send + Sync + 'static
    where
        W: Fn(Asked) -> F + Clone + Send + Sync + 'static,
        F: Future<Output = Done> + Send + 'static,
    {
        self.known(limit, work)
    }

    /// The same for a route that needs of the row only what [`Account`] names. The login of the service has no right on the row itself; Next
    /// notes that the person was here.
    pub(super) fn account<F, W>(
        &self,
        limit: Option<&'static Limit>,
        work: W,
    ) -> impl Fn(State<Cx>, Request) -> Answering + Clone + Send + Sync + 'static
    where
        W: Fn(Asked<Account>) -> F + Clone + Send + Sync + 'static,
        F: Future<Output = Done> + Send + 'static,
    {
        self.known(limit, work)
    }

    fn known<P, F, W>(
        &self,
        limit: Option<&'static Limit>,
        work: W,
    ) -> impl Fn(State<Cx>, Request) -> Answering + Clone + Send + Sync + 'static
    where
        P: Known,
        W: Fn(Asked<P>) -> F + Clone + Send + Sync + 'static,
        F: Future<Output = Done> + Send + 'static,
    {
        let door = self.clone();
        move |State(cx), request| {
            let (door, work) = (door.clone(), work.clone());
            Box::pin(async move {
                let method = request.method().clone();
                // `createSupabaseServer()` throws.
                let Some(caller) = door.caller(&cx, &request) else {
                    let error = "no sign-in with these settings".to_owned();
                    return door.unhandled(method.as_str(), error).into_response();
                };
                let caller = Arc::new(caller);
                let own = caller.clone();
                let done = async {
                    let me = P::of(&own).await?.ok_or(ApiError::auth_required())?;
                    if let Some(limit) = limit {
                        limited(&cx, limit, &me.id().to_string()).await?;
                    }
                    let asked = Asked {
                        cx,
                        me,
                        caller: own,
                        request,
                    };
                    work(asked).await
                };
                let done = done.await;
                let mut answer = door.answer(method.as_str(), done);
                // On a refusal too: a refreshed session that does not reach the browser is lost.
                put_set_cookies(&caller, answer.headers_mut());
                answer
            })
        }
    }

    /// `auth: 'public'`: the limit counts by the address of the visitor.
    pub(super) fn public<F, W>(
        &self,
        limit: &'static Limit,
        work: W,
    ) -> impl Fn(State<Cx>, Request) -> Answering + Clone + Send + Sync + 'static
    where
        W: Fn(Cx, Request) -> F + Clone + Send + Sync + 'static,
        F: Future<Output = Done> + Send + 'static,
    {
        let door = self.clone();
        move |State(cx), request| {
            let (door, work) = (door.clone(), work.clone());
            Box::pin(async move {
                let method = request.method().clone();
                let done = async {
                    limited(&cx, limit, &visitor(&request).0).await?;
                    work(cx, request).await
                };
                let done = done.await;
                door.answer(method.as_str(), done)
            })
        }
    }

    fn answer(&self, method: &str, done: Done) -> Response {
        done.unwrap_or_else(|refusal| match refusal {
            Refusal::Code(error) => error.into_response(),
            Refusal::Text(code) => error_text(StatusCode::BAD_REQUEST, code),
            Refusal::Fault(error) => self.unhandled(method, error.to_string()).into_response(),
        })
    }

    /// What `route()` does with an error nobody caught: the log gets the cause, the visitor `internal_error`.
    fn unhandled(&self, method: &str, message: String) -> ApiError {
        let more = [("path", self.path), ("method", method)];
        log_failure("route.unhandled", message, &more);
        ApiError::internal()
    }
}

/// The address of the visitor. The guard puts it on every request it lets through.
pub(super) fn visitor(request: &Request) -> ClientIp {
    let ip = request.extensions().get::<ClientIp>();
    ip.cloned().unwrap_or_else(|| ClientIp("off-edge".into()))
}

/// `logError(e, { op, … })`
pub(super) fn log_failure(op: &str, message: String, more: &[(&str, &str)]) {
    let error = ErrorInfo {
        name: None,
        message,
        stack: None,
    };
    let context = [("op", op)].into_iter().chain(more.iter().copied());
    let context = context.map(|(name, value)| (name.to_owned(), Value::from(value)));
    log_error(error, Map::from_iter(context));
}

/// The limiter of `route()`, which `next dev` alone skips.
async fn limited(cx: &Cx, limit: &Limit, key: &str) -> Result<(), ApiError> {
    if cx.config.get("NODE_ENV") == Some("development") {
        return Ok(());
    }
    enforce(&cx.db, limit, key).await
}

#[cfg(test)]
#[path = "classroom_1_tests.rs"]
mod tests;
