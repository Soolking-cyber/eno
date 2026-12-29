//! `src/app/api/teachers/video/route.ts`; unit `area:teachers#3`, note `area-teachers-3.md`.
//!
//! `GET ?conversationId=`: a school watches the intro video a teacher sent it, through a link of ten minutes. What the other routes of the
//! unit share stands here too.

#![warn(unused, clippy::all, clippy::todo)]

use std::{
    future::Future,
    pin::Pin,
    sync::{Arc, OnceLock},
};

use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderValue, StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use eno_base::log::{ErrorInfo, log_error};
use eno_core::{
    cx::{Cx, Error},
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::{BoxFuture, Db, DbError};
use eno_guard::{
    ApiError, ClientIp, JSON_BODY_CAP, Json, Limit, code, enforce, exports, read_json_within,
};
use eno_messages::messages::SendError;
use eno_session::admin::{Caller, Own, PhoneCredit, Profile, put_set_cookies};
use eno_trust::{
    enforcement::messaging_gate, trust::record_phone_verified, user_blocks::is_blocked_between,
};
use js_compat::url::Query;
use serde::Serialize;
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::{
    share::{TeacherThread, teacher_thread},
    video_store::sign_teacher_video,
};

const WATCH: Limit = Limit {
    bucket: "teacher-video",
    max: 60,
    window_sec: 3600,
    strict: true,
};

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/teachers/video");
    let get = door.profile(&WATCH, watch);
    Router::new().route(door.path, exports().get(get).done())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Link {
    url: String,
    expires_in: u32,
}

async fn watch(cx: Cx, me: Me, request: Request) -> Result<Response, Refusal> {
    let thread = asked_thread(&cx, me.own(), request.uri()).await?;
    let thread = thread
        .filter(|thread| thread.recruiter_user_id == me.id)
        .ok_or(not_found())?;
    refuse_suspended(&cx, me.id).await?;
    // ⛔ Before every reason that tells something about the teacher: whom the teacher blocked learns nothing more.
    refuse_blocked(&cx, thread.recruiter_user_id, thread.teacher_user_id).await?;
    if !thread.video.available {
        let code = if thread.profile_live {
            code!("video_not_on_request")
        } else {
            code!("profile_hidden")
        };
        return Err(ApiError::new(code, StatusCode::CONFLICT).into());
    }
    if !thread.video.shared {
        return Err(ApiError::new(code!("share_required"), StatusCode::FORBIDDEN).into());
    }
    // ⛔ The path read together with the grant, never a second look.
    let path = thread.private_video_path.filter(|path| !path.is_empty());
    let path = path.ok_or(ApiError::new(code!("video_missing"), StatusCode::NOT_FOUND))?;
    let url = sign_teacher_video(&cx, &path).await;
    let url = url.filter(|url| !url.is_empty()).ok_or(ApiError::new(
        code!("video_store_failed"),
        StatusCode::BAD_GATEWAY,
    ))?;
    let link = Link {
        url,
        expires_in: 600,
    };
    Ok(not_stored(StatusCode::OK, link))
}

pub(super) fn not_found() -> ApiError {
    ApiError::new(code!("not_found"), StatusCode::NOT_FOUND)
}

/// `NextResponse.json(value, { status, headers: { 'Cache-Control': 'private, no-store' } })`
pub(super) fn not_stored(status: StatusCode, value: impl Serialize) -> Response {
    let mut answer = (status, Json(value)).into_response();
    let rule = HeaderValue::from_static("private, no-store");
    answer.headers_mut().insert(header::CACHE_CONTROL, rule);
    answer
}

/// The first `name` of the address, or an empty text.
pub(super) fn asked_for(uri: &Uri, name: &str) -> String {
    // The `&` keeps a second `?` as part of the first name, as `new URL` does; the parser would drop it.
    let query = Query::parse(&format!("&{}", uri.query().unwrap_or_default()));
    query.get(name).unwrap_or_default().to_owned()
}

/// The thread of `?conversationId=`.
pub(super) async fn asked_thread(
    cx: &Cx,
    me: Own,
    uri: &Uri,
) -> Result<Option<TeacherThread>, DbError> {
    thread_of(cx, me, &asked_for(uri, "conversationId")).await
}

/// No row holds a NUL, and Postgres refuses a question with one (DECISIONS-2 27).
pub(super) async fn thread_of(
    cx: &Cx,
    me: Own,
    id: &str,
) -> Result<Option<TeacherThread>, DbError> {
    if id.is_empty() || id.contains('\0') {
        return Ok(None);
    }
    teacher_thread(&cx.db, me, id).await
}

/// `await req.json().catch(() => null)`, whatever the content type.
pub(super) async fn body_or_null(request: Request) -> Value {
    let body = read_json_within(request, JSON_BODY_CAP).await;
    body.unwrap_or_default()
}

/// `body?.conversationId` if it is a text, else empty.
pub(super) fn conversation_id(body: &Value) -> &str {
    let id = body.get("conversationId").and_then(Value::as_str);
    id.unwrap_or_default()
}

/// ⛔ Only a suspension counts: these threads exist already, so the limit on new ones does not.
pub(super) async fn refuse_suspended(cx: &Cx, me: Uuid) -> Result<(), Refusal> {
    if messaging_gate(&cx.db, me).await?.is_some() {
        return Err(ApiError::new(code!("account_suspended"), StatusCode::FORBIDDEN).into());
    }
    Ok(())
}

pub(super) async fn refuse_blocked(cx: &Cx, a: Uuid, b: Uuid) -> Result<(), Refusal> {
    if is_blocked_between(cx, Some(a), Some(b)).await? {
        return Err(ApiError::new(code!("blocked"), StatusCode::FORBIDDEN).into());
    }
    Ok(())
}

/// Why a route of this unit does not answer as asked.
#[derive(Debug)]
pub(super) enum Refusal {
    Code(ApiError),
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

impl From<SendError> for Refusal {
    fn from(error: SendError) -> Self {
        Self::Fault(match error {
            SendError::Db(error) => error.into(),
            other => Error::Other(other.to_string()),
        })
    }
}

/// What a phone confirmed after the account was made adds to its trust.
struct Credit(Db);

impl PhoneCredit for Credit {
    fn record_phone_verified(&self, profile: Uuid) -> BoxFuture<'_, Result<(), Error>> {
        Box::pin(async move { record_phone_verified(&self.0, profile).await.map(drop) })
    }
}

/// Who asks, as a route wants to know them.
pub(super) trait Asking: Sized + Send + 'static {
    /// `None`: a guest.
    fn of(caller: &Caller) -> impl Future<Output = Result<Option<Self>, Error>> + Send;
    fn id(&self) -> Uuid;
}

