//! `src/lib/mcp/apps.ts`; unit `shared:lib/mcp#1`, note `shared-lib_mcp-1.md`.

use serde_json::Value;

#[derive(Clone, Debug)]
pub struct UiCfg {
    pub site_origin: String,
    pub site_name: String,
    pub storage_origin: Option<String>,
}

pub fn tool_ui_meta(uri: &str, invoking: &str, invoked: &str) -> Value {
    todo!()
}

pub fn ui_resource_list(cfg: &UiCfg, uris: &[&str]) -> Vec<Value> {
    todo!()
}

pub fn ui_resource_read(cfg: &UiCfg, uri: Option<&Value>, uris: &[&str]) -> Option<Value> {
    todo!()
}

pub const SEARCH_UI_URI: &str = "ui://eno/search-listings-v1.html";

pub const SHOP_UI_URI: &str = "ui://eno/shop-listings-v1.html";
