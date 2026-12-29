//! `src/app/md/agents/route.ts`; unit `shared:app/md/agents#1`, note `shared-app_md_agents-1.md`.
//!
//! `/agents.md`: what an agent can do on the marketplace. Nothing is read from the request. The words are the TypeScript template,
//! exported to `rust/contract/agents-md.json` with the site's address and the tool list left open; the tool list is read from the
//! registry `tools/list` answers with, so a tool added there arrives here. The services edition is not ported. The public address
//! is rewritten to `/md/agents` in front of this route.
#![warn(clippy::all, clippy::todo)]

use std::sync::LazyLock;

use axum::{Router, response::Response};
use eno_base::md_markdown_response::{markdown_response, site_origin, with_frontmatter};
use eno_core::cx::Cx;
use eno_guard::{bare_500, only_get};
use serde::Deserialize;
use serde_json::Value;
use url::Url;

use crate::mcp_all_tools::main_tool_descriptors;

/// Where the export left the site's address and the tool list out.
const ORIGIN_MARK: &str = "{SITE_ORIGIN}";
const TOOLS_MARK: &str = "{TOOLS}";

#[derive(Deserialize)]
struct Template {
    body: String,
}

/// `None` only if the built-in file is broken, which the tests rule out.
static TEMPLATE: LazyLock<Option<Template>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../../contract/agents-md.json")).ok()
});

/// The document with its frontmatter, for the site at this address. `None` where the TypeScript `GET` throws: an address that is
/// no URL.
fn document(site_origin: &str, tools: &[&Value]) -> Option<String> {
    let canonical = Url::parse(site_origin).ok()?.join("/agents.md").ok()?;
    let (before, after) = TEMPLATE.as_ref()?.body.split_once(TOOLS_MARK)?;
    let list: Vec<String> = tools
        .iter()
        .map(|tool| {
            let text = |key: &str| tool[key].as_str().unwrap_or_default();
            format!("- `{}` — {}", text("name"), text("description"))
        })
        .collect();
    // The list goes in after the address, so nothing a description says is replaced.
    let body = [
        before.replace(ORIGIN_MARK, site_origin),
        list.join("\n"),
        after.replace(ORIGIN_MARK, site_origin),
    ]
    .concat();
    Some(with_frontmatter(&body, canonical.as_str()).into_owned())
}

fn answer(site_origin: &str, tools: &[&Value]) -> Response {
    document(site_origin, tools).map_or_else(bare_500, markdown_response)
}

/// Also what the documentation tools read, by asking these routes for `/md/agents`.
pub fn routes() -> Router<Cx> {
    group(site_origin())
}

/// Apart from [`routes`] so that a test names the address itself.
fn group<S: Clone + Send + Sync + 'static>(origin: &'static str) -> Router<S> {
    let get = move || async move { answer(origin, &main_tool_descriptors()) };
    Router::new().route("/md/agents", only_get(get))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::collections::BTreeMap;

    use axum::{
        body::{Body, to_bytes},
        http::{Method, Request, StatusCode, header},
    };
    use eno_base::md_markdown_response::site_origin_from;
    use eno_guard::as_next_sends;
    use serde_json::json;
    use tower::ServiceExt;

    use super::*;

    /// What the TypeScript `GET` answered for one `NEXT_PUBLIC_APP_URL`, with `tools` in the place of the registry
    /// (`w/shared-app_md_agents-1/oracle/x.ts`).
    #[derive(Deserialize)]
    struct Recorded {
        url: Option<String>,
        origin: String,
        status: u16,
        #[serde(default)]
        headers: BTreeMap<String, String>,
        text: String,
        tools: Vec<Value>,
    }

    /// The same for the real registry and `https://eno.vn`, the whole document.
    const DOCUMENT: &str = include_str!("../../tests/fixtures/shared-app_md_agents-1.md");

    async fn read(response: Response) -> (u16, BTreeMap<String, String>, String) {
        let status = response.status().as_u16();
        let headers = response
            .headers()
            .iter()
            .map(|(name, value)| {
                let value = String::from_utf8_lossy(value.as_bytes()).into_owned();
                (name.as_str().to_owned(), value)
            })
            .collect();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, headers, String::from_utf8(body.to_vec()).unwrap())
    }

    /// The recorded document holds the words of its day, so it is compared with the words taken out of it, not with the
    /// contract's: a new sentence needs an export and no new recording.
    #[tokio::test]
    async fn every_address_as_typescript() {
        let rows: Vec<Recorded> =
            include_str!("../../tests/fixtures/shared-app_md_agents-1-fake.jsonl")
                .lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect();
        assert_eq!(rows.len(), 9);
        for row in rows {
            let origin = site_origin_from(row.url.as_deref(), Some("marketplace"));
            assert_eq!(origin, row.origin, "{:?}", row.url);
            let tools: Vec<&Value> = row.tools.iter().collect();
            let got = read(answer(&origin, &tools)).await;
            if row.status == 200 {
                assert_eq!(got, (200, row.headers, row.text), "{:?}", row.url);
            } else {
                assert_eq!(got.0, row.status, "{:?}", row.url);
            }
        }
    }

    #[test]
    fn a_description_is_never_read_again() {
        let tool = json!({ "name": "a", "description": "{SITE_ORIGIN} {TOOLS} $&" });
        let text = document("https://a.example", &[&tool]).unwrap();
        assert!(text.contains("\n- `a` — {SITE_ORIGIN} {TOOLS} $&\n\nCall `tools/list`"));
    }

    async fn ask(method: Method, uri: &str) -> Response {
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::ACCEPT_ENCODING, "identity");
        as_next_sends(group("https://eno.vn"))
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap()
    }

    /// The whole answer with the real registry. After a change of a tool or of the words, record again and export.
    #[tokio::test]
    async fn the_document_is_that_of_typescript() {
        let (status, headers, body) = read(ask(Method::GET, "/md/agents?x=1").await).await;
        assert_eq!(status, 200);
        assert_eq!(body, DOCUMENT);
        assert_eq!(headers["content-type"], "text/markdown; charset=utf-8");
        assert_eq!(headers["cache-control"], "no-store");
        assert!(headers["vary"].contains(", Accept"));
        assert!(!headers.contains_key("x-robots-tag"));
        assert_eq!(main_tool_descriptors().len(), 28);
    }

    #[tokio::test]
    async fn get_alone_is_exported() {
        // HEAD runs GET, so it needs the registry too.
        let (status, _, body) = read(ask(Method::HEAD, "/md/agents").await).await;
        assert_eq!((status, body.as_str()), (200, ""));
        let (status, headers, _) = read(ask(Method::OPTIONS, "/md/agents").await).await;
        assert_eq!(
            (status, headers["allow"].as_str()),
            (204, "GET, HEAD, OPTIONS")
        );
        let post = ask(Method::POST, "/md/agents").await;
        assert_eq!(post.status(), StatusCode::METHOD_NOT_ALLOWED);
    }
}
