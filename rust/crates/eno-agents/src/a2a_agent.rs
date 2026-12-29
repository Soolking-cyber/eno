//! `src/lib/a2a/agent.ts`; unit `shared:lib/a2a#1`, note `shared-lib_a2a-1.md`.
//!
//! The Agent2Agent server over JSON-RPC: the public search MCP server spoken in A2A, with the same three tools. It keeps
//! no task, signs nobody in and reads no account.
//!
//! The route (`/api/a2a`) parses the body with `js_compat::json::parse`, asks [`requested_version`], then
//! [`handle_a2a`] with a [`SearchRunner`], and writes the answer with `js_compat::json::stringify`.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::future::Future;
use std::sync::LazyLock;

use axum::http::HeaderMap;
use eno_base::mcp_read_capped::header_text;
use eno_base::vnd::{MoneyLocale, format_money_full};
use eno_listings::semantic_rank::{Engine, VertexEngine};
use eno_oauth::protected_resource::Site;
use js_compat::text::{trim, utf16_len, utf16_truncate};
use js_compat::url::Query;
use js_compat::value::{join, to_text, truthy};
use regress::Regex;
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::mcp_search_tools::{
    SearchDeps, SearchError, SearchToolError, Surface, get_listing_details, list_categories,
    parse_args, search_listings,
};

pub const A2A_PATH: &str = "/api/a2a";

/// `A2A_ERR`: the JSON-RPC codes of the A2A errors (§5.4).
pub mod a2a_err {
    pub const PARSE: i32 = -32700;
    pub const INVALID_REQUEST: i32 = -32600;
    pub const METHOD_NOT_FOUND: i32 = -32601;
    pub const INVALID_PARAMS: i32 = -32602;
    pub const INTERNAL: i32 = -32603;
    pub const TASK_NOT_FOUND: i32 = -32001;
    pub const PUSH_NOT_SUPPORTED: i32 = -32003;
    pub const UNSUPPORTED: i32 = -32004;
    pub const CONTENT_TYPE: i32 = -32005;
    pub const EXTENDED_CARD_NOT_CONFIGURED: i32 = -32007;
    pub const VERSION: i32 = -32009;
}

/// The Agent Card, its keys in the order TypeScript writes them.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct AgentCard(Value);

/// `rust/contract/a2a-card.json`: `agentCard()` with `{{issuer}}`, `{{site}}` and `{{company}}` for what the deployment
/// says. The file is compiled in and a test reads it, so the empty one is never served.
static CARD: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contract/a2a-card.json")).unwrap_or_default()
});

