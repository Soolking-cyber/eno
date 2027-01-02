//! `src/lib/mcp/messaging-tools.ts`; unit `shared:lib/mcp#3`, note `shared-lib_mcp-3.md`.
//!
//! The six chat tools of the signed-in MCP server. Each goes THROUGH the function behind the chat route a person's own tap would hit,
//! as an agent of that person, so blocks, enforcement, offer guards and notifications are the route's, not a copy. What this layer adds:
//! the "🤖 AI:" mark, no contact or payment details, budgets of its own (per person), no teacher or desk threads, and a store-review test
//! account never writes to a real person.
//!
//! The names, texts and JSON schemas of `tools/list` come from `rust/contract/mcp-messaging-tools.json`. [`parse_messaging_args`] is the
//! `zod` parse of the dispatcher (after the retired arguments, before the limit); [`call_messaging_tool`] is the handler.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::{Arc, LazyLock, OnceLock};

use axum::response::{IntoResponse, Response};
use eno_base::{
    edition::EditionConfig, log::log_info, review_seat_accounts::STORE_REVIEW_SEAT_EMAILS,
    taxonomy::takes_offers, teachers_constants::TEACHER_LISTING_TYPE,
};
use eno_chat::routes::{
    conversations::{self, Conversations},
    conversations_id::{ReadFlags, Reader, Threads},
    conversations_id_messages::ThreadMessages,
    conversations_id_offer,
};
use eno_core::{
    cx::{Cx, Error},
    edition_scope::EditionScope,
};
use eno_db::{DbError, Window};
use eno_guard::ApiError;
use eno_oauth::{
    agent_text::{AI_PREFIX, CONTACT_RULE, agent_text_problem, is_eno_desk},
    protected_resource::Site,
};
use eno_session::agent_actor::AgentActor;
use js_compat::{
    number,
    text::{trim, utf16_len, utf16_truncate},
    value::truthy,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::mcp_tool_types::{McpTool, ToolAnnotations, ToolDef, ToolError, ToolFailure, ToolScope};

/// The body of an agent's offer with no note: the disclosure alone.
const AI_ONLY: &str = "🤖 AI";
const TEXT_MAX: usize = 1800;
const CONVERSATIONS_PER_CALL: usize = 50;
const MESSAGES_PER_CALL: usize = 50;

/// Agent budgets, per person, on top of the route's own (which an agent spends in its own `agent:` bucket).
#[derive(Clone, Copy, Debug)]
pub struct AgentLimits;

impl AgentLimits {
    pub const NEW_THREADS_PER_DAY: i32 = eno_oauth::agent_text::AGENT_NEW_THREADS_PER_DAY;
    pub const SENDS_PER_DAY: i32 = 150;
    pub const SENDS_PER_CONVERSATION_PER_DAY: i32 = 30;
    pub const OFFERS_PER_CONVERSATION_PER_DAY: i32 = 3;
    /// Messages from this person's agent in a row with no answer from the other side.
    pub const UNANSWERED_IN_A_ROW: usize = 3;
}

/// Which side of an offer the agent's person is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Buyer,
    Seller,
}

/// An offer must be a real amount in VND, near the asking price.
#[must_use]
pub fn offer_problem(amount: f64, listing_price: Option<f64>, role: Role) -> Option<String> {
    let whole = amount.is_finite() && amount.fract() == 0.0;
    if !whole || amount < 10_000.0 {
        return Some(
            "amount is a whole number of VND, at least 10.000 đ (3.5 million is 3500000).".into(),
        );
    }
    let Some(price) = listing_price.filter(|price| *price > 0.0) else {
        return Some(
            "This listing has no asking price: ask the seller for it before making an offer."
                .into(),
        );
    };
    let seller = role == Role::Seller;
    let (low, high, low_percent, high_percent) = if seller {
        (0.7, 1.5, 70, 150)
    } else {
        (0.2, 1.1, 20, 110)
    };
    let shown = number::to_string(price);
    if amount < (price * low).ceil() {
        let why = if seller {
            ": a seller's agent may not go that low; the person can, in the app"
        } else {
            ""
        };
        return Some(format!(
            "That is under {low_percent}% of the asking price ({shown} VND){why}. Amounts are in VND: 3.5 million is 3500000."
        ));
    }
    if amount > (price * high).floor() {
        let why = if seller {
            ""
        } else {
            ": a buyer's agent may not go that high; the person can, in the app"
        };
        return Some(format!(
            "That is over {high_percent}% of the asking price ({shown} VND){why}."
        ));
    }
    None
}

// ---- What `tools/list` prints.

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Printed {
    name: String,
    title: String,
    description: String,
    scope: String,
    annotations: ToolAnnotations,
    input_schema: Value,
    output_schema: Value,
    retired: Vec<(String, String)>,
}

#[derive(Deserialize)]
struct Contract {
    tools: Vec<Printed>,
}

static CONTRACT: LazyLock<Contract> = LazyLock::new(|| {
    let text = include_str!("../../../contract/mcp-messaging-tools.json");
    serde_json::from_str(text).unwrap_or_else(|error| {
        // The test `the_six_tools` reads it: a broken file fails there.
        tracing::error!(%error, "mcp-messaging-tools.json is unreadable");
        Contract { tools: Vec::new() }
    })
});

static RETIRED: LazyLock<Vec<Vec<(&'static str, &'static str)>>> = LazyLock::new(|| {
    let tools = CONTRACT.tools.iter();
    tools
        .map(|tool| {
            let pairs = tool.retired.iter();
            pairs.map(|(a, b)| (a.as_str(), b.as_str())).collect()
        })
        .collect()
});

fn scope_of(text: &str) -> ToolScope {
    if text == ToolScope::MessagesWrite.as_str() {
        ToolScope::MessagesWrite
    } else {
        ToolScope::MessagesRead
    }
}

