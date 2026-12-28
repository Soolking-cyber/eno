//! `src/lib/ucp/mcp.ts`; unit `area:ucp#1`, note `area-ucp-1.md`.

use eno_core::cx::Cx;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Map;
use serde_json::Value;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Tool {}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Args {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meta: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checkout: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub catalog: Option<Value>,
}

#[derive(Clone, Debug)]
pub struct McpReply {
    pub status: u16,
    pub body: Value,
    pub retry_after: Option<i32>,
}

pub async fn handle(cx: &Cx, message: Value, ip: &str) -> Option<McpReply> {
    todo!()
}

pub fn arguments(tool: Tool, given: &Map<String, Value>) -> Result<Args, String> {
    todo!()
}
