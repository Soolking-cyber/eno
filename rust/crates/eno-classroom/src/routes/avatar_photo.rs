//! `src/app/api/classroom/avatar/photo/route.ts`; unit `area:classroom#1`, note `area-classroom-1.md`.
//!
//! The 3D likeness of a teacher. Asking for one is closed, so `POST` refuses everybody (decision 57). ⛔ Taking one back is always open:
//! the class falls back to the photo at once, and a trigger of the database queues the likeness for deletion at Spatius.

#![warn(unused, clippy::all, clippy::todo)]

use axum::{Router, http::StatusCode, response::Response};
use eno_core::cx::Cx;
use eno_db::{DbError, DbTime, sqlx};
use eno_guard::{Limit, code, exports};
use eno_session::admin::Account;
use serde_json::json;

use super::me::{Asked, DAY, Door, Refusal, conflict, no_store, one_row, plain};
use crate::{
    audit::classroom_audit,
    constants::LIKENESS_REQUESTS_OPEN,
    guards::{Open, require_default_tutor, require_teacher},
    tutors::likeness_tutor,
};

/// Opened again, the asking has to be written here first.
const _: () = assert!(!LIKENESS_REQUESTS_OPEN);

const LIMIT: Limit = plain("classroom-photo", 10, DAY);

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/classroom/avatar/photo");
    let post = door.account(Some(&LIMIT), async |_: Asked<Account>| {
        Err(conflict(code!("look_invalid")).into())
    });
    let delete = door.account(None, take_back);
    Router::new().route(door.path, exports().post(post).delete(delete).done())
}

async fn take_back(asked: Asked<Account>) -> Result<Response, Refusal> {
    let (cx, me) = (asked.cx, asked.me.id);
    let teacher = require_teacher(&cx, me, Open::Any).await?;
    let tutor = match likeness_tutor(&cx.db, &teacher.id).await? {
        Some(tutor) => tutor,
        None => require_default_tutor(&cx.db, &teacher.id).await?,
    };
    let was = tutor.custom_status;
    if matches!(was.as_str(), "none" | "removed") {
        return Ok(no_store(StatusCode::OK, json!({ "customStatus": was })));
    }
    let now = DbTime::now();
    let write = cx.db.transaction(move |tx| {
        Box::pin(async move {
            let detail = json!({ "avatarId": tutor.id, "was": was });
            classroom_audit(tx, &me.to_string(), "classroom.photo.withdrawn", detail).await?;
            let custom = tutor.look == "custom";
            let done = sqlx::query(
                r#"UPDATE "ClassroomAvatar"
                      SET "customStatus" = 'removed', "photoWithdrawnAt" = $2, "updatedAt" = $2, "spatiusAvatarId" = NULL,
                          look = CASE WHEN $3 THEN 'photo' ELSE look END,
                          "libraryAvatarId" = CASE WHEN $3 THEN NULL ELSE "libraryAvatarId" END
                    WHERE id = $1"#,
            );
            let done = done.bind(tutor.id).bind(now).bind(custom);
            one_row(&done.execute(&mut **tx).await?)
        })
    });
    write.await.map_err(|error: DbError| Refusal::from(error))?;
    Ok(no_store(
        StatusCode::OK,
        json!({ "customStatus": "removed" }),
    ))
}