/// `MESSAGING_TOOLS`, in its order.
#[must_use]
pub fn messaging_tools() -> [McpTool; 6] {
    std::array::from_fn(|at| match (CONTRACT.tools.get(at), RETIRED.get(at)) {
        (Some(tool), Some(retired)) => McpTool {
            def: ToolDef {
                name: &tool.name,
                title: &tool.title,
                description: &tool.description,
                scope: scope_of(&tool.scope),
                annotations: tool.annotations,
                retired,
            },
            input: tool.input_schema.clone(),
            output: tool.output_schema.clone(),
        },
        // Not reachable with a readable contract.
        _ => McpTool {
            def: ToolDef {
                name: "",
                title: "",
                description: "",
                scope: ToolScope::MessagesRead,
                annotations: ToolAnnotations {
                    read_only_hint: true,
                    destructive_hint: false,
                    idempotent_hint: true,
                    open_world_hint: false,
                },
                retired: &[],
            },
            input: Value::Null,
            output: Value::Null,
        },
    })
}

fn kind_of(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

/// The `zod` parse of a tool's arguments: unknown keys are dropped, and the error is every issue, in the order of the schema.
///
/// # Errors
/// The message of the `invalid_input` refusal.
pub fn parse_messaging_args(name: &str, raw: &Value) -> Result<Map<String, Value>, String> {
    let Value::Object(raw) = raw else {
        let got = kind_of(raw);
        return Err(format!(
            "(root): Invalid input: expected object, received {got}"
        ));
    };
    let tool = CONTRACT.tools.iter().find(|tool| tool.name == name);
    let schema = tool.map(|tool| &tool.input_schema);
    let properties = schema.and_then(|s| s.get("properties")?.as_object());
    let required = schema.and_then(|s| s.get("required")?.as_array());
    let mut parsed = Map::new();
    let mut issues = Vec::new();
    for (key, property) in properties.into_iter().flatten() {
        let wanted = property
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        match raw.get(key) {
            Some(value) if kind_of(value) == wanted => {
                parsed.insert(key.clone(), value.clone());
            }
            Some(value) => issues.push(format!(
                "{key}: Invalid input: expected {wanted}, received {}",
                kind_of(value)
            )),
            None if required.is_some_and(|r| r.iter().any(|k| k == key.as_str())) => {
                issues.push(format!(
                    "{key}: Invalid input: expected {wanted}, received undefined"
                ));
            }
            None => {}
        }
    }
    if issues.is_empty() {
        Ok(parsed)
    } else {
        Err(issues.join("; "))
    }
}

// ---- What a call reads and writes.

/// The listing `toListing` looks at.
#[derive(Clone, Debug, Deserialize, sqlx::FromRow)]
struct Wanted {
    price: f64,
    listing_type: String,
    negotiable: bool,
    seller_id: String,
    owner_id: Option<String>,
}

/// Who is on the two sides of a thread.
#[derive(Clone, Debug, Deserialize, sqlx::FromRow)]
struct Sides {
    buyer: String,
    seller_profile: Option<String>,
    owner: Option<String>,
}

/// What the inbox does not say of a thread.
#[derive(Clone, Debug, Deserialize, sqlx::FromRow)]
struct Fact {
    id: String,
    buyer: String,
    seller_id: String,
    listing_type: Option<String>,
    price: Option<f64>,
    negotiable: Option<bool>,
}

/// A call of one of the five chat routes.
#[derive(Debug)]
enum Call<'a> {
    Inbox,
    Thread(&'a str),
    Start(Value),
    Send(&'a str, Value),
    Offer(&'a str, Value),
}

/// Everything outside this file: the database, the limiter and the chat routes. The tests replay the TypeScript against a fake one.
trait World: Sync {
    /// Whether the account is a store-review test account. None: no such profile.
    async fn seat(&self, profile: &str) -> Result<Option<bool>, Error>;
    async fn listing(&self, id: &str) -> Result<Option<Wanted>, Error>;
    /// The thread of `me` as the buyer about this listing.
    async fn thread_of_listing(&self, me: &str, listing: &str) -> Result<Option<String>, Error>;
    /// The newest thread of `me` with this seller about any listing.
    async fn newest_thread_with(&self, me: &str, seller: &str) -> Result<Option<String>, Error>;
    async fn sides(&self, conversation: &str) -> Result<Option<Sides>, Error>;
    async fn facts(&self, ids: &[String]) -> Result<Vec<Fact>, Error>;
    async fn listing_type(&self, id: &str) -> Result<Option<String>, Error>;
    /// The status and body the route would answer.
    async fn route(&self, call: Call<'_>) -> (u16, Value);
    /// Strict, over 24 hours: whether it passed, and the seconds to the reset.
    async fn limit(&self, bucket: &str, key: &str, limit: i32) -> (bool, i32);
}

type Outcome<T> = Result<T, ToolFailure>;

fn refused<T>(code: &'static str, message: impl Into<String>) -> Outcome<T> {
    Err(ToolError::new(code, message.into()).into())
}

fn failed(what: impl Into<String>) -> ToolFailure {
    ToolFailure::Internal(Error::Other(what.into()))
}

fn id_arg(value: Option<&Value>, name: &str) -> Outcome<String> {
    let id = value.and_then(Value::as_str).map(trim).unwrap_or_default();
    let fits = (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if !fits {
        return refused(
            "invalid_input",
            format!("{name} is an id such as cmh0q2x8f0001…"),
        );
    }
    Ok(id.to_owned())
}

fn text_arg(value: Option<&Value>) -> Outcome<String> {
    let Some(value) = value else {
        return Ok(String::new());
    };
    let Some(text) = value.as_str() else {
        return refused("invalid_input", "message is text.");
    };
    let text = trim(text);
    if utf16_len(text) > TEXT_MAX {
        return refused(
            "invalid_input",
            format!("message is at most {TEXT_MAX} characters."),
        );
    }
    Ok(text.to_owned())
}

fn amount_arg(value: Option<&Value>) -> Outcome<Option<f64>> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(value) => match value.as_f64().filter(|n| n.is_finite()) {
            Some(amount) => Ok(Some(amount)),
            None => refused("invalid_input", "amount is a number of VND."),
        },
    }
}

/// A number as `JSON.stringify` writes it: 18000000, not 18000000.0.
fn js_number(n: f64) -> Value {
    if n.fract() == 0.0 && n.abs() < 9e15 {
        Value::from(n as i64)
    } else {
        Value::from(n)
    }
}

/// The value of a key, null where it is missing.
fn field(value: &Value, key: &str) -> Value {
    value.get(key).cloned().unwrap_or_default()
}

fn amount_field(value: &Value, key: &str) -> Value {
    value
        .get(key)
        .and_then(Value::as_f64)
        .map_or(Value::Null, js_number)
}

fn text_of<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn issuer_url(issuer: &str, kind: &str, id: &str) -> String {
    format!("{issuer}/{kind}/{id}")
}

fn outgoing(text: &str) -> String {
    if text.is_empty() {
        AI_ONLY.to_owned()
    } else {
        format!("{AI_PREFIX}{text}")
    }
}

fn send_body(text: String, amount: Option<f64>) -> Value {
    let mut body = Map::new();
    body.insert("body".to_owned(), text.into());
    if let Some(amount) = amount {
        body.insert("offerAmount".to_owned(), js_number(amount));
    }
    Value::Object(body)
}

/// The route's refusal, in words an agent can act on.
fn refusal(status: u16, data: &Value) -> ToolError {
    let code = match data.get("error").and_then(Value::as_str) {
        Some(code) => code.to_owned(),
        None => match status {
            403 => "forbidden",
            404 => "not_found",
            429 => "rate_limited",
            _ => "failed",
        }
        .to_owned(),
    };
    let words = match code.as_str() {
        "not_found" => "Not found, or not yours to see.",
        "forbidden" => "Not allowed for this account in this conversation.",
        "blocked" => "One of you has blocked the other, so this conversation is closed.",
        "own_listing" => "That is your own listing.",
        "not_negotiable" => {
            "This listing has a fixed price: it takes no offers. Send a message instead."
        }
        "listing_unavailable" => "The listing is no longer on sale.",
        "reference_listing" => {
            "This listing is answered on the site it came from; send the person its page instead."
        }
        "not_actionable" => {
            "That offer can no longer be answered (it was already answered, withdrawn or countered)."
        }
        "rate_limited" => "Too many messages too quickly. Wait a little and try again.",
        "empty" => "Nothing to send: give a message or an offer.",
        "auth_required" => "Sign in again.",
        _ if status == 403 => "This account cannot send messages right now.",
        _ => "The request failed. Try again shortly.",
    };
    ToolError::new(code, words)
}

/// The id of what a route made, on a 200.
fn made(status: u16, data: &Value) -> Result<String, ToolError> {
    match data.get("id").and_then(Value::as_str) {
        Some(id) if status == 200 => Ok(id.to_owned()),
        _ => Err(refusal(status, data)),
    }
}

async fn budget<W: World>(w: &W, bucket: &str, key: &str, limit: i32, what: String) -> Outcome<()> {
    let (passed, reset_sec) = w.limit(bucket, key, limit).await;
    if !passed {
        let minutes = (f64::from(reset_sec) / 60.0).ceil();
        return refused(
            "rate_limited",
            format!(
                "{what} Try again in about {} minutes.",
                number::to_string(minutes)
            ),
        );
    }
    Ok(())
}

async fn day_budget<W: World>(w: &W, me: &str) -> Outcome<()> {
    let limit = AgentLimits::SENDS_PER_DAY;
    let what = format!("This person's agent has sent {limit} messages today.");
    budget(w, "agent-send", &format!("agent:{me}"), limit, what).await
}

/// The per-conversation budgets, charged only after every check that can refuse the call has passed.
async fn thread_budgets<W: World>(
    w: &W,
    me: &str,
    conversation: &str,
    offering: bool,
) -> Outcome<()> {
    let key = format!("agent:{me}:{conversation}");
    let limit = AgentLimits::SENDS_PER_CONVERSATION_PER_DAY;
    let what = format!("This person's agent has sent {limit} messages in this conversation today.");
    budget(w, "agent-send-convo", &key, limit, what).await?;
    if offering {
        let limit = AgentLimits::OFFERS_PER_CONVERSATION_PER_DAY;
        let what =
            format!("This person's agent has made {limit} offers in this conversation today.");
        budget(w, "agent-offer-convo", &key, limit, what).await?;
    }
    Ok(())
}

/// Whether the account is a store-review test account.
async fn writer_checks<W: World>(w: &W, me: &str) -> Outcome<bool> {
    match w.seat(me).await? {
        Some(seat) => Ok(seat),
        None => refused("auth_required", "This account no longer exists."),
    }
}

/// ⛔ A store-review seat never writes to a real person, only to another seat. None at all (an ownerless shop) is no seat.
async fn only_seats<W: World>(w: &W, counterparts: Vec<Option<String>>) -> Outcome<()> {
    let mut ids: Vec<String> = Vec::new();
    for id in counterparts.into_iter().flatten() {
        if !id.is_empty() && !ids.contains(&id) {
            ids.push(id);
        }
    }
    let mut all = !ids.is_empty();
    for id in &ids {
        all &= w.seat(id).await? == Some(true);
    }
    if !all {
        return refused(
            "test_account",
            "This is a store-review test account: it can message only the other review account, not real people.",
        );
    }
    Ok(())
}

/// Every id the other side of a thread has.
async fn counterparts<W: World>(
    w: &W,
    me: &str,
    conversation: &str,
) -> Outcome<Vec<Option<String>>> {
    Ok(match w.sides(conversation).await? {
        None => Vec::new(),
        Some(c) if c.buyer == me => vec![c.seller_profile, c.owner],
        Some(c) => vec![Some(c.buyer)],
    })
}

/// The thread as the person would see it, refused when it is not a buyer to seller chat an agent may be in.
async fn read_thread<W: World>(w: &W, conversation: &str) -> Outcome<Value> {
    let (status, thread) = w.route(Call::Thread(conversation)).await;
    if status != 200 {
        return Err(refusal(status, &thread).into());
    }
    if text_of(&thread, "kind") != "listing"
        || !truthy(thread.get("listing"))
        || truthy(thread.get("desk"))
        || truthy(thread.get("teacher"))
    {
        return refused(
            "not_available_to_agents",
            "This conversation (the eno team, support or a teacher) is open in the app only, not to agents.",
        );
    }
    Ok(thread)
}

fn messages(thread: &Value) -> &[Value] {
    let list = thread.get("messages").and_then(Value::as_array);
    list.map(Vec::as_slice).unwrap_or_default()
}

fn by_agent(message: &Value) -> bool {
    text_of(message, "body").starts_with(AI_ONLY)
}

/// Not into a closed thread, and not a 4th unanswered agent message.
fn thread_checks(thread: &Value) -> Outcome<()> {
    if truthy(thread.get("closed")) {
        return refused(
            "blocked",
            "One of you has blocked the other, so this conversation is closed.",
        );
    }
    let mine = messages(thread)
        .iter()
        .rev()
        .take_while(|m| truthy(m.get("mine")));
    let run = mine.filter(|m| by_agent(m)).count();
    if run >= AgentLimits::UNANSWERED_IN_A_ROW {
        return refused(
            "waiting_for_reply",
            format!(
                "This person's agent has sent {run} messages in a row with no answer. Wait for the other side to reply."
            ),
        );
    }
    Ok(())
}

fn contact_check(text: &str) -> Outcome<()> {
    match (!text.is_empty())
        .then(|| agent_text_problem(text))
        .flatten()
    {
        Some(problem) => refused("contact_details", format!("{problem} {CONTACT_RULE}")),
        None => Ok(()),
    }
}

struct Reached {
    conversation: String,
    created: bool,
    message: Option<String>,
}

/// Who calls, and the address its links start with.
struct Asking<'a> {
    me: &'a str,
    key_id: &'a str,
    issuer: &'a str,
    tool: &'a str,
}

impl Asking<'_> {
    fn log(&self, conversation: &str, rest: [(&str, Value); 2]) {
        let mut ctx = Map::new();
        ctx.insert("op".to_owned(), "agent.message".into());
        ctx.insert("keyId".to_owned(), self.key_id.into());
        ctx.insert("conversationId".to_owned(), conversation.into());
        for (key, value) in rest {
            if !value.is_null() {
                ctx.insert(key.to_owned(), value);
            }
        }
        log_info(&format!("[agent] {}", self.tool), ctx);
    }
}

/// To a listing's seller: this listing's thread, else the person's newest thread with that seller, else a new one.
async fn to_listing<W: World>(
    w: &W,
    asking: &Asking<'_>,
    listing_id: &str,
    text: &str,
    amount: Option<f64>,
) -> Outcome<Reached> {
    let me = asking.me;
    contact_check(text)?;
    let seat = writer_checks(w, me).await?;
    let Some(listing) = w.listing(listing_id).await? else {
        return refused("not_found", "No listing has that id.");
    };
    // A platform-held listing (imported, linked, a desk's) has no person behind it to negotiate with.
    let owner = listing.owner_id.clone().filter(|id| !id.is_empty());
    if owner.is_none() || is_eno_desk(&listing.seller_id) {
        return refused(
            "not_available_to_agents",
            "This listing has no seller on eno for an agent to message; send the person its page instead.",
        );
    }
    if listing.listing_type == TEACHER_LISTING_TYPE {
        return refused(
            "not_available_to_agents",
            "Teacher profiles are contacted from the app, not by agents.",
        );
    }
    if seat {
        only_seats(w, vec![owner]).await?;
    }
    if let Some(amount) = amount {
        // Refused here, before the route: refused offers on fixed-price listings cost the person trust.
        if !takes_offers(listing.negotiable, Some(&listing.listing_type)) {
            return refused(
                "not_negotiable",
                "This listing has a fixed price: it takes no offers. Send a message instead.",
            );
        }
        if let Some(bad) = offer_problem(amount, Some(listing.price), Role::Buyer) {
            return refused("invalid_offer", bad);
        }
    }
    let same = w.thread_of_listing(me, listing_id).await?;
    let mut existing = match &same {
        Some(id) => Some(id.clone()),
        None => w.newest_thread_with(me, &listing.seller_id).await?,
    };
    if let Some(id) = &existing {
        // A thread the agent may not read (gone, a desk's, a teacher's) is not one the route reuses for this listing.
        match read_thread(w, id).await {
            Ok(thread) => thread_checks(&thread)?,
            Err(ToolFailure::Tool(e))
                if e.code == "not_available_to_agents" || e.code == "not_found" =>
            {
                existing = None;
            }
            Err(other) => return Err(other),
        }
    }
    // Every budget that can refuse the OFFER is charged before the first post, so a refusal never leaves a lone opener.
    if amount.is_some() && existing.is_none() {
        let limit = AgentLimits::OFFERS_PER_CONVERSATION_PER_DAY;
        let what = format!("This person's agent has made {limit} offers on this listing today.");
        let key = format!("agent:{me}:{listing_id}");
        budget(w, "agent-offer-new", &key, limit, what).await?;
    }
    if existing.is_none() {
        let limit = AgentLimits::NEW_THREADS_PER_DAY;
        let what = format!("This person's agent has started {limit} conversations today.");
        budget(w, "agent-thread-new", &format!("agent:{me}"), limit, what).await?;
    }
    day_budget(w, me).await?;
    if let Some(id) = &existing {
        thread_budgets(w, me, id, amount.is_some()).await?;
    }
    // The person already has THIS listing's thread: one send, the note on the offer row, exactly as send_message.
    if let Some(id) = existing.as_ref().filter(|id| same.as_ref() == Some(*id)) {
        let body = send_body(outgoing(text), amount);
        let (status, data) = w.route(Call::Send(id, body)).await;
        let message = made(status, &data)?;
        asking.log(
            id,
            [
                ("created", false.into()),
                ("offer", amount.is_some().into()),
            ],
        );
        return Ok(Reached {
            conversation: id.clone(),
            created: false,
            message: Some(message),
        });
    }
    // ⛔ The text opens the thread; the offer follows through the thread's own send, so that the offer row itself carries the AI mark.
    let start = json!({ "listingId": listing_id, "message": outgoing(text) });
    let (status, data) = w.route(Call::Start(start)).await;
    let conversation = made(status, &data)?;
    // The thread exists but the words were not posted: say so, never "sent".
    if data.get("discardedInput") == Some(&Value::Bool(true))
        || data.get("message") == Some(&Value::Null)
    {
        return refused(
            "not_sent",
            format!(
                "The conversation exists but this message was not posted. Ask the person to open it in the app: {}",
                issuer_url(asking.issuer, "messages", &conversation)
            ),
        );
    }
    let mut message = None;
    if let Some(amount) = amount {
        // The text is already sent: a refusal from here on must say so, or the agent retries and the seller gets it twice.
        let offer = async {
            if existing.is_none() {
                thread_budgets(w, me, &conversation, false).await?;
            }
            let body = send_body(AI_ONLY.to_owned(), Some(amount));
            let (status, data) = w.route(Call::Send(&conversation, body)).await;
            Ok::<_, ToolFailure>(made(status, &data)?)
        };
        message = Some(offer.await.map_err(|error| {
            match error {
                ToolFailure::Tool(e) => ToolError::new(
                    e.code,
                    format!("The message was sent, but the offer was not: {}", e.message),
                )
                .into(),
                other => other,
            }
        })?);
    }
    let created = data.get("created") == Some(&Value::Bool(true));
    asking.log(
        &conversation,
        [
            ("created", created.into()),
            ("offer", amount.is_some().into()),
        ],
    );
    Ok(Reached {
        conversation,
        created,
        message,
    })
}

/// Into a conversation the person is in: a message, or an offer or counter-offer.
async fn in_thread<W: World>(
    w: &W,
    asking: &Asking<'_>,
    conversation: &str,
    text: &str,
    amount: Option<f64>,
) -> Outcome<String> {
    let me = asking.me;
    contact_check(text)?;
    let seat = writer_checks(w, me).await?;
    let thread = read_thread(w, conversation).await?;
    if seat {
        let others = counterparts(w, me, conversation).await?;
        only_seats(w, others).await?;
    }
    if let Some(amount) = amount {
        let listing = field(&thread, "listing");
        if listing.get("negotiable") == Some(&Value::Bool(false)) {
            return refused(
                "not_negotiable",
                "This listing has a fixed price: it takes no offers. Send a message instead.",
            );
        }
        let role = if truthy(thread.get("iAmSeller")) {
            Role::Seller
        } else {
            Role::Buyer
        };
        let price = listing.get("price").and_then(Value::as_f64);
        if let Some(bad) = offer_problem(amount, price, role) {
            return refused("invalid_offer", bad);
        }
    }
    thread_checks(&thread)?;
    day_budget(w, me).await?;
    thread_budgets(w, me, text_of(&thread, "id"), amount.is_some()).await?;
    let body = send_body(outgoing(text), amount);
    let (status, data) = w.route(Call::Send(conversation, body)).await;
    let message = made(status, &data)?;
    let offer = amount.is_some().into();
    asking.log(
        conversation,
        [("messageId", message.clone().into()), ("offer", offer)],
    );
    Ok(message)
}

/// The four offer states the chat writes; anything else reads as "countered" (no longer actionable).
fn offer_status(status: Option<&Value>) -> &'static str {
    match status.and_then(Value::as_str) {
        Some("pending") => "pending",
        Some("accepted") => "accepted",
        Some("declined") => "declined",
        _ => "countered",
    }
}

