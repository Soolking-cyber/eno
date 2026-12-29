//! `src/lib/mcp/tools.ts`; unit `shared:lib/mcp#5`, note `shared-lib_mcp-5.md`: the signed-in shop tools.
//!
//! The route asks [`shop_tool`] for what it needs to know of a name, [`validate`] to read the arguments as zod reads them, and [`call`]
//! for the answer. Texts and JSON schemas come from `rust/contract/mcp-shop-tools.json`, written from the TypeScript.
#![warn(unused, clippy::all, clippy::todo)]

use std::borrow::Cow;
use std::future::Future;
use std::sync::LazyLock;
use std::time::Duration;

use axum::http::HeaderMap;
use eno_base::edition::EditionConfig;
use eno_base::feed_text::cut_text;
use eno_base::pagination::{build_page, parse_page};
use eno_base::phone::contains_phone_number;
use eno_base::publish_guard::{
    IdentityBlockCode, PublishBlockCode, PublishBlocked, is_job_text_block_code,
};
use eno_base::review_seat_accounts::REVIEW_SEAT_LISTING_EN;
use eno_base::taxonomy::{pays_salary, resolve_listing_type};
use eno_core::catalogue_seller::DeskScope;
use eno_core::cx::{Cx, Error};
use eno_core::edition_scope::EditionScope;
use eno_core::job_listing::{is_hiring_post, job_text_refusal};
use eno_core::storefront_gone::is_storefront_gone;
use eno_db::{DbError, DbTime, sqlx};
use eno_listings::apply_by::{APPLY_BY_KEY, APPLY_BY_MAX_DAYS};
use eno_listings::bulk::{
    BULK_MAX_ROWS, BulkOutcome, BulkRow, BulkSeller, bulk_import_core, claim_rehosted_images,
    discard_rehosted_images, rehost_listing_image,
};
use eno_listings::listing_analytics::{AnalyticsOpts, InvalidRange, get_listing_analytics};
use eno_listings::listings::{self, CreateCategory, CreateError, CreateInput, CreateSeller};
use eno_listings::seller::update_seller_core;
use eno_listings::serialize::{LISTING_FROM, ListingRow, RAIL_COLUMNS, serialize_listing};
use eno_listings::sync::{SYNC_MAX_ROWS, SyncMode, SyncOutcome, SyncRow, sync_listings_core};
use eno_oauth::auth::{ApiAuth, listing_owned_by};
use eno_oauth::protected_resource::Site;
use eno_oauth::publish_blocked_message::publish_blocked_api_message;
use eno_partner::webhook_endpoints::{
    BadEvents, Door, MAX_HOOKS_PER_SHOP, WEBHOOK_EVENTS, create_webhook_endpoint, is_safe_url,
    webhook_events,
};
use eno_send::webhooks::{ListingEvent, dispatch_listing_events_batch, generate_webhook_secret};
use eno_trust::compliance_publish_block_response::publish_blocked_body;
use eno_trust::enforcement::posting_gate;
use eno_trust::licence_check_copy::{LICENCE_CHECK_REQUIRED_COPY, LISTING_CHANGED_COPY};
use eno_trust::released_charge_copy::RELEASED_CHARGE_CAP_MESSAGE;
use indexmap::IndexMap;
use js_compat::text::{is_space, trim};
use js_compat::url::Query;
use js_compat::value::to_number;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::mcp_ad_tools::ad_tool_descriptors;
use crate::mcp_messaging_tools::messaging_tools;
use crate::mcp_tool_types::{McpTool, ToolAnnotations, ToolDef, ToolError, ToolFailure, ToolScope};

/// `webhook-endpoints.ts` and the two shop pages: events after an answer may take this long.
const EVENTS_LIMIT: Duration = Duration::from_secs(600);
const TRUST_TIERS: [&str; 4] = ["restricted", "standard", "trusted", "exceptional"];
const LISTING_TYPES: [&str; 9] = [
    "sell",
    "rent",
    "free",
    "wanted",
    "wholesale",
    "service",
    "job",
    "event",
    "teacher",
];
const STATUSES: [&str; 3] = ["active", "sold", "hidden"];

// ── The contract ─────────────────────────────────────────────────────────────────

#[derive(Deserialize)]
struct Contract {
    tools: Vec<Map<String, Value>>,
    #[serde(rename = "providerLicenceRequired")]
    provider_licence_required: String,
    #[serde(rename = "deleteHoldMessages")]
    delete_hold_messages: IndexMap<String, String>,
}

struct Shop {
    tools: Vec<McpTool>,
    /// As `tools/list` prints them.
    listed: Vec<Value>,
    provider_licence_required: String,
    delete_hold_messages: IndexMap<String, String>,
}

/// Each text is leaked once, for the life of the process: [`ToolDef`] holds `&'static str`.
fn leak(value: Option<&Value>) -> &'static str {
    let text = value.and_then(Value::as_str).unwrap_or_default();
    Box::leak(text.to_owned().into_boxed_str())
}

fn scope_named(name: &str) -> ToolScope {
    match name {
        "listings:write" => ToolScope::ListingsWrite,
        "analytics:read" => ToolScope::AnalyticsRead,
        _ => ToolScope::ListingsRead,
    }
}

fn read_contract(text: &str) -> serde_json::Result<Shop> {
    let contract: Contract = serde_json::from_str(text)?;
    let mut tools = Vec::new();
    let mut listed = Vec::new();
    for mut entry in contract.tools {
        let scope = entry.shift_remove("scope");
        entry.shift_remove("retired");
        let annotations: ToolAnnotations =
            serde_json::from_value(entry.get("annotations").cloned().unwrap_or_default())?;
        tools.push(McpTool {
            def: ToolDef {
                name: leak(entry.get("name")),
                title: leak(entry.get("title")),
                description: leak(entry.get("description")),
                scope: scope_named(scope.as_ref().and_then(Value::as_str).unwrap_or_default()),
                annotations,
                retired: &[],
            },
            input: entry.get("inputSchema").cloned().unwrap_or_default(),
            output: entry.get("outputSchema").cloned().unwrap_or_default(),
        });
        listed.push(Value::Object(entry));
    }
    Ok(Shop {
        tools,
        listed,
        provider_licence_required: contract.provider_licence_required,
        delete_hold_messages: contract.delete_hold_messages,
    })
}

/// The file is compiled in and a test reads it, so the empty table is never used.
static SHOP: LazyLock<Shop> = LazyLock::new(|| {
    read_contract(include_str!("../../../contract/mcp-shop-tools.json")).unwrap_or_else(|error| {
        tracing::error!(%error, "mcp-shop-tools.json");
        Shop {
            tools: Vec::new(),
            listed: Vec::new(),
            provider_licence_required: String::new(),
            delete_hold_messages: IndexMap::new(),
        }
    })
});

fn tool(name: &str) -> Option<&'static McpTool> {
    SHOP.tools.iter().find(|tool| tool.def.name == name)
}

/// The fifteen tools of this file; the chat and ad tools have their own units.
#[must_use]
pub fn shop_tool(name: &str) -> Option<&'static ToolDef> {
    tool(name).map(|tool| &tool.def)
}

/// A chat tool as `tools/list` prints it. None of them has a `_meta`.
fn listed(tool: &McpTool) -> Value {
    json!({
        "name": tool.def.name,
        "title": tool.def.title,
        "description": tool.def.description,
        "inputSchema": tool.input,
        "outputSchema": tool.output,
        "annotations": tool.def.annotations,
    })
}

