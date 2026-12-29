//! `src/app/api/push/native-subscribe/route.ts`; unit `area:push#1`, note `area-push-1.md`.
//!
//! The app says where its notices go. A token belongs to one account: the device that registers again takes it to the account it is signed in
//! with now.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{Router, extract::Request, http::StatusCode, response::Response};
use eno_core::cx::Cx;
use eno_db::{Db, DbError, cuid};
use eno_guard::{ApiError, code};
use eno_session::admin::Own;
use js_compat::text::trim;
use serde_json::Value;

use super::push_subscribe::{Refusal, for_profile, read_body, text};

pub fn routes(to_next: fn() -> Response) -> Router<Cx> {
    for_profile("/api/push/native-subscribe", to_next, subscribe)
}

async fn subscribe(db: Db, me: Own, request: Request) -> Result<(), Refusal> {
    let body = read_body(request).await?;
    let (Some(token), Some(platform)) = (token_of(&body), platform_of(&body)) else {
        return Err(ApiError::new(code!("invalid_token"), StatusCode::BAD_REQUEST).into());
    };
    // It goes on if the visitor leaves.
    let own = db.clone();
    db.run_to_end(async move { save(&own, me, &token, platform).await })
        .await?;
    Ok(())
}

pub(super) fn token_of(body: &Value) -> Option<String> {
    let token = text(body.get("token"))?;
    Some(trim(&token).to_owned()).filter(|token| !token.is_empty())
}

fn platform_of(body: &Value) -> Option<&'static str> {
    let platform = body.get("platform")?.as_str()?;
    ["ios", "android"]
        .into_iter()
        .find(|known| *known == platform)
}

async fn save(db: &Db, me: Own, token: &str, platform: &str) -> Result<(), DbError> {
    sqlx::query("SELECT public.own_device_save($1, $2, $3, $4, $5)")
        .bind(me.id)
        .bind(me.session)
        .bind(cuid())
        .bind(token)
        .bind(platform)
        .execute(db.one_write())
        .await?;
    Ok(())
}
