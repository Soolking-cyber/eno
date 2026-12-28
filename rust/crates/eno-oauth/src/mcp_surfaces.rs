//! `src/lib/mcp/surfaces.ts`; unit `shared:lib/mcp#4`, note `shared-lib_mcp-4.md`.
//!
//! Which tools each MCP address serves: those that price or buy an ad are served at [`MCP_ADS_PATH`] only, and are unknown everywhere
//! else. This file imports nothing, so that the ads and the MCP server can both read it.

/// In the order in which the page for developers prints them.
pub const AD_BUYING_TOOLS: [&str; 3] = ["get_ad_offer", "promote_listing", "create_ad"];

/// What [`MCP_ADS_PATH`] leaves out: the docs tools, which every other address serves.
pub const ADS_HIDDEN_TOOLS: [&str; 2] = ["search_docs", "get_doc"];

pub const MCP_ADS_PATH: &str = "/api/mcp/ads";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lists_are_those_of_the_typescript() {
        // printed by oracle/x.ts
        assert_eq!(
            AD_BUYING_TOOLS,
            ["get_ad_offer", "promote_listing", "create_ad"]
        );
        assert_eq!(ADS_HIDDEN_TOOLS, ["search_docs", "get_doc"]);
        assert_eq!(MCP_ADS_PATH, "/api/mcp/ads");
    }
}
