//! `src/lib/webmcp-script.ts`; unit `area:page-webmcp_js#1`, note `area-page-webmcp_js-1.md`.

use axum::response::Response;
use serde_json::Value;

pub const WEBMCP_DESCRIPTION_MAX: usize = 500;

pub fn build_webmcp_script(tools: &Value) -> String {
    todo!()
}

pub async fn webmcp_js() -> Response {
    todo!()
}
