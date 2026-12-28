//! Expected values are TypeScript's: `w/shared-lib-54/oracle/pure.ts` and `db.ts`.
#![allow(clippy::unwrap_used, clippy::panic)]

use axum::body::to_bytes;
use eno_base::edition::EditionConfig;
use eno_db::{DbConfig, RoleCheck};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};

use super::*;

fn texts(v: &Value) -> Vec<String> {
    serde_json::from_value(v.clone()).unwrap()
}

fn sha(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

#[tokio::test]
async fn addresses_and_xml_are_the_typescripts() {
    let origin = "https://eno.vn";
    let big: Vec<String> = (0..50_003).map(|i| format!("{i}\n")).collect();
    let mut n = 0;
    for line in include_str!("../tests/fixtures/shared-lib-54-sitemap.jsonl").lines() {
        let c: Value = serde_json::from_str(line).unwrap();
        let text = |i: usize| c[i].as_str().unwrap();
        match text(0) {
            kind @ ("lang" | "none") => {
                let edition = if kind == "lang" {
                    Edition::Marketplace
                } else {
                    Edition::Services
                };
                let lists = sitemap_vi_lists(edition);
                let got = lang_url_entries(origin, text(1), text(2), lists);
                assert_eq!(got, texts(&c[3]), "{c}");
                let got = article_folder_entries(origin, text(1), text(2), lists);
                assert_eq!(got, texts(&c[4]), "{c}");
            }
            // The same as `lang`: how many entries, and the hash of their text.
            "hashed" => {
                let lists = sitemap_vi_lists(Edition::Marketplace);
                let got = lang_url_entries(origin, text(1), text(2), lists);
                assert_eq!(json!([got.len(), sha(&got.concat())]), c[3], "{c}");
                let got = article_folder_entries(origin, text(1), text(2), lists);
                assert_eq!(json!([got.len(), sha(&got.concat())]), c[4], "{c}");
            }
            "parse" => assert_eq!(parse_listing_sitemap_file(text(1)), c[2].as_u64(), "{c}"),
            "count" => assert_eq!(
                listing_sitemap_count(c[1].as_u64().unwrap()),
                c[2].as_u64().unwrap(),
                "{c}"
            ),
            "path" => assert_eq!(listing_sitemap_path(c[1].as_u64().unwrap()), text(2)),
            "index" => assert_eq!(sitemap_index_xml(&texts(&c[1])), text(2)),
            "urlset" => assert_eq!(urlset_xml(&texts(&c[1]), "x"), text(2)),
            "big" => {
                let len = usize::try_from(c[1].as_u64().unwrap()).unwrap();
                assert_eq!(sha(&urlset_xml(&big[..len], "x")), text(2), "{len}");
            }
            "response" => {
                let response = xml_response("<a/>".to_owned());
                assert_eq!(
                    u64::from(response.status().as_u16()),
                    c[1].as_u64().unwrap()
                );
                let mut headers: Vec<(String, String)> = response
                    .headers()
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_str().unwrap().to_owned()))
                    .collect();
                headers.sort();
                assert_eq!(json!(headers), c[2]);
                let body = to_bytes(response.into_body(), 100).await.unwrap();
                assert_eq!(body, text(3).as_bytes());
            }
            "consts" => assert_eq!(
                c[1],
                json!([
                    LISTINGS_PER_SITEMAP,
                    MAX_URLS_PER_SITEMAP,
                    MAX_LISTING_SITEMAPS,
                    PAGES_SITEMAP_PATH,
                    MIN_IMPORT_DESCRIPTION_CHARS
                ])
            ),
            other => panic!("{other}"),
        }
        n += 1;
    }
    assert!(n > 80, "{n}");
}

#[test]
fn the_site_is_eno_vn_unless_the_setting_says_otherwise() {
    let config = |value: &str| Config::new([("NEXT_PUBLIC_APP_URL".to_owned(), value.to_owned())]);
    assert_eq!(site_origin(&config("")), "https://eno.vn");
    assert_eq!(site_origin(&config("http://x.test/")), "http://x.test/");
}

async fn ids(db: &Db, filter: &SubmittedFilter, narrow: &str, some: &[String]) -> Vec<String> {
    let mut sql = QueryBuilder::<Postgres>::new(r#"SELECT l.id FROM "Listing" l WHERE "#);
    filter.push_sql(&mut sql);
    match narrow {
        "none" => {}
        "district" => {
            sql.push(" AND l.district IS NOT NULL");
        }
        "no-teachers" => {
            sql.push(r#" AND l."listingType" <> 'teacher'"#);
        }
        "ids" => {
            sql.push(" AND l.id = ANY(")
                .push_bind(some.to_vec())
                .push(")");
        }
        other => panic!("{other}"),
    }
    sql.push(" ORDER BY l.id");
    let rows = sql.build().fetch_all(db).await.unwrap();
    rows.iter().map(|r| r.get("id")).collect()
}

/// The teachers the search verdict lets in are another unit's read: here the lists the recording gave TypeScript.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_filter_takes_what_the_typescript_predicate_takes() {
    let url = std::env::var("ENO_TEST_DB").unwrap_or_default();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "ENO_TEST_DB must be the fleetdb URL"
    );
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let seed = include_str!("../tests/fixtures/shared-lib-54-seed.sql");
    sqlx::raw_sql(AssertSqlSafe(seed))
        .execute(&mut admin)
        .await
        .unwrap();
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let config = EditionConfig::from_env(|name| match name {
        "NEXT_PUBLIC_ENO_EDITION" => Some("marketplace".to_owned()),
        "HIDDEN_DESK_OWNER_EMAILS" => Some("desk@example.test".to_owned()),
        _ => None,
    })
    .unwrap();
    let scope = EditionScope::new(db.clone(), &config);
    let mut n = 0;
    for line in include_str!("../tests/fixtures/shared-lib-54-submitted.jsonl").lines() {
        let c: Value = serde_json::from_str(line).unwrap();
        let teachers = texts(&c[1]);
        let filter = filter_with(&db, &scope, async { Ok(teachers) })
            .await
            .unwrap();
        let got = ids(&db, &filter, c[0].as_str().unwrap(), &texts(&c[2])).await;
        assert_eq!(got, texts(&c[3]), "{}", c[0]);
        n += 1;
    }
    assert_eq!(n, 16);

    // An allow-list and a category to leave out narrow further.
    let mut filter = filter_with(&db, &scope, async { Ok(Vec::new()) })
        .await
        .unwrap();
    let all = ids(&db, &filter, "none", &[]).await;
    if let Some(seller) = &mut filter.scope.seller {
        seller.r#in = Some(vec!["a".to_owned()]);
    }
    let of_a = ids(&db, &filter, "none", &[]).await;
    assert!(!of_a.is_empty() && of_a.len() < all.len());
    filter.scope.category_not = Some("c".to_owned());
    assert!(ids(&db, &filter, "none", &[]).await.is_empty());

    // No desk, no filter: never widened.
    let lost = EditionConfig {
        hidden_desk_emails: vec!["nobody@example.test".to_owned()],
        ..config
    };
    let refused = filter_with(&db, &EditionScope::new(db.clone(), &lost), async {
        Ok(Vec::new())
    })
    .await;
    assert!(matches!(refused, Err(ScopeError::Desk(_))));
}

/// A route can await the filter. Never run: it has to compile.
#[allow(dead_code)]
fn the_filter_can_be_sent_between_threads(db: &Db, scope: &EditionScope) {
    fn send<T: Send>(_: T) {}
    send(submitted_listing_filter(db, scope));
}
