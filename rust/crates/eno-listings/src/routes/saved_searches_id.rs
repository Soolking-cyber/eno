//! `src/app/api/saved-searches/[id]/route.ts`; unit `area:saved-searches#1`, note `area-saved-searches-1.md`.
//!
//! Removing a saved search and turning its alerts on or off. Both name the caller in the statement, so an id of somebody else and an id
//! nobody has answer the same: `{"ok":false}`.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{Path, Request, State, rejection::PathRejection},
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_db::{Db, DbError};
use eno_guard::{ApiError, Json, code, exports};
use eno_session::admin::{Caller, Own};
use serde_json::{Value, json};

use super::saved_searches::{
    Asked, Auth, Failure, body_of, caller, ends_soon, finished, signed_in,
};

/// `to_next` hands the request on.
pub fn routes(to_next: fn() -> Response) -> Router<Cx> {
    let auth = Auth::default();
    let for_patch = auth.clone();
    let delete = async move |State(cx): State<Cx>,
                             id: Result<Path<String>, PathRejection>,
                             request: Request| {
        let caller = caller(&cx, &auth, &request);
        if ends_soon(caller.as_ref()) {
            return to_next();
        }
        let asked = Asked::of(&request);
        let id = known(id);
        let answer = remove(&cx.db, caller.as_ref(), id).await;
        finished(caller.as_ref(), &asked, answer)
    };
    let patch = async move |State(cx): State<Cx>,
                            id: Result<Path<String>, PathRejection>,
                            request: Request| {
        let caller = caller(&cx, &for_patch, &request);
        if ends_soon(caller.as_ref()) {
            return to_next();
        }
        let asked = Asked::of(&request);
        let id = known(id);
        let answer = set_notify(&cx.db, caller.as_ref(), id, request).await;
        finished(caller.as_ref(), &asked, answer)
    };
    let route = exports().delete(delete).patch(patch).done();
    Router::new().route("/api/saved-searches/{id}", route)
}

fn done(found: bool) -> Response {
    Json(json!({ "ok": found })).into_response()
}

/// The id in the address. None where it is no text, and with a NUL (DECISIONS-2 27): no row has such an id.
fn known(id: Result<Path<String>, PathRejection>) -> Option<String> {
    let id = id.ok().map(|Path(id)| id);
    id.filter(|id| !id.contains('\0'))
}

async fn remove(db: &Db, caller: Option<&Caller>, id: Option<String>) -> Result<Response, Failure> {
    let me = signed_in(caller).await?;
    let Some(id) = id else {
        return Ok(done(false));
    };
    // It goes on if the visitor leaves.
    let own = db.clone();
    let found = db.run_to_end(async move { delete_row(&own, me, &id).await });
    Ok(done(found.await?))
}

async fn delete_row(db: &Db, me: Own, id: &str) -> Result<bool, DbError> {
    let gone = sqlx::query_scalar("SELECT public.own_search_drop($1, $2, $3)");
    let gone = gone.bind(me.id).bind(me.session).bind(id);
    Ok(gone.fetch_one(db.one_write()).await?)
}

/// The last alert's time stays: turning alerts on again brings what was listed meanwhile.
async fn set_notify(
    db: &Db,
    caller: Option<&Caller>,
    id: Option<String>,
    request: Request,
) -> Result<Response, Failure> {
    let me = signed_in(caller).await?;
    let body = body_of(request).await?;
    let Some(notify) = body.get("notify").and_then(Value::as_bool) else {
        return Err(ApiError::new(code!("invalid"), axum::http::StatusCode::BAD_REQUEST).into());
    };
    let Some(id) = id else {
        return Ok(done(false));
    };
    let own = db.clone();
    let found = db.run_to_end(async move { write_notify(&own, me, &id, notify).await });
    Ok(done(found.await?))
}

async fn write_notify(db: &Db, me: Own, id: &str, notify: bool) -> Result<bool, DbError> {
    let written = sqlx::query_scalar("SELECT public.own_search_notify($1, $2, $3, $4)");
    let written = written.bind(me.id).bind(me.session).bind(id).bind(notify);
    Ok(written.fetch_one(db.one_write()).await?)
}
