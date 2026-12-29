//! `src/app/api/notifications/read/route.ts`; unit `area:notifications#1`, note `area-notifications-1.md`.
//!
//! Marks notices of the caller as read: those of `ids`, or all where the body names none. Afterwards the number on the icon of their iPhones
//! goes down.
#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use axum::{
    Router,
    extract::{Request, State},
    http::{StatusCode, request::Parts},
    response::IntoResponse,
};
use eno_base::acting_account::acting_account_mismatch;
use eno_core::cx::Cx;
use eno_db::{Db, DbError, sqlx};
use eno_guard::{ApiError, BodyFault, JSON_BODY_CAP, Json, code, exports, read_json_within};
use eno_session::admin::{Caller, put_set_cookies};
use eno_trust::native_push::sync_badge_to_profile;
use serde_json::{Value, json};
use uuid::Uuid;

use super::notifications::{Auth, account, caller, person, unhandled};

const BADGE: Duration = Duration::from_secs(30);

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let post = async move |State(cx): State<Cx>, request: Request| {
        let (head, body) = request.into_parts();
        let Some(caller) = caller(&cx, &auth, &head) else {
            return ApiError::auth_required().into_response();
        };
        let whole = Request::from_parts(head.clone(), body);
        let mut answer = match mark(&cx, &caller, &head, whole).await {
            Ok(()) => Json(json!({ "ok": true })).into_response(),
            Err(refusal) => refusal.into_response(),
        };
        put_set_cookies(&caller, answer.headers_mut());
        answer
    };
    Router::new().route("/api/notifications/read", exports().post(post).done())
}

#[derive(Debug, PartialEq, Eq)]
enum Marked {
    All,
    These(Vec<String>),
}

/// None where `ids` names something that is no text: TypeScript fails there and marks nothing.
fn marked(body: &Value) -> Option<Marked> {
    let ids = body.get("ids").and_then(Value::as_array);
    let Some(ids) = ids.filter(|ids| !ids.is_empty()) else {
        return Some(Marked::All);
    };
    let ids = ids.iter().map(|id| id.as_str().map(str::to_owned));
    ids.collect::<Option<_>>().map(Marked::These)
}

async fn mark(cx: &Cx, caller: &Caller, head: &Parts, request: Request) -> Result<(), ApiError> {
    let me = person(caller).await.ok_or(ApiError::auth_required())?;
    let me = account(me, head)?;
    // ⛔ First: a tab that still shows one account must not read the notices of the one the browser changed to.
    if acting_account_mismatch(&head.headers, Some(me)) {
        return Err(ApiError::new(
            code!("account_changed"),
            StatusCode::CONFLICT,
        ));
    }
    let which = match read_json_within(request, JSON_BODY_CAP).await {
        Ok(body) => marked(&body)
            .ok_or_else(|| unhandled(&"a notice was named by something that is no text", head))?,
        // The bell sends no body at all.
        Err(BodyFault::Broken) => Marked::All,
        // Not all: it may have named some.
        Err(fault) => return Err(fault.or(code!("bad_request"))),
    };
    // It goes on if the visitor leaves, and the number follows only what was saved.
    let own = cx.clone();
    let done = cx.db.run_to_end(async move {
        write(&own.db, me, which).await?;
        let db = own.db.clone();
        db.spawn_tracked("bell badge", BADGE, async move {
            sync_badge_to_profile(&own, &me.to_string()).await;
        });
        Ok::<_, DbError>(())
    });
    done.await.map_err(|error| unhandled(&error, head))
}

async fn write(db: &Db, me: Uuid, which: Marked) -> Result<(), DbError> {
    let query = match which {
        Marked::All => sqlx::query(
            r#"UPDATE "Notification" SET read = true WHERE "recipientId" = $1 AND NOT read"#,
        )
        .bind(me),
        Marked::These(ids) => sqlx::query(
            r#"UPDATE "Notification" SET read = true WHERE "recipientId" = $1 AND id = ANY($2)"#,
        )
        .bind(me)
        .bind(ids),
    };
    query.execute(db.one_write()).await?;
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn what_a_body_marks() {
        for all in [
            json!(null),
            json!({}),
            json!([]),
            json!(5),
            json!("x"),
            json!({ "ids": [] }),
            json!({ "ids": "a" }),
            json!({ "ids": null, "recipientId": "b" }),
        ] {
            assert_eq!(marked(&all), Some(Marked::All), "{all}");
        }
        let these = Marked::These(vec!["a".to_owned(), String::new()]);
        assert_eq!(marked(&json!({ "ids": ["a", ""] })), Some(these));
        for refused in [json!(["a", 1]), json!([null]), json!([["a"]])] {
            assert_eq!(marked(&json!({ "ids": refused })), None, "{refused}");
        }
    }
}
