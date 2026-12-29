//! How an API key takes a listing of its shop off the site: `scripts/rust-login-partner-listings.sql`. What follows from it is Next's
//! (`src/lib/core/listing-effects.ts`).
#![warn(unused, clippy::all, clippy::todo)]

use axum::{http::StatusCode, response::Response};
use eno_core::cx::{Cx, Error};
use eno_db::{Db, DbError, RateLimit};
use eno_listings::{
    delete_hold_copy::DeleteHoldReason,
    listings::{DeleteResult, Refusal},
};
use eno_oauth::respond::PartnerReply;
use sqlx::{Postgres, query::QueryScalar};

use super::v1_listings::{Refusable, Takedown};

/// The core of the login of this service, which may not write a listing itself.
#[derive(Clone, Copy)]
pub(super) struct ByKey;

impl Takedown for ByKey {
    async fn set_status(&self, cx: &Cx, key: &str, id: &str, status: &str) -> Refusable<String> {
        let asked = sqlx::query_scalar("SELECT listing_down_by_key($1, $2, $3)")
            .bind(key)
            .bind(id)
            .bind(status);
        match &*done(cx, asked).await? {
            "ok" => {
                cx.bridge.take_listing_notes(&cx.db).await;
                Ok(Ok(status.to_owned()))
            }
            "gone" => Ok(Err(refusal(404, "not_found"))),
            "many" => Ok(Err(refusal(429, TOO_MANY))),
            other => Err(unexpected(other)),
        }
    }

    async fn delete(&self, cx: &Cx, key: &str, id: &str) -> Result<DeleteResult, Error> {
        let asked = sqlx::query_scalar("SELECT listing_remove_by_key($1, $2)")
            .bind(key)
            .bind(id);
        let result = match &*done(cx, asked).await? {
            "gone" => return Ok(DeleteResult::NotFound),
            "many" => return Ok(DeleteResult::Refused(refusal(429, TOO_MANY))),
            "deleted" => DeleteResult::Deleted,
            "account_suspended" => DeleteResult::Hidden(DeleteHoldReason::AccountSuspended),
            "account_held" => DeleteResult::Hidden(DeleteHoldReason::AccountHeld),
            "open_report" => DeleteResult::Hidden(DeleteHoldReason::OpenReport),
            other => return Err(unexpected(other)),
        };
        cx.bridge.take_listing_notes(&cx.db).await;
        Ok(result)
    }
}

const TOO_MANY: &str = "rate_limited";

fn refusal(code: u16, error: &'static str) -> Refusal {
    Refusal {
        code,
        error,
        detail: None,
    }
}

/// The answer to a shop that took down as many listings as `listing_may_fall` allows it in an hour.
pub(super) fn too_many(reply: &PartnerReply) -> Response {
    let rate = RateLimit {
        success: false,
        limit: 2000,
        remaining: 0,
        reset_sec: 3600,
        window_sec: 3600,
    };
    let message = "A shop can take down 2,000 listings an hour through the API. Try again later.";
    let status = StatusCode::TOO_MANY_REQUESTS;
    reply.error(status, TOO_MANY, message, Some(&rate))
}

type Asked<'q> = QueryScalar<'q, Postgres, String, sqlx::postgres::PgArguments>;

async fn done(cx: &Cx, asked: Asked<'_>) -> Result<String, Error> {
    let answer = asked.fetch_one(cx.db.one_write()).await;
    Ok(answer.map_err(DbError::from)?)
}

/// `teacher`: it became somebody's profile after [`is_profile`] had been asked. Nothing was changed.
fn unexpected(answer: &str) -> Error {
    Error::Other(format!("a listing was not taken down: {answer}"))
}

/// Whether a listing is a teacher's profile, which only Next takes down.
///
/// # Errors
/// The database.
pub async fn is_profile(db: &Db, id: &str) -> Result<bool, DbError> {
    if id.contains('\0') {
        return Ok(false);
    }
    let asked = sqlx::query_scalar("SELECT listing_is_profile($1)").bind(id);
    Ok(asked.fetch_one(db).await?)
}
