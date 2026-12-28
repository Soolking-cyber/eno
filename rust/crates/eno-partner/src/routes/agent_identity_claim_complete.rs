//! `src/app/api/agent/identity/claim/complete/route.ts`; unit `area:agent#1`, note `area-agent-1.md`.
//!
//! Allow and Cancel of `/oauth/agent`. ⛔ Every check again, on this request: the ticket is this person's, the attempt is still open for
//! their email, and the shop is still theirs. One answer for each ticket.
#![warn(unused, clippy::all, clippy::todo)]

use axum::Router;
use eno_core::cx::{Cx, Error};
use eno_db::Window;

use crate::agent_identity_http::{Back, Desk, Press, agent_auth, failed, form_route};

const DESK: Desk = Desk {
    limit: ("agent-claim-answer", 20, Window::minutes(1)),
    unreadable: "expired",
    op: "agent.claimAnswer",
};

pub fn routes() -> Router<Cx> {
    Router::new().route(
        "/api/agent/identity/claim/complete",
        form_route(DESK, answer),
    )
}

async fn answer(press: Press) -> Result<Back, Error> {
    let (cx, grants, now) = (&press.cx, &press.grants, press.now as f64);
    let allow = press.form.text("allow");
    let sealed = allow.or(press.form.text("deny")).unwrap_or_default();
    let ticket = grants.oauth.open_agent_ticket(sealed, press.now);
    let Some(ticket) = ticket.filter(|ticket| ticket.profile_id == press.profile_id) else {
        return Ok(Back::Problem("expired"));
    };
    // A browser shows only the last of two presses: it must be told what the first one did, whichever button this is.
    if let Some(before) = agent_auth::answer_of(cx, &ticket.reg).await? {
        return Ok(Back::Done(before.into()));
    }
    let hash = press.email_hash();
    let open = agent_auth::open_attempt(cx, &ticket.reg, ticket.n as f64, &hash, now).await?;
    let Some(open) = open else {
        return Ok(Back::Problem("expired"));
    };
    if allow.is_none() {
        // An Allow in another tab may have been first.
        let denied = grants.consume_agent_ticket(&ticket.nonce).await?
            && agent_auth::deny_claim(cx, &open).await?;
        return Ok(answered(denied, "denied"));
    }
    let shop = match grants.eligible_shop(press.profile_id).await? {
        Ok(shop) if shop.id == ticket.seller_id => shop,
        Ok(_) => return Ok(Back::Problem("no_shop")),
        Err(reason) => return Ok(reason.into()),
    };
    // Only now: whatever was refused above leaves the screen usable.
    if !grants.consume_agent_ticket(&ticket.nonce).await? {
        return Ok(Back::Problem("answered"));
    }
    let person = press.profile_id.to_string();
    match agent_auth::complete_claim(cx, &open, &person, &shop.id, now).await {
        Ok(allowed) => Ok(answered(allowed, "allowed")),
        Err(error) => {
            // Nothing was connected: the screen is freed, so that pressing Allow again works once we recover.
            let back = failed(&error, "agent.claimComplete");
            grants.release_agent_ticket(&ticket.nonce).await;
            Ok(back)
        }
    }
}

/// `won`: this press gave the answer, and no other before it.
fn answered(won: bool, answer: &'static str) -> Back {
    if won {
        Back::Done(answer.into())
    } else {
        Back::Problem("answered")
    }
}
