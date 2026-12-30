//! `src/app/api/handle/check/route.ts`; unit `area:handle#1`, note `area-handle-1.md`.
//!
//! `GET ?h=&target=`: the live availability check of the handle editor.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Extension, Router,
    extract::{RawQuery, State},
    http::HeaderMap,
    response::{IntoResponse, Response},
};
use eno_base::handle_format::{HandleError, validate_handle};
use eno_core::{cx::Cx, handle::subdomain_key_holders};
use eno_db::{Db, DbError, sqlx};
use eno_guard::{ApiError, ClientIp, Json, Limit, only_get};
use js_compat::{
    text::{to_lower_case, trim},
    url::Query,
};
use serde::Serialize;

use super::handle::{ByCaller, Who, limited, thrown, with_cookies};

/// Fails open: a public-identifier lookup.
const PER_CALLER: Limit = Limit {
    bucket: "handle-check",
    max: 60,
    window_sec: 60,
    strict: false,
};

/// `to_next` hands the request on.
pub fn routes(to_next: fn() -> Response) -> Router<Cx> {
    routes_for(ByCaller::default(), to_next)
}

pub(super) fn routes_for<W: Who>(who: W, to_next: fn() -> Response) -> Router<Cx> {
    let get = move |State(cx): State<Cx>,
                    Extension(ClientIp(ip)): Extension<ClientIp>,
                    RawQuery(query): RawQuery,
                    headers: HeaderMap| {
        let who = who.clone();
        async move {
            if who.ends_soon(&cx, &headers, &ip) {
                return to_next();
            }
            let told = who.profile_id(&cx, &headers, &ip).await;
            let answer = match told.who.filter(|id| !id.is_empty()) {
                Some(user) => check(&cx, &user, query.as_deref())
                    .await
                    .unwrap_or_else(IntoResponse::into_response),
                None => ApiError::auth_required().into_response(),
            };
            with_cookies(told.cookies, answer)
        }
    };
    Router::new().route("/api/handle/check", only_get(get))
}

#[derive(Serialize)]
struct Check {
    handle: String,
    valid: bool,
    available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<&'static str>,
}

async fn check(cx: &Cx, user: &str, query: Option<&str>) -> Result<Response, ApiError> {
    limited(cx, &PER_CALLER, user).await?;
    // The `?` is put back because `URLSearchParams` drops one, and the URL's own is already gone.
    let p = Query::parse(&format!("?{}", query.unwrap_or_default()));
    let lowered = to_lower_case(trim(p.get("h").unwrap_or_default()));
    let h = lowered.strip_prefix('@').unwrap_or(&lowered).to_owned();
    let answer = |handle, valid, available, reason| {
        Json(Check {
            handle,
            valid,
            available,
            reason,
        })
        .into_response()
    };
    if let Err(error) = validate_handle(&h) {
        let reason = match error {
            HandleError::Reserved => "reserved",
            _ => "invalid",
        };
        return Ok(answer(h, false, false, Some(reason)));
    }
    // Every holder of the subdomain key, not only of `h`.
    let target = p.get("target");
    let rows = subdomain_key_holders(&cx.db, &h).await.map_err(thrown)?;
    // "Mine" is the row a claim would free: the one of the editor's own target.
    let mut mine = true;
    for (_, profile, seller) in rows {
        if target != Some("seller") && profile.as_deref() == Some(user) {
            continue;
        }
        mine = match seller {
            Some(seller) if target != Some("profile") => {
                owns(&cx.db, &seller, user).await.map_err(thrown)?
            }
            _ => false,
        };
        if !mine {
            break;
        }
    }
    Ok(answer(h, true, mine, (!mine).then_some("taken")))
}

async fn owns(db: &Db, seller: &str, user: &str) -> Result<bool, DbError> {
    Ok(sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM "Seller" WHERE "id" = $1 AND "ownerId" = $2::uuid)"#,
    )
    .bind(seller)
    .bind(user)
    .fetch_one(db)
    .await?)
}
