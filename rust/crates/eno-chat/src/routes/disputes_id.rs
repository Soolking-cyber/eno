//! `src/app/api/disputes/[id]/route.ts`; unit `area:disputes#1`, note `area-disputes-1.md`.
//!
//! The room of one case, for one of its two parties.
//!
//! A room with a private picture is Next's to answer: only Next can make the links to them.
//!
//! ⛔ The reported side never learns who reported it: it gets no name and no link to the chat, where only one other person writes.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::{
    Router,
    extract::{Path, Request, State},
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_db::DbTime;
use eno_guard::{Json, only_get};
use eno_session::admin::Own;
use eno_trust::dispute::{
    Audience, Role, SIGNED_FOR_S, Stage, TimelineItem, WITHDRAWN, any_private_picture,
    own_messages, party_can_post, stage, timeline,
};
use serde::Serialize;

use super::disputes::{Ad, Door, Stop, party};

/// `to_next` hands the request on.
pub fn routes(to_next: fn() -> Response) -> Router<Cx> {
    let door = Arc::new(Door::new(to_next));
    let get = async move |State(cx): State<Cx>, Path(id): Path<String>, request: Request| {
        let work = async |me, _| Ok(Json(room(&cx, &id, me).await?).into_response());
        door.person(&cx, request, work).await
    };
    Router::new().route("/api/disputes/{id}", only_get(get))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Room {
    id: String,
    role: Role,
    reason: String,
    status: String,
    stage: Stage,
    can_post: bool,
    submitted: bool,
    withdrawn: bool,
    /// The reported side has appealed: its reporter can no longer take the case back.
    under_appeal: bool,
    created_at: DbTime,
    evidence_until: Option<DbTime>,
    resolved_at: Option<DbTime>,
    decision_note: Option<String>,
    conversation_id: Option<String>,
    listing: Option<Ad>,
    counterparty: Option<String>,
    timeline: Vec<TimelineItem>,
    /// About a review or a post of the help centre, whose author is no party: the page then promises no reply.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    content_case: bool,
}

async fn room(cx: &Cx, id: &str, me: Own) -> Result<Room, Stop> {
    let case = party(cx, id, me).await?;
    let (report, role, submitted) = (case.report, case.role, case.submitted);
    let messages = own_messages(cx, me, &report.id).await?;
    if any_private_picture(&messages) {
        return Err(Stop::ToNext);
    }
    let listing = match report.listing_id.as_deref().filter(|id| !id.is_empty()) {
        Some(id) => ad(cx, id).await?,
        None => None,
    };
    let audience = Audience::Party(role);
    let timeline = timeline(cx, &report, messages, SIGNED_FOR_S, audience).await;
    let open = report.status == "open";
    let now = DbTime::now();
    Ok(Room {
        role,
        stage: stage(&report.status, report.evidence_until, now),
        can_post: party_can_post(&report.status, report.evidence_until, now) && !submitted,
        submitted,
        withdrawn: report.resolved_by.as_deref() == Some(WITHDRAWN),
        under_appeal: open && report.appealed_at.is_some(),
        created_at: report.created_at,
        evidence_until: report.evidence_until,
        resolved_at: report.resolved_at,
        decision_note: report.decision_note.filter(|_| !open),
        conversation_id: report.conversation_id,
        listing,
        counterparty: case.counterparty,
        content_case: timeline.iter().any(|item| item.about.is_some()),
        timeline,
        id: report.id,
        reason: report.reason,
        status: report.status,
    })
}

async fn ad(cx: &Cx, id: &str) -> Result<Option<Ad>, sqlx::Error> {
    let ad = sqlx::query_as::<_, (String, String, Option<String>)>(
        r#"SELECT id, title, images FROM "Listing" WHERE id = $1"#,
    );
    let ad = ad.bind(id).fetch_optional(&cx.db).await?;
    Ok(ad.map(|(id, title, images)| Ad::new(id, title, images.as_deref())))
}
