//! `src/app/api/webhooks/[id]/route.ts`; unit `area:webhooks#1`, note `area-webhooks-1.md`.
//!
//! One webhook of the caller's shop: its secret, on or off, and its end. ⛔ Every refusal is the same 404, for a guest too, and it comes before
//! the body is read: whoever asks learns nothing about the ids of other shops.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{Path, Request, State, rejection::PathRejection},
    http::{HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_core::cx::{Cx, Error};
use eno_db::{Db, DbError, sqlx};
use eno_guard::{ApiError, JSON_BODY_CAP, Json, code, exports, read_json_within};
use eno_session::admin::Caller;
use serde_json::{Value, json};

use super::{
    keys::{Auth, caller, caller_with_shop},
    webhooks::finished,
};
use crate::{webhook_endpoints::Member, webhook_owner::owned_hook};

type Id = Result<Path<String>, PathRejection>;

const PATH: &str = "/api/webhooks/{id}";

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let one = async move |State(cx): State<Cx>, id: Id, request: Request| {
        let caller = caller(&cx, &auth, &request);
        let answer = answer(&cx.db, caller.as_ref(), id, request).await;
        finished(caller.as_ref(), answer)
    };
    let methods = exports().get(one.clone()).patch(one.clone()).delete(one);
    Router::new().route(PATH, methods.done())
}

/// [`routes`] for a login that may not read a secret: showing one stays with Next.
pub fn changes() -> Router<Cx> {
    let auth = Auth::default();
    let one = async move |State(cx): State<Cx>, id: Id, request: Request| {
        let caller = caller(&cx, &auth, &request);
        let answer = answer(&cx.db, caller.as_ref(), id, request).await;
        finished(caller.as_ref(), answer)
    };
    Router::new().route(PATH, exports().patch(one.clone()).delete(one).done())
}

async fn answer(
    db: &Db,
    caller: Option<&Caller>,
    id: Id,
    request: Request,
) -> Result<Response, Error> {
    // Postgres holds no NUL.
    let id = id.ok().map(|Path(id)| id).filter(|id| !id.contains('\0'));
    let who = caller_with_shop(db, caller).await?;
    let method = request.method().clone();
    let (Some(who), Some(id)) = (who, id) else {
        return Ok(not_found(&method));
    };
    match method {
        Method::PATCH | Method::DELETE if !is_own(db, who, &id).await? => Ok(not_found(&method)),
        Method::PATCH => switch(db, who, id, request).await,
        Method::DELETE => {
            let end = sqlx::query_scalar("SELECT public.own_webhook_end($1, $2, $3)");
            change(db, end.bind(who.id).bind(who.session).bind(id)).await?;
            Ok(Json(json!({ "ok": true })).into_response())
        }
        _ => match owned_hook(db, who.id, &id).await? {
            Some(hook) => {
                let hook = json!({ "webhook": { "id": hook.id, "secret": hook.secret } });
                Ok(kept_by_nobody(Json(hook).into_response()))
            }
            None => Ok(not_found(&method)),
        },
    }
}

fn not_found(method: &Method) -> Response {
    let refusal = ApiError::new(code!("not_found"), StatusCode::NOT_FOUND).into_response();
    match *method {
        Method::PATCH | Method::DELETE => refusal,
        _ => kept_by_nobody(refusal),
    }
}

/// Neither by a browser nor on the way.
fn kept_by_nobody(mut answer: Response) -> Response {
    let no_store = HeaderValue::from_static("no-store");
    answer.headers_mut().insert(header::CACHE_CONTROL, no_store);
    answer
}

async fn is_own(db: &Db, who: Member, id: &str) -> Result<bool, DbError> {
    let own = "SELECT EXISTS (SELECT 1 FROM public.own_webhooks($1, $2) w WHERE w.id = $3)";
    let own = sqlx::query_scalar(own).bind(who.id).bind(who.session);
    Ok(own.bind(id).fetch_one(db).await?)
}

async fn switch(db: &Db, who: Member, id: String, request: Request) -> Result<Response, Error> {
    let body = read_json_within(request, JSON_BODY_CAP).await.ok();
    let Some(enabled) = body.and_then(|body| body.get("enabled").and_then(Value::as_bool)) else {
        return Ok(ApiError::new(code!("invalid_input"), StatusCode::BAD_REQUEST).into_response());
    };
    let switch = sqlx::query_scalar("SELECT public.own_webhook_switch($1, $2, $3, $4)");
    let switch = switch.bind(who.id).bind(who.session).bind(id.clone());
    change(db, switch.bind(enabled)).await?;
    Ok(Json(json!({ "webhook": { "id": id, "enabled": enabled } })).into_response())
}

type Change = sqlx::query::QueryScalar<'static, sqlx::Postgres, bool, sqlx::postgres::PgArguments>;

/// A function of `scripts/rust-login-partner-writes.sql`. It goes on if the visitor leaves. An error if the webhook went away since it was
/// looked up, as in Prisma.
async fn change(db: &Db, change: Change) -> Result<(), Error> {
    let own = db.clone();
    let done = db.run_to_end(async move {
        let done = change.fetch_one(own.one_write()).await?;
        Ok::<_, DbError>(done)
    });
    if !done.await? {
        return Err(Error::Other("the webhook is gone".to_owned()));
    }
    Ok(())
}
