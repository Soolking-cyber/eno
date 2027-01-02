//! `POST /api/webmcp` (`src/app/api/webmcp/route.ts`, `src/lib/webmcp-tools.ts`): the signed-in visitor's own tools for the AI
//! agent in their browser. Each tool but the Saved list is the MCP server's own, so its rules are the ones an MCP agent gets; the
//! answers are cut to what an agent needs. The visitor's session and nothing else: checked with the auth server, never a key.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    future::Future,
    net::IpAddr,
    sync::{Arc, OnceLock},
};

use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderValue, header},
    response::{IntoResponse, Response},
};
use eno_base::edition::EditionConfig;
use eno_core::{cx::Cx, edition_scope::EditionScope, supabase_server_fetch::SupabaseHttp};
use eno_db::{Window, sqlx};
use eno_guard::{ApiError, ClientIp, Json, code, exports, read_json};
use eno_listings::saved_listings::saved_listing_ids;
use eno_oauth::auth::ApiAuth;
use eno_session::admin::{Caller, Own, put_set_cookies};
use indexmap::IndexSet;
use js_compat::{
    text::utf16_len,
    value::{to_text, truthy},
};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::{
    mcp_messaging_tools::{self, call_in_session, parse_messaging_args},
    mcp_tool_types::{ToolError, ToolFailure},
    mcp_tools,
};

const PATH: &str = "/api/webmcp";
const CHATS: usize = 10;
const MESSAGES: usize = 12;
/// The newest messages come whole.
const WHOLE: usize = 3;
const LISTINGS: usize = 10;
const SAVED: usize = 15;
const SCOPES: [&str; 4] = [
    "messages:read",
    "messages:write",
    "listings:read",
    "listings:write",
];
/// The keys of `WEBMCP_RUN`.
const TOOLS: [&str; 9] = [
    "list_my_chats",
    "read_chat",
    "reply_in_chat",
    "decline_offer",
    "list_saved_listings",
    "list_my_listings",
    "read_my_listing",
    "update_my_listing",
    "set_my_listing_status",
];

fn is_tool(name: &str) -> bool {
    TOOLS.contains(&name)
}

/// The MCP server's tools and the one read of its own, as the answers are made from them.
trait Backend: Sync {
    /// Whether the account has a shop.
    fn has_shop(&self) -> bool;
    /// A chat tool: its arguments checked by its schema, as `/api/mcp` does.
    fn chat(
        &self,
        name: &'static str,
        args: Map<String, Value>,
    ) -> impl Future<Output = Result<Value, ToolFailure>> + Send;
    /// A shop tool, likewise.
    fn shop(
        &self,
        name: &'static str,
        args: Map<String, Value>,
    ) -> impl Future<Output = Result<Value, ToolFailure>> + Send;
    /// The saved listings that are shown here, newest first, at most `take`: `id, title, price, price_unit, status, district, city`.
    fn saved(&self, take: usize) -> impl Future<Output = Result<Vec<Saved>, ToolFailure>> + Send;
}

#[derive(Debug, sqlx::FromRow)]
struct Saved {
    id: String,
    title: String,
    price: f64,
    price_unit: String,
    status: String,
    district: Option<String>,
    city: Option<String>,
}

struct Live {
    cx: Cx,
    scope: EditionScope,
    profile: Uuid,
    /// The visitor's own: a chat opens with nothing less.
    session: Option<Uuid>,
    seller: String,
}

fn invalid(message: String) -> ToolFailure {
    ToolError::new("invalid_input", message).into()
}

fn internal(message: impl Into<String>) -> ToolFailure {
    ToolFailure::Internal(eno_core::cx::Error::Other(message.into()))
}

impl Backend for Live {
    fn has_shop(&self) -> bool {
        !self.seller.is_empty()
    }

