//! `src/app/api/admin/users/[id]/route.ts`; unit `area:admin-users#1`, note `area-admin-users-1.md`.
//!
//! One account: `GET` is everything the site knows about it, `POST {action, reason, …}` the two acts that only an admin has here. A move on
//! the enforcement ladder is `/api/admin/enforcement`, a message `/api/admin/message`.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{Path, Request, State, rejection::PathRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_account::{
    account_erasure::{EraseActor, EraseOutcome, erase_account},
    admin_users::{RevokeCode, account_id, get_admin_user_detail, revoke_identity},
};
use eno_core::cx::{Cx, Error};
use eno_db::{Db, DbTime};
use eno_guard::{Json, error_text, exports, read_json_within};
use eno_session::admin::AdminEmails;
use js_compat::{
    text::{is_space, to_lower_case, trim, utf16_truncate},
    value,
};
use serde_json::{Value, json};
use uuid::Uuid;

use super::users::{Auth, admins_only, unhandled};

const PATH: &str = "/api/admin/users/{id}";
/// As much of a body as Next hands over: a longer one is no JSON.
const MAX_BODY: usize = 10 * 1024 * 1024;
/// In UTF-16 units, as `slice` counts.
const REASON_MAX: usize = 120;

type Id = Result<Path<String>, PathRejection>;

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let of_get = auth.clone();
    let get = async move |State(cx): State<Cx>, id: Id, request: Request| {
        let own = cx.clone();
        let show = async move |_, _| show(&own.db, &text_of(id)).await;
        admins_only(&cx, &of_get, PATH, request, show).await
    };
    let post = async move |State(cx): State<Cx>, id: Id, request: Request| {
        let own = cx.clone();
        let post = async move |admin, request| post(own, admin, text_of(id), request).await;
        admins_only(&cx, &auth, PATH, request, post).await
    };
    Router::new().route(PATH, exports().get(get).post(post).done())
}

/// A broken `%` escape is no id.
fn text_of(id: Id) -> String {
    id.map(|Path(id)| id).unwrap_or_default()
}

fn refuse(status: StatusCode, code: &'static str) -> Response {
    error_text(status, code)
}

fn not_found() -> Response {
    refuse(StatusCode::NOT_FOUND, "not_found")
}

fn invalid_body() -> Response {
    refuse(StatusCode::BAD_REQUEST, "invalid_body")
}

async fn show(db: &Db, id: &str) -> Response {
    match get_admin_user_detail(db, id).await {
        Ok(Some(detail)) => Json(detail).into_response(),
        Ok(None) => not_found(),
        Err(error) => unhandled(PATH, &error),
    }
}

async fn post(cx: Cx, admin: String, id: String, request: Request) -> Response {
    let Some(profile) = account_id(&id) else {
        return not_found();
    };
    let Ok(body) = read_json_within(request, MAX_BODY).await else {
        return invalid_body();
    };
    // An admin who leaves now has still decided.
    let own = cx.clone();
    let done = cx
        .db
        .run_to_end(async move { act(&own, admin, profile, &body).await });
    match done.await {
        Ok(answer) => answer,
        // A NUL in the reason, which the audit row cannot hold: nothing was written.
        Err(Error::Db(error)) if error.sqlstate().as_deref() == Some("22P05") => invalid_body(),
        Err(error) => unhandled(PATH, &error),
    }
}

/// `String(value ?? '')`
fn word(body: &Value, name: &str) -> String {
    let value = body.get(name).filter(|value| !value.is_null());
    value.map_or_else(String::new, |value| value::to_text(Some(value)))
}

fn without_spaces(text: &str) -> String {
    text.chars().filter(|c| !is_space(*c)).collect()
}

async fn act(cx: &Cx, admin: String, profile: Uuid, body: &Value) -> Result<Response, Error> {
    let reason = utf16_truncate(trim(&word(body, "reason")), REASON_MAX);
    let act = word(body, "action");
    if !matches!(act.as_str(), "revoke-identity" | "erase") {
        return Ok(refuse(StatusCode::BAD_REQUEST, "unknown_action"));
    }
    // The person cannot appeal against either without one, and the audit row carries it.
    if reason.is_empty() {
        return Ok(refuse(StatusCode::BAD_REQUEST, "reason_required"));
    }
    if act == "erase" {
        return erase(cx, admin, profile, reason, &word(body, "confirmEmail")).await;
    }
    let done = revoke_identity(cx, profile, &admin, &reason, DbTime::now()).await?;
    Ok(match done {
        Ok(status) => Json(json!({ "ok": true, "status": status.as_str() })).into_response(),
        Err(RevokeCode::NotFound) => not_found(),
        Err(code) => refuse(StatusCode::CONFLICT, code.as_str()),
    })
}

/// ⛔ There is no way back. The danger is the wrong account, so the admin types its address again, or its number where it has no address, and
/// an admin's account is never erased from here.
async fn erase(
    cx: &Cx,
    admin: String,
    profile: Uuid,
    reason: String,
    typed: &str,
) -> Result<Response, Error> {
    let Some(detail) = get_admin_user_detail(&cx.db, &profile.to_string()).await? else {
        return Ok(not_found());
    };
    let email = to_lower_case(detail.profile.email.as_deref().unwrap_or_default());
    let phone = without_spaces(detail.profile.phone.as_deref().unwrap_or_default());
    let typed = without_spaces(&to_lower_case(trim(typed)));
    if typed.is_empty() || (typed != email && typed != phone) {
        return Ok(refuse(StatusCode::BAD_REQUEST, "confirmation_mismatch"));
    }
    if AdminEmails::from_config(&cx.config).contains(Some(&email)) {
        return Ok(refuse(StatusCode::CONFLICT, "cannot_erase_admin"));
    }
    let actor = EraseActor::Admin {
        email: admin,
        reason,
    };
    Ok(match erase_account(cx, profile, actor, false).await? {
        // What became of the Sign in with Apple is shown: for `queued` and `manual` the reply must tell the person to remove eno there.
        EraseOutcome::Erased { purge, apple } => {
            Json(json!({ "ok": true, "purge": purge, "apple": apple })).into_response()
        }
        EraseOutcome::NotFound => not_found(),
        EraseOutcome::UnderReview => refuse(StatusCode::CONFLICT, "under_review"),
    })
}