async fn list_conversations<W: World>(
    w: &W,
    asking: &Asking<'_>,
    args: &Map<String, Value>,
) -> Outcome<Value> {
    let (status, data) = w.route(Call::Inbox).await;
    if status != 200 {
        return Err(refusal(status, &data).into());
    }
    let all = data.get("conversations").and_then(Value::as_array);
    let rows: Vec<&Value> = all
        .into_iter()
        .flatten()
        .filter(|c| text_of(c, "kind") == "listing" && truthy(c.get("listingId")))
        .collect();
    let ids: Vec<String> = rows.iter().map(|r| text_of(r, "id").to_owned()).collect();
    let facts = if ids.is_empty() {
        Vec::new()
    } else {
        w.facts(&ids).await?
    };
    // The same threads get_conversation opens: never a teacher's, never one of eno's own desks.
    let mut out: Vec<(&Value, &Fact)> = rows
        .into_iter()
        .filter_map(|row| {
            let fact = facts.iter().find(|f| f.id == text_of(row, "id"))?;
            let teacher = fact.listing_type.as_deref() == Some(TEACHER_LISTING_TYPE);
            (!teacher && !is_eno_desk(&fact.seller_id)).then_some((row, fact))
        })
        .collect();
    let unread = |row: &Value| {
        row.get("unread")
            .and_then(Value::as_f64)
            .unwrap_or_default()
    };
    if args.get("unread_only") == Some(&Value::Bool(true)) {
        out.retain(|(row, _)| unread(row) > 0.0);
        out.sort_by(|a, b| unread(b.0).total_cmp(&unread(a.0)));
    }
    let conversations: Vec<Value> = out
        .into_iter()
        .take(CONVERSATIONS_PER_CALL)
        .map(|(row, fact)| {
            let listing_title = match field(row, "listingTitle") {
                Value::Null => Value::from(""),
                title => title,
            };
            // A conversation without a listing row has neither column.
            let takes = fact
                .listing_type
                .as_deref()
                .is_some_and(|kind| takes_offers(fact.negotiable != Some(false), Some(kind)));
            let name = row.get("counterpart").map(|c| text_of(c, "name"));
            let preview = text_of(row, "lastMessageText");
            let last_offer = row
                .get("lastOffer")
                .filter(|offer| offer.get("amount").is_some_and(Value::is_number))
                .map(|offer| {
                    json!({
                        "amount": amount_field(offer, "amount"),
                        "status": offer_status(offer.get("status")),
                        "yours": truthy(offer.get("mine")),
                    })
                });
            json!({
                "id": field(row, "id"),
                "listing_id": field(row, "listingId"),
                "listing_title": listing_title,
                "listing_price": fact.price.map(js_number),
                "takes_offers": takes,
                "your_role": if fact.buyer == asking.me { "buyer" } else { "seller" },
                "with": name.unwrap_or_default(),
                "unread": field(row, "unread"),
                "last_message": (!preview.is_empty()).then(|| utf16_truncate(preview, 200)),
                "last_message_at": field(row, "lastMessageAt"),
                "last_offer": last_offer,
            })
        })
        .collect();
    Ok(json!({ "conversations": conversations }))
}