    async fn chat(
        &self,
        name: &'static str,
        args: Map<String, Value>,
    ) -> Result<Value, ToolFailure> {
        let args = parse_messaging_args(name, &Value::Object(args)).map_err(invalid)?;
        let auth = mcp_messaging_tools::ApiAuth {
            key_id: "webmcp".to_owned(),
            seller_id: self.seller.clone(),
            profile_id: self.profile.to_string(),
        };
        call_in_session(&self.cx, &auth, self.session, name, args).await
    }

    async fn shop(
        &self,
        name: &'static str,
        args: Map<String, Value>,
    ) -> Result<Value, ToolFailure> {
        let args = mcp_tools::validate(name, Value::Object(args)).map_err(|issues| {
            let issues: Vec<String> = issues
                .iter()
                .map(|issue| format!("{}: {}", issue.path, issue.message))
                .collect();
            invalid(issues.join("; "))
        })?;
        let auth = ApiAuth {
            key_id: "webmcp".to_owned(),
            seller_id: self.seller.clone(),
            profile_id: self.profile,
            scopes: SCOPES
                .iter()
                .map(|s| (*s).to_owned())
                .collect::<IndexSet<_>>(),
        };
        mcp_tools::call(&self.cx, &auth, args).await
    }

    async fn saved(&self, take: usize) -> Result<Vec<Saved>, ToolFailure> {
        let profile = self.profile.to_string();
        let ids = saved_listing_ids(&self.cx.db, &self.scope, &profile).await;
        let mut ids = ids.map_err(|error| internal(format!("the saved listings: {error:?}")))?;
        ids.truncate(take);
        let rows: Vec<Saved> = sqlx::query_as(
            r#"SELECT l.id, l.title, l.price, l."priceUnit" AS price_unit, l.status, l.district, l.city
               FROM "Listing" l WHERE l.id = ANY($1) ORDER BY array_position($1, l.id), l.id"#,
        )
        .bind(&ids)
        .fetch_all(&self.cx.db)
        .await
        .map_err(|error| internal(format!("the saved listings: {error}")))?;
        Ok(rows)
    }
}

// ── the answers ─────────────────────────────────────────────────────────────

/// `s.length > max ? first max characters + '…' : s`.
fn cut(s: &str, max: usize) -> String {
    if utf16_len(s) > max {
        let head: String = s.chars().take(max).collect();
        format!("{head}…")
    } else {
        s.to_owned()
    }
}

fn cut_value(v: &Value, max: usize) -> Value {
    v.as_str()
        .map_or_else(|| v.clone(), |s| Value::String(cut(s, max)))
}

/// An object of the keys that are there, in this order: an `undefined` is not written.
fn object<const N: usize>(pairs: [(&str, Option<Value>); N]) -> Map<String, Value> {
    pairs
        .into_iter()
        .filter_map(|(k, v)| Some((k.to_owned(), v?)))
        .collect()
}

fn get(v: &Value, key: &str) -> Option<Value> {
    v.get(key).cloned()
}

