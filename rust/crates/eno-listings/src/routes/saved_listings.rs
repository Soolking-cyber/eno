//! `src/app/api/saved-listings/route.ts`; unit `area:saved-listings#1`, note `area-saved-listings-1.md`.
//!
//! The signed-in person's saved listings: GET reads the ids, POST saves and unsaves.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    net::IpAddr,
    sync::{Arc, OnceLock},
};

use axum::{
    Router,
    extract::{Request, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_base::edition::EditionConfig;
use eno_core::{
    cx::{Cx, Error},
    edition_scope::EditionScope,
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::{BoxFuture, Db, DbTime};
use eno_guard::{
    ApiError, ClientIp, JSON_BODY_CAP, Json, Limit, code, enforce, exports, only_get,
    read_json_within,
};
use eno_session::admin::{Caller, PhoneCredit, put_set_cookies};
use eno_trust::trust::record_phone_verified;
use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

use crate::saved_listings::{
    SAVED_IDS_PER_WRITE, SavedError, SavedWriteResult, is_saved_listing_id, saved_listing_ids,
    write_saved_listings,
};

const PATH: &str = "/api/saved-listings";
const WRITES: Limit = Limit {
    bucket: "saved-listings",
    max: 600,
    window_sec: 3600,
    strict: false,
};

/// What the two files of this unit keep while the server runs.
#[derive(Default)]
pub(super) struct Own {
    sign_in: OnceLock<Result<Option<SupabaseHttp>, String>>,
}

pub fn routes() -> Router<Cx> {
    routes_at(DbTime::now)
}

/// `now`: `Date.now()` of a write; a test stops it.
fn routes_at(now: fn() -> DbTime) -> Router<Cx> {
    let own = Arc::new(Own::default());
    let scope: Arc<OnceLock<EditionScope>> = Arc::default();
    let (for_post, scope_for_post) = (own.clone(), scope.clone());
    let get =
        async move |State(cx): State<Cx>, request: Request| read(&cx, &own, &scope, request).await;
    let post = async move |State(cx): State<Cx>, request: Request| {
        let caller = caller(&cx, &for_post, &request);
        let asked = Asked::of(&request);
        let answer = async {
            let profile = signed_in(caller.as_ref()).await?;
            let scope = scope_of(&cx, &scope_for_post)?;
            let dev = cx.config.get("NODE_ENV") == Some("development");
            write(&cx.db, scope, profile, dev, request, now).await
        }
        .await;
        finished(caller.as_ref(), &asked, answer)
    };
    Router::new().route(PATH, exports().get(get).post(post).done())
}

/// Only the list: saving stays with Next.
pub fn reads() -> Router<Cx> {
    let (own, scope) = (Arc::new(Own::default()), Arc::new(OnceLock::new()));
    let get =
        async move |State(cx): State<Cx>, request: Request| read(&cx, &own, &scope, request).await;
    Router::new().route(PATH, only_get(get))
}

async fn read(cx: &Cx, own: &Own, scope: &OnceLock<EditionScope>, request: Request) -> Response {
    let caller = caller(cx, own, &request).map(Caller::asking_each_time);
    let asked = Asked::of(&request);
    // A body cannot be held over the questions below.
    drop(request);
    let answer = async {
        let caller = caller.as_ref().ok_or_else(no_sign_in)?;
        let uid = caller.profile_id().await.filter(|id| !id.is_empty());
        let uid = uid.ok_or(ApiError::auth_required())?;
        list(&cx.db, scope_of(cx, scope)?, uid).await
    }
    .await;
    finished(caller.as_ref(), &asked, answer)
}

fn scope_of<'a>(cx: &Cx, kept: &'a OnceLock<EditionScope>) -> Result<&'a EditionScope, Failure> {
    if let Some(scope) = kept.get() {
        return Ok(scope);
    }
    let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned))
        .map_err(Error::Other)?;
    Ok(kept.get_or_init(|| EditionScope::new(cx.db.clone(), &edition)))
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
pub(super) fn caller(cx: &Cx, own: &Own, request: &Request) -> Option<Caller> {
    let sign_in = own.sign_in.get_or_init(|| SupabaseHttp::new(&cx.config));
    let Ok(Some(http)) = sign_in else {
        return None;
    };
    let visitor = request.extensions().get::<ClientIp>();
    let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
    // No sign-in record here: until sign-in moves, only Next writes it.
    let credit = Arc::new(Credit(cx.db.clone()));
    Some(Caller::new(cx, http, request.headers(), visitor).with_credit(credit))
}

pub(super) fn no_sign_in() -> Failure {
    Error::Other("no sign-in with these settings".to_owned()).into()
}