async fn get_conversation<W: World>(
    w: &W,
    asking: &Asking<'_>,
    args: &Map<String, Value>,
) -> Outcome<Value> {
    let id = id_arg(args.get("conversation_id"), "conversation_id")?;
    let thread = read_thread(w, &id).await?;
    let listing = field(&thread, "listing");
    let listing_id = text_of(&listing, "id");
    // The same offer rule as list_conversations and contact_seller: a wanted ad or a job takes none, whatever `negotiable` says.
    let kind = w.listing_type(listing_id).await?;
    let all = messages(&thread);
    let latest = &all[all.len().saturating_sub(MESSAGES_PER_CALL)..];
    let shown: Vec<Value> = latest
        .iter()
        .map(|m| {
            let kind = match text_of(m, "kind") {
                kind @ ("text" | "offer") => kind,
                _ => "event",
            };
            let offer = (kind == "offer" && m.get("offerAmount").is_some_and(Value::is_number))
                .then(|| {
                    json!({
                        "amount": amount_field(m, "offerAmount"),
                        "status": offer_status(m.get("offerStatus")),
                    })
                });
            json!({
                "id": field(m, "id"),
                "from": if truthy(m.get("mine")) { "you" } else { "them" },
                "by_ai": by_agent(m),
                "kind": kind,
                "text": if truthy(m.get("deleted")) { "".into() } else { field(m, "body") },
                "offer": offer,
                "sent_at": field(m, "createdAt"),
            })
        })
        .collect();
    let negotiable = listing.get("negotiable") != Some(&Value::Bool(false));
    let name = thread.get("counterpart").map(|c| text_of(c, "name"));
    let thread_id = text_of(&thread, "id");
    Ok(json!({
        "id": thread_id,
        "listing": {
            "id": listing_id,
            "title": field(&listing, "title"),
            "price": amount_field(&listing, "price"),
            "price_unit": field(&listing, "priceUnit"),
            "takes_offers": takes_offers(negotiable, kind.as_deref()),
            "url": issuer_url(asking.issuer, "listings", listing_id),
        },
        "your_role": if truthy(thread.get("iAmSeller")) { "seller" } else { "buyer" },
        "with": name.unwrap_or_default(),
        "closed": truthy(thread.get("closed")),
        "messages": shown,
        "app_url": issuer_url(asking.issuer, "messages", thread_id),
    }))
}

