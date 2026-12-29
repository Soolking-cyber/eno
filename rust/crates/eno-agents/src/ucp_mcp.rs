//! `src/lib/ucp/mcp.ts`; unit `area:ucp#1`, note `area-ucp-1.md`.
//!
//! UCP over MCP: what `/api/ucp` serves over REST, one tool per operation. ⛔ Nothing here that REST does not allow: the same functions,
//! budgets, profile check and session binding. A business outcome is a result; a transport failure is a JSON-RPC error with the matching
//! HTTP status; arguments that do not fit are a result with `isError`, so that the agent can mend them.
//!
//! The descriptors of the tools are exported from the TypeScript into `rust/contract/ucp-mcp-tools.json`; the shapes below are what a
//! call is held to.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use eno_core::cx::Cx;
use eno_db::DbTime;
use eno_listings::semantic_rank::Engine;
use js_compat::{
    json::as_javascript,
    text::{trim, utf16_truncate},
    value::{to_number, to_text},
};
use serde_json::{Map, Value, json};

use crate::routes::mcp_clients_grok::oauth;
use crate::ucp_agent::{AgentCheck, CatalogError, check_profile, platform_profile_url};
use crate::ucp_catalog::{
    Catalog, UCP_LOOKUP, UCP_SEARCH, ucp_error, ucp_lookup, ucp_product, ucp_search,
};
use crate::ucp_checkout::{
    cancel_checkout, complete_checkout, create_checkout, get_checkout, update_checkout,
};
use crate::ucp_checkout_http::{
    Severity, checkout_error, checkout_limited, create_limited, outcome,
};
use crate::ucp_http::catalog_limited;
use crate::ucp_idempotency::{Outcome, idempotent, run_whole};

/// Only the revisions without JSON-RPC batches. The first is offered when another one is asked for.
pub(crate) const PROTOCOLS: [&str; 2] = ["2025-11-25", "2025-06-18"];

#[derive(Clone, Debug, PartialEq)]
pub struct McpReply {
    pub status: u16,
    pub body: Value,
    pub retry_after: Option<i32>,
}

fn rpc_result(id: &Value, result: Value) -> McpReply {
    McpReply {
        status: 200,
        body: json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        retry_after: None,
    }
}

pub(crate) fn rpc_error(
    id: &Value,
    code: i32,
    message: &str,
    status: u16,
    data: Option<Value>,
) -> McpReply {
    let mut error = json!({ "code": code, "message": message });
    if let Some(data) = data {
        error["data"] = data;
    }
    McpReply {
        status,
        body: json!({ "jsonrpc": "2.0", "id": id, "error": error }),
        retry_after: None,
    }
}

pub(crate) fn limited_reply(id: &Value, reset_sec: i32) -> McpReply {
    let data = json!({ "code": "rate_limited", "retry_after": reset_sec });
    McpReply {
        retry_after: Some(reset_sec),
        ..rpc_error(id, -32000, "Rate limit exceeded", 429, Some(data))
    }
}

/// The UCP object, as text and as it is.
fn told(id: &Value, body: Value, wrong: bool) -> McpReply {
    let Ok(text) = js_compat::json::stringify(&body) else {
        return rpc_error(id, -32603, "Internal error", 500, None);
    };
    let mut result = json!({ "content": [{ "type": "text", "text": text }] });
    result["structuredContent"] = body;
    if wrong {
        result["isError"] = true.into();
    }
    rpc_result(id, result)
}

fn answer(id: &Value, body: Value) -> McpReply {
    told(id, body, false)
}

fn bad_arguments(id: &Value, body: Value) -> McpReply {
    told(id, body, true)
}

fn discovery_error(id: &Value, status: u16, code: &str, content: &str) -> McpReply {
    let data = json!({ "code": code, "content": content });
    rpc_error(id, -32001, "UCP discovery failed", status, Some(data))
}