/// `toolDescriptors()`: the shop, chat and ad tools, in the order `TOOLS` has them.
#[must_use]
pub fn tool_descriptors() -> &'static [Value] {
    static ALL: LazyLock<Vec<Value>> = LazyLock::new(|| {
        let mut all = SHOP.listed.clone();
        all.extend(messaging_tools().iter().map(listed));
        all.extend(ad_tool_descriptors().iter().map(|tool| tool.0.clone()));
        all
    });
    &ALL
}

// ── Arguments ────────────────────────────────────────────────────────────────────

/// One thing zod found: `path: message` is what the route joins with `; `.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issue {
    /// Keys and row numbers joined with `.`, `(root)` for the arguments themselves.
    pub path: String,
    pub message: String,
}

/// The arguments of one call as zod hands them on: the schema's keys in its order, the others dropped.
#[derive(Clone, PartialEq)]
pub struct ShopArgs {
    name: &'static str,
    args: Map<String, Value>,
}

impl ShopArgs {
    #[must_use]
    pub fn name(&self) -> &'static str {
        self.name
    }
}

/// What a caller sends can name people.
impl std::fmt::Debug for ShopArgs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ShopArgs")
            .field("tool", &self.name)
            .finish_non_exhaustive()
    }
}

fn kind_of(value: Option<&Value>) -> &'static str {
    match value {
        None => "undefined",
        Some(Value::Null) => "null",
        Some(Value::Bool(_)) => "boolean",
        Some(Value::Number(_)) => "number",
        Some(Value::String(_)) => "string",
        Some(Value::Array(_)) => "array",
        Some(Value::Object(_)) => "object",
    }
}

fn joined(path: &[String]) -> String {
    if path.is_empty() {
        "(root)".to_owned()
    } else {
        path.join(".")
    }
}

/// The zod schemas of this file, read off their JSON Schema: objects (strip), strings, one enum, numbers (one nullable), booleans,
/// arrays with optional bounds.
fn parse_value(
    schema: &Value,
    value: Option<&Value>,
    path: &mut Vec<String>,
    issues: &mut Vec<Issue>,
) -> Option<Value> {
    let types: Vec<&str> = match schema.get("type") {
        Some(Value::String(one)) => vec![one.as_str()],
        Some(Value::Array(many)) => many.iter().filter_map(Value::as_str).collect(),
        _ => schema
            .get("anyOf")
            .and_then(Value::as_array)
            .map(|any| {
                any.iter()
                    .filter_map(|one| one.get("type").and_then(Value::as_str))
                    .collect()
            })
            .unwrap_or_default(),
    };
    let report = |issues: &mut Vec<Issue>, message: String| {
        issues.push(Issue {
            path: joined(path),
            message,
        });
    };
    if let Some(options) = schema.get("enum").and_then(Value::as_array) {
        if let Some(found) = value.filter(|value| options.contains(value)) {
            return Some(found.clone());
        }
        let options: Vec<String> = options.iter().map(ToString::to_string).collect();
        report(
            issues,
            format!("Invalid option: expected one of {}", options.join("|")),
        );
        return None;
    }
    let wanted = types.first().copied().unwrap_or_default();
    if value.is_some_and(Value::is_null) && types.contains(&"null") {
        return Some(Value::Null);
    }
    match (wanted, value) {
        ("string", Some(Value::String(_)))
        | ("number", Some(Value::Number(_)))
        | ("boolean", Some(Value::Bool(_))) => value.cloned(),
        ("object", Some(Value::Object(map))) => {
            let mut out = Map::new();
            let required = schema.get("required").and_then(Value::as_array);
            if let Some(properties) = schema.get("properties").and_then(Value::as_object) {
                for (key, inner) in properties {
                    let sent = map.get(key);
                    let needed = required.is_some_and(|keys| keys.iter().any(|k| k == key));
                    if sent.is_none() && !needed {
                        continue;
                    }
                    path.push(key.clone());
                    if let Some(parsed) = parse_value(inner, sent, path, issues) {
                        out.insert(key.clone(), parsed);
                    }
                    path.pop();
                }
            }
            Some(Value::Object(out))
        }
        ("array", Some(Value::Array(items))) => {
            // A list that is too long or too short is refused for that alone.
            let bound = |key: &str| schema.get(key).and_then(Value::as_u64);
            let length = items.len() as u64;
            if let Some(least) = bound("minItems").filter(|least| length < *least) {
                report(
                    issues,
                    format!("Too small: expected array to have >={least} items"),
                );
                return None;
            }
            if let Some(most) = bound("maxItems").filter(|most| length > *most) {
                report(
                    issues,
                    format!("Too big: expected array to have <={most} items"),
                );
                return None;
            }
            let null = Value::Null;
            let inner = schema.get("items").unwrap_or(&null);
            let mut out = Vec::with_capacity(items.len());
            for (at, item) in items.iter().enumerate() {
                path.push(at.to_string());
                if let Some(parsed) = parse_value(inner, Some(item), path, issues) {
                    out.push(parsed);
                }
                path.pop();
            }
            Some(Value::Array(out))
        }
        _ => {
            report(
                issues,
                format!(
                    "Invalid input: expected {wanted}, received {}",
                    kind_of(value)
                ),
            );
            if let Some((origin, length)) = value.and_then(length_of) {
                length_checks(schema, origin, length, path, issues);
            }
            None
        }
    }
}

/// zod runs a list's bounds on whatever has a `length`, a list or not: a text (in code points) and an object with that key.
fn length_of(value: &Value) -> Option<(&'static str, f64)> {
    match value {
        Value::String(text) => Some(("string", text.chars().count() as f64)),
        Value::Object(map) => map
            .get("length")
            .map(|length| ("unknown", to_number(Some(length)))),
        _ => None,
    }
}

fn length_checks(
    schema: &Value,
    origin: &str,
    length: f64,
    path: &[String],
    issues: &mut Vec<Issue>,
) {
    let mut check = |key: &str, size: &str, sign: &str, holds: fn(f64, f64) -> bool| {
        let Some(bound) = schema.get(key).and_then(Value::as_u64) else {
            return;
        };
        if holds(length, bound as f64) {
            return;
        }
        let message = if origin == "string" {
            format!("Too {size}: expected string to have {sign}{bound} characters")
        } else {
            format!("Too {size}: expected {origin} to be {sign}{bound}")
        };
        issues.push(Issue {
            path: joined(path),
            message,
        });
    };
    check("minItems", "small", ">=", |length, least| length >= least);
    check("maxItems", "big", "<=", |length, most| length <= most);
}

/// `tool.input.safeParse(args)`.
///
/// # Errors
/// What zod would have said, in its order. A name that is not of this file has no issues: the route asks [`shop_tool`] first.
pub fn validate(name: &str, args: Value) -> Result<ShopArgs, Vec<Issue>> {
    let Some(tool) = tool(name) else {
        return Err(Vec::new());
    };
    let mut issues = Vec::new();
    let parsed = parse_value(&tool.input, Some(&args), &mut Vec::new(), &mut issues);
    match parsed {
        Some(Value::Object(args)) if issues.is_empty() => Ok(ShopArgs {
            name: tool.def.name,
            args,
        }),
        _ => Err(issues),
    }
}

// ── Small rules ──────────────────────────────────────────────────────────────────

/// `limit` as the pager reads it: a whole number written out in digits, 1 to 1000.
#[must_use]
pub fn page_limit_arg(v: Option<f64>) -> Option<String> {
    let n = v?.trunc();
    n.is_finite()
        .then(|| format!("{}", n.clamp(1.0, 1000.0) as u32))
}

/// A photo, video or logo as an app can open it: a site-relative path in full, `//host` with https.
#[must_use]
pub fn absolute_asset_url(issuer: &str, u: &str) -> String {
    if u.starts_with("//") {
        format!("https:{u}")
    } else if u.starts_with('/') {
        format!("{issuer}{u}")
    } else {
        u.to_owned()
    }
}

