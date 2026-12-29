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
use eno_guard::{ApiError, Json, code, exports, read_json_within};
use eno_session::admin::Caller;
use serde_json::{Value, json};

use super::{
    keys::{Auth, caller},
    v1_shop::BODY_CAP,
    webhooks::{caller_shop, finished},
};
use crate::webhook_owner::{OwnedHook, owned_hook};

type Id = Result<Path<String>, PathRejection>;

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let one = async move |State(cx): State<Cx>, id: Id, request: Request| {
        let caller = caller(&cx, &auth, &request);
        let answer = answer(&cx.db, caller.as_ref(), id, request).await;
        finished(caller.as_ref(), answer)
    };
    let methods = exports().get(one.clone()).patch(one.clone()).delete(one);
    Router::new().route("/api/webhooks/{id}", methods.done())
}

async fn answer(
    db: &Db,
    caller: Option<&Caller>,
    id: Id,
    request: Request,
) -> Result<Response, Error> {
    let hook = match (caller_shop(db, caller).await?, id) {
        (Some(shop), Ok(Path(id))) => owned_hook(db, &shop, &id).await?,
        _ => None,
    };
    match *request.method() {
        Method::PATCH => switch(db, hook, request).await,
        Method::DELETE => remove(db, hook).await,
        _ => Ok(secret(hook)),
    }
}

fn not_found() -> Response {
    ApiError::new(code!("not_found"), StatusCode::NOT_FOUND).into_response()
}

/// Never kept by a browser or on the way.
fn secret(hook: Option<OwnedHook>) -> Response {
    let mut answer = hook.map_or_else(not_found, |hook| {
        Json(json!({ "webhook": { "id": hook.id, "secret": hook.secret } })).into_response()
    });
    let no_store = HeaderValue::from_static("no-store");
    answer.headers_mut().insert(header::CACHE_CONTROL, no_store);
    answer
}

async fn switch(db: &Db, hook: Option<OwnedHook>, request: Request) -> Result<Response, Error> {
    let Some(OwnedHook { id, .. }) = hook else {
        return Ok(not_found());
    };
    let body = read_json_within(request, BODY_CAP).await.ok();
    let Some(enabled) = body.and_then(|body| body.get("enabled").and_then(Value::as_bool)) else {
        return Ok(ApiError::new(code!("invalid_input"), StatusCode::BAD_REQUEST).into_response());
    };
    let answer = json!({ "webhook": { "id": id, "enabled": enabled } });
    // Switched on again, it starts without its old failures.
    let sql = r#"UPDATE "WebhookEndpoint" SET enabled = $2, "failureCount" = CASE WHEN $2 THEN 0 ELSE "failureCount" END,
        "lastError" = CASE WHEN $2 THEN NULL ELSE "lastError" END WHERE id = $1"#;
    write(db, sqlx::query(sql).bind(id).bind(enabled)).await?;
    Ok(Json(answer).into_response())
}

async fn remove(db: &Db, hook: Option<OwnedHook>) -> Result<Response, Error> {
    let Some(OwnedHook { id, .. }) = hook else {
        return Ok(not_found());
    };
    let sql = r#"DELETE FROM "WebhookEndpoint" WHERE id = $1"#;
    write(db, sqlx::query(sql).bind(id)).await?;
    Ok(Json(json!({ "ok": true })).into_response())
}

type Query = sqlx::query::Query<'static, sqlx::Postgres, sqlx::postgres::PgArguments>;

/// It goes on if the visitor leaves. An error if the webhook went away since it was looked up, as in Prisma.
async fn write(db: &Db, query: Query) -> Result<(), Error> {
    let own = db.clone();
    let done = db.run_to_end(async move {
        let done = query.execute(own.one_write()).await?;
        Ok::<_, DbError>(done.rows_affected())
    });
    if done.await? == 0 {
        return Err(Error::Other("the webhook is gone".to_owned()));
    }
    Ok(())
}