/// Every object takes keys it does not name.
enum Shape {
    Text,
    Number,
    /// Trimmed, then 1 to 255 characters.
    Key,
    List(&'static Shape),
    Object(&'static [Field]),
}

struct Field {
    name: &'static str,
    shape: Shape,
    /// May be absent. `null` is refused all the same.
    optional: bool,
}

const fn must(name: &'static str, shape: Shape) -> Field {
    Field {
        name,
        shape,
        optional: false,
    }
}

const fn may(name: &'static str, shape: Shape) -> Field {
    Field {
        name,
        shape,
        optional: true,
    }
}

const PROFILE: Shape = Shape::Object(&[must("profile", Shape::Text)]);
const META: Field = must(
    "meta",
    Shape::Object(&[
        must("ucp-agent", PROFILE),
        may("idempotency-key", Shape::Key),
    ]),
);
const META_WITH_KEY: Field = must(
    "meta",
    Shape::Object(&[
        must("ucp-agent", PROFILE),
        must("idempotency-key", Shape::Key),
    ]),
);
const META_OPTIONAL: Field = may("meta", Shape::Object(&[may("ucp-agent", PROFILE)]));
const ID: Field = must("id", Shape::Text);
const CONTEXT: Field = may("context", Shape::Object(&[may("language", Shape::Text)]));
const CHECKOUT: Field = must(
    "checkout",
    Shape::Object(&[
        must(
            "line_items",
            Shape::List(&Shape::Object(&[
                must("item", Shape::Object(&[ID])),
                may("quantity", Shape::Number),
            ])),
        ),
        CONTEXT,
    ]),
);
const SEARCH: Field = must(
    "catalog",
    Shape::Object(&[
        may("query", Shape::Text),
        may(
            "filters",
            Shape::Object(&[
                may("categories", Shape::List(&Shape::Text)),
                may(
                    "price",
                    Shape::Object(&[may("min", Shape::Number), may("max", Shape::Number)]),
                ),
            ]),
        ),
        may(
            "pagination",
            Shape::Object(&[may("limit", Shape::Number), may("cursor", Shape::Text)]),
        ),
        CONTEXT,
    ]),
);

const LOOKUP: Field = must(
    "catalog",
    Shape::Object(&[must("ids", Shape::List(&Shape::Text)), CONTEXT]),
);
const PRODUCT: Field = must("catalog", Shape::Object(&[ID, CONTEXT]));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    CreateCheckout,
    GetCheckout,
    UpdateCheckout,
    CompleteCheckout,
    CancelCheckout,
    SearchCatalog,
    LookupCatalog,
    GetProduct,
}

impl Tool {
    const ALL: [Self; 8] = [
        Self::CreateCheckout,
        Self::GetCheckout,
        Self::UpdateCheckout,
        Self::CompleteCheckout,
        Self::CancelCheckout,
        Self::SearchCatalog,
        Self::LookupCatalog,
        Self::GetProduct,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::CreateCheckout => "create_checkout",
            Self::GetCheckout => "get_checkout",
            Self::UpdateCheckout => "update_checkout",
            Self::CompleteCheckout => "complete_checkout",
            Self::CancelCheckout => "cancel_checkout",
            Self::SearchCatalog => "search_catalog",
            Self::LookupCatalog => "lookup_catalog",
            Self::GetProduct => "get_product",
        }
    }

    fn by_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tool| tool.name() == name)
    }

    /// `None`: a checkout tool.
    fn capability(self) -> Option<&'static str> {
        match self {
            Self::SearchCatalog => Some(UCP_SEARCH),
            Self::LookupCatalog | Self::GetProduct => Some(UCP_LOOKUP),
            _ => None,
        }
    }

    /// Complete is not: it must answer the checkout as it is now.
    fn replays(self) -> bool {
        matches!(
            self,
            Self::CreateCheckout | Self::UpdateCheckout | Self::CancelCheckout
        )
    }

    fn input(self) -> &'static [Field] {
        match self {
            Self::CreateCheckout => &[META, CHECKOUT],
            Self::GetCheckout => &[META, ID],
            Self::UpdateCheckout => &[META, ID, CHECKOUT],
            // ⛔ Its `checkout` is never refused by its shape: "fix and retry" would hide a paid order. The checkout itself judges it.
            Self::CompleteCheckout | Self::CancelCheckout => &[META_WITH_KEY, ID],
            Self::SearchCatalog => &[META_OPTIONAL, SEARCH],
            Self::LookupCatalog => &[META_OPTIONAL, LOOKUP],
            Self::GetProduct => &[META_OPTIONAL, PRODUCT],
        }
    }
}

#[derive(Default)]
struct Check {
    path: Vec<String>,
    issues: Vec<String>,
}

impl Check {
    fn issue(&mut self, message: &str) {
        let path = self.path.join(".");
        let path = if path.is_empty() { "arguments" } else { &path };
        self.issues.push(format!("{path}: {message}"));
    }

    fn wrong(&mut self, expected: &str, got: Option<&Value>) {
        let received = match got {
            None => "undefined",
            Some(Value::Null) => "null",
            Some(Value::Bool(_)) => "boolean",
            Some(Value::Number(_)) => "number",
            Some(Value::String(_)) => "string",
            Some(Value::Array(_)) => "array",
            Some(Value::Object(_)) => "object",
        };
        self.issue(&format!(
            "Invalid input: expected {expected}, received {received}"
        ));
    }

