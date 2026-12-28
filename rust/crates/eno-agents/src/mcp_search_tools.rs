//! `src/app/api/mcp/search/tools.ts`; unit `shared:app/api/mcp/search#1`, note `shared-app_api_mcp_search-1.md`.
//!
//! Others also import `MCP_SEARCH_TOOLS_BY_NAME`, `SEARCH_TOOLS_BY_NAME`.

use crate::mcp_tool_types::ToolError;
use eno_core::cx::Cx;
use serde_json::Map;
use serde_json::Value;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct CategoriesOut {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct DetailOut {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct SearchOut {}

#[derive(Clone, Debug)]
pub struct SearchToolError {
    pub code: &'static str,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Site,
    Organic,
}

pub async fn search_listings(
    cx: &Cx,
    args: &Map<String, Value>,
    s: Surface,
) -> Result<SearchOut, ToolError> {
    todo!()
}

pub async fn get_listing_details(
    cx: &Cx,
    args: &Map<String, Value>,
    s: Surface,
) -> Result<DetailOut, ToolError> {
    todo!()
}

pub fn list_categories() -> CategoriesOut {
    todo!()
}

pub fn parse_args(tool: &str, raw: &Value) -> Result<Map<String, Value>, String> {
    todo!()
}

pub fn search_tool_descriptors() -> &'static Value {
    todo!()
}
