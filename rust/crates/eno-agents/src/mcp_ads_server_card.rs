//! `src/lib/mcp/ads-server-card.ts`; unit `area:mcp#2`, note `area-mcp-2.md`.

use axum::body::Bytes;
use axum::http::HeaderValue;
use eno_db::Db;
use serde_json::Value;
use serde_json::value::RawValue;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct PilotError {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Pilot {}

#[derive(Clone, Debug)]
pub struct Surface {
    pub hidden: &'static [&'static str],
    pub challenge: HeaderValue,
    pub ads: bool,
    pub moved: Option<String>,
}

pub fn ads_server_card(issuer: &str) -> Bytes {
    todo!()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PilotTool {
    SearchProducts,
    CreateCheckout,
    GetCheckout,
    CancelCheckout,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PilotArgs {
    Search { query: Option<String> },
    Create { item_id: String, quantity: u8 },
    Get { checkout_id: String },
    Cancel { checkout_id: String },
}

impl PilotTool {
    pub fn by_name(n: &str) -> Option<Self> {
        todo!()
    }
    pub fn parse_args(self, raw: Option<&Value>) -> Result<PilotArgs, String> {
        todo!()
    }
}

pub async fn call_pilot(
    p: &Pilot,
    db: &Db,
    profile_id: &str,
    args: PilotArgs,
) -> Result<Value, PilotError> {
    todo!()
}

pub fn pilot_tool_descriptors() -> &'static RawValue {
    todo!()
}
