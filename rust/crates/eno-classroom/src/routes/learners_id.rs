//! `src/app/api/classroom/learners/[id]/route.ts`; unit `area:classroom#1`, note `area-classroom-1.md`.
//!
//! What an account holder may do with a learner of theirs: leave one class, withdraw the consents, or delete the learner with everything.
//! ⛔ No switch of the classroom closes this: a consent can always be taken back.

#![warn(unused, clippy::all, clippy::todo)]

use axum::{Router, http::StatusCode, response::Response};
use eno_core::cx::Cx;
use eno_db::{Db, DbError, DbTime, Tx, sqlx};
use eno_guard::{code, exports};
use serde_json::{Value, json};
use uuid::Uuid;

use super::me::{Asked, Door, Refusal, bad_request, has_nul, no_store, not_found, one_row};
use crate::{audit::classroom_audit, http::read_capped};

const MAX_BODY: usize = 1_000;

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/classroom/learners/{id}");
    let (patch, delete) = (door.profile(None, change), door.profile(None, erase));
    Router::new().route(door.path, exports().patch(patch).delete(delete).done())
}

fn unknown() -> Refusal {
    not_found(code!("learner_not_found")).into()
}

/// The learner of this account: its id and kind.
async fn own_learner(
    db: &Db,
    id: Option<String>,
    me: Uuid,
) -> Result<Option<(String, String)>, DbError> {
    let Some(id) = id else {
        return Ok(None);
    };
    let own = sqlx::query_as(
        r#"SELECT id, kind FROM "ClassroomLearner" WHERE id = $1 AND "ownerId" = $2"#,
    );
    Ok(own.bind(id).bind(me).fetch_optional(db).await?)
}

async fn change(mut asked: Asked) -> Result<Response, Refusal> {
    let (db, me) = (asked.cx.db.clone(), asked.me.id);
    let id = asked.param().await;
    let (learner, _) = own_learner(&db, id, me).await?.ok_or_else(unknown)?;
    let body = read_capped(asked.request, MAX_BODY).await?;
    let text = |name| body.get(name).and_then(Value::as_str);
    match (text("action"), text("seatId")) {
        (Some("leave"), Some(seat)) => {
            if has_nul(seat) || !leave(&db, me, learner, seat.to_owned()).await? {
                return Err(not_found(code!("seat_not_found")).into());
            }
        }
        (Some("withdraw"), _) => withdraw(&db, me, learner).await?,
        _ => return Err(bad_request().into()),
    }
    Ok(no_store(StatusCode::OK, json!({ "ok": true })))
}

/// ⛔ The row lock of the seat is taken before the audit shortens what a lock may wait.
async fn leave(db: &Db, me: Uuid, learner: String, seat: String) -> Result<bool, DbError> {
    let now = DbTime::now();
    db.transaction(move |tx| {
        Box::pin(async move {
            let left = sqlx::query(
                r#"UPDATE "ClassroomEnrollment" SET status = 'removed', "removedAt" = $3, "updatedAt" = $3
                   WHERE id = $1 AND "learnerId" = $2 AND status IN ('active', 'paused')"#,
            );
            let left = left.bind(&seat).bind(&learner).bind(now);
            let left = left.execute(&mut **tx).await?.rows_affected() > 0;
            if left {
                let detail = json!({ "learnerId": learner, "seatId": seat });
                let action = "classroom.learner.left";
                classroom_audit(tx, &me.to_string(), action, detail).await?;
            }
            Ok(left)
        })
    })
    .await
}

async fn withdraw(db: &Db, me: Uuid, learner: String) -> Result<(), DbError> {
    let now = DbTime::now();
    db.transaction(move |tx| {
        Box::pin(async move {
            let detail = json!({ "learnerId": learner });
            classroom_audit(tx, &me.to_string(), "classroom.learner.withdrawn", detail).await?;
            let taken_back = sqlx::query(
                r#"UPDATE "ClassroomLearner" SET "withdrawnAt" = $2, "updatedAt" = $2 WHERE id = $1"#,
            );
            let taken_back = taken_back.bind(&learner).bind(now).execute(&mut **tx).await?;
            one_row(&taken_back)?;
            sqlx::query(
                r#"UPDATE "ClassroomEnrollment" SET status = 'removed', "removedAt" = $2, "updatedAt" = $2
                   WHERE "learnerId" = $1 AND status IN ('active', 'paused')"#,
            )
            .bind(&learner)
            .bind(now)
            .execute(&mut **tx)
            .await?;
            Ok(())
        })
    })
    .await
}

/// ⛔ The database takes the seats, plans, sessions, turns and reports with it.
async fn erase(mut asked: Asked) -> Result<Response, Refusal> {
    let (db, me) = (asked.cx.db.clone(), asked.me.id);
    let id = asked.param().await;
    let (learner, kind) = own_learner(&db, id, me).await?.ok_or_else(unknown)?;
    db.transaction(move |tx| Box::pin(delete_learner(tx, me, learner, kind)))
        .await?;
    Ok(no_store(StatusCode::OK, json!({ "ok": true })))
}

async fn delete_learner(
    tx: &mut Tx<'_>,
    me: Uuid,
    learner: String,
    kind: String,
) -> Result<(), DbError> {
    let detail = json!({ "learnerId": learner, "kind": kind });
    classroom_audit(tx, &me.to_string(), "classroom.learner.deleted", detail).await?;
    let gone = sqlx::query(r#"DELETE FROM "ClassroomLearner" WHERE id = $1"#);
    one_row(&gone.bind(learner).execute(&mut **tx).await?)
}
