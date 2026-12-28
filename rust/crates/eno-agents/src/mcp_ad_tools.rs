//! `src/lib/mcp/ad-tools.ts`; unit `shared:lib/mcp#1`, note `shared-lib_mcp-1.md`.
//!
//! Others also import `AD_TOOLS`.

use crate::mcp_tool_types::ToolAnswer;
use crate::mcp_tool_types::ToolFailure;
use serde_json::Map;
use serde_json::Value;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct AdToolName {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct AdCtx {}

#[derive(Clone, Debug)]
pub struct ToolDescriptor(pub Value);

pub fn ad_tool_descriptors() -> &'static [ToolDescriptor] {
    todo!()
}

#[derive(Clone, Debug)]
pub struct ToolAuth<'a> {
    pub key_id: &'a str,
    pub seller_id: &'a str,
    pub profile_id: &'a str,
}

pub async fn call_ad_tool(
    cx: &AdCtx,
    name: AdToolName,
    auth: ToolAuth<'_>,
    args: Value,
    meta: Option<&Map<String, Value>>,
) -> Result<ToolAnswer, ToolFailure> {
    todo!()
}

pub fn parse_ad_args(name: AdToolName, raw: &Value) -> Result<Value, String> {
    todo!()
}