const GIVE_A_MESSAGE: &str = "Give a message. To make an offer, use make_offer.";

async fn contact_seller<W: World>(
    w: &W,
    asking: &Asking<'_>,
    args: &Map<String, Value>,
) -> Outcome<Value> {
    let listing = id_arg(args.get("listing_id"), "listing_id")?;
    let text = text_arg(args.get("message"))?;
    if text.is_empty() {
        return refused("empty", GIVE_A_MESSAGE);
    }
    let r = to_listing(w, asking, &listing, &text, None).await?;
    Ok(json!({
        "conversation_id": r.conversation,
        "created": r.created,
        "app_url": issuer_url(asking.issuer, "messages", &r.conversation),
    }))
}

async fn send_message<W: World>(
    w: &W,
    asking: &Asking<'_>,
    args: &Map<String, Value>,
) -> Outcome<Value> {
    let conversation = id_arg(args.get("conversation_id"), "conversation_id")?;
    let text = text_arg(args.get("message"))?;
    if text.is_empty() {
        return refused("empty", GIVE_A_MESSAGE);
    }
    let message = in_thread(w, asking, &conversation, &text, None).await?;
    Ok(json!({
        "message_id": message,
        "app_url": issuer_url(asking.issuer, "messages", &conversation),
    }))
}

