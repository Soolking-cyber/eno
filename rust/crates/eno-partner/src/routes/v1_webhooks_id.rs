//! `src/app/api/v1/webhooks/[id]/route.ts`; unit `area:v1#2`, note `area-v1-2.md`.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Extension, Router,
    extract::{Path, rejection::PathRejection},
    http::{HeaderMap, StatusCode},
    response::Response,
};
use eno_core::cx::Cx;
use eno_db::{Db, DbError, sqlx};
use eno_guard::{ClientIp, exports};
use eno_oauth::{
    auth::resolve_api_key,
    respond::{PartnerApi, or_500},
};
use serde_json::json;

pub fn routes() -> Router<Cx> {
    Router::new().route("/api/v1/webhooks/{id}", exports().delete(remove).done())
}

/// Ends a webhook of the caller's shop. Another shop's is "not found".
async fn remove(
    PartnerApi { grants, reply }: PartnerApi,
    Extension(ip): Extension<ClientIp>,
    id: Result<Path<String>, PathRejection>,
    headers: HeaderMap,
) -> Response {
    let asked = resolve_api_key(&grants, &headers, &ip, Some("listings:write"), None).await;
    let (auth, rate) = match asked {
        Ok(caller) => caller,
        Err(refusal) => return reply.refused(&refusal),
    };
    // Postgres holds no NUL, and an address that is no text names nothing.
    let id = id.ok().map(|Path(id)| id).filter(|id| !id.contains('\0'));
    let removed = match id {
        Some(id) => delete(&grants.db, id, auth.key_id.clone()).await,
        None => Ok(false),
    };
    let answer = removed.map(|removed| {
        if removed {
            reply.ok(&json!({ "ok": true }), Some(&rate), StatusCode::OK)
        } else {
            let status = StatusCode::NOT_FOUND;
            reply.error(status, "not_found", "Webhook not found.", Some(&rate))
        }
    });
    or_500(answer, "v1.webhooks.delete")
}

/// By a function of `scripts/rust-login-partner-writes.sql`, which finds the shop by the key.
async fn delete(db: &Db, id: String, key: String) -> Result<bool, DbError> {
    let own = db.clone();
    // It goes on if the partner hangs up.
    db.run_to_end(async move {
        let end = sqlx::query_scalar("SELECT public.webhook_end_by_key($1, $2)");
        Ok(end.bind(key).bind(id).fetch_one(own.one_write()).await?)
    })
    .await
}
