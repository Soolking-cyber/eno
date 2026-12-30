//! `src/app/api/conversations/[id]/sale-question/route.ts`; unit `area:conversations#2`, note `area-conversations-2.md`.
//!
//! What the seller of this thread asks its buyer to confirm. By seller, not by the listing the thread shows now: a thread moves on to
//! whatever the buyer asked about last.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::{Arc, OnceLock};

use axum::{
    Router,
    extract::{Path, State},
    http::request::Parts,
    response::{IntoResponse, Response},
};
use eno_base::edition::EditionConfig;
use eno_core::{cx::Cx, edition_scope::EditionScope};
use eno_db::{DbTime, sqlx};
use eno_guard::{Json, only_get};
use eno_listings::sale_loop::{SaleQuestion, open_sale_questions};
use eno_session::admin::Own;
use eno_trust::user_blocks::is_blocked_between;
use serde::Serialize;
use uuid::Uuid;

use super::conversations_id_messages_mid::{Auth, Refusal, for_session};

type Scope = Arc<OnceLock<Result<EditionScope, String>>>;

pub fn routes(to_next: fn() -> Response) -> Router<Cx> {
    let (auth, scope) = (Auth::default(), Scope::default());
    let get = async move |State(cx): State<Cx>, Path(id): Path<String>, request: Parts| {
        let ask = async |me: String, session: Option<Uuid>| {
            let scope = scope.get_or_init(|| {
                let edition =
                    EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned))?;
                Ok(EditionScope::new(cx.db.clone(), &edition))
            });
            let scope = scope
                .as_ref()
                .map_err(|error| Refusal::failed(error.clone()))?;
            let questions = questions(&cx, scope, &me, session, &id).await?;
            Ok(Json(Questions { questions }).into_response())
        };
        for_session(&cx, &auth, &request, to_next, ask).await
    };
    Router::new().route("/api/conversations/{id}/sale-question", only_get(get))
}

#[derive(Serialize)]
struct Questions {
    questions: Vec<SaleQuestion>,
}

async fn questions(
    cx: &Cx,
    scope: &EditionScope,
    me: &str,
    session: Option<Uuid>,
    id: &str,
) -> Result<Vec<SaleQuestion>, Refusal> {
    // No id has a NUL in it, and Postgres takes no text that does.
    if id.contains('\0') {
        return Err(Refusal::not_found());
    }
    let thread: Option<(Uuid, String, Option<Uuid>)> = sqlx::query_as(
        r#"SELECT c."buyerProfileId", s.id, s."ownerId" FROM "Conversation" c JOIN "Seller" s ON s.id = c."sellerId" WHERE c.id = $1"#,
    )
    .bind(id)
    .fetch_optional(&cx.db)
    .await?;
    let (buyer, seller, owner) = thread.ok_or(Refusal::not_found())?;
    // Before the buyer: a stranger, too, learns nothing of a thread this site hides.
    let hidden = scope.is_seller_hidden_here(None, Some(&seller)).await;
    if hidden.map_err(Refusal::failed)? {
        return Err(Refusal::not_found());
    }
    if buyer.to_string() != me {
        return Err(Refusal::forbidden());
    }
    // ⛔ Nothing is asked across a block. Who asks is the owner of the shop, as in `POST /sold`.
    if is_blocked_between(cx, Some(buyer), owner).await? {
        return Ok(Vec::new());
    }
    let me = Own { id: buyer, session };
    open_sale_questions(&cx.db, scope, me, &seller, owner, DbTime::now())
        .await
        .map_err(Refusal::failed)
}
