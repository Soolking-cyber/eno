//! `src/lib/api/oauth-hosted-clients.ts`: the metadata documents eno publishes for apps that have none of their own. The apps' people paste
//! the address of the document as the client id, and the sign-in reads it like any other client's.
//!
//! The Grok document names no address on the person's own computer, on purpose: any program there could sign in under the name "Grok".
//! Grok Build is the one exception, chosen by the owner.
#![warn(unused, clippy::all)]

use serde::Serialize;

use crate::oauth::OAuth;

/// A client metadata document, in the order TypeScript prints it.
#[derive(Clone, Debug, Serialize)]
pub struct ClientDocument {
    client_id: String,
    client_name: &'static str,
    client_uri: &'static str,
    redirect_uris: [&'static str; 2],
    grant_types: [&'static str; 2],
    response_types: [&'static str; 1],
    token_endpoint_auth_method: &'static str,
}

impl OAuth {
    #[must_use]
    pub fn grok_client_id(&self) -> String {
        format!("{}/api/mcp/clients/grok", self.issuer())
    }

    #[must_use]
    pub fn grok_build_client_id(&self) -> String {
        format!("{}/api/mcp/clients/grok-build", self.issuer())
    }

    #[must_use]
    pub fn grok_client_document(&self) -> ClientDocument {
        document(
            self.grok_client_id(),
            "Grok",
            "https://grok.com",
            // Addresses match exactly, and xAI documents the first form: the second is for a client that drops the slash.
            [
                "https://grok.com/connectors-oauth-exchange-code/",
                "https://grok.com/connectors-oauth-exchange-code",
            ],
        )
    }

    #[must_use]
    pub fn grok_build_client_document(&self) -> ClientDocument {
        document(
            self.grok_build_client_id(),
            "Grok Build",
            "https://cursor.com",
            [
                "https://www.cursor.com/agents/mcp/oauth/callback",
                "http://localhost:8787/callback",
            ],
        )
    }

    /// The address the consent screen asks the person to recognise: the client's own host. For a document of ours, which names an app on
    /// another site, it is the host the code returns to, or the app's site when that is the person's own computer (`None`).
    ///
    /// By the exact client id, never by the host: any other address on eno that happened to serve a passing document must keep showing
    /// eno's own host.
    #[must_use]
    pub fn consent_identity_host<'a>(
        &self,
        client_id: &str,
        client_host: &'a str,
        return_host: Option<&'a str>,
    ) -> &'a str {
        let app = if client_id == self.grok_client_id() {
            "grok.com"
        } else if client_id == self.grok_build_client_id() {
            "cursor.com"
        } else {
            return client_host;
        };
        return_host.unwrap_or(app)
    }
}

fn document(
    client_id: String,
    client_name: &'static str,
    client_uri: &'static str,
    redirect_uris: [&'static str; 2],
) -> ClientDocument {
    ClientDocument {
        client_id,
        client_name,
        client_uri,
        redirect_uris,
        grant_types: ["authorization_code", "refresh_token"],
        response_types: ["code"],
        token_endpoint_auth_method: "none",
    }
}
