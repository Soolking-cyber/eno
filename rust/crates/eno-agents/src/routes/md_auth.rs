//! `src/app/md/auth/route.ts`; unit `shared:app/md/auth#1`, note `shared-app_md_auth-1.md`.
//!
//! `/auth.md`: how a machine signs in here. Nothing is read from the request. The text is the answer of the TypeScript `GET`,
//! exported to `rust/contract/auth-md.json` with the two addresses left open; `export.ts --check` holds that file to the
//! TypeScript, and the tests hold it to the limits, lifetimes and scopes this service enforces. It opens with its heading, never with a frontmatter block. The public address is rewritten to `/md/auth`
//! in front of this route.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use axum::{Router, response::Response};
use eno_base::md_markdown_response::{markdown_response, site_origin};
use eno_guard::{bare_500, only_get};
use eno_oauth::oauth::OAuth;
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
    let oauth = OAuth::new(site_origin, None);
    // An address that looks like a mark stays as it is.
    let parts = text.split(ORIGIN_MARK);
    let parts = parts.map(|part| part.replace(MCP_MARK, oauth.mcp_resource()));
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
    use eno_oauth::{agent_auth, auth, oauth, oauth_grant};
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

    /// The TypeScript route builds its text from the constants it enforces; here a changed one fails until it is exported again.
    #[test]
    fn it_says_what_this_service_enforces() {
        let text = auth_markdown("https://eno.vn").unwrap();
        let ttl = oauth::TOKEN_TTL_SECONDS;
        let window = oauth::TOKEN_RATE_WINDOW_SEC;
        let days = oauth_grant::GRANT_MAX_AGE_SECONDS / 86_400;
        let poll = agent_auth::POLL_INTERVAL_SECONDS;
        let claim = agent_auth::CLAIM_GRANT;
        let bearer = agent_auth::JWT_BEARER_GRANT;
        let identity = agent_auth::IDENTITY_PATH;
        let claim_path = agent_auth::CLAIM_PATH;
        let page = agent_auth::VERIFICATION_PATH;
        let scopes = oauth_grant::DEFAULT_SIGN_IN_SCOPES;
        for said in [
            format!("exchanged for a {ttl}-second token"),
            format!("\"expires_in\": {ttl},"),
            format!("until it expires, within {ttl} seconds"),
            format!("| {} / {window}s | caller IP |", oauth::TOKEN_RATE_PER_IP),
            format!(
                "| {} / {window}s | `client_id`",
                oauth::TOKEN_RATE_PER_CLIENT
            ),
            format!(
                "authenticated | {} requests / {}s |",
                auth::API_RATE_PER_MIN,
                auth::API_RATE_WINDOW_SEC
            ),
            format!("limited to {} per minute per IP", auth::ANON_RATE_PER_MIN),
            format!("valid for {} seconds;", oauth_grant::CONSENT_TTL_SECONDS),
            format!("lives\n  {} seconds", oauth_grant::CODE_TTL_SECONDS),
            format!("ends {days} days after"),
            format!("past {days} days"),
            format!(
                "\"post_claim_scopes\": {},",
                serde_json::to_string(&scopes).unwrap()
            ),
            format!("asks for `{}`", scopes.join(" ")),
            format!("\"interval\": {poll} }}"),
            format!("`interval` ({poll} s)"),
            format!("Add {poll} seconds."),
            format!("one per {poll}s"),
            format!("at most\n  {} codes", agent_auth::MAX_ATTEMPTS),
            format!("At most {} registrations", agent_auth::IDENTITY_RATE_PER_IP),
            format!(
                "| `POST {identity}` | {} / hour |",
                agent_auth::IDENTITY_RATE_PER_IP
            ),
            format!("`{claim}`, `{bearer}`"),
            format!("grant_type={claim}&"),
            format!("grant_type={bearer}&"),
            format!("\"identity_endpoint\": \"https://eno.vn{identity}\""),
            format!("\"claim_endpoint\": \"https://eno.vn{claim_path}\""),
            format!("\"claim_url\": \"{claim_path}\""),
            format!("\"verification_uri\": \"https://eno.vn{page}\""),
        ] {
            assert!(text.contains(&said), "{said}");
        }
        let (_, table) = text.split_once("| Scope | What it permits |\n").unwrap();
        let (table, _) = table.split_once("\n\n").unwrap();
        let rows: Vec<&str> = table
            .lines()
            .skip(1)
            .map(|row| row.split('`').nth(1).unwrap())
            .collect();
        assert_eq!(rows, oauth::SIGN_IN_SCOPES);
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
