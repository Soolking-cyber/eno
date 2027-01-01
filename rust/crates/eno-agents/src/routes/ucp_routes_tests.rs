//! Against `oracle/e2e.ts` and `oracle/listings.ts`: every UCP route with nothing replaced, the same requests on the same rows, REST and MCP.
//! The second asks for an ad on every kind of listing, those that no ad may run on among them.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;

use axum::http::Request;
use eno_db::sqlx;
use regress::Regex;
use sha2::{Digest, Sha256};
use tower::ServiceExt;

use super::*;
use crate::routes::{
    ucp_catalog_lookup, ucp_catalog_product, ucp_catalog_search, ucp_checkout_sessions,
    ucp_checkout_sessions_id, ucp_checkout_sessions_id_cancel, ucp_checkout_sessions_id_complete,
    ucp_handlers_vietqr, ucp_handlers_vietqr_schema_json,
};
use crate::ucp_http::tests::{assert_answer, catalog, rows, sql, throwaway};

/// The random ids of the sessions, in the order they were first seen.
struct Names {
    seen: Vec<String>,
    id: Regex,
    unseen: Regex,
    time: Regex,
}

impl Names {
    fn mask(&mut self, text: &str) -> String {
        for found in self.id.find_iter(text) {
            let id = &text[found.range()];
            if !self.seen.iter().any(|seen| seen == id) {
                self.seen.push(id.to_owned());
            }
        }
        let mut text = text.to_owned();
        for (at, id) in self.seen.iter().enumerate() {
            text = text.replace(id, &format!("{{chk{at}}}"));
        }
        self.time.replace_all(&text, "{time}")
    }

    fn fill(&self, text: &str) -> String {
        let mut text = text.to_owned();
        for (at, id) in self.seen.iter().enumerate() {
            text = text.replace(&format!("{{chk{at}}}"), id);
        }
        self.unseen.replace_all(&text, "chk_none")
    }
}

fn hex(text: &str) -> String {
    Sha256::digest(text)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn every_route_as_typescript_on_the_same_rows() {
    let routes = [
        include_str!("../../tests/fixtures/ucp-routes-1.jsonl"),
        include_str!("../../tests/fixtures/ucp-routes-2.jsonl"),
        include_str!("../../tests/fixtures/ucp-routes-3.jsonl"),
    ];
    let listings = [
        include_str!("../../tests/fixtures/ucp-routes-listings-1.jsonl"),
        include_str!("../../tests/fixtures/ucp-routes-listings-2.jsonl"),
    ];
    let seen = replay(&routes).await;
    assert!(seen > 110, "{seen}");
    let seen = replay(&listings).await;
    assert!(seen > 80, "{seen}");
}

async fn replay(files: &[&str]) -> usize {
    let cx = throwaway();
    // With `AREA_UCP_1_LOGIN` (`name:password`, a login made by `role.mjs`) the routes have the rights of `grants.toml` and no more.
    let service = std::env::var("AREA_UCP_1_LOGIN").map_or_else(
        |_| cx.clone(),
        |login| {
            let url = std::env::var("AREA_UCP_1_DB").unwrap();
            crate::ucp_http::tests::cx(&url.replacen("//postgres@", &format!("//{login}@"), 1))
        },
    );
    let recorded: Vec<Value> = files.iter().flat_map(|file| rows(file)).collect();
    sql(
        &cx,
        r#"TRUNCATE "ListingAd", "Listing", "Seller", "Profile", "Category", "Brand", kv_store, rl_window CASCADE"#,
    )
    .await;
    for statement in recorded[0]["seed"].as_array().unwrap() {
        sql(&cx, statement.as_str().unwrap()).await;
    }
    let catalog = catalog(&service);
    let router = Router::new()
        .merge(ucp_catalog_search::routes(Arc::clone(&catalog)))
        .merge(ucp_catalog_lookup::routes(Arc::clone(&catalog)))
        .merge(ucp_catalog_product::routes(Arc::clone(&catalog)))
        .merge(routes(catalog))
        .merge(ucp_checkout_sessions::routes())
        .merge(ucp_checkout_sessions_id::routes())
        .merge(ucp_checkout_sessions_id_cancel::routes())
        .merge(ucp_checkout_sessions_id_complete::routes())
        .merge(ucp_handlers_vietqr::routes())
        .merge(ucp_handlers_vietqr_schema_json::routes())
        .layer(Extension(ClientIp("off-edge".into())))
        .with_state(service);
    let mut names = Names {
        seen: Vec::new(),
        id: Regex::new("chk_[A-Za-z0-9_-]{10,}").unwrap(),
        unseen: Regex::new(r"\{chk\d+\}").unwrap(),
        time: Regex::new(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z").unwrap(),
    };
    let mut seen = 0;
    for row in &recorded[1..] {
        if let Some(text) = row["sql"].as_str() {
            sql(&cx, &names.fill(text)).await;
            continue;
        }
        if let Some(keyed) = row["keyed"].as_str() {
            let kept: Vec<(String, Value)> = sqlx::query_as(
                "SELECT value->>'status', value->'body' FROM kv_store WHERE key LIKE 'ucp:idem:%'",
            )
            .fetch_all(&cx.db)
            .await
            .unwrap();
            let mut kept: Vec<String> = kept
                .iter()
                .map(|(status, body)| format!("{status} {}", names.mask(&body.to_string())))
                .collect();
            kept.sort_by(|a, b| js_compat::order::compare_utf16(a, b));
            assert_eq!(hex(&kept.join("\n")), keyed, "{kept:#?}");
            let kinds: Value = sqlx::query_scalar("SELECT jsonb_build_object('chk', count(*) FILTER (WHERE key LIKE 'ucp:chk:%'), 'run', count(*) FILTER (WHERE key LIKE '%:run'), 'idem', count(*) FILTER (WHERE key LIKE 'ucp:idem:%')) FROM kv_store").fetch_one(&cx.db).await.unwrap();
            assert_eq!(kinds, row["kinds"]);
            continue;
        }
        sql(&cx, "TRUNCATE rl_window").await;
        let mut request = Request::builder()
            .method(row["method"].as_str().unwrap())
            .uri(names.fill(row["path"].as_str().unwrap()));
        let headers: BTreeMap<String, String> =
            serde_json::from_value(row["headers"].clone()).unwrap();
        for (name, value) in headers {
            request = request.header(name, value);
        }
        let body = names.fill(row["body"].as_str().unwrap_or(""));
        let request = request.body(Body::from(body)).unwrap();
        let (head, body) = router.clone().oneshot(request).await.unwrap().into_parts();
        let body = axum::body::to_bytes(body, usize::MAX).await.unwrap();
        let mut body = names.mask(std::str::from_utf8(&body).unwrap());
        let about = format!(
            "{} {} {:.300}",
            row["method"],
            row["path"],
            row["body"].to_string()
        );
        if let Some(sha) = row["res"]["sha"].as_str() {
            assert_eq!(hex(&body), sha, "{about}");
            body.clear();
        }
        let mut wanted = row["res"].clone();
        let set = usize::try_from(wanted["headers"].as_u64().unwrap()).unwrap();
        wanted["headers"] = recorded[0]["headers"][set].clone();
        let got = Response::from_parts(head, Body::from(body));
        assert_answer(got, &wanted, &Value::Null, &about).await;
        seen += 1;
    }
    sql(&cx, "TRUNCATE rl_window, kv_store").await;
    seen
}
