//! `src/app/api/seller/identity/status/route.ts`; unit `area:seller#1`, note `area-seller-1.md`.
//!
//! Where a person stands with their identity check. It is worked out from the rows and not read from `Profile.verificationStatus`, which is
//! late by up to a day when a document runs out. ⛔ A status and no identity: no name and no number leave here.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::Response,
};
use eno_base::{compliance_account_state::VerificationStatus, edition::Edition};
use eno_core::cx::Cx;
use eno_db::{Db, DbError, DbTime};
use eno_guard::only_get;
use eno_trust::{
    compliance_declaration_text::VerificationFacts,
    compliance_derive_verification::derive_verification,
    kyc_person_gate::{KycConfig, person_before_business_enforced},
};
use js_compat::text::utf16_truncate;
use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

use super::seller::{Door, Refusal, unkept};

const PATH: &str = "/api/seller/identity/status";
/// What the page has words for. Any other reason is told as `null`.
const TOLD_REASONS: [&str; 5] = [
    "manual",
    "expired",
    "document_expired",
    "document_expires_soon",
    "document_expiry_unreadable",
];
const MAX_NOTE: usize = 500;

#[derive(Serialize)]
struct Standing<'a> {
    status: &'static str,
    #[serde(flatten)]
    refused: Option<Why<'a>>,
    /// Whether a business has to wait for its person.
    gate: bool,
}

#[derive(Serialize)]
struct Why<'a> {
    reason: Option<&'a str>,
    note: Option<String>,
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Row {
    status: String,
    decided_at: Option<DbTime>,
    document_expires_at: Option<DbTime>,
    reject_reason: Option<String>,
    evidence: Option<Value>,
}

impl VerificationFacts for Row {
    fn status(&self) -> &str {
        &self.status
    }
    fn decided_at(&self) -> Option<DbTime> {
        self.decided_at
    }
    fn document_expires_at(&self) -> Option<DbTime> {
        self.document_expires_at
    }
}

impl Row {
    fn why(&self) -> Why<'_> {
        let reason = self.reject_reason.as_deref();
        // The reviewer's words go with a refusal by hand only: beside another reason they may say the opposite.
        let note = self.evidence.as_ref().filter(|_| reason == Some("manual"));
        let note = note.and_then(|evidence| evidence.get("reviewerNote")?.as_str());
        Why {
            reason: reason.filter(|reason| TOLD_REASONS.contains(reason)),
            note: note.map(|note| utf16_truncate(note, MAX_NOTE)),
        }
    }
}

pub fn routes() -> Router<Cx> {
    let door = Arc::new(Door::new(PATH));
    let get = async move |State(cx): State<Cx>, request: Request| {
        let own = cx.clone();
        let standing = |me, _| standing(own, me);
        door.person(&cx, None, request, standing).await
    };
    Router::new().route(PATH, only_get(get))
}

async fn standing(cx: Cx, me: Uuid) -> Result<Response, Refusal> {
    let rows = rows(&cx.db, me).await?;
    let (status, source) = derive_verification(&rows, DbTime::now());
    let source = source.filter(|_| status == VerificationStatus::Rejected);
    let config = KycConfig::new(Edition::Marketplace, &cx.config);
    let standing = Standing {
        status: status.as_str(),
        refused: source.map(Row::why),
        gate: person_before_business_enforced(&config),
    };
    Ok(unkept(StatusCode::OK, standing))
}

async fn rows(db: &Db, me: Uuid) -> Result<Vec<Row>, DbError> {
    // TypeScript names no order. Of two decisions at the same moment the first row speaks, so here it is always the same one.
    Ok(sqlx::query_as(
        r#"SELECT status, "decidedAt", "documentExpiresAt", "rejectReason", evidence FROM identity_verifications
           WHERE "profileId" = $1 ORDER BY id"#,
    )
    .bind(me)
    .fetch_all(db)
    .await?)
}
