//! `src/app/api/schools/[id]/proof/route.ts`; unit `area:schools#1`, note `area-schools-1.md`.
//!
//! The caller's private proof of employment: `GET` its state, `POST {action: "withdraw"}` takes it back. ⛔ Nothing here tells one teacher
//! about another.
//!
//! New proofs are closed while [`REVIEWS_NEED_PROOF`] is off: `{action: "linkedin"}` answers 404. What TypeScript does with one when the
//! switch is on is not ported.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::{Request, State},
    response::{IntoResponse, Response},
};
use eno_base::schools_constants::{EXPIRED_PROOF_REASON, REVIEWS_NEED_PROOF};
use eno_core::cx::Cx;
use eno_db::{Db, DbTime, sqlx};
use eno_guard::{Json, Limit, exports};
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::id_vote::{Auth, Door, Failure, Fields, RowId, body_of, finish, not_found, refresh};
use crate::employment::{proof_configured, proof_key_may_match};

const _: () = assert!(
    !REVIEWS_NEED_PROOF,
    "port the `linkedin` action of proof/route.ts and the `proof_required` check of review/route.ts first"
);

pub(super) const LIMIT: Limit = Limit {
    bucket: "school-proof",
    max: 30,
    window_sec: 3600,
    strict: true,
};

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let for_post = auth.clone();
    let get = async move |State(cx): State<Cx>, RowId(id): RowId, request: Request| {
        let door = Door::new(&cx, &auth, &request);
        let answer = get(&cx, &door, &id).await;
        door.answer(answer)
    };
    let post = async move |State(cx): State<Cx>, RowId(id): RowId, request: Request| {
        let door = Door::new(&cx, &for_post, &request);
        let answer = post(&cx, &door, id, request).await;
        door.answer(answer)
    };
    let route = exports().get(get).post(post).done();
    Router::new().route("/api/schools/{id}/proof", route)
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct OwnProof {
    method: String,
    status: String,
    linkedin_url: Option<String>,
    challenge: Option<String>,
    reject_reason: Option<String>,
    purge_at: Option<DbTime>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ProofView {
    method: String,
    status: String,
    linkedin_url: Option<String>,
    challenge: Option<String>,
    reject_reason: Option<String>,
}

/// What the caller may see: never a hash or a flag. A waiting proof past its date is shown as the nightly sweep will leave it.
fn view(p: OwnProof, now: DbTime) -> ProofView {
    if p.status == "pending" && p.purge_at.is_none_or(|at| at <= now) {
        return ProofView {
            method: p.method,
            status: "rejected".to_owned(),
            linkedin_url: None,
            challenge: None,
            reject_reason: Some(EXPIRED_PROOF_REASON.to_owned()),
        };
    }
    ProofView {
        reject_reason: p.reject_reason.filter(|_| p.status == "rejected"),
        method: p.method,
        status: p.status,
        linkedin_url: p.linkedin_url,
        challenge: p.challenge,
    }
}

const OWN: &str = r#"select method, status, "linkedinUrl", challenge, "rejectReason", "purgeAt" from "SchoolEmployment"
 where "profileId" = $1 and "schoolId" = $2"#;

/// The slug of a school of any status: a proof can be seen and withdrawn after the school was hidden.
async fn slug_of(db: &Db, school: &str) -> Result<String, Failure> {
    let slug = sqlx::query_scalar(r#"select slug from "School" where id = $1"#)
        .bind(school)
        .fetch_optional(db)
        .await?;
    slug.ok_or_else(not_found)
}

async fn get(cx: &Cx, door: &Door, school: &str) -> Result<Response, Failure> {
    let me = door.member(None).await?.id;
    slug_of(&cx.db, school).await?;
    let own: Option<OwnProof> = sqlx::query_as(OWN)
        .bind(me)
        .bind(school)
        .fetch_optional(&cx.db)
        .await?;
    let proof = own.map(|own| view(own, DbTime::now()));
    // Read only: a POST is what records a first fingerprint.
    let open = proof_configured(&cx.config) && proof_key_may_match(cx).await?;
    Ok(Json(json!({ "proof": proof, "open": open })).into_response())
}

pub(super) enum Action {
    Linkedin,
    Withdraw,
}

impl Action {
    pub(super) fn parse(f: &Fields<'_>) -> Option<Self> {
        match f.string("action")? {
            "withdraw" => Some(Self::Withdraw),
            "linkedin" => {
                f.trimmed("url", 10, 300)?;
                f.yes("consent")?;
                Some(Self::Linkedin)
            }
            _ => None,
        }
    }
}

async fn post(cx: &Cx, door: &Door, id: String, request: Request) -> Result<Response, Failure> {
    let me = door.member(Some(&LIMIT)).await?.id;
    let action = body_of(request, Action::parse).await?;
    let own = cx.clone();
    finish(&cx.db, async move {
        let slug = slug_of(&own.db, &id).await?;
        match action {
            // No LinkedIn address is collected while none is needed.
            Action::Linkedin => Err(not_found()),
            Action::Withdraw => withdraw(&own, me, id, &slug).await,
        }
    })
    .await
}

/// What names the person goes now; the hash stays, so that a profile cannot be moved through a fresh account.
async fn withdraw(cx: &Cx, me: Uuid, school: String, slug: &str) -> Result<Value, Failure> {
    let left: Option<OwnProof> = cx
        .db
        .transaction(move |tx| {
            Box::pin(async move {
                // ⛔ Decided on the row as it is now, under its lock: a moderator's answer at the same moment is not overwritten.
                let status: Option<String> = sqlx::query_scalar(
                    r#"select status from "SchoolEmployment" where "profileId" = $1 and "schoolId" = $2 for update"#,
                )
                .bind(me)
                .bind(&school)
                .fetch_optional(&mut **tx)
                .await?;
                let sql = match status.as_deref() {
                    None => return Ok::<_, Failure>(None),
                    Some("withdrawn") => {
                        let own = sqlx::query_as(OWN).bind(me).bind(&school);
                        return Ok(Some(own.fetch_one(&mut **tx).await?));
                    }
                    // Not live already: its decision, and the clock on a review it cannot publish, stay.
                    Some("rejected") => {
                        r#"update "SchoolEmployment" set "linkedinUrl" = null, challenge = null, "updatedAt" = $3
 where "profileId" = $1 and "schoolId" = $2 returning method, status, "linkedinUrl", challenge, "rejectReason", "purgeAt""#
                    }
                    Some(_) => {
                        r#"update "SchoolEmployment" set status = 'withdrawn', "linkedinUrl" = null, challenge = null, "decidedAt" = $3,
 "decidedBy" = 'self', "updatedAt" = $3
 where "profileId" = $1 and "schoolId" = $2 returning method, status, "linkedinUrl", challenge, "rejectReason", "purgeAt""#
                    }
                };
                let own = sqlx::query_as(sql)
                    .bind(me)
                    .bind(&school)
                    .bind(DbTime::now())
                    .fetch_one(&mut **tx)
                    .await?;
                Ok(Some(own))
            })
        })
        .await?;
    // Also when there was no proof, as in TypeScript.
    refresh(cx, slug).await;
    let proof = left.map(|own| view(own, DbTime::now()));
    Ok(json!({ "proof": proof }))
}
