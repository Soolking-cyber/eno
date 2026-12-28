//! `src/app/api/saved-searches/route.ts`; unit `area:saved-searches#1`, note `area-saved-searches-1.md`.
//!
//! A person's saved searches: the list, each with the link that runs it again, and saving the filters of the page. One row for each person
//! and filter set, at most [`MAX_PER_USER`]; the alerts cron reads them.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    net::IpAddr,
    sync::{Arc, OnceLock},
};

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_core::{
    cx::{Cx, Error},
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::{BoxFuture, Db, DbError, DbErrorKind, DbTime, cuid};
use eno_guard::{ApiError, ClientIp, JSON_BODY_CAP, Json, code, exports, read_json_within};
use eno_session::admin::{Caller, PhoneCredit, put_set_cookies};
use eno_trust::trust::record_phone_verified;
use js_compat::text;
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::saved_search::{
    SavedSearchParams, describe_params, normalize_params, saved_search_offered, to_url_params,
};

const PATH: &str = "/api/saved-searches";
/// Muted ones count.
const MAX_PER_USER: i64 = 20;
/// In UTF-16 units.
const MAX_LABEL: usize = 120;

pub(super) type Auth = Arc<OnceLock<Result<Option<SupabaseHttp>, String>>>;

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let for_post = auth.clone();
    let get = async move |State(cx): State<Cx>, request: Request| {
        let caller = caller(&cx, &auth, &request);
        let asked = Asked::of(&request);
        let answer = list(&cx.db, caller.as_ref()).await;
        finished(caller.as_ref(), &asked, answer)
    };
    let post = async move |State(cx): State<Cx>, request: Request| {
        let caller = caller(&cx, &for_post, &request);
        let asked = Asked::of(&request);
        let answer = create(&cx.db, caller.as_ref(), request).await;
        finished(caller.as_ref(), &asked, answer)
    };
    Router::new().route(PATH, exports().get(get).post(post).done())
}

// ── Who asks and how a request ends, for both files ──

/// What a phone confirmed after the account was made adds to its trust.
struct Credit(Db);

impl PhoneCredit for Credit {
    fn record_phone_verified(&self, profile: Uuid) -> BoxFuture<'_, Result<(), Error>> {
        Box::pin(async move { record_phone_verified(&self.0, profile).await.map(drop) })
    }
}

/// None without a sign-in service, where TypeScript throws.
pub(super) fn caller(cx: &Cx, auth: &Auth, request: &Request) -> Option<Caller> {
    let Ok(Some(http)) = auth.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
        return None;
    };
    let visitor = request.extensions().get::<ClientIp>();
    let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
    // No sign-in record here: until sign-in moves, only Next writes it.
    let credit = Arc::new(Credit(cx.db.clone()));
    Some(Caller::new(cx, http, request.headers(), visitor).with_credit(credit))
}

/// What the log says about a request that failed.
pub(super) struct Asked {
    path: String,
    method: String,
}

impl Asked {
    pub(super) fn of(request: &Request) -> Self {
        Self {
            path: request.uri().path().to_owned(),
            method: request.method().as_str().to_owned(),
        }
    }
}

pub(super) enum Failure {
    Refused(ApiError),
    /// What TypeScript throws: `route()` logs it and says `internal_error`.
    Broke(Error),
}

impl From<ApiError> for Failure {
    fn from(refusal: ApiError) -> Self {
        Self::Refused(refusal)
    }
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Self::Broke(error)
    }
}

impl From<DbError> for Failure {
    fn from(error: DbError) -> Self {
        Self::Broke(error.into())
    }
}

/// The answer with the caller's cookies, on a refusal too.
pub(super) fn finished(
    caller: Option<&Caller>,
    asked: &Asked,
    answer: Result<Response, Failure>,
) -> Response {
    let mut answer = answer.unwrap_or_else(|failure| match failure {
        Failure::Refused(refusal) => refusal.into_response(),
        Failure::Broke(error) => {
            let (path, method) = (&asked.path, &asked.method);
            tracing::error!(%error, op = "route.unhandled", path, method);
            ApiError::internal().into_response()
        }
    });
    if let Some(caller) = caller {
        put_set_cookies(caller, answer.headers_mut());
    }
    answer
}

/// `auth: 'profile'`: the caller's own id, with the row read (and made by Next where it is missing).
pub(super) async fn signed_in(caller: Option<&Caller>) -> Result<Uuid, Failure> {
    let Some(caller) = caller else {
        return Err(Error::Other("no sign-in with these settings".to_owned()).into());
    };
    let profile = caller.profile().await?;
    Ok(profile.ok_or(ApiError::auth_required())?.id)
}

/// The body of a POST or a PATCH; its `Content-Type` is not looked at. A body that is `null` is refused (DECISIONS-2 27).
pub(super) async fn body_of(request: Request) -> Result<Value, ApiError> {
    let body = read_json_within(request, JSON_BODY_CAP)
        .await
        .map_err(|fault| fault.or(code!("invalid_body")))?;
    if body.is_null() {
        return Err(invalid_body());
    }
    Ok(body)
}

fn invalid_body() -> ApiError {
    ApiError::new(code!("invalid_body"), StatusCode::BAD_REQUEST)
}

