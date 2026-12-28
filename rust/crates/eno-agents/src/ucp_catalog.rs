//! `src/lib/ucp/catalog.ts`; unit `shared:lib/ucp#1`, note `shared-lib_ucp-1.md`.

use crate::ucp_agent::CatalogError;
use eno_core::cx::Cx;
use serde_json::Value;

#[derive(Clone, Debug)]
pub struct UcpRequestError {
    pub code: &'static str,
    pub message: String,
}

pub fn ucp_error(capability: &str, code: &str, content: &str) -> Value {
    todo!()
}

pub fn ucp_profile() -> Value {
    todo!()
}

pub async fn ucp_search(cx: &Cx, body: &Value) -> Result<Value, CatalogError> {
    todo!()
}

pub async fn ucp_lookup(cx: &Cx, body: &Value) -> Result<Value, CatalogError> {
    todo!()
}

pub async fn ucp_product(cx: &Cx, body: &Value) -> Result<Value, CatalogError> {
    todo!()
}
