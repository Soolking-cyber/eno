//! `src/app/api/agent/identity/claim/lookup/route.ts`; unit `area:agent#1`, note `area-agent-1.md`.
//!
//! The code form of `/oauth/agent`. A code is looked up only among the attempts for the person's own confirmed email, so a guess can only
//! find a request for the guesser's own account. What was found comes back sealed in a ticket, and the page shows it.
#![warn(unused, clippy::all, clippy::todo)]

use axum::Router;
use eno_core::cx::{Cx, Error};
use eno_db::Window;
use js_compat::text::is_space;

use crate::agent_identity_http::{Back, Desk, OpenAttempt, Press, agent_auth, form_route};

/// `AGENT_TICKET_TTL_SECONDS` of `agent-auth.ts`.
const TICKET_TTL_SECONDS: i64 = 10 * 60;

const DESK: Desk = Desk {
    limit: (
        "agent-claim-code",
        agent_auth::CODE_TRIES_PER_PROFILE as i32,
        Window::minutes(10),
    ),
    unreadable: "code",
    op: "agent.claimLookup",
};

pub fn routes() -> Router<Cx> {
    Router::new().route(
        "/api/agent/identity/claim/lookup",
        form_route(DESK, look_up),
    )
}

async fn look_up(press: Press) -> Result<Back, Error> {
    let code = press.form.text("user_code").unwrap_or_default();
    let code: String = code.chars().filter(|sign| !is_space(*sign)).collect();
    let (hash, now) = (press.email_hash(), press.now);
    let found = agent_auth::lookup_by_code(&press.cx, &hash, &code.into(), now as f64).await?;
    let Some(found) = found else {
        return Ok(Back::Problem("code"));
    };
    let OpenAttempt { reg_id, n, .. } = serde_json::from_value(found)?;
    let (grants, person) = (&press.grants, press.profile_id);
    let shop = match grants.eligible_shop(person).await? {
        Ok(shop) => shop,
        Err(reason) => return Ok(reason.into()),
    };
    let oauth = &grants.oauth;
    let ticket = oauth.issue_agent_ticket(&reg_id, n, person, &shop.id, now, TICKET_TTL_SECONDS);
    Ok(ticket.map_or(Back::Problem("unavailable"), Back::Ticket))
}
