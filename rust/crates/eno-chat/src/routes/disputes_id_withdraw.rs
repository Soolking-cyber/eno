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
use eno_db::DbTime;
use eno_guard::{ApiError, Json, code, exports};
use eno_trust::dispute::{Notice, Role, notify, respondent};
use serde_json::json;
use uuid::Uuid;

use super::disputes::{Door, Stop, WITHDRAWN, conflict, party};

pub fn routes() -> Router<Cx> {
    let door = Arc::new(Door::default());
    let post = async move |State(cx): State<Cx>, Path(id): Path<String>, request: Request| {
        let own = cx.clone();
        let work = async move |me, _| withdraw(own, &id, me).await;
        door.person(&cx, request, work).await
    };
    let post = exports().post(post).done();
    Router::new().route("/api/disputes/{id}/withdraw", post)
}

async fn withdraw(cx: Cx, id: &str, me: Uuid) -> Result<Response, Stop> {
    let (report, role) = party(&cx, id, me).await?;
    if role != Role::Reporter {
        return Err(ApiError::new(code!("forbidden"), StatusCode::FORBIDDEN).into());
    }
    let db = cx.db.clone();
    db.run_to_end(async move {
        // ⛔ Never without `appealedAt IS NULL`: an appeal opens a case that the team had confirmed, and whoever could close it then would
        // wipe that decision. A scammer would press the victim to do it.
        let closed = sqlx::query(
            r#"UPDATE "Report" SET status = 'dismissed', "resolvedBy" = $3, "resolvedAt" = $4
               WHERE id = $1 AND status = 'open' AND "reporterProfileId" = $2 AND "appealedAt" IS NULL"#,
        );
        let closed = closed.bind(&report.id).bind(me).bind(WITHDRAWN).bind(DbTime::now());
        if closed.execute(cx.db.one_write()).await?.rows_affected() == 0 {
            return Err(conflict(code!("already_resolved")).into());
        }
        let other = respondent(&cx, &report.parties()).await?;
        if let Some(other) = other.filter(|other| *other != me) {
            notify(&cx, other, &report.id, Notice::WithdrawnRespondent).await;
        }
        Ok(Json(json!({ "ok": true })).into_response())
    })
    .await
}
