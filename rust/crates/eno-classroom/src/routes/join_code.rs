//! `src/app/api/classroom/join/[code]/route.ts`; unit `area:classroom#1`, note `area-classroom-1.md`.
//!
//! The invitation to a seat: whose class it is, shown before anybody signs in, and the claim. ⛔ The link is the key, so the public half is
//! limited by address and codes cannot be walked.

#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::Request,
    http::{HeaderMap, StatusCode},
    response::Response,
};
use eno_base::errors::NoticeChanged;
use eno_core::cx::Cx;
use eno_db::DbTime;
use eno_guard::{ClientIp, Limit, code, exports};
use eno_session::admin::{Caller, Profile};
use eno_trust::first_onboarding::{OnboardingProfile, Visitor, after_individual_onboarding};
use serde_json::json;

use super::me::{
    Asked, Door, HOUR, Refusal, bad_request, no_store, not_found, param, plain, visitor,
};
use crate::{
    http::read_capped,
    join::{JoinAccount, JoinError, claim_seat, invite_preview, parse_join},
};

const PEEK: Limit = plain("classroom-invite-peek", 60, HOUR);
const JOIN: Limit = plain("classroom-join", 20, HOUR);
const MAX_BODY: usize = 4_000;

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/classroom/join/{code}");
    let (get, post) = (door.public(&PEEK, peek), door.profile(Some(&JOIN), join));
    Router::new().route(door.path, exports().get(get).post(post).done())
}

async fn peek(cx: Cx, mut request: Request) -> Result<Response, Refusal> {
    let unknown = not_found(code!("invite_invalid"));
    let code = param(&mut request).await.ok_or(unknown)?;
    let invite = invite_preview(&cx.db, &code, DbTime::now()).await?;
    let invite = invite.ok_or(unknown)?;
    Ok(no_store(StatusCode::OK, json!({ "invite": invite })))
}

async fn join(mut asked: Asked) -> Result<Response, Refusal> {
    // Looked at only after the body, as there.
    let code = asked.param().await;
    let (ip, headers) = (visitor(&asked.request), asked.request.headers().clone());
    let body = read_capped(asked.request, MAX_BODY).await?;
    let body = match parse_join(&body) {
        Ok(body) => body,
        Err(JoinError::NoticeChanged) => {
            let changed = NoticeChanged::new("classroom_join");
            return Ok(no_store(StatusCode::CONFLICT, changed));
        }
        Err(JoinError::BadRequest) => return Err(bad_request().into()),
    };
    let code = code.ok_or(not_found(code!("invite_invalid")))?;
    let (cx, me, caller) = (asked.cx, asked.me, asked.caller);
    let db = cx.db.clone();
    // The seat and what follows a first account step: neither stops half way when the visitor leaves.
    let claimed = db.run_to_end(async move {
        let account = JoinAccount {
            id: me.id,
            account_type: me.account_type.clone(),
            display_name: me.display_name.clone(),
            tos_version: me.tos_version.clone(),
        };
        let claimed = claim_seat(&cx, &code, &account, body, DbTime::now()).await?;
        if claimed.onboarded {
            welcome(&cx, &caller, &headers, &ip, me).await;
        }
        Ok::<_, Refusal>(claimed)
    });
    let claimed = claimed.await?;
    let claimed = json!({ "seatId": claimed.seat_id, "learnerId": claimed.learner_id });
    Ok(no_store(StatusCode::OK, claimed))
}

/// The personal handle and what is told of a new account. It never fails.
async fn welcome(cx: &Cx, caller: &Caller, headers: &HeaderMap, ip: &ClientIp, me: Profile) {
    let person = OnboardingProfile {
        id: me.id,
        email: me.email,
        phone: me.phone,
        display_name: me.display_name,
        tos_version: me.tos_version,
    };
    let from = Visitor {
        headers,
        client_ip: &ip.0,
        apple_linked: Box::pin(caller.apple_linked()),
    };
    after_individual_onboarding(cx, from, &person, None).await;
}
