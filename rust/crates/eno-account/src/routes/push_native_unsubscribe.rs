//! `src/app/api/push/native-unsubscribe/route.ts`; unit `area:push#1`, note `area-push-1.md`.
//!
//! The app signs out. Only the caller's own row goes; a token that is unknown or somebody else's is `ok` as well.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{Router, extract::Request};
use eno_core::cx::Cx;
use eno_db::{Db, DbError};
use uuid::Uuid;

use super::push_native_subscribe::token_of;
use super::push_subscribe::{Refusal, for_profile, read_body};

pub fn routes() -> Router<Cx> {
    for_profile("/api/push/native-unsubscribe", unsubscribe)
}

async fn unsubscribe(db: Db, me: Uuid, request: Request) -> Result<(), Refusal> {
    let Some(token) = token_of(&read_body(request).await?) else {
        return Ok(());
    };
    // It goes on if the visitor leaves.
    let own = db.clone();
    db.run_to_end(async move { remove(&own, me, &token).await })
        .await?;
    Ok(())
}

async fn remove(db: &Db, me: Uuid, token: &str) -> Result<(), DbError> {
    sqlx::query(r#"DELETE FROM "NativePushToken" WHERE "profileId" = $1 AND token = $2"#)
        .bind(me)
        .bind(token)
        .execute(db.one_write())
        .await?;
    Ok(())
}
