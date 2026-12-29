//! `src/app/api/push/native-unsubscribe/route.ts`; unit `area:push#1`, note `area-push-1.md`.
//!
//! The app signs out. Only the caller's own row goes; a token that is unknown or somebody else's is `ok` as well.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{Router, extract::Request, response::Response};
use eno_core::cx::Cx;
use eno_db::{Db, DbError};
use eno_session::admin::Own;

use super::push_native_subscribe::token_of;
use super::push_subscribe::{Refusal, for_profile, read_body};

pub fn routes(to_next: fn() -> Response) -> Router<Cx> {
    for_profile("/api/push/native-unsubscribe", to_next, unsubscribe)
}

async fn unsubscribe(db: Db, me: Own, request: Request) -> Result<(), Refusal> {
    let Some(token) = token_of(&read_body(request).await?) else {
        return Ok(());
    };
    // It goes on if the visitor leaves.
    let own = db.clone();
    db.run_to_end(async move { remove(&own, me, &token).await })
        .await?;
    Ok(())
}

async fn remove(db: &Db, me: Own, token: &str) -> Result<(), DbError> {
    sqlx::query("SELECT public.own_device_drop($1, $2, $3)")
        .bind(me.id)
        .bind(me.session)
        .bind(token)
        .execute(db.one_write())
        .await?;
    Ok(())
}
