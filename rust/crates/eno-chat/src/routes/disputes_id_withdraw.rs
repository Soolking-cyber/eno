//! `src/app/api/disputes/[id]/withdraw/route.ts`; unit `area:disputes#1`, note `area-disputes-1.md`.
//!
//! The reporter takes an open case back. It counts for nobody's trust, in neither direction.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::{
    Router,
    extract::{Path, Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_guard::{ApiError, Json, code, exports};
use eno_session::admin::Own;
use eno_trust::dispute::{Notice, Role, notify};
use serde_json::json;
use uuid::Uuid;

use super::disputes::{Door, Stop, conflict, party};

/// `to_next` hands the request on.
pub fn routes(to_next: fn() -> Response) -> Router<Cx> {
    let door = Arc::new(Door::new(to_next));
    let post = async move |State(cx): State<Cx>, Path(id): Path<String>, request: Request| {
        let own = cx.clone();
        let work = async move |me, _| withdraw(own, &id, me).await;
        door.person(&cx, request, work).await
    };
    let post = exports().post(post).done();
    Router::new().route("/api/disputes/{id}/withdraw", post)
}

async fn withdraw(cx: Cx, id: &str, me: Own) -> Result<Response, Stop> {
    let case = party(&cx, id, me).await?;
    if case.role != Role::Reporter {
        return Err(ApiError::new(code!("forbidden"), StatusCode::FORBIDDEN).into());
    }
    let report = case.report.id;
    let db = cx.db.clone();
    db.run_to_end(async move {
        let closed = sqlx::query_scalar("SELECT other FROM public.own_case_withdraw($1, $2, $3)");
        let closed = closed.bind(me.id).bind(me.session).bind(&report);
        let closed: Option<Option<Uuid>> = closed.fetch_optional(cx.db.one_write()).await?;
        let other = closed.ok_or(conflict(code!("already_resolved")))?;
        if let Some(other) = other {
            notify(&cx, other, &report, Notice::WithdrawnRespondent).await;
        }
        Ok(Json(json!({ "ok": true })).into_response())
    })
    .await
}