fn filled_in(template: &Value, site: &Site) -> Value {
    match template {
        Value::String(text) => Value::String(
            text.replace("{{site}}", site.site_name)
                .replace("{{company}}", site.company_en)
                .replace("{{issuer}}", &site.issuer),
        ),
        Value::Array(items) => items.iter().map(|item| filled_in(item, site)).collect(),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, value)| (key.clone(), filled_in(value, site)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// `agentCard()`.
#[must_use]
pub fn agent_card(site: &Site) -> AgentCard {
    AgentCard(filled_in(&CARD, site))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum A2aVersion {
    V03,
    V10,
}

/// `requestedVersion`: the `a2a-version` header, else the `A2A-Version` parameter of `query` (without its `?`), as
/// Major.Minor. None given: 0.3, unless the method is a 1.0 name (it starts with a capital).
///
/// # Errors
/// The first 20 characters of a version this agent does not speak.
pub fn requested_version(
    headers: &HeaderMap,
    query: Option<&str>,
    method: Option<&Value>,
) -> Result<A2aVersion, String> {
    let asked = header_text(headers, "a2a-version").or_else(|| {
        let query = Query::parse(query.unwrap_or_default());
        query.get("A2A-Version").map(str::to_owned)
    });
    let raw = trim(asked.as_deref().unwrap_or_default());
    if raw.is_empty() {
        let capital = method
            .and_then(Value::as_str)
            .is_some_and(|m| m.starts_with(|c: char| c.is_ascii_uppercase()));
        return Ok(if capital {
            A2aVersion::V10
        } else {
            A2aVersion::V03
        });
    }
    match major_minor(raw) {
        Some(("", "3")) => Ok(A2aVersion::V03),
        Some(("1", "")) => Ok(A2aVersion::V10),
        _ => Err(utf16_truncate(raw, 20)),
    }
}

/// `/^(\d+)\.(\d+)(?:\.\d+)?$/`, each of the first two without its leading zeros (zero is the empty text).
fn major_minor(raw: &str) -> Option<(&str, &str)> {
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    let parts: Vec<&str> = raw.split('.').collect();
    if !(2..=3).contains(&parts.len()) || !parts.iter().all(|part| digits(part)) {
        return None;
    }
    Some((
        parts.first()?.trim_start_matches('0'),
        parts.get(1)?.trim_start_matches('0'),
    ))
}

/// `rpcError`. `id` is a text, a number or null.
#[must_use]
pub fn rpc_error(id: Value, code: i32, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn rpc_result(id: Value, result: Value) -> Value {
    let mut out = Map::new();
    out.insert("jsonrpc".to_owned(), "2.0".into());
    out.insert("id".to_owned(), id);
    out.insert("result".to_owned(), result);
    Value::Object(out)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skill {
    FindListings,
    ListingDetails,
    Categories,
}

impl Skill {
    /// The skill's id in the card and in data parts.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::FindListings => "find-listings",
            Self::ListingDetails => "listing-details",
            Self::Categories => "categories",
        }
    }

    /// The search tool behind it.
    #[must_use]
    pub fn tool(self) -> &'static str {
        match self {
            Self::FindListings => "search_listings",
            Self::ListingDetails => "get_listing_details",
            Self::Categories => "list_categories",
        }
    }

    fn of(id: &str) -> Option<Self> {
        [Self::FindListings, Self::ListingDetails, Self::Categories]
            .into_iter()
            .find(|skill| skill.id() == id)
    }
}

const UNKNOWN_SKILL: &str =
    "Unknown skill. Skills are: find-listings, listing-details, categories.";

/// A bare listing id (a cuid), not a long word typed without spaces.
static LISTING_ID: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::with_flags(r"^c(?=(?:[a-z]*\d){3})[a-z0-9]{23,26}$", "i").ok());

static CATEGORIES_TEXT: LazyLock<Option<Regex>> = LazyLock::new(|| {
    let pattern = r"^(?:list |show )?(?:all )?(?:categories|category list|danh mục)[.?!]*$";
    Regex::with_flags(pattern, "i").ok()
});

/// `text` for a case-blind pattern. JavaScript's `i` without `u` never makes the Kelvin sign a `k` or the long s an `s`;
/// `regress` does. Each is swapped for a sign no pattern here matches, of as many bytes, so positions stay.
fn as_javascript_folds(text: &str) -> String {
    text.replace('\u{212a}', "\u{2603}")
        .replace('\u{17f}', "\u{e9}")
}

fn matches(pattern: &Option<Regex>, text: &str) -> bool {
    let text = as_javascript_folds(text);
    pattern.as_ref().is_some_and(|re| re.find(&text).is_some())
}

/// The id of a listing page of THIS site in `text` (another site's `/listings/` link is just words to search for).
fn listing_in_url<'a>(issuer: &str, text: &'a str) -> Option<&'a str> {
    let url = url::Url::parse(issuer).ok()?;
    let host = url.host_str()?;
    let host = host
        .strip_prefix("www.")
        .unwrap_or(host)
        .replace('.', r"\.");
    let pattern = format!(
        r"(?:^|[\s(])(?:https?://)?(?:www\.)?{host}/listings/([a-z0-9]{{20,40}})(?:[/?#)\s.,;:!]|$)"
    );
    let found = Regex::with_flags(&pattern, "i")
        .ok()?
        .find(&as_javascript_folds(text))?;
    text.get(found.group(1)?)
}