fn asset_value(issuer: &str, value: &Value) -> Value {
    match value {
        Value::String(url) => Value::String(absolute_asset_url(issuer, url)),
        other => other.clone(),
    }
}

fn listing_page_url(issuer: &str, id: &str) -> String {
    format!("{issuer}/listings/{id}")
}

/// An unknown stored tier is read from the shop's own score.
fn trust_tier(stored: &str, score: i32) -> &str {
    if TRUST_TIERS.contains(&stored) {
        stored
    } else if score < 60 {
        "restricted"
    } else {
        "standard"
    }
}

fn refuse(code: &'static str, message: impl Into<Cow<'static, str>>) -> ToolFailure {
    ToolFailure::Tool(ToolError::new(code, message))
}

fn refused_with(
    code: impl Into<Cow<'static, str>>,
    message: impl Into<Cow<'static, str>>,
    detail: Option<String>,
) -> ToolFailure {
    ToolFailure::Tool(ToolError {
        code: code.into(),
        message: message.into(),
        detail,
    })
}

fn invalid(message: impl Into<Cow<'static, str>>) -> ToolFailure {
    refuse("invalid_input", message)
}

fn fault(text: impl Into<String>) -> ToolFailure {
    ToolFailure::Internal(Error::Other(text.into()))
}

fn database(error: sqlx::Error) -> ToolFailure {
    ToolFailure::Internal(DbError::from(error).into())
}

fn text<'a>(args: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}

fn required<'a>(args: &'a Map<String, Value>, key: &str) -> &'a str {
    text(args, key).unwrap_or_default()
}

fn check_salary(v: Option<&Value>) -> Result<(), ToolFailure> {
    let Some(v) = v.filter(|v| !v.is_null()) else {
        return Ok(());
    };
    match v.as_f64() {
        Some(n) if n.is_finite() && n.fract() == 0.0 && n >= 0.0 => {
            if n > 150.0 {
                Err(invalid(
                    "salary_m is in millions of VND and at most 150 (150.000.000 đ a month): send 25 for 25.000.000 đ.",
                ))
            } else {
                Ok(())
            }
        }
        _ => Err(invalid(
            "salary_m must be a whole number of millions of VND, 0 or more: 25 means 25.000.000 đ a month.",
        )),
    }
}

fn check_status(v: Option<&Value>, row: Option<usize>) -> Result<(), ToolFailure> {
    match v {
        None => Ok(()),
        Some(Value::String(s)) if STATUSES.contains(&s.as_str()) => Ok(()),
        Some(_) => {
            let at = row.map(|i| format!("Row {i}: ")).unwrap_or_default();
            Err(invalid(format!(
                "{at}status must be active, sold or hidden."
            )))
        }
    }
}

/// The rows of a call: 1 to `most`, refused before anything is read or written.
fn rows_of(args: &Map<String, Value>, most: usize) -> Result<&[Value], ToolFailure> {
    let rows = args
        .get("listings")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    if rows.is_empty() {
        return Err(invalid("Send at least one row in `listings`."));
    }
    if rows.len() > most {
        return Err(invalid(format!(
            "Send at most {most} rows in one call; send the rest in further calls."
        )));
    }
    Ok(rows)
}

fn is_apply_by(code: &str) -> bool {
    code == "apply_by_invalid" || code == "apply_by_required"
}

/// `^\d{4}-\d{2}-\d{2}\.\.\d{4}-\d{2}-\d{2}$`
fn is_window(detail: &str) -> bool {
    let day = |text: &str| {
        text.len() == 10
            && text.bytes().enumerate().all(|(at, b)| match at {
                4 | 7 => b == b'-',
                _ => b.is_ascii_digit(),
            })
    };
    detail
        .split_once("..")
        .is_some_and(|(first, last)| day(first) && day(last))
}

/// The core's apply-by refusal in this server's words.
fn apply_by_refusal(code: &str, detail: Option<String>) -> ToolFailure {
    let window = detail
        .as_deref()
        .filter(|d| is_window(d))
        .map(|d| format!(" ({})", d.replacen("..", " to ", 1)))
        .unwrap_or_default();
    let rule = format!("from tomorrow to {APPLY_BY_MAX_DAYS} days ahead in Vietnam time{window}");
    let message = if code == "apply_by_required" {
        format!("This job needs apply_by: the last day to apply, written YYYY-MM-DD, {rule}.")
    } else {
        format!(
            "apply_by must be a real day written YYYY-MM-DD, {rule}; leave it out if the job has no closing date."
        )
    };
    refused_with(code.to_owned(), message, detail)
}

/// `JOB_TEXT_REFUSAL[code].en`, when the code is one of the job-text screen's.
fn job_text(code: &str) -> Option<&'static str> {
    if !is_job_text_block_code(code) {
        return None;
    }
    let code: PublishBlockCode = serde_json::from_value(Value::String(code.to_owned())).ok()?;
    job_text_refusal(code).map(|refusal| refusal.en.as_str())
}

fn identity_sentence(code: IdentityBlockCode) -> String {
    publish_blocked_body(PublishBlockCode::of_identity(code), None, false)
        .message
        .en
}

/// What `create_listing` answers when the core said no before it wrote anything.
fn create_refusal(blocked: PublishBlocked) -> ToolFailure {
    let code = blocked.code.as_str();
    match code {
        "released_charge_listing_cap" => refused_with(code, RELEASED_CHARGE_CAP_MESSAGE, None),
        "provider_licence_required" => {
            refused_with(code, SHOP.provider_licence_required.as_str(), None)
        }
        _ => {
            if let Some(sentence) = job_text(code) {
                refused_with(code, sentence, blocked.detail)
            } else if is_apply_by(code) {
                apply_by_refusal(code, blocked.detail)
            } else {
                ToolFailure::Publish(blocked)
            }
        }
    }
}

/// What `update_listing` answers to a refused edit.
fn update_refusal(error: &str, detail: Option<String>) -> ToolFailure {
    if let Some(sentence) = job_text(error) {
        return refused_with(error.to_owned(), sentence, detail);
    }
    if error == "photo_not_allowed" {
        let message =
            publish_blocked_api_message(PublishBlockCode::PhotoNotAllowed, detail.as_deref());
        return refused_with(error.to_owned(), message.into_owned(), detail);
    }
    if is_apply_by(error) {
        return apply_by_refusal(error, detail);
    }
    let message = if error == "listing_changed" {
        LISTING_CHANGED_COPY.en.to_owned()
    } else {
        error.to_owned()
    };
    refused_with(error.to_owned(), message, None)
}

/// What `set_listing_status` answers to a refusal.
fn status_refusal(error: &str, detail: Option<String>) -> ToolFailure {
    let message = if let Some(code) = IdentityBlockCode::parse(error) {
        identity_sentence(code)
    } else {
        match error {
            "account_held" | "account_suspended" => {
                "This account is held or suspended, so its listings cannot be put back on sale right now.".to_owned()
            }
            "released_charge_listing_cap" => RELEASED_CHARGE_CAP_MESSAGE.to_owned(),
            "licence_check_required" => LICENCE_CHECK_REQUIRED_COPY.en.to_owned(),
            "review_seat_listing" => REVIEW_SEAT_LISTING_EN.to_owned(),
            "invalid_status" => "status must be active, sold or hidden (a teacher profile can be active or hidden, not sold).".to_owned(),
            _ => job_text(error).map_or_else(|| error.to_owned(), str::to_owned),
        }
    };
    refused_with(error.to_owned(), message, detail)
}

