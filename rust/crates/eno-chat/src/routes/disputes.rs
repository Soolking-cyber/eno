//! `src/app/api/disputes/route.ts`; unit `area:disputes#1`, note `area-disputes-1.md`.
//!
//! The cases of a person, those they filed and those about them or their shop: the open ones first, then by the last thing that happened.
//! What the five files of `/api/disputes` share stands here as well.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    cmp::Reverse,
    future::Future,
    net::IpAddr,
    sync::{Arc, OnceLock},
};

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_base::log::{ErrorInfo, log_error};
use eno_core::{
    cx::{Cx, Error},
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::{DbError, DbTime};
use eno_guard::{ApiError, ClientIp, ErrorCode, Json, code, only_get};
use eno_session::admin::{Caller, Own, put_set_cookies};
use eno_trust::dispute::{OwnCase, Role, Stage, own_case, party_can_post, stage};
use js_compat::{json, value::truthy};
use serde::Serialize;
use serde_json::{Map, Value};
use uuid::Uuid;

/// `to_next` hands the request on.
pub fn routes(to_next: fn() -> Response) -> Router<Cx> {
    let door = Arc::new(Door::new(to_next));
    let get = async move |State(cx): State<Cx>, request: Request| {
        let work = async |me, _| Ok(Json(cases(&cx, me).await?).into_response());
        door.person(&cx, request, work).await
    };
    Router::new().route("/api/disputes", only_get(get))
}

#[derive(Serialize)]
struct Cases {
    cases: Vec<Case>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Case {
    id: String,
    role: Role,
    reason: String,
    status: String,
    stage: Stage,
    withdrawn: bool,
    created_at: DbTime,
    evidence_until: Option<DbTime>,
    last_activity_at: DbTime,
    message_count: i64,
    listing: Option<Ad>,
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Row {
    id: String,
    reported: bool,
    reason: String,
    status: String,
    withdrawn: bool,
    created_at: DbTime,
    evidence_until: Option<DbTime>,
    last_message_at: Option<DbTime>,
    messages: i64,
    listing_id: Option<String>,
    title: Option<String>,
    images: Option<String>,
}

/// The newest hundred, the open ones among them first.
async fn cases(cx: &Cx, me: Own) -> Result<Cases, DbError> {
    let rows: Vec<Row> = sqlx::query_as(
        r#"SELECT id, reported, reason, status, withdrawn, "createdAt", "evidenceUntil", "lastMessageAt", messages, "listingId", title, images
             FROM public.own_cases($1, $2)"#,
    )
    .bind(me.id)
    .bind(me.session)
    .fetch_all(&cx.db)
    .await?;
    let now = DbTime::now();
    let mut cases: Vec<Case> = rows.into_iter().map(|row| row.case(now)).collect();
    // Stable: of two with the same last activity the newer case stands first.
    cases.sort_by_key(|case| (case.status != "open", Reverse(case.last_activity_at)));
    Ok(Cases { cases })
}

impl Row {
    fn case(self, now: DbTime) -> Case {
        Case {
            role: if self.reported {
                Role::Reporter
            } else {
                Role::Respondent
            },
            stage: stage(&self.status, self.evidence_until, now),
            withdrawn: self.withdrawn,
            created_at: self.created_at,
            evidence_until: self.evidence_until,
            last_activity_at: self.last_message_at.unwrap_or(self.created_at),
            message_count: self.messages,
            listing: self
                .listing_id
                .zip(self.title)
                .map(|(id, title)| Ad::new(id, title, self.images.as_deref())),
            id: self.id,
            reason: self.reason,
            status: self.status,
        }
    }
}

// ── For all five files ──

/// The listing a case is about.
#[derive(Serialize)]
pub(super) struct Ad {
    id: String,
    title: String,
    image: Option<Value>,
}

impl Ad {
    pub(super) fn new(id: String, title: String, images: Option<&str>) -> Self {
        let image = first_image(images);
        Self { id, title, image }
    }
}

/// `firstImg`: the first of the list as it stands there, whatever it is.
fn first_image(images: Option<&str>) -> Option<Value> {
    let Ok(Value::Array(images)) = json::parse(images?) else {
        return None;
    };
    images
        .into_iter()
        .next()
        .filter(|image| truthy(Some(image)))
}

/// Why a request got no more than a code.
#[derive(Debug)]
pub(super) enum Stop {
    Said(ApiError),
    /// Only Next can answer. ⛔ Never once something was counted or written.
    ToNext,
    /// For the log; the visitor reads `internal_error`.
    Failed(Error),
}

impl From<ApiError> for Stop {
    fn from(said: ApiError) -> Self {
        Self::Said(said)
    }
}

impl From<Error> for Stop {
    fn from(error: Error) -> Self {
        Self::Failed(error)
    }
}

impl From<DbError> for Stop {
    fn from(error: DbError) -> Self {
        Self::Failed(error.into())
    }
}

impl From<sqlx::Error> for Stop {
    fn from(error: sqlx::Error) -> Self {
        DbError::from(error).into()
    }
}

pub(super) const fn bad(code: ErrorCode) -> ApiError {
    ApiError::new(code, StatusCode::BAD_REQUEST)
}

pub(super) const fn conflict(code: ErrorCode) -> ApiError {
    ApiError::new(code, StatusCode::CONFLICT)
}

/// Without a hint when to come again, as these routes always answered.
pub(super) const fn too_often(code: ErrorCode) -> ApiError {
    ApiError::new(code, StatusCode::TOO_MANY_REQUESTS)
}

/// `route({ auth: 'userId' })`
pub(super) struct Door {
    to_next: fn() -> Response,
    sign_in: OnceLock<Result<Option<SupabaseHttp>, String>>,
}

impl Door {
    pub(super) fn new(to_next: fn() -> Response) -> Self {
        Self {
            to_next,
            sign_in: OnceLock::new(),
        }
    }

    pub(super) async fn person<F>(
        &self,
        cx: &Cx,
        request: Request,
        work: impl FnOnce(Own, Request) -> F,
    ) -> Response
    where
        F: Future<Output = Result<Response, Stop>>,
    {
        let Some(caller) = self.caller(cx, &request) else {
            return ApiError::auth_required().into_response();
        };
        // ⛔ Before anything else: Next refreshes such a session, and with it does the whole request.
        if caller.needs_a_refresh() {
            return (self.to_next)();
        }
        let (method, path) = (request.method().clone(), request.uri().path().to_owned());
        let done = match person(&caller).await {
            Ok(me) => work(me, request).await,
            Err(stop) => Err(stop),
        };
        let mut answer = done.unwrap_or_else(|stop| match stop {
            Stop::Said(said) => said.into_response(),
            Stop::ToNext => (self.to_next)(),
            Stop::Failed(error) => {
                tracing::error!(%error, op = "route.unhandled", path, %method);
                ApiError::internal().into_response()
            }
        });
        put_set_cookies(&caller, answer.headers_mut());
        answer
    }

    /// None without a sign-in service: then nobody is signed in.
    fn caller(&self, cx: &Cx, request: &Request) -> Option<Caller> {
        let sign_in = self.sign_in.get_or_init(|| SupabaseHttp::new(&cx.config));
        let Ok(Some(http)) = sign_in else {
            tracing::error!("no sign-in with these settings");
            return None;
        };
        let visitor = request.extensions().get::<ClientIp>();
        let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
        // No sign-in record here: until sign-in moves, only Next writes it.
        Some(Caller::new(cx, http, request.headers(), visitor))
    }
}

async fn person(caller: &Caller) -> Result<Own, Stop> {
    let me = caller.profile_id().await.filter(|me| !me.is_empty());
    let me = me.ok_or(ApiError::auth_required())?;
    let me = Uuid::try_parse(me);
    let id = me.map_err(|_| Error::Other("a session that names no account".to_owned()))?;
    let session = caller.session_id().await;
    Ok(Own { id, session })
}

pub(super) const fn not_found() -> ApiError {
    ApiError::new(code!("not_found"), StatusCode::NOT_FOUND)
}

/// ⛔ A case that is not there and one that is somebody else's are the same answer, before every other check: nothing may tell a stranger
/// that an id is real.
pub(super) async fn party(cx: &Cx, id: &str, me: Own) -> Result<OwnCase, Stop> {
    // PostgreSQL takes no NUL in a text, so no case has one.
    let found = if id.contains('\0') {
        None
    } else {
        own_case(cx, me, id).await?
    };
    Ok(found.ok_or(not_found())?)
}

/// While the window is open, and until this side has written its one statement.
pub(super) fn may_write(case: &OwnCase) -> Result<(), Stop> {
    let report = &case.report;
    if !party_can_post(&report.status, report.evidence_until, DbTime::now()) {
        return Err(conflict(code!("window_closed")).into());
    }
    if case.submitted {
        return Err(conflict(code!("already_submitted")).into());
    }
    Ok(())
}

/// `logError(e, { op })`
pub(super) fn log_failure(error: &dyn std::fmt::Display, op: &str) {
    let error = ErrorInfo {
        name: None,
        message: error.to_string(),
        stack: None,
    };
    let context = Map::from_iter([("op".to_owned(), Value::String(op.to_owned()))]);
    log_error(error, context);
}

#[cfg(test)]
#[path = "disputes_tests.rs"]
mod tests;
