//! Which removals of a listing by an API key are answered here, and which are handed on to Next ([`crate::to_next`]): before the key is
//! counted, because Next counts it too.

use axum::{
    body::Body,
    extract::{Path, Request, State, rejection::PathRejection},
    http::Method,
    middleware::Next,
    response::Response,
};
use eno_db::Db;
use eno_oauth::auth::carries_api_key;
use eno_partner::routes::listing_down::is_profile;
use serde_json::Value;

use crate::{
    mcp_split::small,
    to_next::{hand_over, to_next},
};

type Id = Result<Path<String>, PathRejection>;

/// DELETE: all but teachers' profiles. Everything else passes.
pub(crate) async fn removals(
    State(db): State<Db>,
    id: Id,
    request: Request,
    next: Next,
) -> Response {
    let removal = request.method() == Method::DELETE;
    if removal && carries_api_key(request.headers()) && next_s(&db, id).await {
        return hand_over(request).await;
    }
    next.run(request).await
}

/// POST: `sold` and `hidden`, but for teachers' profiles. Putting a listing back on sale asks for papers and identity, and is Next's, as is a
/// body that says something else, or nothing that can be read here.
pub(crate) async fn takedowns(
    State(db): State<Db>,
    id: Id,
    request: Request,
    next: Next,
) -> Response {
    if request.method() != Method::POST {
        return next.run(request).await;
    }
    let (parts, body) = request.into_parts();
    let body = match small(body).await {
        Ok(body) => body,
        Err(error) => {
            tracing::warn!(%error, "a request to the partner API ended early");
            return eno_guard::bare_500();
        }
    };
    if carries_api_key(&parts.headers) {
        let down = body.as_deref().is_some_and(is_takedown);
        if !down || next_s(&db, id).await {
            return to_next();
        }
    }
    // Without a key the answer is a refusal, whatever the body says.
    let body = body.map_or_else(Body::empty, Body::from);
    next.run(Request::from_parts(parts, body)).await
}

fn is_takedown(body: &[u8]) -> bool {
    let body = js_compat::json::parse_bytes(body).ok();
    let status = body.as_ref().and_then(|body| body.get("status"));
    matches!(status.and_then(Value::as_str), Some("sold" | "hidden"))
}

/// A profile is Next's. So is everything while the database does not say.
async fn next_s(db: &Db, id: Id) -> bool {
    let Ok(Path(id)) = id else {
        return false;
    };
    is_profile(db, &id).await.unwrap_or_else(|error| {
        tracing::warn!(%error, "a removal is handed on to Next");
        true
    })
}

#[cfg(test)]
#[path = "down_split_tests.rs"]
mod tests;