type Refusal = (i32, &'static str);

/// `readAsk`: what one incoming message asks for, a skill and the arguments of the search tool behind it. `issuer` is
/// the site's address ([`Site::issuer`]).
///
/// # Errors
/// The JSON-RPC code and sentence of the refusal.
pub fn read_ask(
    issuer: &str,
    message: &Map<String, Value>,
) -> Result<(Skill, Map<String, Value>), Refusal> {
    let invalid = |sentence| Err((a2a_err::INVALID_PARAMS, sentence));
    let parts = message.get("parts").and_then(Value::as_array);
    let Some(parts) = parts.filter(|parts| !parts.is_empty()) else {
        return invalid("message.parts: at least one part is required.");
    };
    if parts.len() > 8 {
        return invalid("message.parts: at most 8 parts.");
    }
    let mut text = String::new();
    let mut data: Option<&Map<String, Value>> = None;
    for part in parts {
        if !part.is_object() && !part.is_array() {
            return invalid("message.parts: each part is an object.");
        }
        if let Some(words) = part.get("text").and_then(Value::as_str) {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(words);
        } else if let Some(value) = part.get("data") {
            let Some(object) = value.as_object() else {
                return invalid("A data part must hold a JSON object.");
            };
            if data.is_some() {
                return invalid("Send at most one data part.");
            }
            data = Some(object);
        } else if ["url", "raw", "file"]
            .iter()
            .any(|key| part.get(key).is_some())
            || part.get("kind").and_then(Value::as_str) == Some("file")
        {
            return Err((
                a2a_err::CONTENT_TYPE,
                "This agent reads text and JSON data parts only, not files.",
            ));
        }
    }
    let words = trim(&text);
    if let Some(data) = data {
        let mut rest = data.clone();
        let chosen = match rest.shift_remove("skill") {
            Some(skill) => match skill.as_str().and_then(Skill::of) {
                Some(skill) => skill,
                None => return invalid(UNKNOWN_SKILL),
            },
            None if rest.get("id").is_some_and(Value::is_string) => Skill::ListingDetails,
            None => Skill::FindListings,
        };
        // A text part beside a search's data part is the words to look for, unless the data names its own `q`.
        if chosen == Skill::FindListings && !rest.contains_key("q") && !words.is_empty() {
            rest.insert("q".to_owned(), utf16_truncate(words, 120).into());
        }
        if chosen == Skill::Categories {
            rest = Map::new();
        }
        return Ok((chosen, rest));
    }
    if words.is_empty() {
        return invalid("Send what to look for as a text part, or a data part.");
    }
    let only = |key: &str, value: String| {
        let mut args = Map::new();
        args.insert(key.to_owned(), value.into());
        args
    };
    if let Some(id) = listing_in_url(issuer, words) {
        return Ok((Skill::ListingDetails, only("id", id.to_owned())));
    }
    if matches(&LISTING_ID, words) {
        return Ok((Skill::ListingDetails, only("id", words.to_owned())));
    }
    if matches(&CATEGORIES_TEXT, words) {
        return Ok((Skill::Categories, Map::new()));
    }
    Ok((Skill::FindListings, only("q", utf16_truncate(words, 120))))
}

fn price_text(row: &Value) -> String {
    let Some(price) = row
        .get("price")
        .and_then(Value::as_f64)
        .filter(|price| *price > 0.0)
    else {
        return "price on request".to_owned();
    };
    let unit = row.get("price_unit");
    let unit = if truthy(unit) {
        to_text(unit)
    } else {
        "VND".to_owned()
    };
    // `/^VND\b/`: "VND/month" keeps its "/month" after the đ.
    match unit.strip_prefix("VND") {
        Some(per) if !per.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_') => {
            format!("{}{per}", format_money_full(price, "₫", MoneyLocale::En))
        }
        _ => format!("{} {unit}", format_money_full(price, "", MoneyLocale::En)),
    }
}