/// The words of the hold, for the reason the core names.
fn deleted_answer(hold: Option<&str>) -> Value {
    match hold {
        Some(reason) => json!({
            "deleted": false,
            "hidden": true,
            "reason": reason,
            "message": SHOP.delete_hold_messages.get(reason),
        }),
        None => json!({ "deleted": true, "hidden": false, "reason": null, "message": null }),
    }
}

/// A stored attributes column as an object to add the day to; an unreadable one reads as none.
fn stored_attributes(raw: Option<&str>) -> Map<String, Value> {
    match raw
        .filter(|raw| !raw.is_empty())
        .map(js_compat::json::parse)
    {
        Some(Ok(Value::Object(map))) => map,
        _ => Map::new(),
    }
}

// ── The cores ────────────────────────────────────────────────────────────────────

/// What `create_listing` hands to the core.
pub(crate) struct NewListing {
    pub seller: BulkSeller,
    pub seller_phone: Option<String>,
    pub category: CreateCategory,
    pub title: String,
    pub price: f64,
    pub body: Map<String, Value>,
}

pub(crate) struct CreatedListing {
    pub id: String,
    pub verified: bool,
    pub held: bool,
}

pub(crate) enum CreateFail {
    /// Refused before the insert.
    Publish(PublishBlocked),
    Fault(Error),
}

pub(crate) enum Edited {
    Saved {
        held: bool,
        unpublished: bool,
    },
    Refused {
        error: String,
        detail: Option<String>,
    },
}

pub(crate) enum Removed {
    Deleted,
    /// Hidden instead, for this reason.
    Held(String),
    Refused {
        code: u16,
        error: String,
    },
}

pub(crate) enum StatusSet {
    Now(String),
    Refused {
        error: String,
        detail: Option<String>,
    },
}

/// The writes that are other units'; the tests stand in for them.
pub(crate) trait Cores: Send + Sync + 'static {
    fn create(
        &self,
        input: NewListing,
    ) -> impl Future<Output = Result<CreatedListing, CreateFail>> + Send;
    fn update(
        &self,
        id: &str,
        body: &Map<String, Value>,
    ) -> impl Future<Output = Result<Edited, Error>> + Send;
    fn set_status(
        &self,
        id: &str,
        status: &str,
    ) -> impl Future<Output = Result<StatusSet, Error>> + Send;
    fn delete(&self, id: &str) -> impl Future<Output = Result<Removed, Error>> + Send;
    fn import(
        &self,
        seller: &BulkSeller,
        rows: &[BulkRow],
    ) -> impl Future<Output = Result<BulkOutcome, Error>> + Send;
    fn sync(
        &self,
        seller: &BulkSeller,
        rows: &[SyncRow],
        mode: SyncMode,
    ) -> impl Future<Output = Result<SyncOutcome, Error>> + Send;
    fn rehost(&self, url: &str, seller: &str) -> impl Future<Output = Option<String>> + Send;
    fn claim(&self, fresh: &[String]) -> impl Future<Output = ()> + Send;
    fn discard(&self, fresh: &[String]) -> impl Future<Output = ()> + Send;
    /// After the answer.
    fn created(&self, ids: Vec<String>, seller: &str);
}

struct Live(Cx);

impl Cores for Live {
    async fn create(&self, input: NewListing) -> Result<CreatedListing, CreateFail> {
        create_in_core(&self.0, input).await
    }

    async fn update(&self, id: &str, body: &Map<String, Value>) -> Result<Edited, Error> {
        let done = listings::update_listing_core(&self.0, id, &Value::Object(body.clone())).await?;
        Ok(edited_from(&done))
    }

    async fn set_status(&self, id: &str, status: &str) -> Result<StatusSet, Error> {
        Ok(
            match listings::set_status(&self.0, id, status, None, None).await? {
                Ok(status) => StatusSet::Now(status),
                Err(refusal) => StatusSet::Refused {
                    error: refusal.error.to_owned(),
                    detail: refusal.detail,
                },
            },
        )
    }

    async fn delete(&self, id: &str) -> Result<Removed, Error> {
        let done = listings::delete_listing_core(&self.0, id).await?;
        Ok(removed_from(&done))
    }

    async fn import(&self, seller: &BulkSeller, rows: &[BulkRow]) -> Result<BulkOutcome, Error> {
        bulk_import_core(&self.0, seller, rows, None).await
    }

    async fn sync(
        &self,
        seller: &BulkSeller,
        rows: &[SyncRow],
        mode: SyncMode,
    ) -> Result<SyncOutcome, Error> {
        sync_listings_core(&self.0, seller, rows, mode).await
    }

    async fn rehost(&self, url: &str, seller: &str) -> Option<String> {
        rehost_listing_image(&self.0, url, Some(seller)).await
    }

    async fn claim(&self, fresh: &[String]) {
        claim_rehosted_images(&self.0, fresh).await;
    }

    async fn discard(&self, fresh: &[String]) {
        discard_rehosted_images(&self.0, fresh).await;
    }

    fn created(&self, ids: Vec<String>, seller: &str) {
        let (cx, seller) = (self.0.clone(), seller.to_owned());
        self.0
            .db
            .spawn_tracked("listing.created", EVENTS_LIMIT, async move {
                dispatch_listing_events_batch(&cx, &ListingEvent::Created, &ids, &seller).await;
            });
    }
}

/// `{ok: true, held?, unpublished?}` or `{ok: false, error, detail?}`.
fn edited_from(done: &Value) -> Edited {
    let flag = |key: &str| done.get(key).and_then(Value::as_bool) == Some(true);
    if flag("ok") {
        Edited::Saved {
            held: flag("held"),
            unpublished: flag("unpublished"),
        }
    } else {
        Edited::Refused {
            error: string_of(done, "error"),
            detail: done
                .get("detail")
                .and_then(Value::as_str)
                .map(str::to_owned),
        }
    }
}

/// `{ok: true, deleted, reason?}` or `{ok: false, code, error}`.
fn removed_from(done: &Value) -> Removed {
    let flag = |key: &str| done.get(key).and_then(Value::as_bool) == Some(true);
    if !flag("ok") {
        let code = done.get("code").and_then(Value::as_u64).unwrap_or_default();
        Removed::Refused {
            code: u16::try_from(code).unwrap_or_default(),
            error: string_of(done, "error"),
        }
    } else if flag("deleted") {
        Removed::Deleted
    } else {
        Removed::Held(string_of(done, "reason"))
    }
}

fn string_of(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// `createListingCore` for a signed-in shop: never a guest, no headers.
async fn create_in_core(cx: &Cx, input: NewListing) -> Result<CreatedListing, CreateFail> {
    let seller = CreateSeller {
        id: input.seller.id,
        trust_tier: input.seller.trust_tier,
        trust_score: input.seller.trust_score,
        phone: input.seller_phone,
        owner_id: input.seller.owner_id,
    };
    let input = CreateInput {
        seller,
        guest_create: false,
        category: input.category,
        title: input.title,
        price: input.price,
        body: input.body,
        headers: HeaderMap::new(),
        // What `clientIp` says of no headers at all. No consent comes with them, so nothing is sent with it.
        client_ip: "off-edge".to_owned(),
        imported: None,
        require_apply_by: false,
    };
    match listings::create(cx, input).await {
        Ok(created) => Ok(CreatedListing {
            id: created.id,
            verified: created.verified,
            held: created.held,
        }),
        Err(CreateError::Blocked(blocked)) => Err(CreateFail::Publish(blocked)),
        Err(CreateError::Failed(error)) => Err(CreateFail::Fault(error)),
    }
}

// ── Reads ────────────────────────────────────────────────────────────────────────

fn issuer(cx: &Cx) -> String {
    Site::from_config(&cx.config).issuer
}

fn edition_scope(cx: &Cx) -> Result<EditionScope, ToolFailure> {
    let edition =
        EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned)).map_err(fault)?;
    Ok(EditionScope::new(cx.db.clone(), &edition))
}

