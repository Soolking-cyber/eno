//! `src/app/api/listings/[id]/status/route.ts`; unit `area:listings#1`, note `area-listings-1.md`.
//!
//! GET tells the owner why the page of the listing is not public; POST puts it back on sale, marks it sold or hides it.
//!
//! What every route of one listing begins and ends with is here too: [`one_listing`] and [`Asked`].
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    future::Future,
    sync::{Arc, OnceLock},
};

use axum::{
    Router,
    extract::{Request, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_base::{
    edition::EditionConfig,
    publish_guard::JOB_TEXT_BLOCK_CODES,
    review_seat_accounts::{REVIEW_SEAT_LISTING_EN, REVIEW_SEAT_LISTING_VI},
};
use eno_core::{
    cx::{Cx, Error},
    edition_scope::{EditionScope, RequestMemo, ScopeError},
    job_listing::job_text_refusal,
};
use eno_db::DbError;
use eno_guard::{ApiError, BodyFault, Json, bare_500, error_text, exports, read_json_within};
use eno_session::admin::{Caller, put_set_cookies};
use eno_trust::{
    compliance_publish_block_response::{IdentityCode, publish_blocked_json},
    licence_check_copy::LICENCE_CHECK_REQUIRED_COPY,
};
use js_compat::{
    url::decode_component,
    value::{to_text, truthy},
};
use serde::Serialize;
use serde_json::{Map, Value, json};
use sqlx::{Postgres, QueryBuilder};
use uuid::Uuid;

use super::saved_listings::{Own, caller};
use crate::{
    c_category_category_data::push_scope,
    id_get_listing::{ListingMemo, is_listing_viewable},
    listing_owner::{OwnerCheck, OwnerCheckErrorCode, check_listing_owner},
    listings::{Refusal, set_status},
};

/// The largest body of a route that names no limit of its own.
pub const BODY_CAP: usize = 10 << 20;
/// `LICENCE_HELD_NOTE` of `licence-stamp.ts`.
const LICENCE_HELD_NOTE: &str = "licence:held";

// ── How the routes of one listing begin and end ──

/// What a route file keeps while the server runs.
#[derive(Default)]
pub struct Door {
    own: Own,
    scope: OnceLock<EditionScope>,
}

/// What ends a request before its answer.
#[derive(Debug)]
pub enum Failure {
    /// A refusal the visitor reads.
    Answer(Response),
    /// What TypeScript throws.
    Broke(Error),
}

impl From<Response> for Failure {
    fn from(refusal: Response) -> Self {
        Self::Answer(refusal)
    }
}

impl From<ApiError> for Failure {
    fn from(refusal: ApiError) -> Self {
        Self::Answer(refusal.into_response())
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

impl From<sqlx::Error> for Failure {
    fn from(error: sqlx::Error) -> Self {
        DbError::from(error).into()
    }
}

impl From<ScopeError> for Failure {
    fn from(error: ScopeError) -> Self {
        Self::other(error)
    }
}

impl Failure {
    pub fn other(error: impl std::fmt::Display) -> Self {
        Self::Broke(Error::Other(error.to_string()))
    }
}

/// The shop and the person that may change this listing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owner {
    pub seller_id: String,
    pub profile_id: Uuid,
}

/// One request about one listing.
pub struct Asked {
    pub cx: Cx,
    pub id: String,
    door: Arc<Door>,
    /// None without a sign-in service.
    caller: Option<Caller>,
}

impl Asked {
    /// # Errors
    /// Without a sign-in service, where TypeScript throws.
    pub fn caller(&self) -> Result<&Caller, Error> {
        let none = || Error::Other("no sign-in with these settings".to_owned());
        self.caller.as_ref().ok_or_else(none)
    }

    /// # Errors
    /// When the settings name no edition.
    pub fn scope(&self) -> Result<&EditionScope, Error> {
        let kept = &self.door.scope;
        if let Some(scope) = kept.get() {
            return Ok(scope);
        }
        let config = &self.cx.config;
        let edition = EditionConfig::from_env(|name| config.get(name).map(str::to_owned))
            .map_err(Error::Other)?;
        Ok(kept.get_or_init(|| EditionScope::new(self.cx.db.clone(), &edition)))
    }

    /// ` AND` the listings of this edition, for a query whose `Listing` is `l`: `scopedListingWhere`.
    ///
    /// # Errors
    /// When the scope cannot be resolved.
    pub async fn push_scope(
        &self,
        q: &mut QueryBuilder<Postgres>,
        memo: Option<&RequestMemo>,
        teachers: bool,
    ) -> Result<(), Failure> {
        push_scope(q, &self.scope()?.scoped_listing(memo, teachers).await?);
        Ok(())
    }

    /// `checkListingOwner(id)`
    async fn check(&self) -> Result<OwnerCheck, Error> {
        let profile = self.caller()?.profile().await?;
        Ok(check_listing_owner(&self.cx.db, profile.map(|p| p.id), &self.id).await?)
    }

    /// The caller, if the listing is theirs.
    ///
    /// # Errors
    /// The answer for everybody else.
    pub async fn owner(&self) -> Result<Owner, Failure> {
        match self.check().await? {
            OwnerCheck::Ok {
                seller_id,
                profile_id,
            } => Ok(Owner {
                seller_id,
                profile_id,
            }),
            OwnerCheck::Refused { status, error } => Err(refused(status, error).into()),
        }
    }
}

fn refused(status: u16, error: OwnerCheckErrorCode) -> Response {
    error_text(status_of(status), error.as_str())
}

/// The status of a refusal of the cores.
#[must_use]
pub fn status_of(code: u16) -> StatusCode {
    StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR)
}

/// The id of `/api/listings/{id}/…`; `None` where Next cannot decode the address. Postgres takes no NUL, so an id with one becomes the
/// empty text, which no listing has.
pub(super) fn listing_id(request: &Request) -> Option<String> {
    let id = decode_component(request.uri().path().split('/').nth(3)?)?;
    Some(if id.contains('\0') { String::new() } else { id })
}

/// Runs `work` to its end, as Next does when the visitor has gone, and puts the caller's cookies on whatever it answers. `thrown`: the
/// answer to an error nobody caught.
pub async fn one_listing<F, W>(
    cx: Cx,
    door: Arc<Door>,
    request: Request,
    thrown: fn() -> Response,
    work: W,
) -> Response
where
    W: FnOnce(Arc<Asked>, Request) -> F + Send + 'static,
    F: Future<Output = Result<Response, Failure>> + Send + 'static,
{
    let Some(id) = listing_id(&request) else {
        return bare_500();
    };
    let db = cx.db.clone();
    let done = db.run_to_end(async move {
        let caller = caller(&cx, &door.own, &request);
        let asked = Arc::new(Asked {
            cx,
            id,
            door,
            caller,
        });
        let (path, method) = (request.uri().path().to_owned(), request.method().clone());
        let mut answer = match work(asked.clone(), request).await {
            Ok(answer) | Err(Failure::Answer(answer)) => answer,
            Err(Failure::Broke(error)) => {
                tracing::error!(%error, op = "route.unhandled", path, %method);
                thrown()
            }
        };
        if let Some(caller) = &asked.caller {
            put_set_cookies(caller, answer.headers_mut());
        }
        Ok::<_, DbError>(answer)
    });
    done.await.unwrap_or_else(|error| {
        tracing::error!(%error, "a request about a listing got no answer");
        thrown()
    })
}

/// `req.json()` of a route whose answer to any other body is `{"error":"Invalid body"}`. `null` is one of those: TypeScript throws on it.
///
/// # Errors
/// That answer.
pub async fn json_body(request: Request) -> Result<Value, Failure> {
    match read_json_within(request, BODY_CAP).await {
        Ok(Value::Null) | Err(_) => Err(error_text(StatusCode::BAD_REQUEST, "Invalid body").into()),
        Ok(body) => Ok(body),
    }
}

/// `{ error, detail?, message? }` with the status of a refusal of `listings`. `message`: the sentence in both languages, for a client that has
/// no words of its own for this code.
pub fn refusal(refused: &Refusal, message: Option<Value>) -> Response {
    let mut body = Map::new();
    body.insert("error".to_owned(), refused.error.into());
    if let Some(detail) = refused.detail.as_deref().filter(|d| !d.is_empty()) {
        body.insert("detail".to_owned(), detail.into());
    }
    if let Some(message) = message {
        body.insert("message".to_owned(), message);
    }
    (status_of(refused.code), Json(body)).into_response()
}

/// `JOB_TEXT_REFUSAL[code]` for a code of the screen of a job's text.
#[must_use]
pub fn job_words(code: &str) -> Option<Value> {
    let code = JOB_TEXT_BLOCK_CODES
        .into_iter()
        .find(|known| known.as_str() == code)?;
    job_text_refusal(code).map(|words| json!({ "en": words.en, "vi": words.vi }))
}

// ── The route ──

pub fn routes() -> Router<Cx> {
    let door = Arc::new(Door::default());
    let for_post = door.clone();
    let get = async move |State(cx): State<Cx>, request: Request| {
        one_listing(cx, door.clone(), request, bare_500, |asked, _| async move {
            state(&asked).await
        })
        .await
    };
    let post = async move |State(cx): State<Cx>, request: Request| {
        let door = for_post.clone();
        one_listing(cx, door, request, bare_500, |asked, request| async move {
            change(&asked, request).await
        })
        .await
    };
    let route = exports().get(get).post(post).done();
    Router::new().route("/api/listings/{id}/status", route)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum OwnListingState {
    Pending,
    Held,
    Hidden,
    Off,
    Live,
    Sold,
}

fn private(answer: impl IntoResponse) -> Response {
    ([(header::CACHE_CONTROL, "private, no-store")], answer).into_response()
}

async fn state(asked: &Asked) -> Result<Response, Failure> {
    let not_found = || private(refused(404, OwnerCheckErrorCode::NotFound));
    // Whoever may not know gets the 404 of a listing that is not there: a listing that is hidden stays unknown to others.
    match asked.check().await? {
        OwnerCheck::Ok { .. } => {}
        OwnerCheck::Refused { status: 401, error } => return Ok(private(refused(401, error))),
        OwnerCheck::Refused { .. } => return Ok(not_found()),
    }
    let (db, scope, memo) = (&asked.cx.db, asked.scope()?, RequestMemo::new());
    let mut q = QueryBuilder::<Postgres>::new(
        r#"SELECT l.status, l.verified, l."identityHold", l."verificationNotes" FROM "Listing" l WHERE l.id = "#,
    );
    q.push_bind(&asked.id);
    asked.push_scope(&mut q, Some(&memo), true).await?;
    let row: Option<(String, bool, bool, Option<String>)> =
        q.build_query_as().fetch_optional(db).await?;
    let Some((status, verified, hold, notes)) = row else {
        return Ok(not_found());
    };
    let state = match status.as_str() {
        "hidden" => OwnListingState::Hidden,
        "sold" => OwnListingState::Sold,
        "active" if hold || notes.as_deref() == Some(LICENCE_HELD_NOTE) => OwnListingState::Held,
        "active" if !verified => OwnListingState::Pending,
        // The rule of the page itself, never a second copy of it.
        "active" => {
            let memo = ListingMemo::new(memo);
            let viewable = is_listing_viewable(db, scope, &memo, &asked.id).await;
            if viewable.map_err(Failure::other)? {
                OwnListingState::Live
            } else {
                OwnListingState::Off
            }
        }
        _ => OwnListingState::Off,
    };
    Ok(private(Json(json!({ "state": state }))))
}

/// `String(body[name] || '')`
pub(super) fn text_or_empty(body: &Value, name: &str) -> String {
    let value = body.get(name).filter(|value| truthy(Some(value)));
    value.map_or_else(String::new, |value| to_text(Some(value)))
}

async fn change(asked: &Asked, request: Request) -> Result<Response, Failure> {
    asked.owner().await?;
    let status = text_or_empty(&json_body(request).await?, "status");
    Ok(
        match set_status(&asked.cx, &asked.id, &status, None, None).await? {
            Ok(status) => Json(json!({ "ok": true, "status": status })).into_response(),
            Err(refused) => status_refusal(&refused),
        },
    )
}

/// A relist that was refused: by the identity gate, or for a reason the owner can read.
fn status_refusal(refused: &Refusal) -> Response {
    if let Some(code) = IdentityCode::parse(refused.error) {
        return (StatusCode::FORBIDDEN, Json(publish_blocked_json(code))).into_response();
    }
    let message = match refused.error {
        "licence_check_required" => Some(json!(LICENCE_CHECK_REQUIRED_COPY)),
        "review_seat_listing" => {
            Some(json!({ "en": REVIEW_SEAT_LISTING_EN, "vi": REVIEW_SEAT_LISTING_VI }))
        }
        code => job_words(code),
    };
    refusal(refused, message)
}

/// A body of [`BodyFault::Broken`] stands for no body at all; one that only this server cannot read changes nothing.
///
/// # Errors
/// 400 `invalid_body`.
pub(super) fn or_nothing(body: Result<Value, BodyFault>) -> Result<Value, Failure> {
    match body {
        Ok(body) if truthy(Some(&body)) => Ok(body),
        Ok(_) | Err(BodyFault::Broken) => Ok(json!({})),
        Err(_) => Err(error_text(StatusCode::BAD_REQUEST, "invalid_body").into()),
    }
}

#[cfg(test)]
#[path = "id_status_tests.rs"]
mod tests;
