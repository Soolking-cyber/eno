//! `src/app/api/admin/message/route.ts`; unit `area:admin-message#1`, note `area-admin-message-1.md`.
//!
//! `POST {recipientId, macroKey, listingId?, conversationId?, reportId?}`: an admin puts one of the prepared texts into a person's bell, in
//! that person's language. One way, and nothing but the bell. Who the admin is, is stored nowhere: the notice is from "eno.vn moderation".
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    net::IpAddr,
    sync::{Arc, OnceLock},
};

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_base::admin_macros::localized_macro;
use eno_core::{cx::Cx, supabase_server_fetch::SupabaseHttp};
use eno_db::{Db, DbError, DbTime, cuid, sqlx};
use eno_guard::{ApiError, ClientIp, Json, code, error_text, exports, read_json_within};
use eno_session::admin::{Caller, put_set_cookies};
use js_compat::{text, value};
use serde_json::{Value, json};
use uuid::Uuid;

/// As much of a body as Next hands over: a longer one is no JSON.
const MAX_BODY: usize = 10 * 1024 * 1024;
const PATH: &str = "/api/admin/message";

type Auth = Arc<OnceLock<Result<Option<SupabaseHttp>, String>>>;

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let post = async move |State(cx): State<Cx>, request: Request| post(cx, &auth, request).await;
    Router::new().route(PATH, exports().post(post).done())
}

async fn post(cx: Cx, auth: &Auth, request: Request) -> Response {
    let Ok(Some(http)) = auth.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
        tracing::error!(
            op = "route.unhandled",
            path = PATH,
            "no sign-in with these settings"
        );
        return ApiError::internal().into_response();
    };
    let visitor = request.extensions().get::<ClientIp>();
    let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
    let caller = Caller::new(&cx, http, request.headers(), visitor);
    // Asked before the body is read.
    let mut answer = if caller.admin().await.is_none() {
        ApiError::not_admin().into_response()
    } else {
        match message(&cx.db, request).await {
            Ok(()) => Json(json!({ "ok": true })).into_response(),
            Err(refusal) => refusal.into_response(),
        }
    };
    put_set_cookies(&caller, answer.headers_mut());
    answer
}

#[derive(Debug)]
enum Refusal {
    InvalidBody,
    Missing,
    Unreachable,
    UnknownMacro,
    Failed(DbError),
}

impl From<DbError> for Refusal {
    fn from(error: DbError) -> Self {
        Self::Failed(error)
    }
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        let bad = StatusCode::BAD_REQUEST;
        match self {
            Self::InvalidBody => error_text(bad, "Invalid body"),
            Self::Missing => error_text(bad, "Missing recipient or message"),
            Self::Unreachable => {
                ApiError::new(code!("recipient_unreachable"), StatusCode::NOT_FOUND).into_response()
            }
            Self::UnknownMacro => ApiError::new(code!("unknown_macro"), bad).into_response(),
            Self::Failed(error) => {
                tracing::error!(%error, op = "route.unhandled", path = PATH, method = "POST");
                ApiError::internal().into_response()
            }
        }
    }
}

/// The part behind the gate.
async fn message(db: &Db, request: Request) -> Result<(), Refusal> {
    let body = read_json_within(request, MAX_BODY).await;
    let ask = Ask::read(&body.map_err(|_| Refusal::InvalidBody)?)?;
    // A visitor who leaves now has still sent it.
    let own = db.clone();
    db.run_to_end(async move { deliver(&own, &ask).await })
        .await
}

/// An optional text may be empty: that names nothing, and is stored as it is.
struct Ask {
    recipient: String,
    macro_key: String,
    listing: Option<String>,
    conversation: Option<String>,
    report: Option<String>,
}