fn rows(v: &Value, key: &str) -> Vec<Value> {
    v.get(key)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn shop_check<B: Backend>(backend: &B) -> Result<(), ToolFailure> {
    // Without a shop the seller's id is empty: never a query with it.
    if backend.has_shop() {
        return Ok(());
    }
    Err(ToolError::new(
        "no_shop",
        "This account has no listings of its own yet. fill_post_form starts the first one.",
    )
    .into())
}

/// What a listing shows of being public: `verified && status !== 'hidden'`.
fn public(l: &Value) -> Value {
    let verified = l.get("verified");
    if truthy(verified) {
        Value::Bool(l.get("status").and_then(Value::as_str) != Some("hidden"))
    } else {
        verified.cloned().unwrap_or(Value::Null)
    }
}

/// `WEBMCP_RUN[name]`. `args` is what the caller sent; only what a tool reads goes on.
async fn run<B: Backend>(
    backend: &B,
    name: &str,
    args: &Map<String, Value>,
) -> Result<Value, ToolFailure> {
    let arg = |key: &str| args.get(key).cloned();
    let answer = match name {
        "list_my_chats" => {
            let got = backend
                .chat(
                    "list_conversations",
                    object([("unread_only", arg("unread_only"))]),
                )
                .await?;
            let all = rows(&got, "conversations");
            let chats: Vec<Value> = all
                .iter()
                .take(CHATS)
                .map(|c| {
                    Value::Object(object([
                        ("chat_id", get(c, "id")),
                        ("with", get(c, "with")),
                        (
                            "listing_title",
                            get(c, "listing_title").map(|v| cut_value(&v, 80)),
                        ),
                        ("listing_price", get(c, "listing_price")),
                        ("your_role", get(c, "your_role")),
                        ("unread", get(c, "unread")),
                        (
                            "last_message",
                            get(c, "last_message").map(|v| cut_value(&v, 100)),
                        ),
                        ("last_message_at", get(c, "last_message_at")),
                        ("last_offer", get(c, "last_offer")),
                    ]))
                })
                .collect();
            json!({ "chats": chats, "more": all.len() > CHATS })
        }
        "read_chat" => {
            let t = backend
                .chat(
                    "get_conversation",
                    object([("conversation_id", arg("chat_id"))]),
                )
                .await?;
            let all = rows(&t, "messages");
            let l = t.get("listing").cloned().unwrap_or(Value::Null);
            let messages: Vec<Value> = all
                .iter()
                .enumerate()
                // An older offer still waiting for the visitor stays in: declining it needs its id.
                .filter(|(i, m)| {
                    *i + MESSAGES >= all.len()
                        || (m["from"] == "them" && m["offer"]["status"] == "pending")
                })
                .map(|(i, m)| {
                    let body = get(m, "text").map(|v| {
                        if i + WHOLE >= all.len() {
                            v
                        } else {
                            cut_value(&v, 200)
                        }
                    });
                    Value::Object(object([
                        ("id", get(m, "id")),
                        ("from", get(m, "from")),
                        ("by_ai", get(m, "by_ai")),
                        ("kind", get(m, "kind")),
                        ("text", body),
                        ("offer", get(m, "offer")),
                        ("sent_at", get(m, "sent_at")),
                    ]))
                })
                .collect();
            let listing = object([
                ("id", get(&l, "id")),
                ("title", get(&l, "title").map(|v| cut_value(&v, 80))),
                ("price", get(&l, "price")),
            ]);
            Value::Object(object([
                ("chat_id", get(&t, "id")),
                ("with", get(&t, "with")),
                ("your_role", get(&t, "your_role")),
                ("listing", Some(Value::Object(listing))),
                ("messages", Some(Value::Array(messages))),
                ("earlier", Some(Value::Bool(all.len() > MESSAGES))),
            ]))
        }
        "reply_in_chat" => {
            let args = object([
                ("conversation_id", arg("chat_id")),
                ("message", arg("message")),
            ]);
            let r = backend.chat("send_message", args).await?;
            json!({ "message": format!("Sent, labelled as an AI assistant's (🤖 AI). The chat: {}", to_text(r.get("app_url"))) })
        }
        "decline_offer" => {
            let args = object([
                ("conversation_id", arg("chat_id")),
                ("message_id", arg("offer_id")),
            ]);
            let r = backend.chat("decline_offer", args).await?;
            json!({ "message": format!("Declined. The chat: {}", to_text(r.get("app_url"))) })
        }
        "list_saved_listings" => {
            let saved = backend.saved(SAVED + 1).await?;
            let listings: Vec<Value> = saved
                .iter()
                .take(SAVED)
                .map(|l| {
                    let place: Vec<&str> = [&l.district, &l.city]
                        .into_iter()
                        .filter_map(|p| p.as_deref().filter(|p| !p.is_empty()))
                        .collect();
                    json!({
                        "id": l.id, "title": cut(&l.title, 80), "price": l.price,
                        "price_unit": l.price_unit, "status": l.status, "place": place.join(", "),
                    })
                })
                .collect();
            json!({ "listings": listings, "more": saved.len() > SAVED })
        }
        "list_my_listings" => {
            shop_check(backend)?;
            let args = object([
                ("limit", Some(json!(LISTINGS))),
                ("cursor", arg("cursor")),
                ("status", arg("status")),
            ]);
            let r = backend.shop("list_listings", args).await?;
            let listings: Vec<Value> = rows(&r, "listings")
                .iter()
                .map(|l| {
                    Value::Object(object([
                        ("id", get(l, "id")),
                        ("title", get(l, "title").map(|v| cut_value(&v, 80))),
                        ("price", get(l, "price")),
                        ("price_unit", get(l, "priceUnit")),
                        ("status", get(l, "status")),
                        ("public", Some(public(l))),
                        ("views", get(l, "views")),
                        ("leads", get(l, "contactCount")),
                    ]))
                })
                .collect();
            Value::Object(object([
                ("listings", Some(Value::Array(listings))),
                ("next_cursor", get(&r, "next_cursor")),
            ]))
        }
        // The whole text, never cut: the update replaces it whole.
        "read_my_listing" => {
            shop_check(backend)?;
            let r = backend
                .shop("get_listing", object([("id", arg("listing_id"))]))
                .await?;
            let Some(l) = r.get("listing").filter(|l| !l.is_null()) else {
                return Err(ToolError::new("not_found", "That listing is no longer there.").into());
            };
            Value::Object(object([
                ("id", get(l, "id")),
                ("title", get(l, "title")),
                ("description", get(l, "description")),
                ("price", get(l, "price")),
                ("price_unit", get(l, "priceUnit")),
                ("condition", get(l, "condition")),
                ("status", get(l, "status")),
                ("public", Some(public(l))),
                ("url", get(l, "url")),
            ]))
        }
        "update_my_listing" => {
            let changes = ["title", "description", "price", "condition"];
            if changes.iter().all(|k| !args.contains_key(*k)) {
                return Err(invalid(
                    "Give at least one of title, description, price or condition.".to_owned(),
                ));
            }
            shop_check(backend)?;
            let sent = object([
                ("id", arg("listing_id")),
                ("title", arg("title")),
                ("description", arg("description")),
                ("price", arg("price")),
                ("condition", arg("condition")),
            ]);
            let r = backend.shop("update_listing", sent).await?;
            let held = if truthy(r.get("held")) {
                ", but the listing is off the site until eno has checked it"
            } else if truthy(r.get("unpublished")) {
                ", but the listing is not shown on the site"
            } else {
                ""
            };
            json!({ "message": format!("Saved{held}. The listing's id: {}", to_text(args.get("listing_id"))) })
        }
        "set_my_listing_status" => {
            shop_check(backend)?;
            let sent = object([("id", arg("listing_id")), ("status", arg("status"))]);
            let r = backend.shop("set_listing_status", sent).await?;
            // "active" is not yet "public": a listing can still be waiting for eno's check. A failed look says only what is known.
            let now = if r["status"] == "active" {
                backend
                    .shop("get_listing", object([("id", arg("listing_id"))]))
                    .await
                    .ok()
            } else {
                None
            };
            let waiting = now.is_some_and(|now| now["listing"]["verified"] == false);
            let wait = if waiting {
                ", but not public yet: it waits for a check by eno"
            } else {
                ""
            };
            json!({ "message": format!("The listing is now {}{wait}.", to_text(r.get("status"))) })
        }
        _ => return Err(internal("webmcp: no such tool")),
    };
    Ok(answer)
}

/// `runWebmcpTool`: the tool's answer, or `{ error }` with the reason, the detail of a refused edit with it.
async fn answer_of<B: Backend>(
    backend: &B,
    name: &str,
    args: &Map<String, Value>,
) -> Result<Value, ToolFailure> {
    match run(backend, name, args).await {
        Err(ToolFailure::Tool(error)) => {
            let said = match error.detail.as_deref().filter(|d| !d.is_empty()) {
                Some(detail) => format!("{} ({detail})", error.message),
                None => error.message.into_owned(),
            };
            Ok(json!({ "error": said }))
        }
        other => other,
    }
}

// ── the route ───────────────────────────────────────────────────────────────

/// `{ tool, input? }`; other keys are dropped.
fn body_of(v: &Value) -> Option<(String, Map<String, Value>)> {
    let v = v.as_object()?;
    let tool = v.get("tool")?.as_str().filter(|t| is_tool(t))?;
    let input = match v.get("input") {
        None => Map::new(),
        Some(input) => input.as_object()?.clone(),
    };
    Some((tool.to_owned(), input))
}

struct Shared {
    auth: OnceLock<Result<Option<SupabaseHttp>, String>>,
    scope: OnceLock<Option<EditionScope>>,
}

pub fn routes() -> Router<Cx> {
    let shared = Arc::new(Shared {
        auth: OnceLock::new(),
        scope: OnceLock::new(),
    });
    let post = async move |State(cx): State<Cx>, request: Request| call(cx, &shared, request).await;
    Router::new().route(PATH, exports().post(post).done())
}

fn unhandled(error: impl std::fmt::Display) -> Response {
    tracing::error!(%error, op = "route.unhandled", path = PATH);
    ApiError::internal().into_response()
}

async fn call(cx: Cx, shared: &Shared, request: Request) -> Response {
    let Ok(Some(http)) = shared.auth.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
        tracing::error!(path = PATH, "no sign-in with these settings");
        return ApiError::auth_required().into_response();
    };
    let visitor = request.extensions().get::<ClientIp>();
    let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
    // No sign-in record here: until sign-in moves, only Next writes it.
    let caller = Caller::new(&cx, http, request.headers(), visitor);
    // `account()`: the login may not read the whole row, and Next notes the visit and the credit for a confirmed phone.
    let mut answer = match caller.account().await {
        Ok(Some(account)) => {
            let own = Own {
                id: account.id,
                session: caller.session_id().await,
            };
            signed_in(cx.clone(), shared, own, request).await
        }
        Ok(None) => ApiError::auth_required().into_response(),
        Err(error) => unhandled(error),
    };
    put_set_cookies(&caller, answer.headers_mut());
    answer
}