/// `summarize`: the human-readable part of the answer; the data part beside it carries the full result.
#[must_use]
pub fn summarize(
    site_name: &str,
    skill: Skill,
    args: &Map<String, Value>,
    result: &Value,
) -> String {
    let list = |key: &str| {
        let rows = result.get(key).and_then(Value::as_array);
        rows.map(Vec::as_slice).unwrap_or_default()
    };
    let sponsored = |row: &Value| {
        if truthy(row.get("sponsored")) {
            " (sponsored)"
        } else {
            ""
        }
    };
    match skill {
        Skill::Categories => {
            let names: Vec<String> = list("categories")
                .iter()
                .map(|c| format!("{} ({})", to_text(c.get("name")), to_text(c.get("slug"))))
                .collect();
            format!("Categories on {site_name}: {}.", names.join(", "))
        }
        Skill::ListingDetails => {
            let listing = result.get("listing");
            let Some(l) = listing.filter(|_| truthy(listing)) else {
                return "That listing is not on the site any more, or is not public.".to_owned();
            };
            let place = [l.get("district"), l.get("city")];
            let place = join(place.into_iter().filter(|v| truthy(*v)).flatten(), ", ");
            let place = if place.is_empty() {
                place
            } else {
                format!(" — {place}")
            };
            let sold = if l.get("status").and_then(Value::as_str) == Some("sold") {
                " (sold)"
            } else {
                ""
            };
            let mut lines = vec![format!(
                "{} — {}{place}{sold}{}",
                to_text(l.get("title")),
                price_text(l),
                sponsored(l)
            )];
            let description = l.get("description").and_then(Value::as_str);
            if let Some(description) = description.filter(|d| !d.is_empty()) {
                lines.push(utf16_truncate(description, 500));
            }
            lines.push(format!(
                "See the photos and contact the seller: {}",
                to_text(l.get("url"))
            ));
            lines.join("\n")
        }
        Skill::FindListings => {
            let rows = list("listings");
            let q = match args.get("q").and_then(Value::as_str) {
                Some(q) if !q.is_empty() => format!(" for “{q}”"),
                _ => String::new(),
            };
            if rows.is_empty() {
                return format!(
                    "No live listings on {site_name}{q} right now. Try fewer or different words, or a wider price range."
                );
            }
            // A feed page has at most 20 rows.
            let shown = Value::from(rows.len());
            let total = result.get("total").filter(|t| t.is_number());
            let total = total.unwrap_or(&shown);
            let number = total.as_f64();
            let s = if number == Some(1.0) { "" } else { "s" };
            let all = if shown.as_f64() == number {
                "All".to_owned()
            } else {
                format!("The first {}", rows.len())
            };
            let mut lines = vec![format!(
                "About {} live listing{s} on {site_name}{q}. {all}:",
                to_text(Some(total))
            )];
            lines.extend(rows.iter().enumerate().map(|(i, row)| {
                format!(
                    "{}. {} — {}{} — {}",
                    i + 1,
                    to_text(row.get("title")),
                    price_text(row),
                    sponsored(row),
                    to_text(row.get("url"))
                )
            }));
            lines.join("\n")
        }
    }
}

/// `Runner`: the rate limit and the search tools behind [`handle_a2a`].
pub trait Runner: Sync {
    /// May this caller spend one more search.
    fn allow_call(&self) -> impl Future<Output = bool> + Send;

    fn tool(
        &self,
        name: &str,
        args: &Map<String, Value>,
    ) -> impl Future<Output = Result<Value, SearchError>> + Send;
}

/// `searchRunner`: the search MCP server's own handlers, the arguments checked by their own input schemas.
pub struct SearchRunner<A, E: Engine = VertexEngine> {
    deps: SearchDeps<E>,
    allow_call: A,
}

impl<A, E: Engine> std::fmt::Debug for SearchRunner<A, E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SearchRunner")
    }
}

/// `searchRunner(allowCall)`.
pub fn search_runner<A, F, E>(deps: SearchDeps<E>, allow_call: A) -> SearchRunner<A, E>
where
    A: Fn() -> F + Sync,
    F: Future<Output = bool> + Send,
    E: Engine,
{
    SearchRunner { deps, allow_call }
}

fn written<T: Serialize>(out: &T) -> Result<Value, SearchError> {
    serde_json::to_value(out)
        .map_err(|e| SearchError::Internal(eno_core::cx::Error::Other(e.to_string())))
}

