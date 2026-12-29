//! `src/lib/mcp/ads-server-card.ts`; unit `area:mcp#2`, note `area-mcp-2.md`.
//!
//! The pilot's tools (`src/lib/checkout-pilot/tools.ts`), which the skeleton also put here, stay in TypeScript (DECISIONS 58).
#![warn(unused, clippy::all, clippy::todo)]

use axum::body::Bytes;
use eno_oauth::{mcp_surfaces::MCP_ADS_PATH, oauth::SIGN_IN_SCOPES};
use serde_json::json;

use crate::mcp_modern::ALL_VERSIONS;
use crate::mcp_server_card_auth::bearer_card_header;

const SITE_NAME: &str = "eno.vn";
/// The site's name backwards, as the MCP Registry names a server.
const RDNS: &str = "vn.eno";

/// The Server Card of the ads address. `issuer` is `OAUTH_ISSUER`.
#[must_use]
pub fn ads_server_card(issuer: &str) -> Bytes {
    let name = format!("{RDNS}/ads");
    let mut meta = serde_json::Map::new();
    meta.insert(
        name.clone(),
        json!({
            "authorizationServer": issuer,
            "protectedResourceMetadata": format!("{issuer}/.well-known/oauth-protected-resource{MCP_ADS_PATH}"),
            "authorizationServerMetadata": format!("{issuer}/.well-known/oauth-authorization-server"),
            "scopes": SIGN_IN_SCOPES,
            "documentation": format!("{issuer}/developers/mcp"),
        }),
    );
    let card = json!({
        "$schema": "https://static.modelcontextprotocol.io/schemas/v1/server-card.schema.json",
        "name": name,
        "version": "2.0.0",
        "description": format!("Buy ads on {SITE_NAME} for AI agents: get an offer, promote a listing or create an ad, read its stats."),
        "title": "eno Agentic Commerce",
        "websiteUrl": format!("{issuer}/developers/mcp"),
        "icons": [{ "src": format!("{issuer}/icon-512.png"), "mimeType": "image/png", "sizes": ["512x512"] }],
        "remotes": [{
            "type": "streamable-http",
            "url": format!("{issuer}{MCP_ADS_PATH}"),
            "supportedProtocolVersions": ALL_VERSIONS,
            "headers": [bearer_card_header("search tools", SITE_NAME)],
        }],
        "_meta": meta,
    });
    Bytes::from(card.to_string())
}
