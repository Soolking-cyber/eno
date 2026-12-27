//! `src/app/robots.txt/route.ts`; unit `area:page-robots_txt#1`, note `area-page-robots_txt-1.md`.
//!
//! The body is what the TypeScript `GET` answers, cut into `rust/contract/robots-txt.json` with a mark where the site's address stands, so
//! a new rule or a new language is a new export and no change here. The body of a services build is not ported: the edition is the
//! marketplace's alone.
#![warn(clippy::all, clippy::todo)]

use std::sync::LazyLock;

use axum::{
    Router,
    http::header,
    response::{IntoResponse, Response},
};
use eno_base::md_markdown_response::site_origin;
use eno_guard::{bare_500, only_get};
use serde::Deserialize;

/// Where `SITE_ORIGIN` stands in the contract file.
const MARK: &str = "{SITE_ORIGIN}";

/// The file, a line of the body each, so that a changed rule is a one-line diff.
#[derive(Deserialize)]
struct Contract {
    lines: Vec<String>,
}

/// Empty only if the file cannot be read; a test reads it.
static TEMPLATE: LazyLock<String> = LazyLock::new(|| {
    let file = include_str!("../../../../contract/robots-txt.json");
    serde_json::from_str::<Contract>(file)
        .map(|contract| contract.lines.join("\n"))
        .unwrap_or_default()
});

pub fn routes() -> Router {
    Router::new().route("/robots.txt", only_get(robots_txt))
}

/// `GET`: the same answer for every request.
async fn robots_txt() -> Response {
    answer(&TEMPLATE, site_origin())
}

/// An empty `robots.txt` would open every path to every crawler, so without the text the answer is an error.
fn answer(template: &str, origin: &str) -> Response {
    if template.is_empty() {
        return bare_500();
    }
    (
        [
            (header::CONTENT_TYPE, "text/plain; charset=utf-8"),
            (
                header::CACHE_CONTROL,
                "public, max-age=3600, s-maxage=86400",
            ),
        ],
        template.replace(MARK, origin),
    )
        .into_response()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::collections::BTreeMap;

    use axum::{
        body::{Body, to_bytes},
        http::{Method, Request},
    };
    use eno_base::md_markdown_response::site_origin_from;
    use eno_guard::as_next_sends;
    use tower::ServiceExt;

    use super::*;

    /// What the TypeScript `GET` answered for each `NEXT_PUBLIC_APP_URL` (`w/area-page-robots_txt-1/oracle/x.ts`).
    #[derive(Deserialize)]
    struct Recorded {
        /// The body without an address.
        base: Vec<String>,
        cases: Vec<Case>,
    }

    #[derive(Deserialize)]
    struct Case {
        app_url: Option<String>,
        status: u16,
        headers: BTreeMap<String, String>,
        /// How many lines the body has, and those that differ from `base`.
        lines: usize,
        changed: Vec<(usize, String)>,
    }

    impl Case {
        fn body(&self, base: &[String]) -> String {
            let mut lines = base.to_vec();
            lines.resize(self.lines, String::new());
            for (at, line) in &self.changed {
                lines[*at].clone_from(line);
            }
            lines.join("\n")
        }

        /// The address the TypeScript wrote. The rules are those of the contract file, so that a new one does not need a new recording.
        fn origin(&self, base: &[String]) -> String {
            let body = self.body(base);
            let (_, after) = body.split_once("\nAgentmap: ").unwrap();
            after.split_once("/.well-known/").unwrap().0.to_owned()
        }
    }

    fn recorded() -> Recorded {
        let text = include_str!("../../tests/fixtures/area-page-robots_txt-1.json");
        serde_json::from_str(text).unwrap()
    }

    async fn ask(method: Method, uri: &str, gzip: bool) -> Response {
        let mut request = Request::builder().method(method).uri(uri);
        if gzip {
            request = request.header("accept-encoding", "gzip");
        }
        let request = request.body(Body::empty()).unwrap();
        as_next_sends(routes()).oneshot(request).await.unwrap()
    }

    async fn text(answer: Response) -> String {
        let bytes = to_bytes(answer.into_body(), 100_000).await.unwrap();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    /// Status, and each header of the handler exactly once.
    fn check_head(answer: &Response, case: &Case) {
        assert_eq!(answer.status().as_u16(), case.status);
        for (name, value) in &case.headers {
            let sent: Vec<_> = answer.headers().get_all(name).iter().collect();
            assert_eq!(sent, [value.as_str()], "{name}");
        }
    }

    #[tokio::test]
    async fn get_is_the_typescript_one_for_every_address() {
        let recorded = recorded();
        assert!(recorded.cases.len() > 15);
        for case in &recorded.cases {
            let origin = site_origin_from(case.app_url.as_deref(), Some("marketplace"));
            let answer = answer(&TEMPLATE, &origin);
            assert_eq!(answer.status().as_u16(), case.status);
            for (name, value) in &case.headers {
                assert_eq!(&answer.headers()[name.as_str()], value, "{name}");
            }
            assert_eq!(
                text(answer).await,
                TEMPLATE.replace(MARK, &case.origin(&recorded.base)),
                "{:?}",
                case.app_url
            );
        }
    }

    #[tokio::test]
    async fn the_query_changes_nothing_and_the_body_can_be_packed() {
        let case = &recorded().cases[0];
        let answer = ask(Method::GET, "/robots.txt?x=1&%zz", false).await;
        check_head(&answer, case);
        assert_eq!(text(answer).await, TEMPLATE.replace(MARK, "https://eno.vn"));

        let packed = ask(Method::GET, "/robots.txt", true).await;
        check_head(&packed, case);
        assert_eq!(packed.headers()[header::CONTENT_ENCODING], "gzip");
        let vary = packed.headers()[header::VARY].to_str().unwrap();
        assert!(vary.ends_with(", Accept-Encoding"), "{vary}");
    }

    #[tokio::test]
    async fn other_methods_and_spellings() {
        let case = &recorded().cases[0];
        let head = ask(Method::HEAD, "/robots.txt", false).await;
        check_head(&head, case);
        assert!(text(head).await.is_empty());

        let options = ask(Method::OPTIONS, "/robots.txt", false).await;
        assert_eq!(options.status().as_u16(), 204);
        assert_eq!(options.headers()[header::ALLOW], "GET, HEAD, OPTIONS");

        for method in [Method::POST, Method::PUT, Method::PATCH, Method::DELETE] {
            let answer = ask(method.clone(), "/robots.txt", false).await;
            assert_eq!(answer.status().as_u16(), 405, "{method}");
            assert!(text(answer).await.is_empty(), "{method}");
        }
        for uri in ["/Robots.txt", "/robots.txt/", "/vi/robots.txt"] {
            let answer = ask(Method::GET, uri, false).await;
            assert_eq!(answer.status().as_u16(), 404, "{uri}");
        }
    }

    #[test]
    fn the_contract_file_is_read_and_has_its_marks() {
        // Agentmap, Schemamap and the Sitemap lines.
        assert!(TEMPLATE.matches(MARK).count() > 4);
    }

    #[test]
    fn without_the_text_there_is_no_open_door() {
        assert_eq!(answer("", "https://eno.vn").status().as_u16(), 500);
    }
}
