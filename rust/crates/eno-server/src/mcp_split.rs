//! Which requests to the MCP servers are answered here, and which are handed on to Next ([`crate::to_next`]).

use axum::{
    body::{Body, Bytes},
    extract::{Request, State},
    http::{Method, header},
    middleware::Next,
    response::Response,
};
use eno_agents::routes::mcp::{At, PUBLIC_READS, SHOP_READS};
use eno_oauth::auth::carries_api_key;
use http_body_util::BodyExt;
use serde_json::Value;

use crate::to_next::to_next;

/// The size of a body without a credential in TypeScript. What is longer brings pictures or a catalogue, which are Next's.
const BODY_MAX: usize = 64 * 1024;

/// These need no credential either, but answer from documents that change without a release of Rust.
const DOCS_TOOLS: [&str; 2] = ["get_doc", "search_docs"];

/// The server that is asked.
#[derive(Clone, Copy)]
pub(crate) enum Server {
    /// `/api/mcp` and the addresses beside it that take a credential. `keys` says whether an API key is answered here at all.
    SignedIn { at: At, keys: bool },
    /// `/api/mcp/docs`, which asks nobody who they are.
    Docs,
}

pub(crate) async fn all_but_reads(
    State(server): State<Server>,
    request: Request,
    next: Next,
) -> Response {
    if request.method() != Method::POST {
        return next.run(request).await;
    }
    let (parts, body) = request.into_parts();
    // Read to its end in any case: nginx may miss an answer that comes while it is still sending.
    let body = match small(body).await {
        Ok(Some(body)) => body,
        Ok(None) => return to_next(),
        Err(error) => {
            tracing::warn!(%error, "a request to the MCP server ended early");
            return eno_guard::bare_500();
        }
    };
    let keyed = parts.headers.contains_key(header::AUTHORIZATION);
    if let Server::SignedIn { keys, .. } = server
        && keyed
        && !(keys && carries_api_key(&parts.headers))
    {
        return to_next();
    }
    // JavaScript reads numbers and depths that `js_compat` does not, so what is no JSON here is not refused here.
    let ours = tools_called(&body)
        .is_some_and(|names| names.iter().all(|name| server.answers(name, keyed)));
    if !ours {
        return to_next();
    }
    next.run(Request::from_parts(parts, Body::from(body))).await
}

/// `None` for a body over [`BODY_MAX`], which is thrown away as it comes.
async fn small(mut body: Body) -> Result<Option<Bytes>, axum::Error> {
    let (mut kept, mut fits) = (Vec::new(), true);
    while let Some(frame) = body.frame().await {
        let Ok(data) = frame?.into_data() else {
            continue;
        };
        fits = fits && kept.len() + data.len() <= BODY_MAX;
        if fits {
            kept.extend_from_slice(&data);
        } else {
            kept = Vec::new();
        }
    }
    Ok(fits.then(|| kept.into()))
}

impl Server {
    /// Whether a call of this tool stays here.
    fn answers(self, name: &str, keyed: bool) -> bool {
        let docs = DOCS_TOOLS.contains(&name);
        match self {
            // The ads address does not have them, and says so to everybody.
            Self::SignedIn { at, .. } if docs => at.hides(name),
            Self::SignedIn { .. } if keyed => {
                PUBLIC_READS.contains(&name) || SHOP_READS.contains(&name)
            }
            // Without a credential every other tool only gets the way to sign in, or that it is unknown.
            Self::SignedIn { .. } => true,
            Self::Docs => !docs,
        }
    }
}

/// The tools a body calls; a call whose tool has no name as the empty one. `None` when it is no JSON.
fn tools_called(body: &[u8]) -> Option<Vec<String>> {
    let body = js_compat::json::parse_bytes(body).ok()?;
    let messages = match &body {
        Value::Array(messages) => messages.as_slice(),
        one => std::slice::from_ref(one),
    };
    let calls = messages
        .iter()
        .filter(|message| message.get("method").and_then(Value::as_str) == Some("tools/call"));
    let name = |call: &Value| {
        let name = call.get("params").and_then(|params| params.get("name"));
        name.and_then(Value::as_str).unwrap_or_default().to_owned()
    };
    Some(calls.map(name).collect())
}

#[cfg(test)]
#[path = "mcp_split_tests.rs"]
mod tests;
