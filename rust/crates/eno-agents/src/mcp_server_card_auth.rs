//! `src/lib/mcp/server-card-auth.ts`; unit `shared:lib/mcp#4`, note `shared-lib_mcp-4.md`.

use serde_json::{Value, json};

/// The Authorization header a server card asks a client for. The credential is a setting of the connection, never an argument of a tool:
/// as a secret variable of a header, the client asks the person for it and the model does not see it.
/// `open` names the tools of the address that need no credential.
#[must_use]
pub fn bearer_card_header(open: &str, site_name: &str) -> Value {
    json!({
        "name": "Authorization",
        "description": format!("Bearer credential for one shop, set in the client and sent on every request. No tool takes it as an argument. The {open} need none."),
        // Optional: a client that leaves it out gets the 401 and signs in. Required, it would ask for a key and never offer sign-in.
        "isRequired": false,
        "isSecret": true,
        "value": "Bearer {api_key}",
        "variables": {
            "api_key": {
                "description": format!("Partner API key, issued in the {site_name} dashboard under Developers. Leave it out to sign in with {site_name} instead; an OAuth 2.0 access token works here too."),
                "isRequired": false,
                "isSecret": true,
                "format": "string",
                "placeholder": "eno_live_…",
            },
        },
    })
}
