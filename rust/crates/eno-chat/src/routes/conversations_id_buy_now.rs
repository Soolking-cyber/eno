//! `src/app/api/conversations/[id]/buy-now/route.ts`; unit `area:conversations#1`, note `area-conversations-1.md`.
//!
//! A shop that eno runs puts its "Buy now" button into the chat again: a fixed line, under which the page draws the button. ⛔ The link
//! itself is neither in the row nor in the answer.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::{Arc, OnceLock};

use axum::{
    Router,
    extract::{Path, State},
    http::{StatusCode, request::Parts},
    response::{IntoResponse, Response},
};
use eno_base::{
    edition::EditionConfig, eno_run_partners::is_eno_run_partner,
    partner_welcome_line::PARTNER_BUY_LINE,
};
use eno_core::{cx::Cx, edition_scope::EditionScope};
use eno_db::sqlx;
use eno_guard::{ApiError, Json, Limit, code, enforce, exports};
use eno_listings::partner_buy::partner_buy_url;
use eno_messages::messages::{
    ConvoForSend, PlainKind, SendOpts, SerializedMessage, insert_message,
};
use eno_trust::{enforcement::messaging_gate, user_blocks::is_blocked_between};
use serde_json::json;
use uuid::Uuid;

use super::conversations_id_messages_mid::{Auth, Refusal, for_user};

const LIMIT: Limit = Limit {
    bucket: "buy-now",
    max: 20,
    window_sec: 60,
    strict: false,
};

/// Which shops this site shows, read from the settings at the first request.
#[derive(Clone, Default)]
pub(super) struct Scope(Arc<OnceLock<Result<EditionScope, String>>>);

impl Scope {
    pub(super) fn of(&self, cx: &Cx) -> Result<EditionScope, Refusal> {
        let scope = self.0.get_or_init(|| {
            let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned))?;
            Ok(EditionScope::new(cx.db.clone(), &edition))
        });
        scope.clone().map_err(Refusal::failed)
    }
}

pub fn routes() -> Router<Cx> {
    let (auth, scope) = (Auth::default(), Scope::default());
    let post = async move |State(cx): State<Cx>, Path(id): Path<String>, request: Parts| {
        let answer = async |me: String| -> Result<Response, Refusal> {
            enforce(&cx.db, &LIMIT, &me).await.map_err(Refusal::Said)?;
            let me = Uuid::try_parse(&me).map_err(Refusal::failed)?;
            let (own, scope) = (cx.clone(), scope.of(&cx)?);
            // It goes on if the shop closes the page.
            let sent = async move { buy_now(&own, &scope, me, &id).await };
            let message = cx.db.run_to_end(sent).await?;
            Ok(Json(json!({ "message": message })).into_response())
        };
        for_user(&cx, &auth, &request, answer).await
    };
    let route = exports().post(post).done();
    Router::new().route("/api/conversations/{id}/buy-now", route)
}

pub(super) const fn no(code: eno_guard::ErrorCode, status: StatusCode) -> Refusal {
    Refusal::Said(ApiError::new(code, status))
}

type Row = (
    Uuid,
    Option<Uuid>,
    Option<String>,
    String,
    Option<Uuid>,
    bool,
);

/// ⛔ Who asks is judged before what the listing is.
async fn buy_now(
    cx: &Cx,
    scope: &EditionScope,
    me: Uuid,
    id: &str,
) -> Result<SerializedMessage, Refusal> {
    if messaging_gate(&cx.db, me).await?.is_some() {
        return Err(no(code!("account_suspended"), StatusCode::FORBIDDEN));
    }
    // PostgreSQL takes no NUL in a text, so no row has one.
    if id.contains('\0') {
        return Err(Refusal::not_found());
    }
    let thread: Option<Row> = sqlx::query_as(
        r#"SELECT c."buyerProfileId", c."sellerProfileId", c."listingId", s.id, s."ownerId", s."officialPartner"
           FROM "Conversation" c JOIN "Seller" s ON s.id = c."sellerId" WHERE c.id = $1"#,
    )
    .bind(id)
    .fetch_optional(&cx.db)
    .await?;
    let (buyer, seller, listing_id, shop, owner, official) = thread.ok_or(Refusal::not_found())?;
    let hidden = scope.is_seller_hidden_here(None, Some(&shop)).await;
    if hidden.map_err(Refusal::failed)? {
        return Err(Refusal::not_found());
    }
    let owner_id = owner.map(|owner| owner.to_string());
    if seller != Some(me)
        || owner != Some(me)
        || buyer == me
        || !is_eno_run_partner(Some(&shop), owner_id.as_deref(), Some(official))
    {
        return Err(Refusal::forbidden());
    }
    if is_blocked_between(cx, Some(buyer), seller).await? {
        return Err(no(code!("blocked"), StatusCode::FORBIDDEN));
    }
    // None: sold, hidden or without a link.
    let url = partner_buy_url(&cx.db, scope, listing_id.as_deref()).await;
    if url.map_err(Refusal::failed)?.is_none() {
        return Err(no(code!("listing_unavailable"), StatusCode::CONFLICT));
    }
    let thread = ConvoForSend {
        id: id.to_owned(),
        buyer_profile_id: buyer,
        seller_profile_id: seller,
        listing_id,
        visa_application_id: None,
    };
    let line = SendOpts {
        kind: PlainKind::PartnerBuy,
        ..SendOpts::default()
    };
    insert_message(cx, &thread, me, PARTNER_BUY_LINE, line)
        .await
        .map_err(Refusal::failed)
}