/// The whole row of the account, which the service's own login may not read: for routes that are still with Next.
impl Asking for Profile {
    async fn of(caller: &Caller) -> Result<Option<Self>, Error> {
        caller.profile().await
    }

    fn id(&self) -> Uuid {
        self.id
    }
}

/// What a route knows of a person beside their session. Next notes that they were here.
pub(super) struct Me {
    pub(super) id: Uuid,
    pub(super) email: Option<String>,
    session: Option<Uuid>,
}

impl Me {
    pub(super) const fn own(&self) -> Own {
        Own {
            id: self.id,
            session: self.session,
        }
    }
}

impl Asking for Me {
    async fn of(caller: &Caller) -> Result<Option<Self>, Error> {
        let Some(account) = caller.account().await? else {
            return Ok(None);
        };
        Ok(Some(Self {
            id: account.id,
            email: account.email,
            session: caller.session_id().await,
        }))
    }

    fn id(&self) -> Uuid {
        self.id
    }
}

type Answering = Pin<Box<dyn Future<Output = Response> + Send>>;

/// `route()` for one address: who asks, then the limit, then the work.
#[derive(Clone)]
pub(super) struct Door {
    pub(super) path: &'static str,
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
        Some(Caller::new(cx, http, request.headers(), visitor))
    }

    /// `auth: 'profile'`: the auth server is asked, and the account has its row. `limit`: a `&'static Limit`, or `None` for a route that
    /// declares none.
    pub(super) fn profile<M, F, W>(
        &self,
        limit: impl Into<Option<&'static Limit>>,
        work: W,
    ) -> impl Fn(State<Cx>, Request) -> Answering + Clone + Send + Sync + 'static
    where
        M: Asking,
        W: Fn(Cx, M, Request) -> F + Clone + Send + Sync + 'static,
        F: Future<Output = Result<Response, Refusal>> + Send + 'static,
    {
        let (door, limit) = (self.clone(), limit.into());
        move |State(cx), mut request: Request| {
            let (door, work) = (door.clone(), work.clone());
            Box::pin(async move {
                let method = request.method().clone();
                // `createSupabaseServer()` throws.
                let Some(caller) = door.caller(&cx, &request) else {
                    let error = "no sign-in with these settings".to_owned();
                    return door.unhandled(method.as_str(), error).into_response();
                };
                let caller = Arc::new(caller.with_credit(Arc::new(Credit(cx.db.clone()))));
                // For a route that asks more about the visitor. ⛔ Never a second `Caller`: it could refresh the session twice.
                request.extensions_mut().insert(Arc::clone(&caller));
                let done = async {
                    let me = M::of(&caller).await?.ok_or(ApiError::auth_required())?;
                    if let Some(limit) = limit {
                        limited(&cx, limit, &me.id().to_string()).await?;
                    }
                    work(cx, me, request).await
                };
                let done = done.await;
                door.answer(&caller, method.as_str(), done)
            })
        }
    }

    /// `auth: 'userId'`: the token is checked here, and the account may have no row.
    pub(super) fn user<F, W>(
        &self,
        limit: &'static Limit,
        work: W,
    ) -> impl Fn(State<Cx>, Request) -> Answering + Clone + Send + Sync + 'static
    where
        W: Fn(Cx, Uuid, Request) -> F + Clone + Send + Sync + 'static,
        F: Future<Output = Result<Response, Refusal>> + Send + 'static,
    {
        let door = self.clone();
        move |State(cx), request| {
            let (door, work) = (door.clone(), work.clone());
            Box::pin(async move {
                // `getCurrentProfileId()` never throws: without a sign-in service nobody is signed in.
                let Some(caller) = door.caller(&cx, &request) else {
                    return ApiError::auth_required().into_response();
                };
                let method = request.method().clone();
                let done = async {
                    let id = caller.profile_id().await.filter(|id| !id.is_empty());
                    let id = id.ok_or(ApiError::auth_required())?;
                    limited(&cx, limit, id).await?;
                    let id = Uuid::parse_str(id)
                        .map_err(|_| Error::Other("a session that names no account".to_owned()))?;
                    work(cx, id, request).await
                };
                let done = done.await;
                door.answer(&caller, method.as_str(), done)
            })
        }
    }

    fn answer(&self, caller: &Caller, method: &str, done: Result<Response, Refusal>) -> Response {
        let mut answer = done.unwrap_or_else(|refusal| match refusal {
            Refusal::Code(error) => error.into_response(),
            Refusal::Fault(error) => self.unhandled(method, error.to_string()).into_response(),
        });
        // On a refusal too: a refreshed session that does not reach the browser is lost.
        put_set_cookies(caller, answer.headers_mut());
        answer
    }

    /// What `route()` does with an error nobody caught: the log gets the cause, the visitor `internal_error`.
    fn unhandled(&self, method: &str, message: String) -> ApiError {
        let error = ErrorInfo {
            name: None,
            message,
            stack: None,
        };
        let context = [
            ("op", "route.unhandled"),
            ("path", self.path),
            ("method", method),
        ];
        let context = context.map(|(name, value)| (name.to_owned(), Value::from(value)));
        log_error(error, Map::from_iter(context));
        ApiError::internal()
    }
}

/// The limiter of `route()`, which `next dev` alone skips.
async fn limited(cx: &Cx, limit: &Limit, key: &str) -> Result<(), ApiError> {
    if cx.config.get("NODE_ENV") == Some("development") {
        return Ok(());
    }
    enforce(&cx.db, limit, key).await
}

#[cfg(test)]
#[path = "video_tests.rs"]
mod tests;
