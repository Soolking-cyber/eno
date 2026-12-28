//! `src/app/api/seller/identity/submit/route.ts`; unit `area:seller#1`, note `area-seller-1.md`.
//!
//! A person hands in their document. ⛔ This only ever files a case that waits: a human decides it.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::Response,
};
use eno_core::cx::Cx;
use eno_db::{Db, DbError, DbTime};
use eno_guard::{JSON_BODY_CAP, Limit, exports, read_json_within};
use eno_trust::{
    compliance_identity_effects::SiteEffects,
    kyc_service::{KycSubmitError, KycSubmitInput, submit_kyc_for_review},
};
use serde_json::json;
use uuid::Uuid;

use super::seller::{Door, Refusal, invalid_body, unkept, unread};

const PATH: &str = "/api/seller/identity/submit";
/// ⛔ Do not loosen it: it is what bounds the guesses at a challenge.
const LIMIT: Limit = Limit {
    bucket: "identity-submit",
    max: 5,
    window_sec: 86_400,
    strict: true,
};

pub fn routes() -> Router<Cx> {
    let door = Arc::new(Door::new(PATH));
    let post = async move |State(cx): State<Cx>, request: Request| {
        let own = cx.clone();
        let submit = |me, request| submit(own, me, request);
        door.person(&cx, Some(&LIMIT), request, submit).await
    };
    Router::new().route(PATH, exports().post(post).done())
}

async fn submit(cx: Cx, me: Uuid, request: Request) -> Result<Response, Refusal> {
    let body = read_json_within(request, JSON_BODY_CAP)
        .await
        .map_err(unread)?;
    let input = KycSubmitInput::from_json(&body).ok_or_else(invalid_body)?;
    // The name of the document is compared with it, and a difference goes to the reviewer.
    let name = display_name(&cx.db, me).await?.unwrap_or_default();
    let effects = Arc::new(SiteEffects(cx.db.clone()));
    let filed = submit_kyc_for_review(cx, effects, me, name, input, DbTime::now()).await?;
    Ok(match filed {
        Ok(case) => unkept(
            StatusCode::CREATED,
            json!({ "status": "pending", "verificationId": case.verification_id }),
        ),
        Err(refused) => unkept(status_of(refused), json!({ "error": refused.as_str() })),
    })
}

async fn display_name(db: &Db, me: Uuid) -> Result<Option<String>, DbError> {
    let name: Option<Option<String>> =
        sqlx::query_scalar(r#"SELECT "displayName" FROM "Profile" WHERE id = $1"#)
            .bind(me)
            .fetch_optional(db)
            .await?;
    Ok(name.flatten())
}

const fn status_of(refused: KycSubmitError) -> StatusCode {
    use KycSubmitError as No;
    match refused {
        // The request contradicts itself, or the attempt is over.
        No::ChallengeMissing | No::ChallengeExpired | No::ChallengeMismatch | No::TierMismatch => {
            StatusCode::BAD_REQUEST
        }
        No::PathNotOwned => StatusCode::FORBIDDEN,
        No::AlreadyPending | No::DuplicateIdentity => StatusCode::CONFLICT,
        // What the seller can put right.
        No::DocumentUnreadable
        | No::DocumentNumberInvalid
        | No::DocumentDetailsMissing
        | No::Rejected => StatusCode::UNPROCESSABLE_ENTITY,
        // Our settings, never the seller's fault.
        No::IdentityHashingUnavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}
