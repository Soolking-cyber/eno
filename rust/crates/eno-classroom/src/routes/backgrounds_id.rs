//! `src/app/api/classroom/backgrounds/[id]/route.ts`; unit `area:classroom#1`, note `area-classroom-1.md`.
//!
//! A teacher removes a room of their own: the row and its picture are deleted. ⛔ One that an admin took down stays, for the record.

#![warn(unused, clippy::all, clippy::todo)]

use axum::{Router, http::StatusCode, response::Response};
use eno_core::cx::Cx;
use eno_db::{DbError, sqlx};
use eno_guard::{code, exports};
use eno_session::admin::Account;
use serde_json::json;

use super::me::{Asked, Door, Refusal, no_store, not_found};
use crate::guards::{Open, require_teacher};

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/classroom/backgrounds/{id}");
    let delete = door.account(None, remove);
    Router::new().route(door.path, exports().delete(delete).done())
}

async fn remove(mut asked: Asked<Account>) -> Result<Response, Refusal> {
    let teacher = require_teacher(&asked.cx, asked.me.id, Open::Any).await?;
    let unknown = not_found(code!("background_not_found"));
    let id = asked.param().await.ok_or(unknown)?;
    let db = asked.cx.db.clone();
    let gone = db.run_to_end(async move {
        let gone = sqlx::query(
            r#"DELETE FROM "ClassroomBackground" WHERE id = $1 AND "teacherProfileId" = $2 AND status = 'ok'"#,
        );
        let gone = gone.bind(id).bind(teacher.id);
        Ok::<_, DbError>(gone.execute(asked.cx.db.one_write()).await?.rows_affected())
    });
    if gone.await? == 0 {
        return Err(unknown.into());
    }
    Ok(no_store(StatusCode::OK, json!({ "ok": true })))
}
