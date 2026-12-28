//! `src/lib/mcp/messaging-tools.ts`; unit `shared:lib/mcp#3`, note `shared-lib_mcp-3.md`.

use crate::mcp_tool_types::McpTool;
use crate::mcp_tool_types::ToolFailure;
use eno_core::cx::Cx;
use serde_json::Map;
use serde_json::Value;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Role {}

#[derive(Clone, Debug)]
pub struct AgentLimits;

pub fn offer_problem(amount: f64, listing_price: Option<f64>, role: Role) -> Option<String> {
    todo!()
}

pub fn messaging_tools() -> [McpTool; 6] {
    todo!()
}

/// The note gives no type for `key_id`, `seller_id`, `profile_id`.
#[derive(Clone, Debug)]
pub struct ApiAuth {
    pub key_id: String,
    pub seller_id: String,
    pub profile_id: String,
}

pub async fn call_messaging_tool(
    st: &Cx,
    auth: &ApiAuth,
    name: &str,
    args: Map<String, Value>,
) -> Result<Value, ToolFailure> {
    todo!()
}