async fn make_offer<W: World>(
    w: &W,
    asking: &Asking<'_>,
    args: &Map<String, Value>,
) -> Outcome<Value> {
    let Some(amount) = amount_arg(args.get("amount"))? else {
        return refused(
            "invalid_input",
            "amount is the offered price in VND, e.g. 4500000 for 4.5 million.",
        );
    };
    let given = |v: Option<&Value>| v.is_some_and(|v| !v.is_null() && v.as_str() != Some(""));
    let in_conversation = given(args.get("conversation_id"));
    if in_conversation == given(args.get("listing_id")) {
        return refused(
            "invalid_input",
            "Pass conversation_id to offer or counter in a conversation, or listing_id for a first offer on a listing: one of them.",
        );
    }
    let text = text_arg(args.get("message"))?;
    let (conversation, message, created) = if in_conversation {
        let conversation = id_arg(args.get("conversation_id"), "conversation_id")?;
        let message = in_thread(w, asking, &conversation, &text, Some(amount)).await?;
        (conversation, message, false)
    } else {
        let listing = id_arg(args.get("listing_id"), "listing_id")?;
        let r = to_listing(w, asking, &listing, &text, Some(amount)).await?;
        let Some(message) = r.message.filter(|id| !id.is_empty()) else {
            return refused(
                "not_sent",
                format!(
                    "The offer was not posted. Ask the person to open the conversation in the app: {}",
                    issuer_url(asking.issuer, "messages", &r.conversation)
                ),
            );
        };
        (r.conversation, message, r.created)
    };
    Ok(json!({
        "conversation_id": conversation,
        "message_id": message,
        "created": created,
        "app_url": issuer_url(asking.issuer, "messages", &conversation),
    }))
}