/// `auth: 'profile'`: the caller's own id, with the row read (and made by Next where it is missing).
pub(super) async fn signed_in(caller: Option<&Caller>) -> Result<Uuid, Failure> {
    let profile = caller.ok_or_else(no_sign_in)?.profile().await?;
    Ok(profile.ok_or(ApiError::auth_required())?.id)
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

#[derive(Debug)]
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

impl From<SavedError> for Failure {
    fn from(error: SavedError) -> Self {
        Self::Broke(Error::Other(error.to_string()))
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

/// Only the 200 answers carry it.
pub(super) fn private<T: Serialize>(body: T) -> Response {
    let no_store = [(header::CACHE_CONTROL, "private, no-store")];
    (no_store, Json(body)).into_response()
}

// ── GET ──

#[derive(Serialize)]
struct Ids<'a> {
    uid: &'a str,
    ids: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    available: Option<bool>,
}

/// `uid`: the `sub` of the caller's token.
async fn list(db: &Db, scope: &EditionScope, uid: &str) -> Result<Response, Failure> {
    let (ids, available) = match saved_listing_ids(db, scope, uid).await {
        Ok(ids) => (ids, None),
        // The table is not there yet: said, not shown as an empty list.
        Err(error) if error.is_missing_table() => (Vec::new(), Some(false)),
        Err(error) => return Err(error.into()),
    };
    Ok(private(Ids {
        uid,
        ids,
        available,
    }))
}

// ── POST ──

#[derive(Debug, PartialEq, Eq)]
struct Body {
    uid: String,
    add: Vec<String>,
    remove: Vec<String>,
}

/// `z.string().uuid()` of zod 4: a version of 1 to 8 and the RFC's variant, or all zeros, or all `f` in small letters.
fn is_uuid(s: &str) -> bool {
    if s == "00000000-0000-0000-0000-000000000000" || s == "ffffffff-ffff-ffff-ffff-ffffffffffff" {
        return true;
    }
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            14 => (b'1'..=b'8').contains(&b),
            19 => matches!(b, b'8' | b'9' | b'a' | b'b' | b'A' | b'B'),
            _ => b.is_ascii_hexdigit(),
        })
}

/// `ids.optional()`: absent is no id; anything else must be a list, `null` included.
fn ids(value: Option<&Value>) -> Option<Vec<String>> {
    let Some(value) = value else {
        return Some(Vec::new());
    };
    let list = value.as_array()?;
    if list.len() > SAVED_IDS_PER_WRITE {
        return None;
    }
    let id = |v: &Value| {
        v.as_str()
            .filter(|s| is_saved_listing_id(s))
            .map(str::to_owned)
    };
    list.iter().map(id).collect()
}

/// The schema of the route. Keys it does not name are left out.
fn parse(body: &Value) -> Option<Body> {
    let object = body.as_object()?;
    let uid = object.get("uid")?.as_str().filter(|s| is_uuid(s))?;
    let add = ids(object.get("add"))?;
    let remove = ids(object.get("remove"))?;
    let nothing = add.is_empty() && remove.is_empty();
    if nothing || add.iter().any(|id| remove.contains(id)) {
        return None;
    }
    Some(Body {
        uid: uid.to_owned(),
        add,
        remove,
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Written {
    ok: bool,
    not_stored: Vec<String>,
}

/// The POST after the caller is known. `dev`: `next dev` alone skips the limit.
async fn write(
    db: &Db,
    scope: &EditionScope,
    profile: Uuid,
    dev: bool,
    request: Request,
    now: fn() -> DbTime,
) -> Result<Response, Failure> {
    let profile = profile.to_string();
    // Counted before the body is read: a bad body counts too.
    if !dev {
        enforce(db, &WRITES, &profile).await?;
    }
    let body = read_json_within(request, JSON_BODY_CAP)
        .await
        .map_err(|fault| fault.or(code!("invalid_body")))?;
    let body = parse(&body).ok_or(ApiError::new(
        code!("invalid_body"),
        StatusCode::BAD_REQUEST,
    ))?;
    // As texts: an id spelled in capitals is another one.
    if body.uid != profile {
        return Err(ApiError::new(code!("account_changed"), StatusCode::CONFLICT).into());
    }
    let (now, own, scope) = (now(), db.clone(), scope.clone());
    // A visitor who leaves must not undo a write half way.
    let written = db
        .run_to_end(async move {
            write_saved_listings(&own, &scope, &profile, &body.add, &body.remove, now).await
        })
        .await;
    let written = match written {
        Ok(written) => written,
        Err(error) if error.is_missing_table() => {
            let unavailable = code!("saved_listings_unavailable");
            return Err(ApiError::new(unavailable, StatusCode::SERVICE_UNAVAILABLE).into());
        }
        Err(error) => return Err(error.into()),
    };
    if written.result == SavedWriteResult::LimitReached {
        return Err(ApiError::new(code!("limit_reached"), StatusCode::CONFLICT).into());
    }
    Ok(private(Written {
        ok: true,
        not_stored: written.not_stored,
    }))
}

#[cfg(test)]
#[path = "saved_listings_tests.rs"]
mod tests;