// ── GET ──

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Row {
    id: String,
    label: String,
    params: String,
    notify: bool,
    created_at: DbTime,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    id: String,
    label: String,
    notify: bool,
    created_at: DbTime,
    url: String,
}

#[derive(Serialize)]
struct List {
    searches: Vec<Item>,
}

fn link(params: &SavedSearchParams) -> String {
    format!("/?{}", to_url_params(params))
}

/// The row as the list shows it. The stored filters are not normalised again; a text that is no JSON names none.
fn item(row: Row) -> Result<Item, Error> {
    let url = match SavedSearchParams::from_stored(&row.params) {
        Ok(Some(params)) => link(&params),
        Ok(None) => return Err(Error::Other("a saved search holds `null`".to_owned())),
        Err(_) => link(&SavedSearchParams::default()),
    };
    Ok(Item {
        id: row.id,
        label: row.label,
        notify: row.notify,
        created_at: row.created_at,
        url,
    })
}

async fn list(db: &Db, caller: Option<&Caller>) -> Result<Response, Failure> {
    let me = signed_in(caller).await?;
    let rows: Vec<Row> = sqlx::query_as(
        r#"SELECT id, label, params, notify, "createdAt" FROM "SavedSearch" WHERE "profileId" = $1
        ORDER BY "createdAt" DESC, id DESC"#,
    )
    .bind(me)
    .fetch_all(db)
    .await
    .map_err(DbError::from)?;
    let searches = rows.into_iter().map(item).collect::<Result<_, _>>()?;
    Ok(Json(List { searches }).into_response())
}

// ── POST ──

#[derive(Serialize)]
struct Saved {
    id: String,
    label: String,
    url: String,
}

async fn create(db: &Db, caller: Option<&Caller>, request: Request) -> Result<Response, Failure> {
    let me = signed_in(caller).await?;
    let body = body_of(request).await?;
    let params = normalize_params(body.get("params").unwrap_or(&Value::Null));
    // ⛔ No alert is ever sent about a person: refused before the table is read.
    if !saved_search_offered(params.category.as_deref()) {
        return Err(ApiError::new(code!("not_offered"), StatusCode::UNPROCESSABLE_ENTITY).into());
    }
    let sent = body.get("label").and_then(Value::as_str);
    let sent = sent.map(text::trim).filter(|label| !label.is_empty());
    let sent = sent.map(str::to_owned);
    // It goes on if the visitor leaves.
    let own = db.clone();
    let answer = db.run_to_end(async move { save(&own, me, &params, sent).await });
    Ok(answer.await?)
}

async fn find(db: &Db, me: Uuid, params: &str) -> Result<Option<(String, String)>, DbError> {
    Ok(sqlx::query_as(
        r#"SELECT id, label FROM "SavedSearch" WHERE "profileId" = $1 AND params = $2 LIMIT 1"#,
    )
    .bind(me)
    .bind(params)
    .fetch_optional(db)
    .await?)
}

/// The same filters again give the row there is, with its own label, also for somebody at the limit.
async fn save(
    db: &Db,
    me: Uuid,
    params: &SavedSearchParams,
    label: Option<String>,
) -> Result<Response, DbError> {
    let stored = params.to_json();
    let url = link(params);
    let found =
        |(id, label): (String, String), url: String| Json(Saved { id, label, url }).into_response();
    if let Some(row) = find(db, me, &stored).await? {
        return Ok(found(row, url));
    }
    let count: i64 =
        sqlx::query_scalar(r#"SELECT count(*) FROM "SavedSearch" WHERE "profileId" = $1"#)
            .bind(me)
            .fetch_one(db)
            .await?;
    if count >= MAX_PER_USER {
        let full = json!({ "error": "limit_reached", "max": MAX_PER_USER });
        return Ok((StatusCode::CONFLICT, Json(full)).into_response());
    }
    let label = label.unwrap_or_else(|| describe_params(params));
    let label = text::utf16_truncate(&label, MAX_LABEL);
    // Postgres holds no NUL (DECISIONS-2 27). In the filters it is an escape, which can be kept.
    if label.contains('\0') {
        return Ok(invalid_body().into_response());
    }
    let now = DbTime::now();
    // A new search alerts about what is listed from now on.
    let made: Result<(String, String), DbError> = sqlx::query_as(
        r#"INSERT INTO "SavedSearch" (id, "profileId", label, params, notify, "lastNotifiedAt", "createdAt")
        VALUES ($1, $2, $3, $4, true, $5, $5) RETURNING id, label"#,
    )
    .bind(cuid())
    .bind(me)
    .bind(label)
    .bind(&stored)
    .bind(now)
    .fetch_one(db.one_write())
    .await
    .map_err(DbError::from);
    match made {
        Ok((id, label)) => {
            Ok((StatusCode::CREATED, Json(Saved { id, label, url })).into_response())
        }
        // Two saves at once: the unique index stopped this one, and the other's row is the answer.
        Err(error) if error.kind() == DbErrorKind::UniqueViolation => {
            match find(db, me, &stored).await? {
                Some(row) => Ok(found(row, url)),
                None => Err(error),
            }
        }
        Err(error) => Err(error),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "saved_searches_tests.rs"]
mod tests;
