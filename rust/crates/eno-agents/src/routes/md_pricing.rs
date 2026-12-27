//! `src/app/md/pricing/route.ts`; unit `shared:app/md/pricing#1`, note `shared-app_md_pricing-1.md`.
//!
//! `/pricing.md`: what using the marketplace costs. Nothing is read from the request. The words, the fee table and the headers are
//! the answer of the TypeScript `GET`, exported to `rust/contract/pricing-md.json` with the site's address left open; a fee announced
//! in TypeScript (`POSTING_IS_FREE` off) therefore arrives here as the 404 of the next export. The services edition is not ported.
//! The public address is rewritten to `/md/pricing` in front of this route.
#![warn(clippy::all, clippy::todo)]

use std::{collections::BTreeMap, sync::LazyLock};

use axum::{
    Router,
    body::Body,
    http::{HeaderName, HeaderValue, StatusCode},
    response::Response,
};
use eno_base::md_markdown_response::site_origin;
use eno_guard::{bare_500, only_get};
use serde::Deserialize;

/// Where the export left the site's address out.
const ORIGIN_MARK: &str = "{SITE_ORIGIN}";

#[derive(Deserialize)]
struct Document {
    status: u16,
    headers: BTreeMap<String, String>,
    body: String,
}

/// `None` only if the built-in file is broken, which the tests rule out.
static DOCUMENT: LazyLock<Option<Document>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../../contract/pricing-md.json")).ok()
});

/// `pricingMarkdown()` for callers without HTTP (the documentation tools). `None` where the route does not answer 200: there is no
/// such document then.
#[must_use]
pub fn pricing_markdown(site_origin: &str) -> Option<String> {
    let document = DOCUMENT.as_ref()?;
    (document.status == StatusCode::OK.as_u16())
        .then(|| document.body.replace(ORIGIN_MARK, site_origin))
}

/// `GET`, for the site at this address.
#[must_use]
pub fn pricing_document(site_origin: &str) -> Response {
    DOCUMENT
        .as_ref()
        .and_then(|document| answer(document, site_origin))
        .unwrap_or_else(bare_500)
}

fn answer(document: &Document, site_origin: &str) -> Option<Response> {
    let body = document.body.replace(ORIGIN_MARK, site_origin);
    let mut response = Response::new(Body::from(body));
    *response.status_mut() = StatusCode::from_u16(document.status).ok()?;
    for (name, value) in &document.headers {
        let name = HeaderName::try_from(name).ok()?;
        let value = HeaderValue::try_from(value).ok()?;
        response.headers_mut().insert(name, value);
    }
    Some(response)
}

pub fn routes() -> Router {
    group(site_origin())
}

/// Apart from [`routes`] so that a test names the address itself.
fn group(origin: &'static str) -> Router {
    let get = move || async move { pricing_document(origin) };
    Router::new().route("/md/pricing", only_get(get))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use axum::{
        body::to_bytes,
        http::{Method, Request, header},
    };
    use eno_guard::as_next_sends;
    use tower::ServiceExt;

    use super::*;

    /// What the TypeScript `GET` answered for one `NEXT_PUBLIC_APP_URL` (`w/shared-app_md_pricing-1/oracle/x.ts`).
    #[derive(Deserialize)]
    struct Recorded {
        url: Option<String>,
        origin: String,
        status: u16,
        headers: BTreeMap<String, String>,
        body: String,
    }

    fn recorded() -> Vec<Recorded> {
        include_str!("../../tests/fixtures/shared-app_md_pricing-1.jsonl")
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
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

    /// The recording has a document of its own, so that a new price list needs an export and no new recording.
    #[tokio::test]
    async fn every_address_as_typescript() {
        let rows = recorded();
        let eno = rows
            .iter()
            .find(|r| r.status == 200 && r.origin == "https://eno.vn");
        let eno = eno.unwrap();
        let exported = Document {
            status: eno.status,
            headers: eno.headers.clone(),
            body: eno.body.replace(&eno.origin, ORIGIN_MARK),
        };
        let free: Vec<Recorded> = rows.into_iter().filter(|r| r.status == 200).collect();
        assert_eq!(free.len(), 19);
        for row in free {
            let origin = eno_base::md_markdown_response::site_origin_from(
                row.url.as_deref(),
                Some("marketplace"),
            );
            assert_eq!(origin, row.origin, "{:?}", row.url);
            let got = read(answer(&exported, &origin).unwrap()).await;
            assert_eq!(got, (row.status, row.headers, row.body), "{:?}", row.url);
        }
    }

    #[tokio::test]
    async fn a_fee_announced_is_the_404_of_typescript() {
        let row = recorded().into_iter().find(|r| r.status == 404).unwrap();
        let exported = Document {
            status: row.status,
            headers: row.headers.clone(),
            body: row.body.clone(),
        };
        let got = read(answer(&exported, &row.origin).unwrap()).await;
        assert_eq!(got, (404, row.headers, "Not found".to_owned()));
    }

    /// Whatever the contract says today: the price list, or the 404 after a fee is announced.
    #[tokio::test]
    async fn the_contract_is_what_is_served() {
        let document = DOCUMENT.as_ref().unwrap();
        assert!([200, 404].contains(&document.status));
        assert!(!document.body.contains("https://eno.vn"));
        let body = document.body.replace(ORIGIN_MARK, "https://a.example");
        let markdown = pricing_markdown("https://a.example");
        assert_eq!(markdown, (document.status == 200).then(|| body.clone()));
        let got = read(pricing_document("https://a.example")).await;
        assert_eq!(got, (document.status, document.headers.clone(), body));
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
        let (status, headers, body) = read(ask(Method::GET, "/md/pricing?x=1").await).await;
        let document = DOCUMENT.as_ref().unwrap();
        assert_eq!(status, document.status);
        assert_eq!(body, document.body.replace(ORIGIN_MARK, "https://eno.vn"));
        for (name, value) in &document.headers {
            assert_eq!(&headers[name], value, "{name}");
        }
        assert!(!headers["vary"].split(", ").any(|name| name == "Accept"));

        let head = ask(Method::HEAD, "/md/pricing").await;
        assert_eq!(head.status(), document.status);
        let options = ask(Method::OPTIONS, "/md/pricing").await;
        assert_eq!(options.status(), 204);
        assert_eq!(options.headers()[header::ALLOW], "GET, HEAD, OPTIONS");
        for method in [Method::POST, Method::PUT, Method::PATCH, Method::DELETE] {
            assert_eq!(ask(method, "/md/pricing").await.status(), 405);
        }
    }
}
