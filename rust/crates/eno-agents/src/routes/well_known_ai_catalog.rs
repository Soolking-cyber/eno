//! `src/app/api/well-known/ai-catalog/route.ts`; unit `area:well-known#1`, note `area-well-known-1.md`.
//!
//! `/.well-known/ai-catalog.json` (Agentic Resource Discovery): everything an agent can use here. Each entry has a `url`, never its data.
//! The entry of the authorization server speaks of one grant and two methods although there are more: these are the words of today.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Router,
    extract::State,
    http::{HeaderName, header},
    response::{IntoResponse, Response},
};
use eno_base::mcp_registry::{MCP_REGISTRY_URL, MCP_SERVER_TITLE};
use eno_core::cx::Cx;
use eno_guard::{Json, only_get};
use eno_oauth::{
    auth::{API_RATE_PER_MIN, API_RATE_WINDOW_SEC},
    mcp_surfaces::AD_BUYING_TOOLS,
    oauth::{OAUTH_SCOPES, TOKEN_TTL_SECONDS},
    protected_resource::Site,
};
use serde_json::{Value, json};

use crate::mcp_all_tools::all_tool_descriptors;

/// The headers of a document that a client may keep for an hour.
pub(super) const DOCUMENT: [(HeaderName, &str); 2] = [
    (header::CONTENT_TYPE, "application/json"),
    (header::CACHE_CONTROL, "public, max-age=3600"),
];

/// `tools`: the names of those `/api/mcp` serves, in its order.
#[allow(clippy::too_many_lines)] // one document
pub(super) fn ai_catalog(site: &Site, tools: &[&str]) -> Value {
    let Site {
        issuer,
        host,
        site_name,
        ..
    } = site;
    let urn = |kind: &str, name: &str| format!("urn:air:{host}:{kind}:{name}");
    let url = |path: &str| format!("{issuer}{path}");
    let scopes = OAUTH_SCOPES.len();
    json!({
        "specVersion": "1.0",
        "host": {
            "displayName": site.company_en,
            "identifier": host,
            "documentationUrl": url("/developers"),
        },
        "entries": [
            {
                "identifier": urn("endpoint", "status"),
                "displayName": format!("{site_name} Partner API status"),
                "type": "application/json",
                "url": url("/api/v1/status"),
                "description": "The only endpoint that needs no credential. Returns the edition, the API version, links to the OpenAPI spec and the OAuth metadata, and carries live RateLimit headers so a client can see the throttle before it has a key.",
                "tags": ["status", "public", "no-auth"],
            },
            {
                "identifier": urn("api", "partner-v1"),
                "displayName": format!("{site_name} Partner API"),
                // As the document is served, not the media type of OpenAPI.
                "type": "application/json",
                "url": url("/openapi.json"),
                "description": "OpenAPI 3.1 description of the shop-scoped REST API: listings, bulk import, catalogue sync, analytics, media and webhooks. Every operation is authenticated and acts for exactly one shop.",
                "tags": ["openapi", "rest", "marketplace"],
                "version": "v1",
            },
            {
                "identifier": urn("server", "partner-mcp"),
                "displayName": format!("{site_name} Partner MCP server"),
                "type": "application/json",
                "url": url("/api/mcp/server-card"),
                "description": format!("{MCP_SERVER_TITLE}, the hosted MCP server at {issuer}/api/mcp — Streamable HTTP, JSON-RPC over POST, stateless. Search the listings with no key; with a shop's sign-in or API key, run its listings, bulk import, catalogue sync, analytics, webhooks, chat and paid ads. The credential is held in the client's connection config; no tool takes it as an argument."),
                "tags": ["mcp", "tools", "storefront", "search", "agentic-commerce"],
                "capabilities": tools,
                "representativeQueries": [
                    "find a furnished apartment for rent in District 2 under 15 million đồng a month",
                    "list my shop's active listings",
                    "create a listing for a used motorbike with photos",
                    "how many views and leads did my listings get last week",
                ],
                "trustManifests": [{
                    "contributor": issuer,
                    "provenance": [{ "relation": "publishedFrom", "sourceId": url("/api/mcp"), "registryUri": MCP_REGISTRY_URL }],
                }],
            },
            {
                "identifier": urn("agent", "marketplace-search"),
                "displayName": format!("{site_name} marketplace search agent (A2A)"),
                "type": "application/json",
                "url": url("/.well-known/agent-card.json"),
                "description": format!("A2A agent at {issuer}/api/a2a — JSON-RPC, A2A 1.0 and 0.3, no sign-in. Finds live listings for sale or rent in Vietnam, one listing's details, and the categories. Read-only."),
                "tags": ["a2a", "agent", "search", "marketplace"],
                "capabilities": ["find-listings", "listing-details", "categories"],
                "representativeQueries": [
                    "2 bedroom apartment in district 7 under 20 million",
                    "used honda motorbike in district 3",
                    "what categories can I search",
                ],
            },
            {
                "identifier": urn("metadata", "oauth-authorization-server"),
                "displayName": "OAuth 2.0 Authorization Server Metadata",
                "type": "application/json",
                "url": url("/.well-known/oauth-authorization-server"),
                "description": format!("RFC 8414 metadata: the token endpoint, the single supported grant (client_credentials), the {scopes} scopes, and the two client authentication methods. Access tokens live {TOKEN_TTL_SECONDS} seconds."),
                "tags": ["oauth2", "rfc8414", "auth"],
            },
            {
                "identifier": urn("metadata", "oauth-protected-resource"),
                "displayName": "OAuth 2.0 Protected Resource Metadata",
                "type": "application/json",
                "url": url("/.well-known/oauth-protected-resource/api/v1"),
                "description": "RFC 9728 metadata: which resource a token is for, and which authorization server issues it. An agent that receives a 401 reads this to find its way in.",
                "tags": ["oauth2", "rfc9728", "auth"],
            },
            {
                "identifier": urn("doc", "llms-txt"),
                "displayName": "llms.txt",
                "type": "text/plain",
                "url": url("/llms.txt"),
                "description": "What this site is and when to use it, written for an agent rather than a crawler: the key pages, the categories, the data feeds, and the developer surface.",
                "tags": ["llms.txt", "overview"],
            },
            {
                "identifier": urn("doc", "agents-md"),
                "displayName": "agents.md",
                "type": "text/markdown",
                "url": url("/agents.md"),
                "description": "What an agent can do on this deployment without credentials and with them, the entry points, the rate limits, and the rules about contact details.",
                "tags": ["agents.md", "overview"],
            },
            {
                "identifier": urn("doc", "auth-md"),
                "displayName": "auth.md",
                "type": "text/markdown",
                "url": url("/auth.md"),
                "description": format!("How to authenticate: the eno_live_ bearer key, the OAuth 2.0 client-credentials grant, the {scopes} scopes, the {API_RATE_PER_MIN}-per-{API_RATE_WINDOW_SEC}s budget, and where a partner gets a key."),
                "tags": ["auth", "oauth2", "api-keys"],
            },
        ],
    })
}

async fn get(State(cx): State<Cx>) -> Response {
    // Those that buy ads have an address of their own.
    let tools: Vec<&str> = all_tool_descriptors()
        .into_iter()
        .filter_map(|tool| tool["name"].as_str())
        .filter(|name| !AD_BUYING_TOOLS.contains(name))
        .collect();
    let site = Site::from_config(&cx.config);
    (DOCUMENT, Json(ai_catalog(&site, &tools))).into_response()
}

pub fn routes() -> Router<Cx> {
    Router::new().route("/api/well-known/ai-catalog", only_get(get))
}
