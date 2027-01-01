//! `src/app/api/seller/verification/route.ts`; unit `area:seller#1`, note `area-seller-1.md`.
//!
//! The business behind a shop, as its owner sees it: where the case stands, and handing it in.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_base::{
    business_verification::{VERIFICATION_CONSENT_VERSION, VerificationView},
    edition::Edition,
};
use eno_core::cx::{Cx, Error};
use eno_db::DbTime;
use eno_guard::{
    ApiError, JSON_BODY_CAP, Json, Limit, code, error_text, exports, read_json_within,
};
use eno_trust::{
    business_verification_service::{
        OwnCase, SubmitError, load_own_verification, own_verification_view, submit_verification,
    },
    business_verification_store::VerificationDocKind,
    kyc_person_gate::{KycConfig, owner_person_verified, person_before_business_enforced},
};
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::seller::{Door, Refusal, own_shop};

const PATH: &str = "/api/seller/verification";
const LIMIT: Limit = Limit {
    bucket: "business-verif-submit",
    max: 10,
    window_sec: 3600,
    strict: true,
};

pub fn routes() -> Router<Cx> {
    let door = Arc::new(Door::new(PATH));
    let for_post = door.clone();
    let get = async move |State(cx): State<Cx>, request: Request| {
        let own = cx.clone();
        let show = |me, _| show(own, me);
        door.person(&cx, None, request, show).await
    };
    let post = async move |State(cx): State<Cx>, request: Request| {
        let own = cx.clone();
        let submit = |me, request| submit(own, me, request);
        for_post.person(&cx, Some(&LIMIT), request, submit).await
    };
    Router::new().route(PATH, exports().get(get).post(post).done())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Shown {
    /// Whether the person has to be verified first. ⛔ Only for the page: [`submit_verification`] is what refuses.
    person_gate: bool,
    person_verified: bool,
    /// The badge as it is now, not the status of the case.
    view: VerificationView,
    case: Option<Case>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Case {
    status: String,
    /// Which papers are there. ⛔ Never where they are.
    document_kinds: Vec<VerificationDocKind>,
    submitted_at: Option<DbTime>,
    reviewed_at: Option<DbTime>,
    note: Option<String>,
}

impl From<OwnCase> for Case {
    fn from(case: OwnCase) -> Self {
        let mut document_kinds = Vec::new();
        for paper in &case.documents {
            if !document_kinds.contains(&paper.kind) {
                document_kinds.push(paper.kind);
            }
        }
        Self {
            document_kinds,
            submitted_at: case.submitted_at,
            reviewed_at: case.reviewed_at,
            note: case.note.filter(|_| case.status == "rejected"),
            status: case.status,
        }
    }
}

/// `GET /api/seller/verification`
async fn show(cx: Cx, me: Uuid) -> Result<Response, Refusal> {
    let seller = own_shop(&cx.db, me).await?;
    let config = KycConfig::new(Edition::Marketplace, &cx.config);
    let person_gate = person_before_business_enforced(&config);
    let person = async {
        if person_gate {
            Ok::<_, Error>(owner_person_verified(&cx.db, &config, Some(me)).await?)
        } else {
            Ok(true)
        }
    };
    let (case, view, person_verified) = tokio::try_join!(
        load_own_verification(&cx.db, &seller),
        own_verification_view(&cx.db, &seller),
        person,
    )?;
    let shown = Shown {
        person_gate,
        person_verified,
        view,
        case: case.map(Case::from),
    };
    Ok(Json(shown).into_response())
}

/// `POST /api/seller/verification`
async fn submit(cx: Cx, me: Uuid, request: Request) -> Result<Response, Refusal> {
    let seller = own_shop(&cx.db, me).await?;
    // Without a clear yes, whatever was sent. A bare `null` is refused, and so is more than the guard lets through: the page sends one word.
    let body = read_json_within(request, JSON_BODY_CAP).await;
    if !body.is_ok_and(|body| body.get("consent") == Some(&Value::Bool(true))) {
        let error = ApiError::new(code!("consent_required"), StatusCode::BAD_REQUEST);
        return Err(error.into());
    }
    let db = cx.db.clone();
    let done = db.run_to_end(async move {
        submit_verification(&cx, &seller, VERIFICATION_CONSENT_VERSION).await
    });
    Ok(match done.await? {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(refused) => {
            let status = match refused {
                SubmitError::DuplicateTax => StatusCode::CONFLICT,
                SubmitError::NoSeller => StatusCode::FORBIDDEN,
                _ => StatusCode::BAD_REQUEST,
            };
            error_text(status, refused.as_str())
        }
    })
}
