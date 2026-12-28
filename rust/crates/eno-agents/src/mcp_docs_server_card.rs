//! `src/lib/mcp/docs-server-card.ts`; unit `area:mcp#3`, note `area-mcp-3.md`.

use crate::mcp_search_server_card::{ServerCard, card};

pub fn docs_server_card(issuer: &str) -> ServerCard {
    card(
        issuer,
        "vn.eno/docs",
        "eno.vn Docs",
        "Search and read the docs for agents and developers: APIs, MCP, auth and rules. No sign-in.",
        "/developers",
        "/api/mcp/docs",
    )
}

/// What an address serves of the skills (`mcp_skills`).
#[derive(Clone, Copy, Debug)]
pub struct SkillScope {
    pub ads: bool,
}
