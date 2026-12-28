//! `src/lib/api/discovery-links.ts`: where the documents of the partner API live, and the two headers that lead to them. `iss` is
//! [`crate::oauth::OAuth::issuer`].
#![warn(unused, clippy::all)]

use url::{Position, Url};

use crate::auth::{AuthChallenge, ChallengeError};

/// `DOC_PATHS`: paths of this site. [`doc_url`] makes an address of one.
pub mod doc_paths {
    pub const DEVELOPERS: &str = "/developers";
    pub const MCP: &str = "/developers/mcp";
    pub const CLI: &str = "/developers/cli";
    pub const VERSIONING: &str = "/developers/versioning";
    pub const SANDBOX: &str = "/developers/sandbox";
    pub const SANDBOX_OPENAPI: &str = "/api/v1/sandbox/openapi.json";
    pub const OPENAPI: &str = "/openapi.json";
    /// RFC 9727.
    pub const API_CATALOG: &str = "/.well-known/api-catalog";
    pub const STATUS: &str = "/api/v1/status";
    /// RFC 9728, for the resource `<origin>/api/v1`.
    pub const PROTECTED_RESOURCE: &str = "/.well-known/oauth-protected-resource/api/v1";
}

/// As IANA lists it. The document itself is served as `application/json`.
pub const OPENAPI_MEDIA_TYPE: &str = "application/vnd.oai.openapi+json";

#[must_use]
pub fn doc_url(iss: &str, path: &str) -> String {
    format!("{iss}{path}")
}

/// `Link`, on every answer of the partner API. `rel="deprecation"` names the policy and says of nothing that it is deprecated (RFC 9745, 3):
/// ⛔ a `Deprecation` header beside it would say so of every operation.
#[must_use]
pub fn api_link_header(iss: &str) -> String {
    use doc_paths::{API_CATALOG, DEVELOPERS, OPENAPI, VERSIONING};
    format!(
        "<{iss}{OPENAPI}>; rel=\"service-desc\"; type=\"{OPENAPI_MEDIA_TYPE}\", \
         <{iss}{DEVELOPERS}>; rel=\"service-doc\"; type=\"text/html\", \
         <{iss}{VERSIONING}>; rel=\"deprecation\"; type=\"text/html\", \
         <{iss}{API_CATALOG}>; rel=\"api-catalog\""
    )
}

/// `WWW-Authenticate` of a refused call to `/api/v1`: every 401 must have one (RFC 9110, 15.5.2). A client finds the token endpoint and the
/// scopes from it.
#[must_use]
pub fn bearer_challenge(iss: &str, challenge: &AuthChallenge) -> String {
    let site = Url::parse(iss);
    let host = site
        .as_ref()
        .map_or("", |url| &url[Position::BeforeHost..Position::AfterPort]);
    let mut text = format!("Bearer realm=\"{host} Partner API\"");
    if let Some(error) = challenge.error {
        text += &format!(", error=\"{}\"", error.as_str());
    }
    if let (Some(ChallengeError::InsufficientScope), Some(scope)) =
        (challenge.error, &challenge.scope)
        && !scope.is_empty()
    {
        text += &format!(", scope=\"{scope}\"");
    }
    let metadata = doc_url(iss, doc_paths::PROTECTED_RESOURCE);
    text + &format!(", resource_metadata=\"{metadata}\"")
}