async fn read_shop(cx: &Cx, key: &str) -> Result<Value, ToolFailure> {
    type Row = (
        String,
        Option<Uuid>,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        i32,
        String,
        i32,
        DbTime,
        i64,
    );
    let row: Option<Row> = sqlx::query_as(
        r#"SELECT s.id, s."ownerId", s.name, s.bio, s.location, s.phone, s."avatarUrl", s."trustScore", s."trustTier",
             s."responseRate", s."memberSince",
             (SELECT count(*) FROM "Listing" l WHERE l."sellerId" = s.id AND l.verified AND l.status = 'active')
           FROM shop_of_key($1) s"#,
    )
    .bind(key)
    .fetch_optional(&cx.db)
    .await
    .map_err(database)?;
    let not_found = || refuse("not_found", "Shop not found.");
    let Some((id, owner, name, bio, location, phone, avatar, score, tier, response, since, active)) =
        row
    else {
        return Err(not_found());
    };
    if is_storefront_gone(&cx.db, &id, owner, u64::try_from(active).unwrap_or(0)).await? {
        return Err(not_found());
    }
    let issuer = issuer(cx);
    Ok(json!({
        "id": id,
        "name": name,
        "bio": bio,
        "location": location,
        "phone": phone,
        "avatar_url": avatar.map(|url| absolute_asset_url(&issuer, &url)),
        "trust_score": score,
        "trust_tier": trust_tier(&tier, score),
        "response_rate": response,
        "member_since": since,
        "active_listings": active,
    }))
}

/// The listing as MCP answers it.
///
/// # Errors
/// A stored `images` column that is JSON but no list.
pub fn listing_out(
    issuer: &str,
    row: &ListingRow,
    now: DbTime,
) -> Result<Map<String, Value>, ToolFailure> {
    let s = serialize_listing(row, now).map_err(|error| fault(error.to_string()))?;
    let listing_type = if LISTING_TYPES.contains(&s.listing_type.as_str()) {
        s.listing_type.as_str()
    } else {
        "sell"
    };
    let images: Vec<Value> = s
        .images
        .iter()
        .map(|url| asset_value(issuer, url))
        .collect();
    let out = json!({
        "id": s.id,
        "title": s.title,
        "description": s.description,
        "price": s.price,
        "priceUnit": s.price_unit,
        "negotiable": s.negotiable,
        "status": s.status,
        "verified": s.verified,
        "listingType": listing_type,
        "condition": s.condition,
        "location": s.location,
        "district": s.district,
        "city": s.city,
        "images": images,
        "video": s.video.as_deref().map(|url| absolute_asset_url(issuer, url)),
        "category": { "slug": s.category.slug, "name": s.category.name },
        "subcategorySlug": s.subcategory_slug,
        "postedAt": s.posted_at,
        "views": s.views,
        "contactCount": s.contact_count,
        "url": listing_page_url(issuer, &s.id),
    });
    match out {
        Value::Object(map) => Ok(map),
        _ => Err(fault("a listing that is no object")),
    }
}

/// `list_listings`' item: the summary an agent scans a page by.
///
/// # Errors
/// As [`listing_out`].
pub fn listing_summary_out(
    issuer: &str,
    row: &ListingRow,
    now: DbTime,
) -> Result<Value, ToolFailure> {
    let f = listing_out(issuer, row, now)?;
    let get = |key: &str| f.get(key).cloned().unwrap_or(Value::Null);
    let images = f
        .get("images")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let slug = f
        .get("category")
        .and_then(|category| category.get("slug"))
        .cloned()
        .unwrap_or(Value::Null);
    Ok(json!({
        "id": get("id"),
        "title": get("title"),
        "price": get("price"),
        "priceUnit": get("priceUnit"),
        "status": get("status"),
        "verified": get("verified"),
        "district": get("district"),
        "city": get("city"),
        "cover": images.first().cloned().unwrap_or(Value::Null),
        "photos": images.len(),
        "categorySlug": slug,
        "postedAt": get("postedAt"),
        "views": get("views"),
        "contactCount": get("contactCount"),
        "url": get("url"),
    }))
}

async fn full_row(cx: &Cx, id: &str) -> Result<Option<ListingRow>, ToolFailure> {
    let query = format!("SELECT {RAIL_COLUMNS} FROM {LISTING_FROM} WHERE l.id = $1");
    sqlx::query_as(sqlx::AssertSqlSafe(query))
        .bind(id)
        .fetch_optional(&cx.db)
        .await
        .map_err(database)
}

async fn owned(cx: &Cx, id: &str, seller: &str) -> Result<(), ToolFailure> {
    if listing_owned_by(&cx.db, id, seller).await {
        Ok(())
    } else {
        Err(refuse("not_found", "Listing not found."))
    }
}

/// The query string the pager reads.
fn query_of(limit: Option<String>, cursor: Option<&str>) -> String {
    let mut pairs = url::form_urlencoded::Serializer::new(String::new());
    if let Some(limit) = limit {
        pairs.append_pair("limit", &limit);
    }
    if let Some(cursor) = cursor.filter(|cursor| !cursor.is_empty()) {
        pairs.append_pair("cursor", cursor);
    }
    pairs.finish()
}

async fn list_listings(
    cx: &Cx,
    auth: &ApiAuth,
    args: &Map<String, Value>,
) -> Result<Value, ToolFailure> {
    check_status(args.get("status"), None)?;
    let limit = page_limit_arg(args.get("limit").and_then(Value::as_f64));
    let page = parse_page(&Query::parse(&query_of(limit, text(args, "cursor"))));
    // ⛔ The guard against removed rows is AND-ed with the status, never replaced by it. The cursor names a row whose id bounds
    // the page and is itself skipped, as Prisma does; a cursor with no row gives an empty page.
    let query = format!(
        r#"SELECT {RAIL_COLUMNS} FROM {LISTING_FROM}
           WHERE l."sellerId" = $1 AND l.status <> 'removed' AND ($2::text IS NULL OR l.status = $2)
             AND ($3::text IS NULL OR (l.id <= $3 AND EXISTS (SELECT 1 FROM "Listing" edge WHERE edge.id = $3)))
           ORDER BY l.id DESC LIMIT $4 OFFSET $5"#
    );
    let rows: Vec<ListingRow> = sqlx::query_as(sqlx::AssertSqlSafe(query))
        .bind(&auth.seller_id)
        .bind(text(args, "status"))
        .bind(page.cursor.as_deref())
        .bind(page.take())
        .bind(i64::from(page.cursor.is_some()))
        .fetch_all(&cx.db)
        .await
        .map_err(database)?;
    let (items, next) = build_page(rows, page.limit, |row: &ListingRow| row.id.as_str());
    let (issuer, now) = (issuer(cx), DbTime::now());
    let listings = items
        .iter()
        .map(|row| listing_summary_out(&issuer, row, now))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(json!({ "listings": listings, "next_cursor": next }))
}

// ── Writes ───────────────────────────────────────────────────────────────────────