    /// zod measures whatever has a length, a value of the wrong type too. What is no number at all is outside both bounds.
    fn odd_length(&mut self, got: Option<&Value>) {
        let (length, small, big) = match got {
            Some(Value::Array(items)) => (
                items.len() as f64,
                "array to have >=1 items",
                "array to have <=255 items",
            ),
            Some(Value::Object(fields)) if fields.contains_key("length") => (
                to_number(fields.get("length")),
                "unknown to be >=1",
                "unknown to be <=255",
            ),
            _ => return,
        };
        if length < 1.0 || length.is_nan() {
            self.issue(&format!("Too small: expected {small}"));
        }
        if length > 255.0 || length.is_nan() {
            self.issue(&format!("Too big: expected {big}"));
        }
    }

    /// The value as zod gives it back. After an issue the result is of no use.
    fn value(&mut self, shape: &Shape, got: Option<&Value>) -> Value {
        match (shape, got) {
            (Shape::Text, Some(text @ Value::String(_))) => return text.clone(),
            (Shape::Number, Some(number @ Value::Number(_))) => return number.clone(),
            (Shape::Key, Some(Value::String(key))) => {
                let key = trim(key);
                if key.is_empty() {
                    self.issue("Too small: expected string to have >=1 characters");
                } else if key.chars().count() > 255 {
                    self.issue("Too big: expected string to have <=255 characters");
                }
                return key.into();
            }
            (Shape::List(item), Some(Value::Array(given))) => {
                return given
                    .iter()
                    .enumerate()
                    .map(|(at, one)| self.at(at.to_string(), item, Some(one)))
                    .collect();
            }
            (Shape::Object(fields), Some(Value::Object(given))) => {
                return Value::Object(self.object(fields, given));
            }
            (Shape::Key, _) => {
                self.wrong("string", got);
                self.odd_length(got);
            }
            (Shape::Text, _) => self.wrong("string", got),
            (Shape::Number, _) => self.wrong("number", got),
            (Shape::List(_), _) => self.wrong("array", got),
            (Shape::Object(_), _) => self.wrong("object", got),
        }
        Value::Null
    }

    fn at(&mut self, step: String, shape: &Shape, got: Option<&Value>) -> Value {
        self.path.push(step);
        let value = self.value(shape, got);
        self.path.pop();
        value
    }

    /// Its own fields first, in their order, then the others as they came.
    fn object(&mut self, fields: &[Field], given: &Map<String, Value>) -> Map<String, Value> {
        let mut out = Map::new();
        for field in fields {
            let got = given.get(field.name);
            if got.is_some() || !field.optional {
                let value = self.at(field.name.to_owned(), &field.shape, got);
                out.insert(field.name.to_owned(), value);
            }
        }
        for (key, value) in given {
            // zod never copies this one.
            if key != "__proto__" && !out.contains_key(key) {
                out.insert(key.clone(), value.clone());
            }
        }
        out
    }
}

/// The arguments held to the shape of the tool and rebuilt as zod rebuilds them, or what is wrong with them: the first five faults.
///
/// The order of the keys matters: the hash of a call with a key is taken of it.
pub fn arguments(tool: Tool, given: &Map<String, Value>) -> Result<Map<String, Value>, String> {
    let mut check = Check::default();
    let found = check.object(tool.input(), given);
    if check.issues.is_empty() {
        return Ok(found);
    }
    check.issues.truncate(5);
    Err(check.issues.join("; "))
}

/// The file is compiled in and the tests read it, so the empty fallback is never served.
static DESCRIPTORS: LazyLock<Value> = LazyLock::new(|| {
    let text = include_str!("../../../contract/ucp-mcp-tools.json");
    serde_json::from_str(text).unwrap_or_else(|_| json!([]))
});

fn initialize(issuer: &str, asked: Option<&str>) -> Value {
    let version = asked
        .filter(|asked| PROTOCOLS.contains(asked))
        .unwrap_or(PROTOCOLS[0]);
    json!({
        "protocolVersion": version,
        "capabilities": { "tools": { "listChanged": false } },
        "serverInfo": {
            "name": "eno.vn UCP",
            "title": "eno.vn UCP",
            "version": "1.0.0",
            "description": "eno.vn's Universal Commerce Protocol service: search goods for sale, and buy an ad on a listing, paid by VietQR. No sign-in.",
            "websiteUrl": issuer,
            "icons": [{ "src": format!("{issuer}/icon-512.png"), "mimeType": "image/png", "sizes": ["512x512"] }],
        },
        "instructions": "Find goods with search_catalog; the person buys them from the seller on the product's page. To advertise a listing, look up \"ad:<listing id>\", start a checkout, and give the shop its continue_url: it signs in on eno.vn and pays by VietQR. Checkout tools need meta[\"ucp-agent\"].profile, your platform's UCP profile address.",
    })
}

