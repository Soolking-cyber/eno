//! `src/lib/mcp/tools.ts`; unit `shared:lib/mcp#5`, note `shared-lib_mcp-5.md`.
//!
//! Others also import `TOOLS_BY_NAME`.

use crate::mcp_messaging_tools::ApiAuth;
use crate::mcp_tool_types::ToolDef;
use crate::mcp_tool_types::ToolError;
use eno_base::publish_guard::PublishBlocked;
use eno_core::cx::Cx;
use eno_core::cx::Error;
use eno_listings::serialize::ListingRow;
use serde_json::Value;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct AfterResponse {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct ShopArgs {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Issue {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct ListingSummaryOut {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct ListingOut {}

#[derive(Debug)]
pub enum ToolFail {
    Tool(ToolError),
    Publish(PublishBlocked),
    PaymentRequired(Value),
    Internal(Error),
}

pub fn page_limit_arg(v: Option<f64>) -> Option<String> {
    todo!()
}

pub fn absolute_asset_url(issuer: &str, u: &str) -> String {
    todo!()
}

pub fn listing_out(row: &ListingRow) -> ListingOut {
    todo!()
}

pub fn listing_summary_out(row: &ListingRow) -> ListingSummaryOut {
    todo!()
}

pub fn shop_tool(name: &str) -> Option<&'static ToolDef> {
    todo!()
}

pub fn tool_descriptors() -> &'static [Value] {
    todo!()
}

pub fn validate(name: &str, args: Value) -> Result<ShopArgs, Vec<Issue>> {
    todo!()
}

pub async fn call(
    state: &Cx,
    auth: &ApiAuth,
    args: ShopArgs,
    after: &mut AfterResponse,
) -> Result<Value, ToolFail> {
    todo!()
}