async fn update_shop(
    cx: &Cx,
    auth: &ApiAuth,
    args: &Map<String, Value>,
) -> Result<Value, ToolFailure> {
    let mut body = args.clone();
    if let Some(avatar) = body.shift_remove("avatar_url") {
        body.insert("avatarUrl".to_owned(), avatar);
    }
    let profile = auth.profile_id.to_string();
    let done = update_seller_core(cx, &auth.seller_id, &profile, &Value::Object(body)).await?;
    if done.get("ok").and_then(Value::as_bool) != Some(true) {
        let error = string_of(&done, "error");
        // The core's words for a NUL, which TypeScript fails on in the database (DECISIONS-2 27). They are no code.
        if error == "Invalid body" {
            return Err(invalid(
                "A text has a NUL character, which cannot be stored. Nothing was changed.",
            ));
        }
        return Err(refused_with(error.clone(), error, None));
    }
    // The change is saved: a read-back that fails answers null.
    let shop = read_shop(cx, &auth.key_id).await.ok();
    Ok(json!({ "shop": shop }))
}

async fn rehost_all<C: Cores>(
    cores: &C,
    urls: Option<&Value>,
    seller: &str,
) -> (Vec<String>, Vec<String>) {
    let (mut images, mut fresh) = (Vec::new(), Vec::new());
    let urls = urls
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    for url in urls.iter().take(8).filter_map(Value::as_str) {
        let Some(stored) = cores.rehost(url, seller).await.filter(|h| !h.is_empty()) else {
            continue;
        };
        if stored != url {
            fresh.push(stored.clone());
        }
        images.push(stored);
    }
    (images, fresh)
}

async fn seller_for(cx: &Cx, id: &str) -> Result<(BulkSeller, Option<String>), ToolFailure> {
    type Row = (String, Option<Uuid>, String, i32, Option<String>);
    let row: Option<Row> = sqlx::query_as(
        r#"SELECT id, "ownerId", "trustTier", "trustScore", phone FROM "Seller" WHERE id = $1"#,
    )
    .bind(id)
    .fetch_optional(&cx.db)
    .await
    .map_err(database)?;
    let Some((id, owner_id, trust_tier, trust_score, phone)) = row else {
        return Err(refuse("not_found", "Shop not found."));
    };
    Ok((
        BulkSeller {
            id,
            owner_id,
            trust_tier,
            trust_score,
        },
        phone,
    ))
}