async fn signed_in(cx: Cx, shared: &Shared, own: Own, request: Request) -> Response {
    let profile = own.id;
    // Strict: these tools write, so an unsure limiter refuses.
    let limit = cx
        .db
        .rate_limit_strict("webmcp-tool", &profile.to_string(), 30, Window::minutes(1))
        .await;
    if !limit.success {
        return ApiError::rate_limited(limit.reset_sec).into_response();
    }
    let value = match read_json(request).await {
        Ok(value) => value,
        Err(error) if error.status == axum::http::StatusCode::PAYLOAD_TOO_LARGE => {
            return error.into_response();
        }
        Err(_) => return invalid_body(),
    };
    let Some((tool, input)) = body_of(&value) else {
        return invalid_body();
    };
    let scope = shared.scope.get_or_init(|| {
        let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned));
        edition
            .ok()
            .map(|edition| EditionScope::new(cx.db.clone(), &edition))
    });
    let Some(scope) = scope.clone() else {
        return unhandled("the edition of the site is not set");
    };
    let seller: Result<Option<String>, _> =
        sqlx::query_scalar(r#"SELECT id FROM "Seller" WHERE "ownerId" = $1"#)
            .bind(profile)
            .fetch_optional(&cx.db)
            .await;
    let seller = match seller {
        Ok(seller) => seller.unwrap_or_default(),
        Err(error) => return unhandled(error),
    };
    let backend = Live {
        cx: cx.clone(),
        scope,
        profile,
        session: own.session,
        seller,
    };
    match answer_of(&backend, &tool, &input).await {
        Ok(answer) => {
            let private = HeaderValue::from_static("private, no-store");
            ([(header::CACHE_CONTROL, private)], Json(answer)).into_response()
        }
        Err(failure) => unhandled(format!("{failure:?}")),
    }
}

fn invalid_body() -> Response {
    ApiError::new(code!("invalid_body"), axum::http::StatusCode::BAD_REQUEST).into_response()
}

#[cfg(test)]
#[path = "webmcp_tests.rs"]
mod tests;
