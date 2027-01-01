//! `src/app/api/account/delete/route.ts`; unit `area:account#1`, note `area-account-1.md`.
//!
//! A person deletes their own account. ⛔ It cannot be undone, so the order of the checks is the design: the page that asks, the session,
//! the typed word, the limit, and only then [`erase_account`]. No parameter names an account. The texts are sentences: the dialog shows
//! them to the person as they are.
//!
//! ⛔ Next answers this address until sign-in itself moves: before that the service's login may not write the record the law asks for
//! ([`eno_core::sign_in_record`]), and the sign-out of every deletion would be lost with nothing but a line in the log.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::{Arc, OnceLock};

use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderMap, HeaderName, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_base::site_legal::COMPANY;
use eno_core::{
    cx::{Cx, Error},
    sign_in_record::SignInRecord,
};
use eno_db::{BoxFuture, DbError, Window};
use eno_guard::{Json, bare_500, error_text, exports, read_json_within};
use eno_session::admin::{AppleClaims, Caller};
use serde_json::json;
use url::Url;
use uuid::Uuid;

use super::account::{Door, visitor_of};
use crate::account_erasure::{
    AppleEraseStatus, EraseActor, EraseOutcome, apple_status_after_erasure, erase_account,
};

const PATH: &str = "/api/account/delete";

/// As much of a body as Next hands over: a longer one confirms nothing.
const MAX_JSON: usize = 10 * 1024 * 1024;

/// What became of the account.
enum Done {
    Deleted(AppleEraseStatus),
    /// Reports are open, or the account is held: nothing was touched.
    UnderReview,
    NotFound,
}

/// The erasure itself. The tests stand in for it.
trait Erasure: Send + Sync + 'static {
    fn erase(
        &self,
        cx: Cx,
        person: Uuid,
        apple_linked: bool,
    ) -> BoxFuture<'static, Result<Done, Error>>;

    /// None unless the auth server itself says that the login is gone.
    fn after<'a>(
        &'a self,
        cx: &'a Cx,
        user: Uuid,
        claims: &'a AppleClaims,
    ) -> BoxFuture<'a, Option<AppleEraseStatus>>;
}

struct Live;

impl Erasure for Live {
    fn erase(
        &self,
        cx: Cx,
        person: Uuid,
        apple_linked: bool,
    ) -> BoxFuture<'static, Result<Done, Error>> {
        Box::pin(async move {
            let outcome = erase_account(&cx, person, EraseActor::Itself, apple_linked).await?;
            Ok(match outcome {
                EraseOutcome::Erased { apple, .. } => Done::Deleted(apple),
                EraseOutcome::UnderReview => Done::UnderReview,
                EraseOutcome::NotFound => Done::NotFound,
            })
        })
    }

    fn after<'a>(
        &'a self,
        cx: &'a Cx,
        user: Uuid,
        claims: &'a AppleClaims,
    ) -> BoxFuture<'a, Option<AppleEraseStatus>> {
        let email = claims.email.as_deref();
        Box::pin(apple_status_after_erasure(
            cx,
            user,
            claims.apple_linked,
            email,
        ))
    }
}

/// For all requests of the service.
struct Kept<E> {
    door: Door,
    record: OnceLock<Arc<SignInRecord>>,
    erasure: E,
}

pub fn routes() -> Router<Cx> {
    routes_with(Live)
}

fn routes_with(erasure: impl Erasure) -> Router<Cx> {
    let kept = Arc::new(Kept {
        door: Door::new(PATH),
        record: OnceLock::new(),
        erasure,
    });
    let post = async move |State(cx): State<Cx>, request: Request| kept.post(&cx, request).await;
    Router::new().route(PATH, exports().post(post).done())
}

impl<E: Erasure> Kept<E> {
    /// `POST /api/account/delete`
    async fn post(&self, cx: &Cx, request: Request) -> Response {
        // Before anybody is asked who this is.
        if from_another_site(request.headers()) {
            return error_text(StatusCode::FORBIDDEN, "Forbidden");
        }
        let Some(caller) = self.door.caller(cx, &request) else {
            return bare_500();
        };
        let new_record = || Arc::new(SignInRecord::new(cx.db.clone(), &cx.config));
        let record = Arc::clone(self.record.get_or_init(new_record));
        let caller = caller.with_record(Arc::clone(&record));
        let done = self.delete(cx, &caller, record, request).await;
        self.door.answer(&caller, done)
    }

