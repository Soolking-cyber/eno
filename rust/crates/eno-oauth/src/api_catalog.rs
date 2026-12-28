//! `src/lib/api/api-catalog.ts`; unit `area:well-known#1`, note `area-well-known-1.md`.
#![warn(unused, clippy::all, clippy::todo)]

use serde_json::{Value, json};

use crate::discovery_links::{OPENAPI_MEDIA_TYPE, doc_paths, doc_url};
use crate::protected_resource::Site;

/// A linkset (RFC 9264) with the profile RFC 9727 asks for.
pub const API_CATALOG_MEDIA_TYPE: &str =
    "application/linkset+json; profile=\"https://www.rfc-editor.org/info/rfc9727\"";

/// The document at `/.well-known/api-catalog`.
#[must_use]
pub fn api_catalog(site: &Site) -> Value {
    let url = |path: &str| doc_url(&site.issuer, path);
    let link = |path: &str, kind: &str| json!([{ "href": url(path), "type": kind }]);
    let (rest, mcp, a2a) = (url("/api/v1"), url("/api/mcp"), url("/api/a2a"));
    let about_a2a = format!("{}#a2a", doc_paths::DEVELOPERS);
    json!({
        "linkset": [
            {
                "anchor": url(doc_paths::API_CATALOG),
                "item": [{ "href": rest }, { "href": mcp }, { "href": a2a }],
            },
            {
                "anchor": rest,
                "service-desc": link(doc_paths::OPENAPI, OPENAPI_MEDIA_TYPE),
                "service-doc": link(doc_paths::DEVELOPERS, "text/html"),
                "service-meta": link(doc_paths::PROTECTED_RESOURCE, "application/json"),
                "status": link(doc_paths::STATUS, "application/json"),
            },
            {
                "anchor": mcp,
                "service-desc": link("/.well-known/mcp.json", "application/json"),
                "service-doc": link(doc_paths::MCP, "text/html"),
            },
            {
                "anchor": a2a,
                "service-desc": link("/.well-known/agent-card.json", "application/json"),
                "service-doc": link(&about_a2a, "text/html"),
            },
        ],
    })
}