async fn decline_offer<W: World>(
    w: &W,
    asking: &Asking<'_>,
    args: &Map<String, Value>,
) -> Outcome<Value> {
    let conversation = id_arg(args.get("conversation_id"), "conversation_id")?;
    let message = id_arg(args.get("message_id"), "message_id")?;
    let seat = writer_checks(w, asking.me).await?;
    // The same "agents may be here" rule as every other tool.
    read_thread(w, &conversation).await?;
    if seat {
        let others = counterparts(w, asking.me, &conversation).await?;
        only_seats(w, others).await?;
    }
    day_budget(w, asking.me).await?;
    let body = json!({ "messageId": message, "action": "decline" });
    let (status, data) = w.route(Call::Offer(&conversation, body)).await;
    if status != 200 {
        return Err(refusal(status, &data).into());
    }
    asking.log(
        &conversation,
        [("messageId", Value::Null), ("offer", Value::Null)],
    );
    Ok(json!({
        "declined": true,
        "offer_id": message,
        "app_url": issuer_url(asking.issuer, "messages", &conversation),
    }))
}

async fn run<W: World>(w: &W, asking: &Asking<'_>, args: &Map<String, Value>) -> Outcome<Value> {
    match asking.tool {
        "list_conversations" => list_conversations(w, asking, args).await,
        "get_conversation" => get_conversation(w, asking, args).await,
        "contact_seller" => contact_seller(w, asking, args).await,
        "send_message" => send_message(w, asking, args).await,
        "make_offer" => make_offer(w, asking, args).await,
        "decline_offer" => decline_offer(w, asking, args).await,
        other => Err(failed(format!("no messaging tool is called {other}"))),
    }
}

// ---- The real world.

/// What the chat routes keep while the server runs.
#[derive(Default)]
struct Kept {
    conversations: Arc<Conversations>,
    threads: Threads,
    messages: Arc<ThreadMessages>,
    scope: OnceLock<Result<EditionScope, String>>,
}

static KEPT: LazyLock<Kept> = LazyLock::new(Kept::default);

struct Live<'a> {
    cx: &'a Cx,
    kept: &'a Kept,
    /// With what an agent reads a thread. None: a thread is refused.
    session: Option<Uuid>,
    agent: AgentActor,
}

/// The status and body of a route's answer, as the TypeScript reads them off the `Response`.
async fn read_response(response: Response) -> (u16, Value) {
    let status = response.status().as_u16();
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20).await;
    let body = bytes.ok().and_then(|b| serde_json::from_slice(&b).ok());
    (status, body.unwrap_or_else(|| json!({})))
}

/// What a route that threw answers.
fn unhandled(error: impl std::fmt::Display) -> (u16, Value) {
    tracing::error!(%error, op = "route.unhandled", "an agent's chat call failed");
    (500, json!({ "error": "internal_error" }))
}

/// A refusal of the list, the start or the send route, as its handler answers it.
async fn said(refusal: conversations::Refusal) -> (u16, Value) {
    if let conversations::Refusal::Failed(error) = &refusal {
        tracing::error!(%error, op = "route.unhandled", "an agent's chat call failed");
    }
    read_response(refusal.into_response()).await
}

fn ok_body<T: serde::Serialize>(body: &T) -> (u16, Value) {
    match serde_json::to_value(body) {
        Ok(body) => (200, body),
        Err(error) => unhandled(error),
    }
}

