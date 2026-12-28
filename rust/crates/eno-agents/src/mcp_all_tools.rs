//! `src/lib/mcp/all-tools.ts`; unit `shared:lib/mcp#1`, note `shared-lib_mcp-1.md`.
//!
//! Every tool of the one MCP server, in the order `tools/list` answers: the search tools, then the shop, chat and ad tools, then the
//! docs. `/api/mcp`'s list and the AI catalogue read this one list, so neither can drift from the other.
#![warn(unused, clippy::all, clippy::todo)]

use eno_oauth::mcp_surfaces::AD_BUYING_TOOLS;
use serde_json::Value;

use crate::{mcp_docs_tools, mcp_search_tools, mcp_tools};

#[must_use]
pub fn all_tool_descriptors() -> Vec<&'static Value> {
    mcp_search_tools::search_tool_descriptors()
        .as_array()
        .into_iter()
        .flatten()
        .chain(mcp_tools::tool_descriptors())
        .chain(mcp_docs_tools::docs_tool_descriptors())
        .collect()
}

/// The list of `/api/mcp` and `/api/mcp/chatgpt`: every tool but the ad-buying ones.
#[must_use]
pub fn main_tool_descriptors() -> Vec<&'static Value> {
    without(all_tool_descriptors(), &AD_BUYING_TOOLS)
}

fn without<'a>(tools: Vec<&'a Value>, hidden: &[&str]) -> Vec<&'a Value> {
    tools
        .into_iter()
        .filter(|tool| {
            tool["name"]
                .as_str()
                .is_none_or(|name| !hidden.contains(&name))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_ad_buying_tools_are_left_out_and_the_order_stays() {
        let tools: Vec<Value> = [
            "a",
            "get_ad_offer",
            "list_ads",
            "create_ad",
            "promote_listing",
            "z",
        ]
        .iter()
        .map(|name| json!({ "name": name }))
        .collect();
        let kept = without(tools.iter().collect(), &AD_BUYING_TOOLS);
        let names: Vec<_> = kept.iter().map(|tool| tool["name"].as_str()).collect();
        assert_eq!(names, [Some("a"), Some("list_ads"), Some("z")]);
    }

    #[test]
    fn the_names_as_typescript_lists_them() {
        let names: Vec<_> = all_tool_descriptors()
            .iter()
            .filter_map(|tool| tool["name"].as_str())
            .collect();
        assert_eq!(names.len(), 31);
        assert_eq!(
            names[..3],
            ["search_listings", "get_listing_details", "list_categories"]
        );
        assert_eq!(names[29..], ["search_docs", "get_doc"]);
        assert_eq!(main_tool_descriptors().len(), 28);
        // The budget of the TypeScript's `tool-list-budget.test.ts`.
        let kept: Vec<Value> = main_tool_descriptors()
            .into_iter()
            .map(|t| {
                json!({ "name": t["name"], "title": t["title"], "description": t["description"],
                        "inputSchema": t["inputSchema"], "annotations": t["annotations"] })
            })
            .collect();
        let text = js_compat::json::stringify(&Value::Array(kept)).unwrap_or_default();
        let kept = js_compat::json::parse(&text).unwrap_or_default();
        assert!((js_compat::text::utf16_len(&text) + separators(&kept)) / 4 <= 9900);
    }

    /// One ", " for each item after the first, one ": " for each key.
    fn separators(value: &Value) -> usize {
        let (own, inner): (usize, Vec<&Value>) = match value {
            Value::Array(items) => (items.len().saturating_sub(1), items.iter().collect()),
            Value::Object(fields) => (
                fields.len().saturating_sub(1) + fields.len(),
                fields.values().collect(),
            ),
            _ => (0, Vec::new()),
        };
        own + inner.into_iter().map(separators).sum::<usize>()
    }
}
