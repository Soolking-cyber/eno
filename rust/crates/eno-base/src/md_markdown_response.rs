//! `src/app/md/markdown-response.ts`; unit `shared:app/md#1`, note `shared-app_md-1.md`.
#![warn(clippy::all, clippy::todo)]

use axum::body::Body;
use axum::http::{HeaderValue, header};
use axum::response::Response;
use js_compat::{json, text};
use std::borrow::Cow;
use std::sync::LazyLock;

pub const MARKDOWN_CONTENT_TYPE: &str = "text/markdown; charset=utf-8";

/// `SITE_ORIGIN` for these values: app_url = NEXT_PUBLIC_APP_URL, edition = NEXT_PUBLIC_ENO_EDITION. The address is taken as
/// written; without one it is the site of the edition, and every word but `marketplace` is the services edition (`edition.ts`).
#[must_use]
pub fn site_origin_from(app_url: Option<&str>, edition: Option<&str>) -> String {
    match app_url {
        Some(url) if !url.is_empty() => url.to_owned(),
        _ if edition == Some("marketplace") => "https://eno.vn".to_owned(),
        _ => "https://eno.forum".to_owned(),
    }
}

/// `SITE_ORIGIN`, read once. This server is the marketplace's alone, so without `NEXT_PUBLIC_APP_URL` it is eno.vn.
#[must_use]
pub fn site_origin() -> &'static str {
    static ORIGIN: LazyLock<String> = LazyLock::new(|| {
        let app_url = std::env::var_os("NEXT_PUBLIC_APP_URL")
            .map(|value| value.to_string_lossy().into_owned());
        site_origin_from(app_url.as_deref(), Some("marketplace"))
    });
    &ORIGIN
}

/// `withFrontmatter`: title and summary taken from the document itself; without a first `# ` heading with words, the document.
#[must_use]
pub fn with_frontmatter<'a>(body: &'a str, canonical: &str) -> Cow<'a, str> {
    let mut lines = body.split('\n');
    let title = lines
        .find_map(|line| line.strip_prefix("# "))
        .map(text::trim)
        .filter(|title| !title.is_empty());
    let Some(title) = title else {
        return Cow::Borrowed(body);
    };
    let summary: Vec<&str> = lines
        .skip_while(|line| text::trim(line).is_empty())
        .map_while(|line| line.strip_prefix('>'))
        .map(text::trim)
        .collect();
    let description = summary
        .join(" ")
        .split(text::is_space)
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    // A string cannot fail to serialise.
    let quoted = |value: &str| json::stringify(value).unwrap_or_default();
    let mut fields = format!("title: {}\n", quoted(title));
    if !description.is_empty() {
        fields.push_str(&format!("description: {}\n", quoted(&description)));
    }
    Cow::Owned(format!(
        "---\n{fields}canonical: {}\n---\n\n{body}",
        quoted(canonical)
    ))
}

/// `markdownResponse`: 200 and never stored, because the same address also answers with the HTML page. No `x-robots-tag`.
#[must_use]
pub fn markdown_response(body: impl Into<String>) -> Response {
    let mut response = Response::new(Body::from(body.into()));
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(MARKDOWN_CONTENT_TYPE),
    );
    headers.insert(header::VARY, HeaderValue::from_static("Accept"));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    /// Written by `w/shared-app_md-1/oracle/x.ts`, which runs the TypeScript.
    fn expected() -> Value {
        serde_json::from_str(include_str!("../tests/fixtures/shared-app_md-1.json"))
            .unwrap_or_default()
    }

    fn rows<'a>(all: &'a Value, name: &str) -> &'a [Value] {
        all[name].as_array().map(Vec::as_slice).unwrap_or_default()
    }

    #[test]
    fn frontmatter_as_typescript() {
        let all = expected();
        let docs = rows(&all, "docs");
        assert!(docs.len() > 400);
        for row in docs {
            let body = row[0].as_str().unwrap_or("missing");
            let canonical = row[1].as_str().unwrap_or("missing");
            let got = with_frontmatter(body, canonical);
            assert_eq!(Some(&*got), row[2].as_str(), "{body:?}");
        }
    }

    #[test]
    fn origin_as_typescript() {
        let all = expected();
        let origins = rows(&all, "origins");
        assert_eq!(origins.len(), 42);
        for row in origins {
            let got = site_origin_from(row[0].as_str(), row[1].as_str());
            assert_eq!(Some(got.as_str()), row[2].as_str(), "{row}");
        }
    }

    #[tokio::test]
    async fn response_as_typescript() {
        let all = expected();
        let responses = rows(&all, "responses");
        assert_eq!(responses.len(), 3);
        for row in responses {
            let got = markdown_response(row["body"].as_str().unwrap_or("missing"));
            assert_eq!(
                Some(u64::from(got.status().as_u16())),
                row["status"].as_u64()
            );
            let mut headers: Vec<[&str; 2]> = got
                .headers()
                .iter()
                .map(|(name, value)| [name.as_str(), value.to_str().unwrap_or_default()])
                .collect();
            headers.sort_unstable();
            assert_eq!(serde_json::json!(headers), row["headers"]);
            let bytes = axum::body::to_bytes(got.into_body(), usize::MAX).await;
            let bytes = bytes.unwrap_or_default();
            assert_eq!(serde_json::json!(bytes.to_vec()), row["bytes"]);
        }
    }
}