impl World for Live<'_> {
    /// The address itself stays in the database: the service's login may not read it.
    async fn seat(&self, profile: &str) -> Result<Option<bool>, Error> {
        let Ok(profile) = Uuid::try_parse(profile) else {
            return Err(Error::Other("the account is no uuid".to_owned()));
        };
        let seat = sqlx::query_scalar(
            r#"SELECT public.has_one_of_the_addresses(id, $2) FROM "Profile" WHERE id = $1"#,
        )
        .bind(profile)
        .bind(&STORE_REVIEW_SEAT_EMAILS[..])
        .fetch_optional(&self.cx.db)
        .await
        .map_err(DbError::from)?;
        Ok(seat)
    }

    async fn listing(&self, id: &str) -> Result<Option<Wanted>, Error> {
        let scope = self.kept.scope.get_or_init(|| {
            let get = |name: &str| self.cx.config.get(name).map(str::to_owned);
            let edition = EditionConfig::from_env(get)?;
            Ok(EditionScope::new(self.cx.db.clone(), &edition))
        });
        let scope = scope.as_ref().map_err(|e| Error::Other(e.clone()))?;
        let scope = scope.scoped_listing(None, true).await;
        let scope = scope.map_err(|e| Error::Other(e.to_string()))?;
        let (only, never) = match scope.seller {
            Some(filter) => (filter.r#in, filter.not_in),
            None => (None, None),
        };
        let row = sqlx::query_as(
            r#"SELECT l.price, l."listingType" AS listing_type, l.negotiable, l."sellerId" AS seller_id,
                      s."ownerId"::text AS owner_id
               FROM "Listing" l JOIN "Seller" s ON s.id = l."sellerId"
               WHERE l.id = $1 AND ($2::text[] IS NULL OR l."sellerId" <> ALL($2))
                 AND ($3::text[] IS NULL OR l."sellerId" = ANY($3))"#,
        )
        .bind(id)
        .bind(never)
        .bind(only)
        .fetch_optional(&self.cx.db)
        .await
        .map_err(DbError::from)?;
        Ok(row)
    }

    async fn thread_of_listing(&self, me: &str, listing: &str) -> Result<Option<String>, Error> {
        let row = sqlx::query_scalar(
            r#"SELECT id FROM "Conversation" WHERE "buyerProfileId" = $1::uuid AND "listingId" = $2 ORDER BY id LIMIT 1"#,
        )
        .bind(me)
        .bind(listing)
        .fetch_optional(&self.cx.db)
        .await
        .map_err(DbError::from)?;
        Ok(row)
    }

    async fn newest_thread_with(&self, me: &str, seller: &str) -> Result<Option<String>, Error> {
        let row = sqlx::query_scalar(
            r#"SELECT id FROM "Conversation"
               WHERE "buyerProfileId" = $1::uuid AND "sellerId" = $2 AND "listingId" IS NOT NULL
               ORDER BY "lastMessageAt" DESC, id DESC LIMIT 1"#,
        )
        .bind(me)
        .bind(seller)
        .fetch_optional(&self.cx.db)
        .await
        .map_err(DbError::from)?;
        Ok(row)
    }

    async fn sides(&self, conversation: &str) -> Result<Option<Sides>, Error> {
        let row = sqlx::query_as(
            r#"SELECT c."buyerProfileId"::text AS buyer, c."sellerProfileId"::text AS seller_profile, s."ownerId"::text AS owner
               FROM "Conversation" c JOIN "Seller" s ON s.id = c."sellerId" WHERE c.id = $1"#,
        )
        .bind(conversation)
        .fetch_optional(&self.cx.db)
        .await
        .map_err(DbError::from)?;
        Ok(row)
    }

    async fn facts(&self, ids: &[String]) -> Result<Vec<Fact>, Error> {
        let rows = sqlx::query_as(
            r#"SELECT c.id, c."buyerProfileId"::text AS buyer, c."sellerId" AS seller_id, l."listingType" AS listing_type,
                      l.price, l.negotiable
               FROM "Conversation" c LEFT JOIN "Listing" l ON l.id = c."listingId" WHERE c.id = ANY($1)"#,
        )
        .bind(ids)
        .fetch_all(&self.cx.db)
        .await
        .map_err(DbError::from)?;
        Ok(rows)
    }

    async fn listing_type(&self, id: &str) -> Result<Option<String>, Error> {
        let row = sqlx::query_scalar(r#"SELECT "listingType" FROM "Listing" WHERE id = $1"#)
            .bind(id)
            .fetch_optional(&self.cx.db)
            .await
            .map_err(DbError::from)?;
        Ok(row)
    }

    async fn route(&self, call: Call<'_>) -> (u16, Value) {
        let (cx, agent) = (self.cx, self.agent.clone());
        match call {
            Call::Inbox => {
                let me = agent.profile_id;
                match self.kept.conversations.inbox(cx, me, None).await {
                    Ok(inbox) => ok_body(&inbox),
                    Err(refusal) => said(refusal).await,
                }
            }
            Call::Thread(id) => {
                let me = agent.profile_id;
                let reader = Reader {
                    me,
                    session: self.session,
                    // ⛔ An agent is never the support desk.
                    staff: false,
                };
                let flags = ReadFlags::new(true, false);
                match self.kept.threads.read(cx, &reader, id, flags, None).await {
                    Ok(thread) => ok_body(&thread),
                    Err(refusal) => read_response(ApiError::from(refusal).into_response()).await,
                }
            }
            Call::Start(body) => {
                let opened = self.kept.conversations.open_by_agent(cx, agent, &body);
                match opened.await {
                    Ok(opened) => ok_body(&opened),
                    Err(refusal) => said(refusal).await,
                }
            }
            Call::Send(id, body) => {
                let sent = &self.kept.messages;
                let sent = sent.send_by_agent_in(cx, agent, self.session, id, body);
                match sent.await {
                    Ok(sent) => ok_body(&sent),
                    Err(refusal) => said(refusal).await,
                }
            }
            Call::Offer(id, body) => {
                match conversations_id_offer::by_agent(cx, agent, id, &body).await {
                    Ok(()) => (200, json!({ "ok": true })),
                    Err(refusal) => read_response(ApiError::from(refusal).into_response()).await,
                }
            }
        }
    }

    async fn limit(&self, bucket: &str, key: &str, limit: i32) -> (bool, i32) {
        let counted = self
            .cx
            .db
            .rate_limit_strict(bucket, key, limit, Window::hours(24));
        let counted = counted.await;
        (counted.success, counted.reset_sec)
    }
}

/// The note gives no type for `key_id`, `seller_id`, `profile_id`.
#[derive(Clone, Debug)]
pub struct ApiAuth {
    pub key_id: String,
    pub seller_id: String,
    pub profile_id: String,
}

/// The handler of one chat tool; `args` as [`parse_messaging_args`] gave them. Without a session of the person no thread opens: those
/// calls stay with Next.
///
/// # Errors
/// [`ToolFailure::Tool`] is what the agent reads; [`ToolFailure::Internal`] is for the log.
pub async fn call_messaging_tool(
    st: &Cx,
    auth: &ApiAuth,
    name: &str,
    args: Map<String, Value>,
) -> Result<Value, ToolFailure> {
    call_in_session(st, auth, None, name, args).await
}

/// [`call_messaging_tool`] for an agent in the person's own browser: `session` is theirs, and the auth server has just said yes to it.
///
/// # Errors
/// As [`call_messaging_tool`].
pub async fn call_in_session(
    st: &Cx,
    auth: &ApiAuth,
    session: Option<Uuid>,
    name: &str,
    args: Map<String, Value>,
) -> Result<Value, ToolFailure> {
    let profile_id = Uuid::try_parse(&auth.profile_id);
    let profile_id = profile_id.map_err(|_| failed("the account is no uuid"))?;
    call_with(st, &KEPT, auth, (profile_id, session), name, &args).await
}

async fn call_with(
    st: &Cx,
    kept: &Kept,
    auth: &ApiAuth,
    (profile_id, session): (Uuid, Option<Uuid>),
    name: &str,
    args: &Map<String, Value>,
) -> Result<Value, ToolFailure> {
    let live = Live {
        cx: st,
        kept,
        session,
        agent: AgentActor {
            profile_id,
            key_id: auth.key_id.clone(),
        },
    };
    let issuer = Site::from_config(&st.config).issuer;
    let me = profile_id.to_string();
    let asking = Asking {
        me: &me,
        key_id: &auth.key_id,
        issuer: &issuer,
        tool: name,
    };
    run(&live, &asking, args).await
}

#[cfg(test)]
#[path = "mcp_messaging_tools_tests.rs"]
mod tests;
