//! `src/lib/mcp-registry.ts`; unit `shared:lib#30`, note `shared-lib-30.md`.
//!
//! The official MCP Registry record of eno.vn's hosted MCP server, for the pages and files that agents read.

pub const MCP_SERVER_TITLE: &str = "eno Agentic Commerce";

pub const MCP_REGISTRY_NAME: &str = "vn.eno/commerce";

/// The exact record, never a search: a search matches any name that contains the words, so a stranger's entry would stand beside ours.
pub const MCP_REGISTRY_URL: &str =
    "https://registry.modelcontextprotocol.io/v0.1/servers/vn.eno%2Fcommerce/versions/latest";

pub const MCP_NPM_PACKAGE: &str = "eno-vn-mcp";

pub const MCP_NPM_URL: &str = "https://www.npmjs.com/package/eno-vn-mcp";

#[cfg(test)]
mod tests {
    use super::*;

    /// As TypeScript puts the two addresses together.
    #[test]
    fn the_addresses_name_the_record_and_the_package() {
        let record = js_compat::url::encode_component(MCP_REGISTRY_NAME);
        assert_eq!(
            MCP_REGISTRY_URL,
            format!(
                "https://registry.modelcontextprotocol.io/v0.1/servers/{record}/versions/latest"
            )
        );
        assert_eq!(
            MCP_NPM_URL,
            format!("https://www.npmjs.com/package/{MCP_NPM_PACKAGE}")
        );
    }
}
