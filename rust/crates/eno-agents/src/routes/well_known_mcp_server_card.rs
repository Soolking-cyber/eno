//! `src/app/api/well-known/mcp-server-card/route.ts`; unit `area:well-known#1`, note `area-well-known-1.md`.
//!
//! The card of the MCP server, for `/api/mcp/server-card` and five addresses under `/.well-known`.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use axum::{
    Router,
    extract::State,
    http::{HeaderMap, HeaderName, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_base::{
    mcp_read_capped::header_text,
    mcp_registry::{MCP_REGISTRY_NAME, MCP_SERVER_TITLE},
};
use eno_core::cx::Cx;
use eno_guard::{Json, exports};
use eno_oauth::{oauth::SIGN_IN_SCOPES, protected_resource::Site};
use regress::Regex;
use serde_json::{Value, json};

use crate::{mcp_modern::ALL_VERSIONS, mcp_server_card_auth::bearer_card_header};

/// ⛔ The `serverInfo.version` of the MCP server must be the same.
pub const SERVER_VERSION: &str = "2.0.0";

const CARD_TYPE: &str = "application/mcp-server-card+json";

const CORS: [(HeaderName, &str); 4] = [
    (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
    (header::ACCESS_CONTROL_ALLOW_METHODS, "GET, OPTIONS"),
    (
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        "Content-Type, If-None-Match",
    ),
    (header::ACCESS_CONTROL_EXPOSE_HEADERS, "ETag"),
];

/// The last three fields are for readers of an older form of the card. No tools are listed: they are the server's to tell.
fn server_card(site: &Site) -> Value {
    let Site { issuer, .. } = site;
    let name = MCP_REGISTRY_NAME;
    let url = format!("{issuer}/api/mcp");
    let transport = "streamable-http";
    let page = format!("{issuer}/developers/mcp");
    json!({
        "$schema": "https://static.modelcontextprotocol.io/schemas/v1/server-card.schema.json",
        "name": name,
        "version": SERVER_VERSION,
        "description": "Source and sell for AI agents: search listings, run a shop, chat with buyers and sellers.",
        "title": MCP_SERVER_TITLE,
        "websiteUrl": page,
        "icons": [{ "src": format!("{issuer}/icon-512.png"), "mimeType": "image/png", "sizes": ["512x512"] }],
        "remotes": [{
            "type": transport,
            "url": url,
            "supportedProtocolVersions": ALL_VERSIONS,
            "headers": [bearer_card_header("search and docs tools", site.site_name)],
        }],
        "_meta": {
            name: {
                "authorizationServer": issuer,
                "protectedResourceMetadata": format!("{issuer}/.well-known/oauth-protected-resource/api/mcp"),
                "authorizationServerMetadata": format!("{issuer}/.well-known/oauth-authorization-server"),
                "scopes": SIGN_IN_SCOPES,
                "documentation": page,
            },
        },
        "url": url,
        "transport": transport,
        "mcpServers": { name: { "url": url, "transport": transport } },
    })
}

/// Whether the caller names the card's own type and nowhere refuses it with `q=0`. The bytes are the same either way.
///
/// Each part between commas is read once, from its first type on.
fn wants_card(accept: &str) -> bool {
    static REFUSED: LazyLock<Option<Regex>> =
        LazyLock::new(|| Regex::with_flags(r";\s*q\s*=\s*0(?:\.0*)?(?![0-9.])", "i").ok());
    let refused = |part: &str| {
        let part = part.to_ascii_lowercase();
        let after = part.split_once(CARD_TYPE).map(|(_, after)| after);
        after.is_some_and(|after| REFUSED.as_ref().is_some_and(|r| r.find(after).is_some()))
    };
    accept.contains(CARD_TYPE) && !accept.split(',').any(refused)
}

async fn get(State(cx): State<Cx>, headers: HeaderMap) -> Response {
    let accept = header_text(&headers, "accept").unwrap_or_default();
    let kind = if wants_card(&accept) {
        CARD_TYPE
    } else {
        "application/json"
    };
    let own = [
        (header::CONTENT_TYPE, format!("{kind}; charset=utf-8")),
        (header::VARY, "Accept".to_owned()),
        (header::CACHE_CONTROL, "public, max-age=3600".to_owned()),
    ];
    let card = server_card(&Site::from_config(&cx.config));
    (own, CORS, Json(card)).into_response()
}

async fn options() -> Response {
    let keep = [(header::ACCESS_CONTROL_MAX_AGE, "86400")];
    (StatusCode::NO_CONTENT, CORS, keep).into_response()
}

pub fn routes() -> Router<Cx> {
    let methods = exports().get(get).options(options).done();
    Router::new().route("/api/well-known/mcp-server-card", methods)
}
