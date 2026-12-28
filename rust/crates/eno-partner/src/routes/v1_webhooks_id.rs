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
        Some(id) => delete(&grants.db, &id, &auth.seller_id).await,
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

async fn delete(db: &Db, id: &str, shop: &str) -> Result<bool, DbError> {
    let (own, id, shop) = (db.clone(), id.to_owned(), shop.to_owned());
    // It goes on if the partner hangs up.
    db.run_to_end(async move {
        let done =
            sqlx::query(r#"DELETE FROM "WebhookEndpoint" WHERE id = $1 AND "sellerId" = $2"#)
                .bind(id)
                .bind(shop)
                .execute(own.one_write())
                .await?;
        Ok(done.rows_affected() > 0)
    })
    .await
}
