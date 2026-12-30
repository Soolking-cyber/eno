//! A signed-in seller takes a listing of their own shop off the site: `POST /api/listings/{id}/status` for `sold` and `hidden`,
//! `POST /api/listings/{id}/sold` for a sale to nobody on eno, `DELETE /api/listings/{id}`. By their live session
//! (`scripts/rust-login-own-listings.sql`), because the login of this service may not write a listing.
//!
//! Next answers the rest, and gets the whole request before anything is counted or written: putting a listing back on sale (identity, licence and
//! job texts are checked then), a sale to a buyer on eno (who is asked about it), a teacher's profile, and more than 2,000 changes of a shop an
//! hour. What follows a change is Next's too (`src/lib/core/listing-effects.ts`).
//!
//! The files `id_status.rs`, `id_sold.rs` and those of `/api/listings/{id}` have the routes of TypeScript whole, for a login that may write.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Extension, Router,
    extract::{Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use eno_base::{
    acting_account::{ACTING_ACCOUNT_HEADER, acting_account_mismatch},
    trade_loop::{PriceInput, normalize_sale_price},
};
use eno_core::cx::{Cx, Error};
use eno_db::{DbError, float15};
use eno_guard::{ClientIp, Json, bare_500, error_text, exports, read_json_within};
use eno_session::admin::Own;
use js_compat::text::{trim, utf16_truncate};
use serde_json::{Value, json};
use sqlx::{Postgres, postgres::PgArguments, query::QueryScalar};
use uuid::Uuid;

use super::{
    handle::{ByCaller, Who, with_cookies},
    id_sold::MAX_PLATFORM_LEN,
    id_status::{BODY_CAP, Failure, json_body, listing_id, or_nothing, status_of, text_or_empty},
};
use crate::{
    delete_hold_copy::{DELETE_HOLD_COPY, DeleteHoldReason},
    listing_owner::{OwnerCheck, check_listing_owner},
};

/// `to_next` hands the request on.
pub fn routes(to_next: fn() -> Response) -> Router<Cx> {
    let who = ByCaller::default();
    let route = |what: What| {
        let who = who.clone();
        async move |State(cx): State<Cx>,
                    Extension(ClientIp(ip)): Extension<ClientIp>,
                    request: Request| {
            let db = cx.db.clone();
            // To its end, as Next does when the visitor has gone.
            let done = db.run_to_end(async move {
                Ok::<_, DbError>(answer(&cx, &who, &ip, what, request, to_next).await)
            });
            done.await.unwrap_or_else(|error| {
                tracing::error!(%error, "a request about a listing got no answer");
                bare_500()
            })
        }
    };
    let status = exports().post(route(What::Status)).done();
    let sold = exports().post(route(What::Sold)).done();
    let whole = exports().delete(route(What::Delete)).done();
    Router::new()
        .route("/api/listings/{id}/status", status)
        .route("/api/listings/{id}/sold", sold)
        .route("/api/listings/{id}", whole)
}

#[derive(Clone, Copy)]
enum What {
    Status,
    Sold,
    Delete,
}

/// What a function of the database said, or that Next has to answer.
enum Done {
    Said(Response),
    ToNext,
}

async fn answer(
    cx: &Cx,
    who: &ByCaller,
    ip: &str,
    what: What,
    request: Request,
    to_next: fn() -> Response,
) -> Response {
    let Some(id) = listing_id(&request) else {
        return bare_500();
    };
    let headers = request.headers().clone();
    if who.ends_soon(cx, &headers, ip) {
        return to_next();
    }
    if let What::Delete = what
        && let Some(refused) = of_another_account(cx, who, &headers, ip).await
    {
        return refused;
    }
    let told = who.own(cx, &headers, ip).await;
    let done = match told.who {
        Ok(me) => take_down(cx, me, &id, what, request).await,
        Err(error) => Err(error.into()),
    };
    let answer = match done {
        Ok(Done::ToNext) => return to_next(),
        Ok(Done::Said(answer)) | Err(Failure::Answer(answer)) => answer,
        Err(Failure::Broke(error)) => {
            tracing::error!(%error, op = "route.unhandled", "a listing was not taken down");
            bare_500()
        }
    };
    with_cookies(told.cookies, answer)
}

/// ⛔ Asked first: the page waits before it sends a delete, and may belong to somebody else by then.
async fn of_another_account(
    cx: &Cx,
    who: &ByCaller,
    headers: &HeaderMap,
    ip: &str,
) -> Option<Response> {
    if !headers.contains_key(ACTING_ACCOUNT_HEADER) {
        return None;
    }
    let told = who.profile_id(cx, headers, ip).await;
    let caller = told.who.and_then(|id| Uuid::parse_str(&id).ok());
    let other = acting_account_mismatch(headers, caller);
    let refused = other.then(|| error_text(StatusCode::CONFLICT, "account_changed"));
    refused.map(|refused| with_cookies(told.cookies, refused))
}

async fn take_down(
    cx: &Cx,
    me: Option<Own>,
    id: &str,
    what: What,
    request: Request,
) -> Result<Done, Failure> {
    let owner = check_listing_owner(&cx.db, me.map(|me| me.id), id).await?;
    if let OwnerCheck::Refused { status, error } = owner {
        return Err(error_text(status_of(status), error.as_str()).into());
    }
    let signed_out = || error_text(StatusCode::UNAUTHORIZED, "auth_required");
    let me = me.ok_or_else(signed_out)?;
    let (asked, ok) = match what {
        What::Status => {
            let status = text_or_empty(&json_body(request).await?, "status");
            if !matches!(&*status, "sold" | "hidden") {
                return Ok(Done::ToNext);
            }
            let sql = "SELECT public.own_listing_down($1, $2, $3, $4)";
            let ok = json!({ "ok": true, "status": status });
            (by(sql, me, id).bind(status), ok)
        }
        What::Sold => {
            let body = or_nothing(read_json_within(request, BODY_CAP).await)?;
            let Some(sale) = Sale::of(&body)? else {
                return Ok(Done::ToNext);
            };
            let price = sqlx::query_scalar(r#"SELECT price FROM "Listing" WHERE id = $1"#);
            let price: Option<f64> = price.bind(id).fetch_optional(&cx.db).await?;
            // A figure nobody can mean counts as "did not say": it must not cost the seller the sale.
            let price = match normalize_sale_price(body.get("salePrice"), price.map(float15)) {
                PriceInput::Price(price) => Some(price),
                PriceInput::NotSaid | PriceInput::Invalid => None,
            };
            let sql = "SELECT public.own_listing_sold($1, $2, $3, $4, $5, $6)";
            let asked = by(sql, me, id).bind(sale.elsewhere).bind(sale.platform);
            // Nobody on eno was named, so nobody was asked whether they bought it.
            (asked.bind(price), json!({ "ok": true, "asked": false }))
        }
        What::Delete => {
            let sql = "SELECT public.own_listing_remove($1, $2, $3)";
            (by(sql, me, id), json!({ "ok": true }))
        }
    };
    let said: Option<String> = asked
        .fetch_one(cx.db.one_write())
        .await
        .map_err(DbError::from)?;
    let hidden = |reason| json!({ "ok": true, "deleted": false, "hidden": true, "reason": reason, "message": DELETE_HOLD_COPY.get(reason) });
    let body = match said.as_deref() {
        // The session ended since the auth server was asked.
        None => return Err(signed_out().into()),
        Some("ok" | "deleted") => ok,
        Some("account_suspended") => hidden(DeleteHoldReason::AccountSuspended),
        Some("account_held") => hidden(DeleteHoldReason::AccountHeld),
        Some("open_report") => hidden(DeleteHoldReason::OpenReport),
        // Gone already counts as deleted.
        Some("gone") if matches!(what, What::Delete) => return Ok(Done::Said(said_ok(&ok))),
        Some("gone") => return Err(error_text(StatusCode::NOT_FOUND, "not_found").into()),
        Some(code @ ("listing_unavailable" | "already_confirmed")) => {
            return Err(error_text(StatusCode::CONFLICT, code).into());
        }
        Some("teacher" | "many") => return Ok(Done::ToNext),
        Some(other) => {
            let error = format!("a listing was not taken down: {other}");
            return Err(Error::Other(error).into());
        }
    };
    cx.bridge.take_listing_notes(&cx.db).await;
    Ok(Done::Said(said_ok(&body)))
}

fn said_ok(body: &Value) -> Response {
    Json(body).into_response()
}

type Asked<'q> = QueryScalar<'q, Postgres, Option<String>, PgArguments>;

fn by<'q>(sql: &'static str, me: Own, id: &'q str) -> Asked<'q> {
    sqlx::query_scalar(sql)
        .bind(me.id)
        .bind(me.session)
        .bind(id)
}

/// A sale to nobody on eno.
#[derive(Debug, PartialEq, Eq)]
struct Sale {
    elsewhere: bool,
    /// The marketplace, in the seller's words.
    platform: Option<String>,
}

impl Sale {
    /// None: the body names a buyer.
    fn of(body: &Value) -> Result<Option<Self>, Failure> {
        let text = |name: &str| body.get(name).and_then(Value::as_str);
        let elsewhere = text("channel") == Some("external");
        if !elsewhere && text("buyerProfileId").is_some_and(|buyer| !buyer.is_empty()) {
            return Ok(None);
        }
        let platform = text("platform").filter(|_| elsewhere);
        let platform = platform.map(|platform| utf16_truncate(trim(platform), MAX_PLATFORM_LEN));
        let platform = platform.filter(|platform| !platform.is_empty());
        if platform.as_ref().is_some_and(|text| text.contains('\0')) {
            return Err(error_text(StatusCode::BAD_REQUEST, "invalid_body").into());
        }
        Ok(Some(Self {
            elsewhere,
            platform,
        }))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn a_sale_that_names_a_buyer_is_next_s() {
        let sale = |body: Value| Sale::of(&body).unwrap();
        let some = |elsewhere, platform: Option<&str>| {
            let platform = platform.map(str::to_owned);
            Some(Sale {
                elsewhere,
                platform,
            })
        };
        for buyer in ["00000000-0000-4000-8000-00000000bbbb", "x", " "] {
            assert_eq!(sale(json!({ "buyerProfileId": buyer })), None);
            let other = json!({ "buyerProfileId": buyer, "channel": "eno", "platform": "x" });
            assert_eq!(sale(other), None);
            let elsewhere = json!({ "buyerProfileId": buyer, "channel": "external" });
            assert_eq!(sale(elsewhere), some(true, None));
        }
        for nobody in [
            json!({}),
            json!([]),
            json!({ "buyerProfileId": "", "platform": "x" }),
            json!({ "buyerProfileId": 5 }),
        ] {
            assert_eq!(sale(nobody), some(false, None));
        }
        let long = "x".repeat(70);
        for (said, kept) in [
            (" Chợ Tốt ", Some("Chợ Tốt")),
            ("  ", None),
            (&long, Some(&long[..60])),
        ] {
            let body = json!({ "channel": "external", "platform": said });
            assert_eq!(sale(body), some(true, kept));
        }
        assert!(Sale::of(&json!({ "channel": "external", "platform": "a\0" })).is_err());
    }
}