/// Answer one JSON-RPC message; `None` for a notification, which gets no reply and runs nothing.
pub async fn handle<E: Engine>(
    cx: &Cx,
    catalog: &Catalog<E>,
    message: &Value,
    ip: &str,
) -> Option<McpReply> {
    let id = message.get("id");
    let good_id = id.is_none_or(|id| id.is_null() || id.is_string() || id.is_number());
    let version = message.get("jsonrpc").and_then(Value::as_str);
    let method = message.get("method").and_then(Value::as_str);
    let (Some("2.0"), Some(method), true) = (version, method, good_id) else {
        let id = id.filter(|_| good_id).unwrap_or(&Value::Null);
        return Some(rpc_error(id, -32600, "Invalid Request", 400, None));
    };
    let id = id?;
    let params = message.get("params");
    if params.is_some_and(|params| !params.is_object()) {
        return Some(rpc_error(id, -32602, "Invalid params", 200, None));
    }
    let param = |name: &str| params.and_then(|params| params.get(name));
    Some(match method {
        "initialize" => {
            let asked = param("protocolVersion").and_then(Value::as_str);
            rpc_result(id, initialize(oauth(cx).issuer(), asked))
        }
        "ping" => rpc_result(id, json!({})),
        "tools/list" => rpc_result(id, json!({ "tools": *DESCRIPTORS })),
        "tools/call" => {
            let name = param("name").and_then(Value::as_str).unwrap_or("");
            let given = param("arguments").and_then(Value::as_object);
            let given = given.cloned().unwrap_or_default();
            match Tool::by_name(name) {
                Some(tool) => call(cx, catalog, id, tool, given, ip).await,
                None => {
                    let message = format!("Unknown tool: {}", utf16_truncate(name, 80));
                    rpc_error(id, -32602, &message, 200, None)
                }
            }
        }
        _ => {
            let message = format!("Method not found: {}", utf16_truncate(method, 80));
            rpc_error(id, -32601, &message, 200, None)
        }
    })
}

async fn call<E: Engine>(
    cx: &Cx,
    catalog: &Catalog<E>,
    id: &Value,
    tool: Tool,
    given: Map<String, Value>,
    ip: &str,
) -> McpReply {
    // Counted before the arguments are read: a malformed call costs its caller the same as over REST.
    let limited = match tool.capability() {
        Some(_) => catalog_limited(&cx.db, ip).await,
        None => checkout_limited(&cx.db, ip).await,
    };
    if let Some(limited) = limited {
        return limited_reply(id, limited.reset_sec);
    }
    match tool.capability() {
        Some(capability) => read_catalog(catalog, id, tool, capability, &given).await,
        None => checkout(cx, id, tool, given, ip).await,
    }
}

async fn read_catalog<E: Engine>(
    catalog: &Catalog<E>,
    id: &Value,
    tool: Tool,
    capability: &str,
    given: &Map<String, Value>,
) -> McpReply {
    let args = match arguments(tool, given) {
        Ok(args) => args,
        Err(what) => return bad_arguments(id, ucp_error(capability, "invalid_request", &what)),
    };
    let asked = args.get("catalog").unwrap_or(&Value::Null);
    let found = match tool {
        Tool::SearchCatalog => ucp_search(catalog, asked).await,
        Tool::LookupCatalog => ucp_lookup(catalog, asked).await,
        _ => ucp_product(catalog, asked).await,
    };
    match found {
        Ok(found) => answer(id, found),
        Err(CatalogError::Request(e)) => {
            bad_arguments(id, ucp_error(capability, e.code, &e.message))
        }
        Err(CatalogError::Internal(error)) => {
            tracing::error!(%error, "ucp.mcp.{}", tool.name());
            let message = "Something went wrong on our side; retry.";
            rpc_error(id, -32603, message, 500, None)
        }
    }
}

