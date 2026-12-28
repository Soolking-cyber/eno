//! `src/lib/mcp/search-server-card.ts`; unit `area:mcp#3`, note `area-mcp-3.md`.

use js_compat::number::from_text;
use js_compat::text::{to_lower_case, trim};
use serde::Serialize;

pub const SEARCH_CARD_TYPE: &str = "application/mcp-server-card+json";

/// True when `accept` names the card type with q > 0.
pub fn accepts_card_type(accept: &str) -> bool {
    accept.split(',').any(|part| {
        let mut pieces = part.split(';').map(|p| to_lower_case(trim(p)));
        if pieces.next().as_deref() != Some(SEARCH_CARD_TYPE) {
            return false;
        }
        pieces
            .find_map(|p| p.strip_prefix("q=").map(|q| from_text(q) > 0.0))
            .unwrap_or(true)
    })
}

#[derive(Clone, Debug, Serialize)]
pub struct CardIcon {
    pub src: String,
    #[serde(rename = "mimeType")]
    pub mime_type: &'static str,
    pub sizes: [&'static str; 1],
}

#[derive(Clone, Debug, Serialize)]
pub struct CardRemote {
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub url: String,
    #[serde(rename = "supportedProtocolVersions")]
    pub supported_protocol_versions: [&'static str; 4],
}

/// The fields are in the order the TypeScript writes them.
#[derive(Clone, Debug, Serialize)]
pub struct ServerCard {
    #[serde(rename = "$schema")]
    pub schema: &'static str,
    pub name: &'static str,
    pub version: &'static str,
    pub description: &'static str,
    pub title: &'static str,
    #[serde(rename = "websiteUrl")]
    pub website_url: String,
    pub icons: [CardIcon; 1],
    pub remotes: [CardRemote; 1],
}

/// What the search and the docs card share. `issuer` is `OAUTH_ISSUER`, without a final slash.
pub(crate) fn card(
    issuer: &str,
    name: &'static str,
    title: &'static str,
    description: &'static str,
    website: &str,
    endpoint: &str,
) -> ServerCard {
    ServerCard {
        schema: "https://static.modelcontextprotocol.io/schemas/v1/server-card.schema.json",
        name,
        version: "1.0.0",
        description,
        title,
        website_url: format!("{issuer}{website}"),
        icons: [CardIcon {
            src: format!("{issuer}/icon-512.png"),
            mime_type: "image/png",
            sizes: ["512x512"],
        }],
        remotes: [CardRemote {
            kind: "streamable-http",
            url: format!("{issuer}{endpoint}"),
            supported_protocol_versions: ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"],
        }],
    }
}

pub fn search_server_card(issuer: &str) -> ServerCard {
    card(
        issuer,
        "vn.eno/search",
        "eno.vn Search",
        "Search live listings: housing, vehicles, jobs, services and second-hand goods. No sign-in.",
        "/developers/mcp#search",
        "/api/mcp/search",
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn accept_as_the_typescript() {
        let cases = include_str!("../tests/fixtures/mcp_card_accept.jsonl");
        let mut n = 0;
        for line in cases.lines() {
            let (accept, want): (String, bool) = serde_json::from_str(line).unwrap();
            assert_eq!(accepts_card_type(&accept), want, "{line}");
            n += 1;
        }
        assert!(n > 300, "{n}");
    }

    #[test]
    fn cards_as_the_typescript() {
        let cases = include_str!("../tests/fixtures/mcp_server_cards.json");
        let want: Value = serde_json::from_str(cases).unwrap();
        let issuer = want["issuer"].as_str().unwrap();
        assert_eq!(
            serde_json::to_string(&search_server_card(issuer)).unwrap(),
            want["search"].as_str().unwrap()
        );
        assert_eq!(
            serde_json::to_string(&crate::mcp_docs_server_card::docs_server_card(issuer)).unwrap(),
            want["docs"].as_str().unwrap()
        );
    }
}
