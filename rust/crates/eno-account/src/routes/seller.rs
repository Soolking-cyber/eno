//! `src/app/api/seller/route.ts`; unit `area:seller#1`, note `area-seller-1.md`.
//!
//! A shop owner edits the public words and pictures of their own shop, by the rules of the partner API. A save with a phone number or a field of the
//! legal identity is Next's, whole. What the routes under `/api/seller/` share stands here as well.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    future::Future,
    net::IpAddr,
    sync::{Arc, OnceLock},
};

use axum::{
    Router,
    body::Bytes,
    extract::{Request, State},
    http::{HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_base::errors::unlisted_error;
use eno_core::{
    cx::{Cx, Error},
    supabase_admin::BUSINESS_VERIFICATION_BUCKET,
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::{Db, DbError, DbTime};
use eno_guard::{
    ANSWER_WITHIN, ApiError, BodyFault, ClientIp, Entered, Hall, Json, Limit, code, enforce,
    error_text, exports, read_bytes, read_json_within, weight,
};
use eno_listings::seller::{OwnShop, save_own_shop};
use eno_session::admin::{Caller, Own, put_set_cookies};
use eno_trust::storage_tombstones::{TombstoneReason, TombstoneRef, write_tombstones};
use serde::Serialize;
use serde_json::{Map, Value, json};
use tokio::{sync::AcquireError, time::timeout};
use uuid::Uuid;

const PATH: &str = "/api/seller";

/// As much of a body as Next hands over: a longer one is no JSON.
const MAX_JSON: usize = 10 * 1024 * 1024;

/// `to_next` hands the request on.
pub fn routes(to_next: fn() -> Response) -> Router<Cx> {
    let door = Arc::new(Door::new(PATH));
    let patch = async move |State(cx): State<Cx>, request: Request| {
        let own = cx.clone();
        let edit = |me, request| edit(own, me, request);
        door.own(&cx, to_next, request, edit).await
    };
    Router::new().route(PATH, exports().patch(patch).done())
}

/// `PATCH /api/seller`
async fn edit(cx: Cx, me: Own, request: Request) -> Result<Response, Refusal> {
    // Before the body is read.
    own_shop(&cx.db, me.id).await?;
    // Any JSON will do, and what is no object changes nothing. A bare `null` is refused.
    let body = read_json_within(request, MAX_JSON).await;
    let Some(mut body) = body.ok().filter(|body| !body.is_null()) else {
        return Ok(unlisted_error(StatusCode::BAD_REQUEST, "Invalid body"));
    };
    leave_out_a_blank_number(&mut body);
    let db = cx.db.clone();
    let done = db.run_to_end(async move { save_own_shop(&cx, me, &body).await });
    match done.await? {
        OwnShop::Said(said) => Ok(saved(&said)?),
        OwnShop::ToNext => Err(Refusal::ToNext),
        OwnShop::None => Err(no_storefront().into()),
        OwnShop::Ended => Err(ApiError::auth_required().into()),
    }
}

/// An editor of before sends a blank `idNumber` with every save: here only `null` clears it.
fn leave_out_a_blank_number(body: &mut Value) {
    if let Some(sent) = body.as_object_mut()
        && sent.get("idNumber").is_some_and(|number| number == "")
    {
        sent.shift_remove("idNumber");
    }
}

/// The answer to what `update_seller_core` says: `{ ok: true }` or `{ ok: false, code, error }`, as in TypeScript.
fn saved(done: &Value) -> Result<Response, Error> {
    if done["ok"] == true {
        return Ok(Json(json!({ "ok": true })).into_response());
    }
    let status = done["code"]
        .as_f64()
        .and_then(|code| format!("{code:.0}").parse().ok())
        .and_then(|code| StatusCode::from_u16(code).ok());
    match (status, done["error"].as_str()) {
        (Some(status), Some(error)) => Ok(error_text(status, error)),
        _ => Err(Error::Other("a refusal without its code".to_owned())),
    }
}

/// Why a route here gives no answer of its own.
pub(super) enum Refusal {
    Code(ApiError),
    /// Only Next can do it, with the whole request. ⛔ Never once something was counted or written.
    ToNext,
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

/// `route()` for a signed-in person: who asks, then the limit, then the work.
pub(super) struct Door {
    path: &'static str,
    auth: OnceLock<Result<Option<SupabaseHttp>, String>>,
}

impl Door {
    pub(super) const fn new(path: &'static str) -> Self {
        Self {
            path,
            auth: OnceLock::new(),
        }
    }

    /// None where the settings name no sign-in service.
    fn caller(&self, cx: &Cx, request: &Request) -> Option<Caller> {
        let Ok(Some(http)) = self.auth.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
            tracing::error!(path = self.path, "no sign-in with these settings");
            return None;
        };
        let visitor = request.extensions().get::<ClientIp>();
        let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
        // No sign-in record here: until sign-in moves, only Next writes it.
        Some(Caller::new(cx, http, request.headers(), visitor))
    }

    /// `auth: 'userId'`: the `sub` of the token is the key of the limit. The auth server is asked too: these are papers of people, and a
    /// session that was ended opens nothing here.
    pub(super) async fn person<F>(
        &self,
        cx: &Cx,
        limit: Option<&Limit>,
        request: Request,
        work: impl FnOnce(Uuid, Request) -> F,
    ) -> Response
    where
        F: Future<Output = Result<Response, Refusal>>,
    {
        // `getCurrentProfileId()` never throws: without a sign-in service nobody is signed in.
        let Some(caller) = self.caller(cx, &request).map(Caller::asking_each_time) else {
            return ApiError::auth_required().into_response();
        };
        let method = request.method().clone();
        let done = async {
            let me = caller.profile_id().await.filter(|id| !id.is_empty());
            let me = me.ok_or(ApiError::auth_required())?;
            if let Some(limit) = limit {
                enforce(&cx.db, limit, me).await?;
            }
            let me = Uuid::parse_str(me)
                .map_err(|_| Error::Other("a session that names no account".to_owned()))?;
            work(me, request).await
        };
        let done = done.await;
        self.answer(&caller, &method, done)
    }

    /// `auth: 'profile'` for a route that knows of the person only who they are and with which session they ask. ⛔ A session about to end goes
    /// to Next with the whole request before anything else, for Next refreshes it.
    async fn own<F>(
        &self,
        cx: &Cx,
        to_next: fn() -> Response,
        request: Request,
        work: impl FnOnce(Own, Request) -> F,
    ) -> Response
    where
        F: Future<Output = Result<Response, Refusal>>,
    {
        // `createSupabaseServer()` throws.
        let Some(caller) = self.caller(cx, &request) else {
            return ApiError::internal().into_response();
        };
        if caller.needs_a_refresh() {
            return to_next();
        }
        let method = request.method().clone();
        let done = match caller.account().await {
            Ok(Some(account)) => {
                let session = caller.session_id().await;
                let id = account.id;
                work(Own { id, session }, request).await
            }
            Ok(None) => Err(ApiError::auth_required().into()),
            Err(error) => Err(error.into()),
        };
        if matches!(done, Err(Refusal::ToNext)) {
            return to_next();
        }
        self.answer(&caller, &method, done)
    }

    fn answer(
        &self,
        caller: &Caller,
        method: &Method,
        done: Result<Response, Refusal>,
    ) -> Response {
        let mut answer = match done {
            Ok(answer) => answer,
            Err(Refusal::Code(error)) => error.into_response(),
            Err(Refusal::ToNext) => ApiError::internal().into_response(),
            Err(Refusal::Fault(error)) => {
                tracing::error!(op = "route.unhandled", %error, path = self.path, %method);
                ApiError::internal().into_response()
            }
        };
        put_set_cookies(caller, answer.headers_mut());
        answer
    }
}

/// The id of the caller's shop.
pub(super) async fn own_shop(db: &Db, me: Uuid) -> Result<String, Refusal> {
    let id: Option<String> = sqlx::query_scalar(r#"SELECT id FROM "Seller" WHERE "ownerId" = $1"#)
        .bind(me)
        .fetch_optional(db)
        .await
        .map_err(DbError::from)?;
    Ok(id.ok_or(no_storefront())?)
}

fn no_storefront() -> ApiError {
    ApiError::new(code!("no_storefront"), StatusCode::FORBIDDEN)
}

/// What `body:` of `route()` answers for a body it cannot read.
pub(super) fn unread(fault: BodyFault) -> Refusal {
    fault.or(code!("invalid_body")).into()
}

pub(super) fn invalid_body() -> Refusal {
    ApiError::new(code!("invalid_body"), StatusCode::BAD_REQUEST).into()
}

/// `internal_error` with 503: what failed is ours, and a second try may go well.
pub(super) fn try_again() -> Refusal {
    ApiError::new(code!("internal_error"), StatusCode::SERVICE_UNAVAILABLE).into()
}

/// The body of an upload, of at most `most` bytes, once there is room for it: the large forms of all routes share one, and a person has one of them
/// in it at a time. ⛔ [`Entered`] is kept for as long as anything of the body is in memory.
pub(super) async fn large_body(
    me: Uuid,
    request: Request,
    most: usize,
) -> Result<(Result<Bytes, BodyFault>, Entered), Refusal> {
    let room = weight(request.headers(), most);
    let who = me.to_string();
    let read = async {
        let entered = Hall::of_all().enter(&who, false, room).await?;
        Ok::<_, AcquireError>((read_bytes(request, most).await, entered))
    };
    match timeout(ANSWER_WITHIN, read).await {
        Ok(Ok(read)) => Ok(read),
        Ok(Err(error)) => Err(Error::Other(error.to_string()).into()),
        Err(_) => {
            tracing::error!("an upload of a seller found no room or did not arrive in time");
            Err(try_again())
        }
    }
}

/// JSON that no cache may keep.
pub(super) fn unkept(status: StatusCode, body: impl Serialize) -> Response {
    let mut answer = (status, Json(body)).into_response();
    let headers = answer.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    answer
}

/// Notes a file of the private bucket for the sweep, which looks from an hour after `from` on whether anything still names it.
pub(super) async fn tombstone(
    cx: &Cx,
    path: &str,
    reason: TombstoneReason,
    from: DbTime,
) -> Result<(), Error> {
    let own = cx.clone();
    let file = TombstoneRef {
        bucket: BUSINESS_VERIFICATION_BUCKET.to_owned(),
        path: path.to_owned(),
    };
    let written = cx.db.transaction(move |tx| {
        Box::pin(async move {
            let usual = Value::Object(Map::new());
            write_tombstones(&own, tx, &[file], &reason, from, &usual).await
        })
    });
    written.await.map(drop)
}

#[cfg(test)]
#[path = "seller_tests.rs"]
mod tests;
