//! `src/app/md/auth/route.ts`; unit `shared:app/md/auth#1`, note `shared-app_md_auth-1.md`.
//!
//! `/auth.md`: how a machine signs in here. Nothing is read from the request. The text is the answer of the TypeScript `GET`,
//! exported to `rust/contract/auth-md.json` with the two addresses left open; `export.ts --check` holds that file to the
//! TypeScript. It opens with its heading, never with a frontmatter block. The public address is rewritten to `/md/auth`
//! in front of this route.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use axum::{Router, response::Response};
use eno_base::md_markdown_response::{markdown_response, site_origin};
use eno_guard::{bare_500, only_get};
use serde::Deserialize;

/// Where the export left the site's address out.
const ORIGIN_MARK: &str = "{SITE_ORIGIN}";
/// Where it left out the address of the MCP server, which has no doubled slash when the site's address ends in one.
const MCP_MARK: &str = "{MCP_RESOURCE}";

#[derive(Deserialize)]
struct Document {
    body: String,
}

/// `None` only if the built-in file is broken, which the tests rule out.
static DOCUMENT: LazyLock<Option<Document>> =
    LazyLock::new(|| serde_json::from_str(include_str!("../../../../contract/auth-md.json")).ok());

/// The document for callers without HTTP (the documentation tools). `None` only if the built-in file is broken.
#[must_use]
pub fn auth_markdown(site_origin: &str) -> Option<String> {
    let document = DOCUMENT.as_ref()?;
    Some(filled(&document.body, site_origin))
}

fn filled(text: &str, site_origin: &str) -> String {
    // `MCP_RESOURCE` of `src/lib/api/oauth-grant.ts`: the issuer, which has no slash at its end, and the path.
    let mcp = format!("{}/api/mcp", site_origin.trim_end_matches('/'));
    // An address that looks like a mark stays as it is.
    let parts = text.split(ORIGIN_MARK);
    let parts = parts.map(|part| part.replace(MCP_MARK, &mcp));
    parts.collect::<Vec<_>>().join(site_origin)
}

/// `GET`, for the site at this address.
#[must_use]
pub fn auth_document(site_origin: &str) -> Response {
    auth_markdown(site_origin).map_or_else(bare_500, markdown_response)
}

pub fn routes() -> Router {
    group(site_origin())
}

/// Apart from [`routes`] so that a test names the address itself.
fn group(origin: &'static str) -> Router {
    let get = move || async move { auth_document(origin) };
    Router::new().route("/md/auth", only_get(get))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::collections::BTreeMap;

    use axum::{
        body::{Body, to_bytes},
        http::{Method, Request, header},
    };
    use eno_guard::as_next_sends;
    use tower::ServiceExt;

    use super::*;

    /// What the TypeScript `GET` answered for one `NEXT_PUBLIC_APP_URL` (`w/shared-app_md_auth-1/oracle/x.ts`).
    #[derive(Deserialize)]
    struct Recorded {
        url: Option<String>,
        origin: String,
        mcp: String,
        status: u16,
        headers: BTreeMap<String, String>,
        body: String,
    }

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

    /// The recording has a document of its own, so that a new text needs an export and no new recording.
    #[tokio::test]
    async fn every_address_as_typescript() {
        let rows: Vec<Recorded> = include_str!("../../tests/fixtures/shared-app_md_auth-1.jsonl")
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert!(rows.len() >= 3);
        assert_eq!(rows[0].origin, "https://eno.vn");
        let exported = rows[0].body.replace(&rows[0].mcp, MCP_MARK);
        let exported = exported.replace(&rows[0].origin, ORIGIN_MARK);
        for row in rows {
            let origin = eno_base::md_markdown_response::site_origin_from(
                row.url.as_deref(),
                Some("marketplace"),
            );
            assert_eq!(origin, row.origin, "{:?}", row.url);
            let got = read(markdown_response(filled(&exported, &origin))).await;
            assert_eq!(got, (row.status, row.headers, row.body), "{:?}", row.url);
        }
    }

    #[test]
    fn the_mcp_address_has_one_slash() {
        let asked = "https://a.example/";
        assert_eq!(filled(MCP_MARK, asked), "https://a.example/api/mcp");
    }

    #[tokio::test]
    async fn the_contract_is_what_is_served() {
        #[derive(Deserialize)]
        struct Answer {
            status: u16,
            headers: BTreeMap<String, String>,
            body: String,
        }
        let contract: Answer =
            serde_json::from_str(include_str!("../../../../contract/auth-md.json")).unwrap();
        assert!(!contract.body.contains("https://eno.vn"));
        let body = contract
            .body
            .replace(MCP_MARK, "https://a.example/api/mcp")
            .replace(ORIGIN_MARK, "https://a.example/");
        assert_eq!(auth_markdown("https://a.example/").as_deref(), Some(&*body));
        let got = read(auth_document("https://a.example/")).await;
        assert_eq!(got, (contract.status, contract.headers, body));
    }

    /// `agent-discovery.test.ts`: a check of the document looks for a heading first, and the steps come in this order.
    #[test]
    fn it_opens_with_a_heading_and_keeps_its_steps() {
        let text = auth_markdown("https://eno.vn").unwrap();
        assert!(text.starts_with("# eno.vn auth.md — authentication for the Partner API\n\n> "));
        let headings: Vec<&str> = text
            .lines()
            .filter_map(|line| line.strip_prefix("## "))
            .collect();
        assert_eq!(
            headings,
            [
                "Step 1 — Discover",
                "Step 2 — Pick a method",
                "Step 3 — Register",
                "Step 4 — Claim",
                "Step 5 — Exchange",
                "Step 6 — Use the access_token",
                "Errors",
                "Revocation",
                "Discovery documents",
            ]
        );
    }

    async fn ask(method: Method, uri: &str) -> Response {
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::ACCEPT, "text/html")
            .header(header::ACCEPT_ENCODING, "identity");
        as_next_sends(group("https://eno.vn"))
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn the_route_reads_nothing_and_exports_get_alone() {
        let (status, headers, body) = read(ask(Method::GET, "/md/auth?x=1").await).await;
        assert_eq!(status, 200);
        assert_eq!(Some(body), auth_markdown("https://eno.vn"));
        assert_eq!(headers["content-type"], "text/markdown; charset=utf-8");
        assert_eq!(headers["cache-control"], "no-store");
        assert!(headers["vary"].split(", ").any(|name| name == "Accept"));
        assert!(!headers.contains_key("x-robots-tag"));

        let head = ask(Method::HEAD, "/md/auth").await;
        assert_eq!(head.status(), 200);
        assert_eq!(read(head).await.2, "");
        let options = ask(Method::OPTIONS, "/md/auth").await;
        assert_eq!(options.status(), 204);
        assert_eq!(options.headers()[header::ALLOW], "GET, HEAD, OPTIONS");
        for method in [Method::POST, Method::PUT, Method::PATCH, Method::DELETE] {
            assert_eq!(ask(method, "/md/auth").await.status(), 405);
        }
    }
}