    async fn delete(
        &self,
        cx: &Cx,
        caller: &Caller,
        record: Arc<SignInRecord>,
        request: Request,
    ) -> Result<Response, Error> {
        let Some(profile) = caller.profile().await? else {
            let again = self.repeated(cx, caller, request).await;
            return Ok(again.unwrap_or_else(unauthorized));
        };
        let visitor = visitor_of(&request);
        if !confirmed(request).await {
            return Ok(error_text(StatusCode::BAD_REQUEST, "Confirmation required"));
        }
        // After the typed word: a request without it must not use up one of the three.
        if !may_try(cx, &profile.id.to_string()).await {
            return Ok(too_many());
        }
        // Both are read while the account exists: a token about to end could not be refreshed after it.
        let apple = caller.apple_claims().await;
        let apple_linked = apple.is_some_and(|claims| claims.apple_linked);
        let session = caller.claims().await.map(|claims| claims.raw.clone());
        let erased = self.erasure.erase(cx.clone(), profile.id, apple_linked);
        // The sign-out is noted also for a person who has left the page meanwhile.
        let work = async move {
            let done = erased.await?;
            if let (Done::Deleted(_), Some(session)) = (&done, session) {
                record.note_sign_out(&session, visitor);
            }
            Ok::<_, Error>(done)
        };
        Ok(match cx.db.run_to_end(work).await? {
            Done::Deleted(apple) => deleted(apple),
            Done::UnderReview => under_review(),
            Done::NotFound => unauthorized(),
        })
    }

    /// `repeatAfterErasure`: a slow erasure can outlast a proxy. The person presses Delete again, the account is gone, and a 401 would say
    /// that a deletion that worked has failed. So it answers what the first request would have, on proof only: the typed word, a token that
    /// still verifies, no profile, the same limit, and the auth server's own word that the login is gone. It deletes nothing.
    async fn repeated(&self, cx: &Cx, caller: &Caller, request: Request) -> Option<Response> {
        if !confirmed(request).await {
            return None;
        }
        let claims = caller.apple_claims().await?;
        let id = Uuid::parse_str(&claims.id).ok()?;
        let profile: Result<Option<Uuid>, _> =
            sqlx::query_scalar(r#"SELECT id FROM "Profile" WHERE id = $1"#)
                .bind(id)
                .fetch_optional(&cx.db)
                .await;
        match profile {
            Ok(None) => {}
            Ok(Some(_)) => return None,
            Err(error) => {
                let error = DbError::from(error);
                tracing::error!(%error, path = PATH, "whether the account is gone could not be read");
                return None;
            }
        }
        if !may_try(cx, &claims.id).await {
            return Some(too_many());
        }
        let apple = self.erasure.after(cx, id, &claims).await?;
        tracing::info!(%id, apple = name(apple), "[account-delete] repeat request — already erased");
        Some(deleted(apple))
    }
}

/// Browsers keep the cookies of this site from other sites' requests already; this holds if one day they did not.
fn from_another_site(headers: &HeaderMap) -> bool {
    let (Some(origin), Some(host)) = (text(headers, header::ORIGIN), text(headers, header::HOST))
    else {
        return false;
    };
    Url::parse(&origin).map_or(true, |origin| host_of(&origin) != host)
}

/// `req.headers.get(name)`, one character for each byte. None for an empty one, too.
fn text(headers: &HeaderMap, name: HeaderName) -> Option<String> {
    let lines = headers.get_all(name).iter();
    let lines: Vec<String> = lines
        .map(|line| line.as_bytes().iter().copied().map(char::from).collect())
        .collect();
    Some(lines.join(", ")).filter(|text| !text.is_empty())
}

/// `new URL(…).host`: the port only where it is not the usual one.
fn host_of(url: &Url) -> String {
    let name = url.host_str().unwrap_or_default();
    url.port()
        .map_or_else(|| name.to_owned(), |port| format!("{name}:{port}"))
}

/// The person typed DELETE. What is no JSON confirms nothing.
async fn confirmed(request: Request) -> bool {
    let body = read_json_within(request, MAX_JSON).await;
    body.is_ok_and(|body| body.get("confirm").is_some_and(|word| word == "DELETE"))
}

/// Three an hour, none while the limiter is down: support deletes by hand until it is back.
async fn may_try(cx: &Cx, account: &str) -> bool {
    let hour = Window::hours(1);
    let gate = cx
        .db
        .rate_limit_strict("account-delete", account, 3, hour)
        .await;
    gate.success
}

const fn name(apple: AppleEraseStatus) -> &'static str {
    match apple {
        AppleEraseStatus::None => "none",
        AppleEraseStatus::Revoked => "revoked",
        AppleEraseStatus::Queued => "queued",
        AppleEraseStatus::Manual => "manual",
    }
}

/// For `queued` and `manual` the dialog ends with the notice about the Apple Account.
fn deleted(apple: AppleEraseStatus) -> Response {
    Json(json!({ "ok": true, "apple": name(apple) })).into_response()
}

fn under_review() -> Response {
    let message = format!(
        "Your account has open reports or an active review — contact {} to complete deletion.",
        COMPANY.email
    );
    let body = json!({ "error": "under_review", "message": message });
    (StatusCode::CONFLICT, Json(body)).into_response()
}

fn unauthorized() -> Response {
    error_text(StatusCode::UNAUTHORIZED, "Unauthorized")
}

fn too_many() -> Response {
    let text = "Too many attempts — try again later";
    error_text(StatusCode::TOO_MANY_REQUESTS, text)
}

#[cfg(test)]
#[path = "delete_tests.rs"]
pub(crate) mod tests;