async fn create_listing<C: Cores>(
    cx: &Cx,
    cores: &C,
    auth: &ApiAuth,
    args: &Map<String, Value>,
) -> Result<Value, ToolFailure> {
    check_salary(args.get("salary_m"))?;
    let title = cut_text(trim(required(args, "title")), 140.0);
    let slug = required(args, "category_slug");
    let listing_type =
        resolve_listing_type(slug, args.get("listing_type").unwrap_or(&Value::Null)).as_str();
    // A job is paid a salary: its price is derived from `salary_m` in the core.
    let price = if pays_salary(Some(listing_type)) {
        0.0
    } else {
        args.get("price")
            .and_then(Value::as_f64)
            .unwrap_or(f64::NAN)
    };
    if title.encode_utf16().count() < 3 || !price.is_finite() || !(0.0..=1e12).contains(&price) {
        return Err(invalid(
            "A title (≥3 chars) and a valid price are required.",
        ));
    }
    if contains_phone_number(&title)
        || contains_phone_number(text(args, "description").unwrap_or_default())
    {
        return Err(refuse(
            "no_phone_in_listing",
            "Phone numbers are not allowed in the title or description.",
        ));
    }
    let category: Option<(String, String, String, String)> =
        sqlx::query_as(r#"SELECT id, slug, name, "nameVi" FROM "Category" WHERE slug = $1"#)
            .bind(slug)
            .fetch_optional(&cx.db)
            .await
            .map_err(database)?;
    let Some((category_id, category_slug, name, name_vi)) = category else {
        return Err(refuse(
            "unknown_category",
            format!("Unknown category \"{slug}\"."),
        ));
    };
    let (seller, seller_phone) = seller_for(cx, &auth.seller_id).await?;
    if let Some(owner) = seller.owner_id {
        let desks = DeskScope::new(edition_scope(cx)?);
        if let Some(gate) = posting_gate(&cx.db, &desks, owner, &seller.id).await? {
            return Err(refuse(
                gate.error,
                "Posting is blocked for this account right now.",
            ));
        }
    }
    let (images, fresh) = rehost_all(cores, args.get("images"), &auth.seller_id).await;
    let hiring = is_hiring_post(Some(&category_slug), Some(listing_type));
    let mut body = Map::new();
    let mut put = |key: &str, value: Option<&Value>| {
        if let Some(value) = value {
            body.insert(key.to_owned(), value.clone());
        }
    };
    put("description", args.get("description"));
    put("images", Some(&json!(images)));
    put("district", args.get("district"));
    put("condition", args.get("condition"));
    put("negotiable", args.get("negotiable"));
    put("listingType", args.get("listing_type"));
    put("brand", args.get("brand"));
    put("model", args.get("model"));
    put("salaryM", args.get("salary_m"));
    put("price", args.get("price"));
    if let Some(day) = args.get("apply_by").filter(|_| hiring) {
        put("attributes", Some(&json!({ APPLY_BY_KEY: day })));
    }
    let input = NewListing {
        seller,
        seller_phone,
        category: CreateCategory {
            id: category_id,
            slug: category_slug.clone(),
            name,
            name_vi,
        },
        title,
        price,
        body,
    };
    match cores.create(input).await {
        Ok(created) => {
            cores.claim(&fresh).await;
            let url = listing_page_url(&issuer(cx), &created.id);
            Ok(
                json!({ "listing": { "id": created.id, "verified": created.verified, "held": created.held, "url": url } }),
            )
        }
        // Every refusal of the core comes before its insert, so nothing will hold these images. Any other failure leaves them to
        // the tombstone sweep.
        Err(CreateFail::Publish(blocked)) => {
            cores.discard(&fresh).await;
            Err(create_refusal(blocked))
        }
        Err(CreateFail::Fault(error)) => Err(error.into()),
    }
}

/// The read-back of an edit: `None` when the row cannot be read or does not fit the published schema.
async fn read_back(cx: &Cx, id: &str) -> Option<Map<String, Value>> {
    let row = full_row(cx, id).await.ok()??;
    let out = listing_out(&issuer(cx), &row, DbTime::now()).ok()?;
    let images = out.get("images").and_then(Value::as_array)?;
    images.iter().all(Value::is_string).then_some(out)
}

async fn update_listing<C: Cores>(
    cx: &Cx,
    cores: &C,
    auth: &ApiAuth,
    args: &Map<String, Value>,
) -> Result<Value, ToolFailure> {
    check_salary(args.get("salary_m"))?;
    let id = required(args, "id");
    owned(cx, id, &auth.seller_id).await?;
    let mut body = Map::new();
    for key in ["title", "description", "price", "district", "condition"] {
        if let Some(value) = args.get(key) {
            body.insert(key.to_owned(), value.clone());
        }
    }
    if let Some(salary) = args.get("salary_m") {
        body.insert("salaryM".to_owned(), salary.clone());
    }
    // A job's closing day, read before any photo is stored. The core's `attributes` replace the row's, so the day goes in
    // beside the stored ones.
    if let Some(day) = args.get("apply_by") {
        let row: Option<(String, Option<String>, Option<String>, String)> = sqlx::query_as(
            r#"SELECT l."listingType", l."affiliateUrl", l.attributes, c.slug FROM "Listing" l
               JOIN "Category" c ON c.id = l."categoryId" WHERE l.id = $1"#,
        )
        .bind(id)
        .fetch_optional(&cx.db)
        .await
        .map_err(database)?;
        let Some((listing_type, affiliate, attributes, slug)) = row else {
            return Err(refuse("not_found", "Listing not found."));
        };
        if is_hiring_post(Some(&slug), Some(&listing_type)) && affiliate.is_none() {
            let mut stored = stored_attributes(attributes.as_deref());
            stored.insert(APPLY_BY_KEY.to_owned(), day.clone());
            body.insert("attributes".to_owned(), Value::Object(stored));
        }
    }
    let mut fresh = Vec::new();
    if args.get("images").is_some_and(Value::is_array) {
        let (images, new) = rehost_all(cores, args.get("images"), &auth.seller_id).await;
        body.insert("images".to_owned(), json!(images));
        fresh = new;
    }
    match cores.update(id, &body).await? {
        Edited::Refused { error, detail } => {
            cores.discard(&fresh).await;
            Err(update_refusal(&error, detail))
        }
        Edited::Saved { held, unpublished } => {
            cores.claim(&fresh).await;
            let listing = read_back(cx, id).await;
            Ok(json!({ "held": held, "unpublished": unpublished, "listing": listing }))
        }
    }
}

async fn bulk_create<C: Cores>(
    cx: &Cx,
    cores: &C,
    auth: &ApiAuth,
    args: &Map<String, Value>,
) -> Result<Value, ToolFailure> {
    let sent = rows_of(args, BULK_MAX_ROWS)?;
    let (seller, _) = seller_for(cx, &auth.seller_id).await?;
    let rows: Vec<BulkRow> = sent
        .iter()
        .map(|row| {
            let mut out = Map::new();
            for key in [
                "category_slug",
                "title",
                "description",
                "price",
                "district",
                "condition",
            ] {
                if let Some(value) = row.get(key) {
                    out.insert(key.to_owned(), value.clone());
                }
            }
            if let Some(images) = row.get("images").and_then(Value::as_array)
                && !images.is_empty()
            {
                let urls: Vec<&str> = images.iter().filter_map(Value::as_str).collect();
                out.insert("image_urls".to_owned(), Value::String(urls.join("|")));
            }
            if let Some(id) = row.get("external_id") {
                out.insert("external_id".to_owned(), id.clone());
            }
            BulkRow(Value::Object(out))
        })
        .collect();
    let result = cores.import(&seller, &rows).await?;
    if let Some(code) = result.blocked {
        return Err(refuse(code.as_str(), identity_sentence(code)));
    }
    let ids: Vec<String> = result
        .results
        .iter()
        .filter_map(|row| row.id.clone().filter(|id| !id.is_empty()))
        .collect();
    if !ids.is_empty() {
        cores.created(ids, &seller.id);
    }
    let results: Vec<Value> = result
        .results
        .iter()
        .map(
            |r| json!({ "row": r.row, "id": r.id, "external_id": r.external_id, "error": r.error }),
        )
        .collect();
    Ok(json!({ "created": result.created, "failed": result.failed, "results": results }))
}

async fn sync_catalogue<C: Cores>(
    cx: &Cx,
    cores: &C,
    auth: &ApiAuth,
    args: &Map<String, Value>,
) -> Result<Value, ToolFailure> {
    let sent = rows_of(args, SYNC_MAX_ROWS)?;
    let (seller, _) = seller_for(cx, &auth.seller_id).await?;
    let mode = match args.get("mode") {
        None => SyncMode::Partial,
        Some(Value::String(mode)) if mode == "partial" => SyncMode::Partial,
        Some(Value::String(mode)) if mode == "full" => SyncMode::Full,
        Some(_) => return Err(invalid("mode must be partial or full.")),
    };
    for (at, row) in sent.iter().enumerate() {
        check_status(row.get("status"), Some(at + 1))?;
    }
    // The sync core takes a row's fields by their stored names; a key is set only when the row sent it.
    let rows: Vec<SyncRow> = sent
        .iter()
        .map(|row| {
            let mut out = row.as_object().cloned().unwrap_or_default();
            let slug = out.shift_remove("category_slug");
            let external = out.shift_remove("external_id");
            if let Some(slug) = slug {
                out.insert("categorySlug".to_owned(), slug);
            }
            if let Some(external) = external {
                out.insert("externalId".to_owned(), external);
            }
            SyncRow(Value::Object(out))
        })
        .collect();
    let out = cores.sync(&seller, &rows, mode).await?;
    let results = out
        .results
        .iter()
        .map(|r| {
            let action = serde_json::to_value(r.action)?;
            Ok(json!({
                "external_id": r.external_id, "id": r.id, "action": action, "error": r.error, "detail": r.detail,
            }))
        })
        .collect::<Result<Vec<_>, serde_json::Error>>()
        .map_err(Error::from)?;
    let blocked = out
        .blocked
        .map(|code| json!({ "code": code.as_str(), "message": identity_sentence(code) }));
    Ok(json!({
        "created": out.created,
        "updated": out.updated,
        "retired": out.retired,
        "failed": out.failed,
        "results": results,
        "publish_blocked": blocked,
    }))
}

// ── Analytics ────────────────────────────────────────────────────────────────────

async fn analytics_summary(cx: &Cx, auth: &ApiAuth) -> Result<Value, ToolFailure> {
    let totals = sqlx::query_as::<_, (i64, i64, i64)>(
        r#"SELECT count(*), coalesce(sum(views), 0)::bigint, coalesce(sum("contactCount"), 0)::bigint
           FROM "Listing" WHERE "sellerId" = $1 AND status <> 'removed'"#,
    )
    .bind(&auth.seller_id)
    .fetch_one(&cx.db);
    let by_status = sqlx::query_as::<_, (String, i64)>(
        r#"SELECT status, count(*) FROM "Listing" WHERE "sellerId" = $1 AND status <> 'removed' GROUP BY status"#,
    )
    .bind(&auth.seller_id)
    .fetch_all(&cx.db);
    let held = sqlx::query_scalar::<_, i64>(
        r#"SELECT count(*) FROM "Listing" WHERE "sellerId" = $1 AND status = 'active' AND NOT verified"#,
    )
    .bind(&auth.seller_id)
    .fetch_one(&cx.db);
    let ((total, views, leads), by_status, held) =
        tokio::try_join!(totals, by_status, held).map_err(database)?;
    let of = |status: &str| {
        by_status
            .iter()
            .find(|row| row.0 == status)
            .map_or(0, |row| row.1)
    };
    Ok(json!({ "summary": {
        "total_listings": total,
        "total_views": views,
        "total_leads": leads,
        "active": of("active"),
        "sold": of("sold"),
        "hidden": of("hidden"),
        "held": held,
    } }))
}

async fn analytics_listings(
    cx: &Cx,
    auth: &ApiAuth,
    args: &Map<String, Value>,
) -> Result<Value, ToolFailure> {
    let owned = |key: &str| text(args, key).map(str::to_owned);
    let opts = AnalyticsOpts {
        from: owned("from"),
        to: owned("to"),
        limit: page_limit_arg(args.get("limit").and_then(Value::as_f64)),
        cursor: owned("cursor"),
    };
    let out = get_listing_analytics(&cx.db, &auth.seller_id, opts)
        .await?
        .map_err(|_| refuse(InvalidRange::CODE, InvalidRange::MESSAGE))?;
    let listings: Vec<Value> = out
        .listings
        .iter()
        .map(|r| {
            let daily: Vec<Value> = r
                .daily
                .iter()
                .map(|d| json!({ "day": d.day, "views": d.views, "leads": d.leads }))
                .collect();
            json!({
                "id": r.id, "external_id": r.external_id, "title": r.title, "status": r.status,
                "views_total": r.views_total, "leads_total": r.leads_total, "daily": daily,
            })
        })
        .collect();
    Ok(json!({
        "range": { "from": out.range.from, "to": out.range.to },
        "listings": listings,
        "next_cursor": out.next_cursor,
    }))
}

// ── Webhooks ─────────────────────────────────────────────────────────────────────

/// The stored events as a closed set; a name outside it is left out and logged.
fn events_out(id: &str, events: &str) -> Vec<String> {
    if events == "*" {
        return vec!["*".to_owned()];
    }
    let known = |name: &str| name == "*" || WEBHOOK_EVENTS.contains(&name);
    let names = events.split(is_space).filter(|name| !name.is_empty());
    let (kept, dropped): (Vec<&str>, Vec<&str>) = names.partition(|name| known(name));
    if !dropped.is_empty() {
        let dropped = cut_units(&dropped.join(" "), 200);
        tracing::warn!(webhook_id = id, %dropped, "mcp webhook: stored event names outside the known set");
    }
    kept.into_iter().map(str::to_owned).collect()
}

/// `text.slice(0, most)`
fn cut_units(text: &str, most: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().take(most).collect();
    String::from_utf16_lossy(&units)
}

async fn list_webhooks(cx: &Cx, auth: &ApiAuth) -> Result<Value, ToolFailure> {
    type Row = (
        String,
        String,
        String,
        bool,
        i32,
        Option<String>,
        Option<DbTime>,
        DbTime,
    );
    let rows: Vec<Row> = sqlx::query_as(
        r#"SELECT id, url, events, enabled, "failureCount", "lastError", "lastDeliveryAt", "createdAt"
           FROM webhooks_of_key($1) ORDER BY "createdAt" DESC, id DESC"#,
    )
    .bind(&auth.key_id)
    .fetch_all(&cx.db)
    .await
    .map_err(database)?;
    let webhooks: Vec<Value> = rows
        .into_iter()
        .map(|(id, url, events, enabled, failures, error, delivered, created)| {
            json!({
                "id": id, "url": url, "events": events_out(&id, &events), "enabled": enabled,
                "failure_count": failures, "last_error": error, "last_delivery_at": delivered, "created_at": created,
            })
        })
        .collect();
    Ok(json!({ "webhooks": webhooks }))
}

async fn register_webhook(
    cx: &Cx,
    auth: &ApiAuth,
    args: &Map<String, Value>,
) -> Result<Value, ToolFailure> {
    let url = trim(required(args, "url")).to_owned();
    let events = webhook_events(args.get("events")).map_err(|bad| {
        let unknown = match bad {
            BadEvents::Unknown(name) => name,
            BadEvents::NoList => js_compat::value::to_text(args.get("events")),
        };
        invalid(format!(
            "Unknown event \"{}\". Valid: {}.",
            cut_units(&unknown, 60),
            WEBHOOK_EVENTS.join(", ")
        ))
    })?;
    if !is_safe_url(&url).await {
        return Err(invalid("url must be a public HTTPS endpoint."));
    }
    let secret = generate_webhook_secret();
    let door = Door::Key(&auth.key_id);
    let Some(hook) = create_webhook_endpoint(&cx.db, door, &url, events, secret).await? else {
        return Err(refuse(
            "limit_reached",
            format!("A shop may register at most {MAX_HOOKS_PER_SHOP} webhooks."),
        ));
    };
    // ⛔ Never the secret itself: the shop's owner reads it on the site.
    let page = format!("{}/dashboard/settings?tab=developers", issuer(cx));
    Ok(json!({ "webhook": {
        "id": hook.id,
        "url": hook.url,
        "events": events_out(&hook.id, &hook.events),
        "enabled": true,
        "created_at": hook.created_at,
        "secret_page": page,
    } }))
}

async fn delete_webhook(
    cx: &Cx,
    auth: &ApiAuth,
    args: &Map<String, Value>,
) -> Result<Value, ToolFailure> {
    let id = required(args, "id");
    let seller: Option<String> =
        sqlx::query_scalar(r#"SELECT "sellerId" FROM "WebhookEndpoint" WHERE id = $1"#)
            .bind(id)
            .fetch_optional(&cx.db)
            .await
            .map_err(database)?;
    if seller.as_deref() != Some(auth.seller_id.as_str()) {
        return Err(refuse("not_found", "Webhook not found."));
    }
    let done = sqlx::query(r#"DELETE FROM "WebhookEndpoint" WHERE id = $1"#)
        .bind(id)
        .execute(cx.db.one_write())
        .await
        .map_err(database)?;
    // Prisma fails a delete of a row that is gone.
    if done.rows_affected() == 0 {
        return Err(fault("the webhook was gone before it could be removed"));
    }
    Ok(json!({ "id": id }))
}

// ── The call ─────────────────────────────────────────────────────────────────────

async fn run<C: Cores>(
    cx: &Cx,
    cores: &C,
    auth: &ApiAuth,
    args: ShopArgs,
) -> Result<Value, ToolFailure> {
    let ShopArgs { name, args } = args;
    let seller = auth.seller_id.as_str();
    match name {
        "get_shop" => Ok(json!({ "shop": read_shop(cx, &auth.key_id).await? })),
        "update_shop" => update_shop(cx, auth, &args).await,
        "list_listings" => list_listings(cx, auth, &args).await,
        "get_listing" => {
            let id = required(&args, "id");
            owned(cx, id, seller).await?;
            let listing = match full_row(cx, id).await? {
                Some(row) => Some(listing_out(&issuer(cx), &row, DbTime::now())?),
                None => None,
            };
            Ok(json!({ "listing": listing }))
        }
        "create_listing" => create_listing(cx, cores, auth, &args).await,
        "update_listing" => update_listing(cx, cores, auth, &args).await,
        "set_listing_status" => {
            let id = required(&args, "id");
            owned(cx, id, seller).await?;
            match cores.set_status(id, required(&args, "status")).await? {
                StatusSet::Now(status) => Ok(json!({ "id": id, "status": status })),
                StatusSet::Refused { error, detail } => Err(status_refusal(&error, detail)),
            }
        }
        "delete_listing" => {
            let id = required(&args, "id");
            owned(cx, id, seller).await?;
            match cores.delete(id).await? {
                Removed::Held(reason) => Ok(deleted_answer(Some(&reason))),
                Removed::Refused { code, error } if code != 404 => Err(refused_with(
                    error,
                    "The listing is under review and could not be hidden; it was not deleted.",
                    None,
                )),
                // A 404 here: the row went between the two looks, so it is gone either way.
                Removed::Refused { .. } | Removed::Deleted => Ok(deleted_answer(None)),
            }
        }
        "bulk_create_listings" => bulk_create(cx, cores, auth, &args).await,
        "sync_catalogue" => sync_catalogue(cx, cores, auth, &args).await,
        "analytics_summary" => analytics_summary(cx, auth).await,
        "analytics_listings" => analytics_listings(cx, auth, &args).await,
        "list_webhooks" => list_webhooks(cx, auth).await,
        "register_webhook" => register_webhook(cx, auth, &args).await,
        "delete_webhook" => delete_webhook(cx, auth, &args).await,
        _ => Err(fault(format!("no shop tool {name}"))),
    }
}

/// The work runs to its end though the caller hangs up, as in Next.
async fn call_with<C: Cores>(
    cx: &Cx,
    cores: C,
    auth: &ApiAuth,
    args: ShopArgs,
) -> Result<Value, ToolFailure> {
    let (own, auth) = (cx.clone(), auth.clone());
    cx.db
        .run_to_end(async move { run(&own, &cores, &auth, args).await })
        .await
}

/// One call of a shop tool: `args` from [`validate`], the scope already checked by the route.
///
/// # Errors
/// [`ToolFailure`].
pub async fn call(cx: &Cx, auth: &ApiAuth, args: ShopArgs) -> Result<Value, ToolFailure> {
    call_with(cx, Live(cx.clone()), auth, args).await
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#[path = "mcp_tools_tests.rs"]
mod tests;
