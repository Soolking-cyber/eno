//! `src/lib/api/protected-resource.ts`; unit `area:well-known#1`, note `area-well-known-1.md`.
//!
//! RFC 9728: one document for each resource, because a client must be told about the resource whose document it fetched. The bare path is
//! the origin's; no token is ever issued for the origin. Also [`Site`], the addresses that all documents under `/.well-known` print.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::{edition::Edition, mcp_registry::MCP_SERVER_TITLE, site_legal::COMPANY};
use eno_core::cx::Config;
use serde_json::{Value, json};
use url::{Position, Url};

use crate::oauth::{OAUTH_SCOPES, OAuth, SIGN_IN_SCOPES};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Site {
    /// `OAUTH_ISSUER`: as configured, without a slash at the end.
    pub issuer: String,
    /// `new URL(OAUTH_ISSUER).host`. Empty when the issuer is no address.
    pub host: String,
    /// `new URL(OAUTH_ISSUER).origin`: without a path, and as a browser spells it.
    pub origin: String,
    pub site_name: &'static str,
    pub company_en: &'static str,
    /// `<team>.<bundle>`; None until the owner sets the team.
    pub apple_app_id: Option<String>,
}

impl Site {
    #[must_use]
    pub fn from_config(config: &Config) -> Self {
        let site_name = Edition::Marketplace.site_name();
        let own = format!("https://{site_name}");
        let issuer = config.get("NEXT_PUBLIC_APP_URL").unwrap_or(&own);
        let issuer = OAuth::new(issuer, None).issuer().to_owned();
        let url = Url::parse(&issuer).ok();
        let host = url
            .as_ref()
            .map(|url| url[Position::BeforeHost..Position::AfterPort].to_owned());
        let origin = url.map(|url| url.origin().ascii_serialization());
        let bundle = config.get("APPLE_BUNDLE_ID").unwrap_or("vn.eno.app");
        Self {
            host: host.unwrap_or_default(),
            origin: origin.unwrap_or_default(),
            issuer,
            site_name,
            company_en: COMPANY.name_en,
            apple_app_id: config
                .get("APPLE_TEAM_ID")
                .map(|team| format!("{team}.{bundle}")),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resource {
    /// For discovery only.
    Origin,
    Rest,
    Mcp,
    McpChatgpt,
    McpAds,
    /// The checkout pilot: admins only, linked from nowhere.
    McpPilot,
}

#[must_use]
pub fn protected_resource(site: &Site, which: Resource) -> Value {
    let Site { issuer, host, .. } = site;
    let oauth = OAuth::new(issuer, None);
    let resource = match which {
        Resource::Origin => issuer.clone(),
        Resource::Rest => format!("{issuer}/api/v1"),
        Resource::Mcp => oauth.mcp_resource().to_owned(),
        Resource::McpChatgpt => oauth.mcp_chatgpt_resource(),
        Resource::McpAds => oauth.mcp_ads_resource(),
        Resource::McpPilot => oauth.mcp_pilot_resource(),
    };
    // Those this resource enforces. No route of the REST API reads the two for messages, so its document must not list them.
    let scopes: &[&str] = match which {
        Resource::Origin | Resource::Rest => &OAUTH_SCOPES,
        Resource::Mcp | Resource::McpChatgpt | Resource::McpAds => &SIGN_IN_SCOPES,
        Resource::McpPilot => &["messages:read"],
    };
    let name = match which {
        Resource::Origin => host.clone(),
        Resource::Rest => format!("{host} Partner API"),
        _ => MCP_SERVER_TITLE.to_owned(),
    };
    json!({
        "resource": resource,
        "authorization_servers": [issuer],
        "scopes_supported": scopes,
        // Nothing else is read: a credential in an address would end up in logs.
        "bearer_methods_supported": ["header"],
        "resource_name": name,
        "resource_documentation": format!("{issuer}/developers"),
    })
}
