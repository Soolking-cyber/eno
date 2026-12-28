//! `src/lib/mcp/tool-types.ts`; unit `shared:lib/mcp#4`, note `shared-lib_mcp-4.md`.
//!
//! The contract of the tools of the signed-in MCP server. TypeScript throws `ToolError` and `ToolPaymentRequired` and returns
//! `ToolResultWithMeta`; here they are [`ToolFailure`] and [`ToolAnswer`]. A tool has no `handler`: it is called by its name.

use std::borrow::Cow;

use eno_base::publish_guard::PublishBlocked;
use eno_core::cx::Error;
use eno_db::DbError;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// A refusal the agent reads: `{"error":{"code","message"[,"detail"]}}`. An empty `detail` is left out, as a missing one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolError {
    pub code: Cow<'static, str>,
    pub message: Cow<'static, str>,
    pub detail: Option<String>,
}

impl ToolError {
    pub fn new(code: impl Into<Cow<'static, str>>, message: impl Into<Cow<'static, str>>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            detail: None,
        }
    }
}

/// Why a tool gave no answer.
#[derive(Debug)]
pub enum ToolFailure {
    Tool(ToolError),
    /// The publish gate said no: its code and sentence are the answer, not an internal error.
    Publish(PublishBlocked),
    /// x402 over MCP: the PaymentRequired object, sent as it is with `isError`, never inside the envelope of [`ToolError`].
    PaymentRequired(Value),
    /// For the log. The agent reads `internal_error`.
    Internal(Error),
}

impl From<ToolError> for ToolFailure {
    fn from(error: ToolError) -> Self {
        Self::Tool(error)
    }
}

impl From<PublishBlocked> for ToolFailure {
    fn from(blocked: PublishBlocked) -> Self {
        Self::Publish(blocked)
    }
}

impl From<Error> for ToolFailure {
    fn from(error: Error) -> Self {
        Self::Internal(error)
    }
}

impl From<DbError> for ToolFailure {
    fn from(error: DbError) -> Self {
        Self::Internal(error.into())
    }
}

#[derive(Clone, PartialEq)]
pub enum ToolAnswer {
    Plain(Value),
    /// With a `_meta` beside the result: the x402 settlement.
    WithMeta(Value, Map<String, Value>),
}

/// An answer can hold people's messages.
impl std::fmt::Debug for ToolAnswer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Plain(_) => "ToolAnswer::Plain",
            Self::WithMeta(..) => "ToolAnswer::WithMeta",
        })
    }
}

/// Hints for the client. What holds a caller back is the [`ToolScope`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolAnnotations {
    pub read_only_hint: bool,
    pub destructive_hint: bool,
    pub idempotent_hint: bool,
    pub open_world_hint: bool,
}

/// The three classes in which a directory reviews tools.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolAccess {
    Read,
    Write,
    SensitiveWrite,
}

impl ToolAccess {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "Read",
            Self::Write => "Write",
            Self::SensitiveWrite => "Sensitive write",
        }
    }
}

#[must_use]
pub fn tool_access(a: &ToolAnnotations) -> ToolAccess {
    if a.read_only_hint {
        ToolAccess::Read
    } else if a.destructive_hint {
        ToolAccess::SensitiveWrite
    } else {
        ToolAccess::Write
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolScope {
    ListingsRead,
    ListingsWrite,
    AnalyticsRead,
    MediaWrite,
    AdsWrite,
    MessagesRead,
    MessagesWrite,
}

impl ToolScope {
    /// As a key and a token carry it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ListingsRead => "listings:read",
            Self::ListingsWrite => "listings:write",
            Self::AnalyticsRead => "analytics:read",
            Self::MediaWrite => "media:write",
            Self::AdsWrite => "ads:write",
            Self::MessagesRead => "messages:read",
            Self::MessagesWrite => "messages:write",
        }
    }
}

/// What the server itself needs to know of a tool.
#[derive(Clone, Debug)]
pub struct ToolDef {
    pub name: &'static str,
    /// The short label a client shows.
    pub title: &'static str,
    pub description: &'static str,
    pub scope: ToolScope,
    pub annotations: ToolAnnotations,
    /// Arguments the tool used to take, in order, each with the refusal for a caller that still sends it. Looked at before the
    /// arguments are parsed, which would drop them without a word.
    pub retired: &'static [(&'static str, &'static str)],
}

/// A tool with the JSON schemas that `tools/list` prints.
#[derive(Clone, Debug)]
pub struct McpTool {
    pub def: ToolDef,
    pub input: Value,
    pub output: Value,
}

#[derive(Clone, Copy, Default)]
pub struct ToolCallContext<'a> {
    /// The `_meta` of the request, when it is an object. Only the ad tools read it: the x402 payment.
    pub meta: Option<&'a Map<String, Value>>,
}

/// The payment is signed.
impl std::fmt::Debug for ToolCallContext<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ToolCallContext")
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_type_that_holds_words_of_people_prints_none() {
        let mut meta = Map::new();
        meta.insert("x402/payment".to_owned(), json!("signature"));
        let answer = ToolAnswer::WithMeta(json!("hello"), meta.clone());
        assert_eq!(format!("{answer:?}"), "ToolAnswer::WithMeta");
        let context = ToolCallContext { meta: Some(&meta) };
        assert_eq!(format!("{context:?}"), "ToolCallContext");
    }

    #[test]
    fn a_failure_stays_what_it_was() {
        let failure = ToolFailure::from(ToolError::new("not_found", "No such listing."));
        assert!(
            matches!(failure, ToolFailure::Tool(e) if e.code == "not_found" && e.detail.is_none())
        );
    }
}