async fn checkout(
    cx: &Cx,
    id: &Value,
    tool: Tool,
    given: Map<String, Value>,
    ip: &str,
) -> McpReply {
    // ⛔ The platform before the other arguments.
    let named = given.get("meta").and_then(|meta| meta.get("ucp-agent"));
    let named = named.and_then(|agent| agent.get("profile"));
    let Some(url) = named.and_then(Value::as_str).and_then(platform_profile_url) else {
        let content = "meta[\"ucp-agent\"].profile must be the https:// address of your platform's UCP profile.";
        return discovery_error(id, 400, "invalid_profile_url", content);
    };
    let args = match arguments(tool, &given) {
        Ok(args) => args,
        Err(what) => {
            let severity = Severity::Recoverable;
            return bad_arguments(id, checkout_error("invalid_request", &what, severity, None));
        }
    };
    let profile = match admit(id, check_profile(cx, Some(&url), ip).await) {
        Ok(profile) => profile,
        Err(refused) => return refused,
    };
    if tool == Tool::CreateCheckout
        && let Some(limited) = create_limited(&cx.db, ip, &profile).await
    {
        return limited_reply(id, limited.reset_sec);
    }
    let kept = repeat(tool, &args, &profile);
    let run = operate(cx.clone(), tool, args, profile);
    from_outcome(
        id,
        match kept {
            Some(Repeat { scope, key, asked }) => {
                idempotent(&cx.db, &scope, &key, &asked, run).await.outcome
            }
            None => run_whole(&cx.db, run).await,
        },
    )
}

/// The platform's profile, or the answer to a platform that cannot be served.
fn admit(id: &Value, agent: AgentCheck) -> Result<String, McpReply> {
    Err(match agent {
        AgentCheck::Ok { profile } => return Ok(profile),
        AgentCheck::RateLimited { reset_sec, .. } => limited_reply(id, reset_sec),
        // It was read, and does not list the one version of the checkout: a business outcome.
        AgentCheck::Refused { code, content, .. } if code == "capabilities_incompatible" => {
            let severity = Severity::Unrecoverable;
            answer(id, checkout_error(code, &content, severity, None))
        }
        AgentCheck::Refused {
            code,
            content,
            status,
        } => discovery_error(id, status, code, &content),
    })
}

/// What a repeat of a call is known by.
#[derive(Debug, PartialEq)]
struct Repeat {
    scope: String,
    key: String,
    asked: String,
}

/// `None`: the call runs each time. ⛔ Never `payment`: it is not read here, and a credential sent by mistake is not kept, not even as a
/// hash.
fn repeat(tool: Tool, args: &Map<String, Value>, profile: &str) -> Option<Repeat> {
    let key = args
        .get("meta")
        .and_then(|meta| meta.get("idempotency-key"));
    let key = key.and_then(Value::as_str).filter(|_| tool.replays())?;
    let checkout = args.get("checkout").and_then(Value::as_object);
    let checkout = checkout.map_or(Value::Null, |checkout| {
        let mut checkout = checkout.clone();
        checkout.shift_remove("payment");
        Value::Object(checkout)
    });
    // `create_checkout` names no `id`, but one that is sent counts.
    let session = args.get("id").unwrap_or(&Value::Null);
    let asked = as_javascript(json!([session, checkout]));
    let session = Some(session).filter(|id| !id.is_null());
    let session = session.map_or(String::new(), |id| to_text(Some(id)));
    Some(Repeat {
        scope: format!("{profile} MCP {} {session}", tool.name()),
        key: key.to_owned(),
        asked: js_compat::json::stringify(&asked).ok()?,
    })
}

async fn operate(cx: Cx, tool: Tool, args: Map<String, Value>, profile: String) -> Outcome {
    let id = args.get("id").and_then(Value::as_str).unwrap_or("");
    let checkout = args.get("checkout");
    let body = checkout.unwrap_or(&Value::Null);
    let now = DbTime::now();
    outcome(match tool {
        Tool::CreateCheckout => create_checkout(&cx, body, &profile, now).await.map(Some),
        Tool::UpdateCheckout => update_checkout(&cx, id, body, &profile, now).await,
        Tool::CompleteCheckout => complete_checkout(&cx, id, checkout, &profile, now).await,
        Tool::CancelCheckout => cancel_checkout(&cx, id, &profile, now).await,
        _ => get_checkout(&cx, id, &profile, now).await,
    })
}

/// The shared outcome in this transport's words.
fn from_outcome(id: &Value, out: Outcome) -> McpReply {
    if out.status < 400 || out.status == 404 {
        return answer(id, out.body);
    }
    let first = &out.body["messages"][0];
    let content = first["content"].as_str();
    let content = content.unwrap_or("The request could not be completed.");
    let code = first["code"].as_str().unwrap_or("internal_error");
    let rpc = if out.status == 500 { -32603 } else { -32000 };
    rpc_error(id, rpc, content, out.status, Some(json!({ "code": code })))
}

#[cfg(test)]
#[path = "ucp_mcp_tests.rs"]
mod tests;
