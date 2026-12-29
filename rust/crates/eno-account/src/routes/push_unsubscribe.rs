//! `src/app/api/push/unsubscribe/route.ts`; unit `area:push#1`, note `area-push-1.md`.
//!
//! A browser no longer wants notices. Only the caller's own row goes; an endpoint that is unknown or somebody else's is `ok` as well.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{Router, extract::Request, response::Response};
use eno_core::cx::Cx;
use eno_db::{Db, DbError};
use eno_session::admin::Own;

use super::push_subscribe::{Refusal, for_profile, read_body, text};

pub fn routes(to_next: fn() -> Response) -> Router<Cx> {
    for_profile("/api/push/unsubscribe", to_next, unsubscribe)
}

async fn unsubscribe(db: Db, me: Own, request: Request) -> Result<(), Refusal> {
    let body = read_body(request).await?;
    let Some(endpoint) = text(body.get("endpoint")).filter(|endpoint| !endpoint.is_empty()) else {
        return Ok(());
    };
    // It goes on if the visitor leaves.
    let own = db.clone();
    db.run_to_end(async move { remove(&own, me, &endpoint).await })
        .await?;
    Ok(())
}

async fn remove(db: &Db, me: Own, endpoint: &str) -> Result<(), DbError> {
    sqlx::query("SELECT public.own_browser_drop($1, $2, $3)")
        .bind(me.id)
        .bind(me.session)
        .bind(endpoint)
        .execute(db.one_write())
        .await?;
    Ok(())
}