impl<A, F, E> Runner for SearchRunner<A, E>
where
    A: Fn() -> F + Sync,
    F: Future<Output = bool> + Send,
    E: Engine,
{
    fn allow_call(&self) -> impl Future<Output = bool> + Send {
        (self.allow_call)()
    }

    async fn tool(&self, name: &str, args: &Map<String, Value>) -> Result<Value, SearchError> {
        let refused = |code, message| SearchError::Tool(SearchToolError { code, message });
        if !["search_listings", "get_listing_details", "list_categories"].contains(&name) {
            return Err(refused("internal_error", "Unknown tool.".to_owned()));
        }
        let parsed = parse_args(name, &Value::Object(args.clone()))
            .map_err(|issues| refused("invalid_input", issues))?;
        match name {
            "search_listings" => {
                written(&search_listings(&self.deps, &parsed, Surface::Site).await?)
            }
            "get_listing_details" => {
                written(&get_listing_details(&self.deps, &parsed, Surface::Site).await?)
            }
            _ => written(&list_categories()),
        }
    }
}

/// A v4 UUID, lower case with hyphens. `None` when the system gives no random bytes.
fn random_uuid() -> Option<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).ok()?;
    let id = uuid::Builder::from_random_bytes(bytes).into_uuid();
    Some(id.to_string())
}

/// The answer to a `send`: a Message (1.0 wraps it in `{message}`).
fn reply(v: A2aVersion, message_id: String, context_id: &str, text: String, data: Value) -> Value {
    match v {
        A2aVersion::V10 => json!({ "message": {
            "messageId": message_id,
            "contextId": context_id,
            "role": "ROLE_AGENT",
            "parts": [{ "text": text }, { "data": data, "mediaType": "application/json" }],
        } }),
        A2aVersion::V03 => json!({
            "kind": "message",
            "messageId": message_id,
            "contextId": context_id,
            "role": "agent",
            "parts": [{ "kind": "text", "text": text }, { "kind": "data", "data": data }],
        }),
    }
}

/// What the method is not: it is answered without reading `params`.
fn not_send(method: &str, id: Value) -> Value {
    let (code, sentence) = match method {
        "SendStreamingMessage" | "message/stream" | "SubscribeToTask" | "tasks/resubscribe" => (
            a2a_err::UNSUPPORTED,
            "This agent does not stream: use SendMessage.",
        ),
        "CreateTaskPushNotificationConfig"
        | "GetTaskPushNotificationConfig"
        | "ListTaskPushNotificationConfigs"
        | "DeleteTaskPushNotificationConfig"
        | "tasks/pushNotificationConfig/set"
        | "tasks/pushNotificationConfig/get"
        | "tasks/pushNotificationConfig/list"
        | "tasks/pushNotificationConfig/delete" => (
            a2a_err::PUSH_NOT_SUPPORTED,
            "This agent does not send push notifications.",
        ),
        "GetExtendedAgentCard" | "agent/getAuthenticatedExtendedCard" => (
            a2a_err::EXTENDED_CARD_NOT_CONFIGURED,
            "This agent has no extended card: the public card is all of it.",
        ),
        "GetTask" | "tasks/get" | "CancelTask" | "tasks/cancel" => (
            a2a_err::TASK_NOT_FOUND,
            "Task not found: this agent answers each message directly and keeps no tasks.",
        ),
        "ListTasks" | "tasks/list" => {
            let none = json!({ "tasks": [], "nextPageToken": "", "pageSize": 0, "totalSize": 0 });
            return rpc_result(id, none);
        }
        other => {
            let sentence = format!("Method not found: {}", utf16_truncate(other, 60));
            return rpc_error(id, a2a_err::METHOD_NOT_FOUND, &sentence);
        }
    };
    rpc_error(id, code, sentence)
}

