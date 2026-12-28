//! `src/app/api/disputes/[id]/route.ts`; unit `area:disputes#1`, note `area-disputes-1.md`.
//!
//! The room of one case, for one of its two parties.
//!
//! ⛔ The reported side never learns who reported it: it gets no name and no link to the chat, where only one other person writes.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::{
    Router,
    extract::{Path, Request, State},
    response::IntoResponse,
};
use eno_core::cx::Cx;
use eno_db::DbTime;
use eno_guard::{Json, only_get};
use eno_trust::dispute::{
    Audience, Role, SIGNED_FOR_S, Stage, TimelineItem, counterparty_name, party_can_post,
    party_has_submitted, stage, timeline,
};
use serde::Serialize;
use uuid::Uuid;

use super::disputes::{Ad, Door, Stop, WITHDRAWN, party};

pub fn routes() -> Router<Cx> {
    let door = Arc::new(Door::default());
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

async fn room(cx: &Cx, id: &str, me: Uuid) -> Result<Room, Stop> {
    let (report, role) = party(cx, id, me).await?;
    let listing = match report.listing_id.as_deref().filter(|id| !id.is_empty()) {
        Some(id) => ad(cx, id).await?,
        None => None,
    };
    let submitted = party_has_submitted(cx, &report.id, me).await?;
    let timeline = timeline(cx, &report, SIGNED_FOR_S, Audience::Party(role)).await?;
    let reporter = role == Role::Reporter;
    let counterparty = if reporter {
        let shop = report.target_seller_id.as_deref();
        counterparty_name(cx, shop, report.target_profile_id).await?
    } else {
        None
    };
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
        conversation_id: report.conversation_id.filter(|_| reporter),
        listing,
        counterparty,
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
