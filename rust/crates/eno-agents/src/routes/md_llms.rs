//! `src/app/md/{index,llms-full,llms-guides,llms-teach}/route.ts`: the llms.txt family. The words are [`crate::llms_txt`]'s.
//! `/index.md`, `/llms-full.txt`, `/guides/llms.txt` and `/teach-in-vietnam/llms.txt` are rewritten to these.
#![warn(clippy::all, clippy::todo)]

use std::time::{SystemTime, UNIX_EPOCH};

use axum::{Router, extract::State, response::IntoResponse, response::Response};
use eno_base::md_markdown_response::{markdown_response, site_origin, with_frontmatter};
use eno_core::cx::Cx;
use eno_guard::{bare_500, only_get};
use eno_listings::site_facts::SiteFactsCache;
use url::Url;

use crate::llms_txt::{
    LLMS_HEADERS, LLMS_LIVE_HEADERS, SiteCfg, llms_full_body, llms_index_body,
    marketplace_guides_body, teach_guides_body,
};

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| i64::try_from(since.as_millis()).unwrap_or(0))
}

/// `/index.md`: llms.txt's bytes with a frontmatter block made from them. A 500 where the address is no URL, as TypeScript throws.
fn index_document(origin: &str, body: &str) -> Response {
    let Ok(canonical) = Url::parse(origin).and_then(|origin| origin.join("/")) else {
        return bare_500();
    };
    markdown_response(with_frontmatter(body, canonical.as_str()).into_owned())
}

/// The two documents with the live counts of the process's site facts.
pub fn routes(facts: SiteFactsCache) -> Router<Cx> {
    let index_facts = facts.clone();
    let index = move |State(cx): State<Cx>| {
        let facts = index_facts.clone();
        async move {
            let site = SiteCfg::new(cx.config.get("NEXT_PUBLIC_APP_URL"));
            index_document(site_origin(), &llms_index_body(&site, &facts).await)
        }
    };
    let full = move |State(cx): State<Cx>| {
        let facts = facts.clone();
        async move {
            let site = SiteCfg::new(cx.config.get("NEXT_PUBLIC_APP_URL"));
            (LLMS_LIVE_HEADERS, llms_full_body(&site, &facts).await).into_response()
        }
    };
    Router::new()
        .route("/md/index", only_get(index))
        .route("/md/llms-full", only_get(full))
}

/// The two section files: guide text only, so no database.
pub fn section_routes() -> Router {
    sections(site_origin())
}

fn sections(origin: &'static str) -> Router {
    let guides = move || async move {
        let site = SiteCfg::new(Some(origin));
        (LLMS_HEADERS, marketplace_guides_body(&site, now_ms())).into_response()
    };
    let teach = move || async move {
        let site = SiteCfg::new(Some(origin));
        (LLMS_HEADERS, teach_guides_body(&site, now_ms())).into_response()
    };
    Router::new()
        .route("/md/llms-guides", only_get(guides))
        .route("/md/llms-teach", only_get(teach))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::Arc;

    use axum::{
        body::{Body, to_bytes},
        http::Request,
    };
    use eno_base::edition::EditionConfig;
    use eno_bridge::Bridge;
    use eno_core::{cx::Config, edition_scope::EditionScope};
    use eno_db::{Db, DbConfig, RoleCheck};
    use eno_fetch::Fetch;
    use serde_json::Value;
    use tower::ServiceExt;

    use super::*;

    const RECORDED: &str = include_str!("../../tests/fixtures/md-pages-static.json");

    async fn section(name: &str) -> Response {
        let request = Request::get(format!("/md/{name}"))
            .body(Body::empty())
            .unwrap();
        sections("https://eno.vn").oneshot(request).await.unwrap()
    }

    #[tokio::test]
    async fn the_section_files_have_the_headers_of_typescript() {
        let recorded: Value = serde_json::from_str(RECORDED).unwrap();
        for name in ["llms-guides", "llms-teach"] {
            let response = section(name).await;
            assert_eq!(response.status(), 200);
            for (header, value) in recorded[name]["headers"].as_object().unwrap() {
                let got = response.headers().get(header).unwrap().to_str().unwrap();
                assert_eq!(Some(got), value.as_str(), "{name} {header}");
            }
        }
    }

    /// Once, against the recording of `w/md-pages/oracle/s.ts` of the same day: guides are released by the date.
    #[tokio::test]
    #[ignore = "needs the full recording in MD_FULL"]
    async fn the_section_files_word_for_word() {
        let path = std::env::var("MD_FULL").unwrap();
        let recorded: Value =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        for name in ["llms-teach", "llms-guides"] {
            let body = to_bytes(section(name).await.into_body(), usize::MAX)
                .await
                .unwrap();
            assert_eq!(
                std::str::from_utf8(&body).unwrap(),
                recorded[name]["body"].as_str().unwrap(),
                "{name}"
            );
        }
    }

    /// The one line that names the minute the counts were read.
    fn without_stamp(body: &str) -> String {
        body.lines()
            .filter(|line| !line.contains("counts are as of"))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// `/md/index` and `/md/llms-full` over the live counts, against what the TypeScript routes answered on the same rows
    /// (`w/md-pages/oracle/dbllms.ts`, the same day).
    #[tokio::test]
    #[ignore = "needs a seeded throwaway database and its recording"]
    async fn the_full_files_as_typescript_on_the_same_rows() {
        let url = std::env::var("MD_LLMS_DB").unwrap();
        assert!(
            url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"),
            "{url}"
        );
        let path = std::env::var("MD_LLMS").unwrap();
        let recorded: Value =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
        let edition = EditionConfig::from_env(|key| match key {
            "NEXT_PUBLIC_ENO_EDITION" => Some("marketplace".to_owned()),
            "HIDDEN_DESK_OWNER_EMAILS" => Some("desk@example.com".to_owned()),
            _ => None,
        })
        .unwrap();
        let scope = EditionScope::new(db.clone(), &edition);
        let facts = SiteFactsCache::new(db.clone(), scope);
        let cx = Cx {
            db,
            fetch: Fetch::public().unwrap(),
            bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(40)).unwrap(),
            storage: None,
            config: Arc::new(Config::new([(
                "NEXT_PUBLIC_APP_URL".to_owned(),
                "https://eno.vn".to_owned(),
            )])),
        };
        let routes = routes(facts).with_state(cx);
        for name in ["index", "llms-full"] {
            let want = &recorded[name];
            let request = Request::get(format!("/md/{name}"))
                .body(Body::empty())
                .unwrap();
            let response = routes.clone().oneshot(request).await.unwrap();
            assert_eq!(
                u64::from(response.status().as_u16()),
                want["status"].as_u64().unwrap(),
                "{name}"
            );
            for (header, value) in want["headers"].as_object().unwrap() {
                let got = response.headers().get(header).map(|v| v.to_str().unwrap());
                assert_eq!(got, value.as_str(), "{name} {header}");
            }
            let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
            assert_eq!(
                without_stamp(std::str::from_utf8(&body).unwrap()),
                without_stamp(want["body"].as_str().unwrap()),
                "{name}"
            );
        }
    }

    #[tokio::test]
    async fn the_index_has_its_frontmatter() {
        let response = index_document("https://eno.vn", "# T\n\n> S\n\nx");
        assert_eq!(
            response.headers()["content-type"],
            "text/markdown; charset=utf-8"
        );
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        assert_eq!(
            std::str::from_utf8(&body).unwrap(),
            "---\ntitle: \"T\"\ndescription: \"S\"\ncanonical: \"https://eno.vn/\"\n---\n\n# T\n\n> S\n\nx"
        );
    }
}
