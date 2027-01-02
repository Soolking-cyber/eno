//! `src/app/md/{privacy,terms,not-found}/route.ts`. The words are the TypeScript's, exported to `rust/contract/md-pages.json` with
//! the site's address and the Terms' version line left open; that line depends on the day and is written here. The services
//! edition is not ported. `/privacy` and `/terms` asking for Markdown are rewritten by Next, which keeps those spellings.
#![warn(clippy::all, clippy::todo)]

use std::{
    sync::LazyLock,
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{Router, http::StatusCode, response::Response, routing::get};
use eno_base::compliance_legal_amendment::{LEGAL_AMENDMENT, amended_dates};
use eno_base::md_markdown_response::{markdown_response, site_origin};
use eno_base::site_legal::{TOS_PREVIOUS_VERSION, TOS_VERSION, tos_version_in_force};
use eno_guard::{bare_500, only_get};
use serde::Deserialize;

const ORIGIN_MARK: &str = "{SITE_ORIGIN}";
const VERSION_MARK: &str = "{VERSION_LINE}";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Documents {
    privacy: String,
    terms: String,
    not_found: String,
    pub(crate) twin_roots: Vec<String>,
}

/// `None` only if the built-in file is broken, which the tests rule out.
pub(crate) static DOCUMENTS: LazyLock<Option<Documents>> =
    LazyLock::new(|| serde_json::from_str(include_str!("../../../../contract/md-pages.json")).ok());

/// `versionLine`.
fn version_line(origin: &str, now_ms: f64) -> Option<String> {
    let in_force = tos_version_in_force(now_ms);
    let dates = amended_dates(&LEGAL_AMENDMENT).ok()?;
    let archived = format!("{origin}/terms/v{TOS_PREVIOUS_VERSION}");
    Some(if in_force == TOS_VERSION {
        format!(
            "Version in force: {in_force}, since {}. The previous version, {TOS_PREVIOUS_VERSION}, is published at {archived}.",
            dates.in_force_en
        )
    } else {
        format!(
            "Version in force: {in_force}. Version {TOS_VERSION} — the text now published at {origin}/terms — was published on {} and takes effect on {}; until then version {TOS_PREVIOUS_VERSION} remains in force, and its text is published at {archived}.",
            dates.published_en, dates.in_force_en
        )
    })
}

fn privacy_document(origin: &str) -> Option<String> {
    Some(DOCUMENTS.as_ref()?.privacy.replace(ORIGIN_MARK, origin))
}

fn terms_document(origin: &str, now_ms: f64) -> Option<String> {
    let template = &DOCUMENTS.as_ref()?.terms;
    let text = template.replace(ORIGIN_MARK, origin);
    Some(text.replacen(VERSION_MARK, &version_line(origin, now_ms)?, 1))
}

/// `GET /md/not-found`, and every other method of it: the Markdown of a 404.
fn not_found_document(origin: &str) -> Response {
    let Some(documents) = DOCUMENTS.as_ref() else {
        return bare_500();
    };
    let mut response = markdown_response(documents.not_found.replace(ORIGIN_MARK, origin));
    *response.status_mut() = StatusCode::NOT_FOUND;
    response
}

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |since| since.as_millis() as f64)
}

pub fn routes() -> Router {
    group(site_origin())
}

/// Apart from [`routes`] so that a test names the address itself.
fn group(origin: &'static str) -> Router {
    let privacy =
        move || async move { privacy_document(origin).map_or_else(bare_500, markdown_response) };
    let terms = move || async move {
        terms_document(origin, now_ms()).map_or_else(bare_500, markdown_response)
    };
    let not_found = move || async move { not_found_document(origin) };
    Router::new()
        .route("/md/privacy", only_get(privacy))
        .route("/md/terms", only_get(terms))
        // Each method by name, as the TypeScript file exports them: a method nobody knows is still refused with `Allow`.
        .route(
            "/md/not-found",
            get(not_found)
                .post(not_found)
                .put(not_found)
                .patch(not_found)
                .delete(not_found)
                .options(not_found),
        )
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use axum::{
        body::{Body, to_bytes},
        http::{Method, Request},
    };
    use serde_json::Value;
    use tower::ServiceExt;

    use super::*;

    /// What the TypeScript routes answer for `https://eno.vn` (`w/md-pages/oracle/s.ts`).
    const RECORDED: &str = include_str!("../../tests/fixtures/md-pages-static.json");

    async fn ask(method: Method, path: &str) -> (u16, Vec<(String, String)>, String) {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .body(Body::empty())
            .unwrap();
        let response = group("https://eno.vn").oneshot(request).await.unwrap();
        let status = response.status().as_u16();
        let headers = response
            .headers()
            .iter()
            .filter(|(name, _)| name.as_str() != "content-length")
            .map(|(n, v)| (n.to_string(), v.to_str().unwrap().to_owned()))
            .collect();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, headers, String::from_utf8(body.to_vec()).unwrap())
    }

    #[tokio::test]
    async fn as_typescript() {
        let recorded: Value = serde_json::from_str(RECORDED).unwrap();
        for name in ["privacy", "terms", "not-found"] {
            let want = &recorded[name];
            let (status, headers, body) = ask(Method::GET, &format!("/md/{name}?x=1")).await;
            assert_eq!(
                u64::from(status),
                want["status"].as_u64().unwrap(),
                "{name}"
            );
            assert_eq!(body, want["body"].as_str().unwrap(), "{name}");
            for (header, value) in want["headers"].as_object().unwrap() {
                let got = headers.iter().find(|h| &h.0 == header);
                assert_eq!(got.map(|h| h.1.as_str()), value.as_str(), "{name} {header}");
            }
        }
    }

    #[tokio::test]
    async fn every_method_of_a_missing_page_is_not_found() {
        for method in [
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
            Method::OPTIONS,
        ] {
            let (status, _, body) = ask(method.clone(), "/md/not-found").await;
            assert_eq!(status, 404, "{method}");
            assert!(body.starts_with("# 404"), "{method}");
        }
        assert_eq!(ask(Method::HEAD, "/md/not-found").await.0, 404);
        assert_eq!(ask(Method::POST, "/md/terms").await.0, 405);
        let unknown = Method::from_bytes(b"PROBE").unwrap();
        let (status, headers, _) = ask(unknown, "/md/not-found").await;
        assert_eq!(status, 405);
        assert!(
            headers
                .iter()
                .any(|h| h.0 == "allow" && h.1.contains("GET"))
        );
    }

    #[test]
    fn the_version_line_before_the_day() {
        let line = version_line("https://eno.vn", 0.0).unwrap();
        assert!(
            line.starts_with("Version in force: 4. Version 5 "),
            "{line}"
        );
    }
}