/// `handleA2A`: one JSON-RPC request to its answer. `None` for a notification, which gets no answer.
pub async fn handle_a2a<R: Runner>(
    msg: &Value,
    v: A2aVersion,
    site: &Site,
    run: &R,
) -> Option<Value> {
    let envelope = msg.as_object();
    let id = envelope.and_then(|m| m.get("id"));
    let sound_id = matches!(
        id,
        None | Some(Value::Null | Value::String(_) | Value::Number(_))
    );
    let echoed = |id: &Value| js_compat::json::as_javascript(id.clone());
    let method = envelope
        .filter(|m| m.get("jsonrpc").and_then(Value::as_str) == Some("2.0") && sound_id)
        .and_then(|m| m.get("method"))
        .and_then(Value::as_str);
    let (Some(envelope), Some(method)) = (envelope, method) else {
        let id = id.filter(|id| id.is_string() || id.is_number());
        let id = id.map_or(Value::Null, echoed);
        return Some(rpc_error(id, a2a_err::INVALID_REQUEST, "Invalid Request"));
    };
    // A notification: JSON-RPC sends no response.
    let id = echoed(id?);
    if !matches!(method, "SendMessage" | "message/send") {
        return Some(not_send(method, id));
    }
    Some(send(id, envelope.get("params"), v, site, run).await)
}

async fn send<R: Runner>(
    id: Value,
    params: Option<&Value>,
    v: A2aVersion,
    site: &Site,
    run: &R,
) -> Value {
    let message = params
        .and_then(|p| p.get("message"))
        .and_then(Value::as_object);
    let Some(message) = message else {
        return rpc_error(id, a2a_err::INVALID_PARAMS, "params.message is required.");
    };
    match message.get("taskId") {
        None | Some(Value::Null) => {}
        Some(Value::String(task)) if task.is_empty() => {}
        Some(_) => {
            let sentence =
                "Task not found: this agent keeps no tasks. Send a new message without taskId.";
            return rpc_error(id, a2a_err::TASK_NOT_FOUND, sentence);
        }
    }
    let accepted = params
        .and_then(|p| p.get("configuration"))
        .and_then(|c| c.get("acceptedOutputModes"))
        .and_then(Value::as_array);
    let ours = |mode: &Value| {
        matches!(
            mode.as_str(),
            Some("text/plain" | "application/json" | "*/*" | "text/*")
        )
    };
    if accepted.is_some_and(|modes| !modes.is_empty() && !modes.iter().any(ours)) {
        let sentence = "This agent answers in text/plain and application/json.";
        return rpc_error(id, a2a_err::CONTENT_TYPE, sentence);
    }
    let (skill, args) = match read_ask(&site.issuer, message) {
        Ok(ask) => ask,
        Err((code, sentence)) => return rpc_error(id, code, sentence),
    };
    let given = message.get("contextId").and_then(Value::as_str);
    let context_id = match given.filter(|c| !c.is_empty() && utf16_len(c) <= 128) {
        Some(given) => Some(given.to_owned()),
        None => random_uuid(),
    };
    let failed = "The search failed. Try again shortly.";
    let (Some(context_id), Some(message_id)) = (context_id, random_uuid()) else {
        tracing::error!("[a2a] no random bytes");
        return rpc_error(id, a2a_err::INTERNAL, failed);
    };
    if !run.allow_call().await {
        let sentence = "Too many searches right now. Wait a minute and try again.";
        return rpc_error(id, a2a_err::INTERNAL, sentence);
    }
    let result = match run.tool(skill.tool(), &args).await {
        Ok(result) => result,
        // A listing that is gone is an answer, not a failure: the client asked a fair question.
        Err(SearchError::Tool(e)) if e.code == "not_found" && skill == Skill::ListingDetails => {
            json!({ "listing": null })
        }
        Err(SearchError::Tool(e)) => {
            let code = match e.code {
                "invalid_input" | "not_available" => a2a_err::INVALID_PARAMS,
                _ => a2a_err::INTERNAL,
            };
            return rpc_error(id, code, &e.message);
        }
        Err(SearchError::Internal(e)) => {
            tracing::error!(skill = skill.id(), error = %e, "[a2a] skill failed");
            return rpc_error(id, a2a_err::INTERNAL, failed);
        }
    };
    let text = summarize(site.site_name, skill, &args, &result);
    // `{ skill, ...result }`
    let mut data = Map::new();
    data.insert("skill".to_owned(), skill.id().into());
    if let Value::Object(result) = result {
        data.extend(result);
    }
    rpc_result(
        id,
        reply(v, message_id, &context_id, text, Value::Object(data)),
    )
}

#[cfg(test)]
#[path = "a2a_agent_tests.rs"]
mod tests;