impl Ask {
    fn read(body: &Value) -> Result<Self, Refusal> {
        let field = |name: &str| {
            let value = body.get(name);
            value::truthy(value).then(|| text::trim(&value::to_text(value)).to_owned())
        };
        let needed = |name: &str| field(name).filter(|text| !text.is_empty());
        Ok(Self {
            recipient: needed("recipientId").ok_or(Refusal::Missing)?,
            macro_key: needed("macroKey").ok_or(Refusal::Missing)?,
            listing: field("listingId"),
            conversation: field("conversationId"),
            report: field("reportId"),
        })
    }
}

/// Postgres refuses the character, so no row has it.
fn storable(texts: &[Option<&str>]) -> Result<(), Refusal> {
    if texts.iter().flatten().any(|text| text.contains('\0')) {
        return Err(Refusal::InvalidBody);
    }
    Ok(())
}

async fn deliver(db: &Db, ask: &Ask) -> Result<(), Refusal> {
    if ask.recipient.contains('\0') {
        return Err(Refusal::Unreachable);
    }
    // Postgres reads the id, as it does today: what is no uuid is an error of the database, not a missing person.
    let found: Option<(Uuid, Option<String>)> =
        sqlx::query_as(r#"SELECT "id", "locale" FROM "Profile" WHERE "id" = $1::text::uuid"#)
            .bind(&ask.recipient)
            .fetch_optional(db)
            .await
            .map_err(DbError::from)?;
    let (recipient, locale) = found.ok_or(Refusal::Unreachable)?;
    let body = localized_macro(&ask.macro_key, locale.as_deref()).ok_or(Refusal::UnknownMacro)?;

    // To the person who filed the case the notice opens that case, where details can be added, and not the chat.
    let url = own_case(db, recipient, ask)
        .await?
        .map(|id| format!("/reports/{id}"));
    let listing = ask.listing.as_deref();
    let conversation = ask.conversation.as_deref().filter(|_| url.is_none());
    storable(&[listing, conversation])?;
    sqlx::query(
        r#"INSERT INTO "Notification" ("id", "recipientId", "type", "title", "body", "actorName", "listingId", "conversationId", "url", "read", "createdAt")
        VALUES ($1, $2, 'system', 'Message from eno.vn', $3, 'eno.vn moderation', $4, $5, $6, false, $7)"#,
    )
    .bind(cuid())
    .bind(recipient)
    .bind(body)
    .bind(listing)
    .bind(conversation)
    .bind(url)
    .bind(DbTime::now())
    .execute(db.one_write())
    .await
    .map_err(DbError::from)?;
    Ok(())
}

/// The case this is about, if the recipient filed it: the one named, whatever its state, or else the newest open one about the chat or the
/// listing. A named one that is not theirs gives none.
async fn own_case(db: &Db, recipient: Uuid, ask: &Ask) -> Result<Option<String>, Refusal> {
    let named = |id: &'_ Option<String>| id.clone().filter(|id| !id.is_empty());
    if let Some(report) = named(&ask.report) {
        storable(&[Some(&report)])?;
        let found = sqlx::query_scalar(
            r#"SELECT "id" FROM "Report" WHERE "id" = $1 AND "reporterProfileId" = $2"#,
        );
        let found = found.bind(report).bind(recipient).fetch_optional(db);
        return Ok(found.await.map_err(DbError::from)?);
    }
    let (conversation, listing) = (named(&ask.conversation), named(&ask.listing));
    if conversation.is_none() && listing.is_none() {
        return Ok(None);
    }
    storable(&[conversation.as_deref(), listing.as_deref()])?;
    // NULL equals nothing, so an id that was not sent is no condition.
    let found = sqlx::query_scalar(
        r#"SELECT "id" FROM "Report" WHERE "reporterProfileId" = $1 AND "status" = 'open' AND ("conversationId" = $2 OR "listingId" = $3)
        ORDER BY "createdAt" DESC, "id" LIMIT 1"#,
    );
    let found = found.bind(recipient).bind(conversation).bind(listing);
    Ok(found.fetch_optional(db).await.map_err(DbError::from)?)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
#[path = "message_tests.rs"]
mod tests;
