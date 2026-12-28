//! `src/lib/a2a/agent.ts`; unit `shared:lib/a2a#1`, note `shared-lib_a2a-1.md`.

use eno_oauth::protected_resource::Site;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Map;
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rpc {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub jsonrpc: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub method: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
}

/// Its fields belong to the unit.
#[derive(Clone, Debug, Serialize)]
pub struct AgentCard {}

pub const A2A_PATH: &str = "/api/a2a";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum A2aVersion {
    V03,
    V10,
}

pub fn requested_version(
    header: Option<&str>,
    query: Option<&str>,
    method: Option<&Value>,
) -> Result<A2aVersion, String> {
    todo!()
}

pub fn rpc_error(id: Value, code: i32, message: &str) -> Value {
    todo!()
}

pub fn agent_card(site: &Site) -> &'static AgentCard {
    todo!()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skill {
    FindListings,
    ListingDetails,
    Categories,
}

pub fn read_ask(
    message: &Map<String, Value>,
) -> Result<(Skill, Map<String, Value>), (i32, &'static str)> {
    todo!()
}

pub fn summarize(skill: Skill, args: &Map<String, Value>, result: &Value) -> String {
    todo!()
}

pub trait Runner {}

pub async fn handle_a2a<R: Runner>(msg: &Value, v: A2aVersion, run: &R) -> Option<Value> {
    todo!()
}
