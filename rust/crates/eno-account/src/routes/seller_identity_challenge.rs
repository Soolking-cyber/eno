//! `src/app/api/seller/identity/challenge/route.ts`; unit `area:seller#1`, note `area-seller-1.md`.
//!
//! The one way to a challenge, and so to uploading a document: the person affirms the declaration they were shown.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderValue, StatusCode, header},
    response::Response,
};
use eno_base::errors::NoticeChanged;
use eno_core::cx::Cx;
use eno_db::{Db, DbTime};
use eno_guard::{ClientIp, JSON_BODY_CAP, Limit, exports, read_json_within};
use eno_trust::{
    compliance_declaration::{Affirmed, declaration_hash},
    compliance_declaration_text::CURRENT_DECLARATION,
    identity_challenge::{Issued, issue_challenge},
};
use serde_json::{Value, json};
use uuid::Uuid;

use super::seller::{Door, Refusal, invalid_body, unkept, unread};

const PATH: &str = "/api/seller/identity/challenge";
/// Bounds the writes. That nobody collects codes is the cooldown's work.
const LIMIT: Limit = Limit {
    bucket: "identity-challenge",
    max: 20,
    window_sec: 3600,
    strict: true,
};

pub fn routes() -> Router<Cx> {
    let door = Arc::new(Door::new(PATH));
    let post = async move |State(cx): State<Cx>, request: Request| {
        let db = cx.db.clone();
        let issue = |me, request| issue(db, me, request);
        door.person(&cx, Some(&LIMIT), request, issue).await
    };
    Router::new().route(PATH, exports().post(post).done())
}

async fn issue(db: Db, me: Uuid, request: Request) -> Result<Response, Refusal> {
    let visitor = request.extensions().get::<ClientIp>();
    let ip = visitor.map(|ClientIp(ip)| ip.to_string());
    let body = read_json_within(request, JSON_BODY_CAP)
        .await
        .map_err(unread)?;
    // The version is the one the page showed, never one put in its place here.
    let version = body.get("version").and_then(Value::as_str);
    let version = version.ok_or_else(invalid_body)?;
    // Only a clear yes makes a record of consent.
    if body.get("accepted") != Some(&Value::Bool(true)) {
        return Err(invalid_body());
    }
    let hash = declaration_hash(version).ok_or_else(invalid_body)?;
    // An older text is not affirmed any more. Nothing is written, no wait begins; the page loads the text of today.
    if version != CURRENT_DECLARATION {
        let changed = NoticeChanged::new("declaration");
        return Ok(unkept(StatusCode::CONFLICT, changed));
    }
    let now = DbTime::now();
    let affirmed = Affirmed {
        version: version.to_owned(),
        hash,
        declared_at: now,
        ip: ip.filter(|ip| !ip.is_empty()),
    };
    let own = db.clone();
    let issued =
        db.run_to_end(async move { issue_challenge(&own, me, &affirmed, DbTime::now()).await });
    Ok(match issued.await? {
        // This code opens the upload: a kept copy could be spent by somebody else.
        Issued::Ok { code, expires_at } => unkept(
            StatusCode::OK,
            json!({ "code": code, "expiresAt": expires_at }),
        ),
        Issued::Cooldown { retry_after_sec } => {
            let mut answer = unkept(
                StatusCode::TOO_MANY_REQUESTS,
                json!({ "error": "cooldown", "retryAfterSeconds": retry_after_sec }),
            );
            let seconds = HeaderValue::from(retry_after_sec);
            answer.headers_mut().insert(header::RETRY_AFTER, seconds);
            answer
        }
    })
}
