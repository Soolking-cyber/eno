//! Expected values: `oracle/record.ts`, which runs `build.ts` with the real helpers of `lib/sitemap.ts`.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::cell::RefCell;

use super::*;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck, sqlx};
use eno_listings::duplicate_import::KEPT_IMPORTS_SQL;
use serde_json::Value;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

fn fnv(text: &str) -> String {
    let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3)
    });
    format!("{hash:x}")
}

fn entries(prefix: &str, n: u64) -> Vec<String> {
    (0..n)
        .map(|i| format!("  <url><loc>{prefix}{i}</loc></url>\n"))
        .collect()
}

#[tokio::test]
async fn as_typescript() {
    let mut seen = 0;
    for line in include_str!("../tests/fixtures/sitemap-xml-build.jsonl").lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let number = |name: &str| case[name].as_u64().unwrap();
        let (submitted, pages, listings) =
            (number("submitted"), number("pages"), number("listings"));
        let fail = case["fail"].as_str().unwrap();
        let host = case["host"].as_str();
        let host = host.map(|host| ("NEXT_PUBLIC_APP_URL".to_owned(), host.to_owned()));
        let host = sitemap::site_origin(&Config::new(host));
        let want = &case["out"];
        seen += 1;
        // A failed count ends both functions before anything here is reached.
        if fail == "count" {
            assert_eq!(want["error"], "count", "{line}");
            continue;
        }
        let kids = children(&host, submitted);
        let calls = RefCell::new(Vec::new());
        let got = root(
            kids.clone(),
            async {
                calls.borrow_mut().push("pages:require");
                if fail == "pages" {
                    return Err("pages");
                }
                Ok(entries("p", pages))
            },
            async {
                let mut all = Vec::new();
                for call in ["listings:0", "listings:1", "listings:2"]
                    .iter()
                    .take(usize::try_from(listing_sitemap_count(submitted)).unwrap())
                {
                    calls.borrow_mut().push(call);
                    if fail == "listings" {
                        return Err("listings");
                    }
                    all.extend(entries("l", listings));
                }
                Ok(all)
            },
        )
        .await;
        let got = match got {
            Ok(got) => got,
            Err(error) => {
                assert_eq!(want["error"], error, "{line}");
                continue;
            }
        };
        let form = match got.form {
            RootForm::Urlset => "urlset",
            RootForm::Index => "index",
        };
        assert_eq!(want["form"], form, "{line}");
        assert_eq!(
            want["len"].as_u64(),
            u64::try_from(got.xml.len()).ok(),
            "{line}"
        );
        assert_eq!(want["fnv"], fnv(&got.xml), "{line}");
        if let Some(xml) = want["xml"].as_str() {
            assert_eq!(got.xml, xml);
        }
        assert_eq!(want["count"].as_u64(), Some(kids.submitted), "{line}");
        assert_eq!(
            want["locs"].as_u64(),
            u64::try_from(kids.locs.len()).ok(),
            "{line}"
        );
        let first: Vec<&str> = kids.locs.iter().take(3).map(String::as_str).collect();
        assert_eq!(want["first"], serde_json::json!(first), "{line}");
        assert_eq!(
            want["last"].as_str(),
            kids.locs.last().map(String::as_str),
            "{line}"
        );
        let mut calls = calls.into_inner();
        calls.push("count");
        calls.sort_unstable();
        assert_eq!(want["calls"], serde_json::json!(calls), "{line}");
    }
    assert!(seen > 40, "{seen}");
}

/// The rows and the numbers of `oracle/count.ts`: the real `sitemapIndexChildren` over Prisma. The condition is the one of
/// `submittedListingWhere`, written out: `eno_listings::sitemap` tests the real one.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn counts_what_typescript_counts() {
    let url = std::env::var("SITEMAP_XML_DB").unwrap();
    assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let db = Db::open(&config).unwrap();
    let texts = |v: &Value| serde_json::from_value::<Vec<String>>(v.clone()).unwrap();
    let mut counts = Vec::new();
    for line in include_str!("../tests/fixtures/sitemap-xml-count.jsonl").lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        for statement in texts(&case["sql"]) {
            sqlx::raw_sql(AssertSqlSafe(statement))
                .execute(&mut admin)
                .await
                .unwrap();
        }
        let kept: Vec<String> = sqlx::query_scalar(KEPT_IMPORTS_SQL)
            .bind(200_i64)
            .fetch_all(&db)
            .await
            .unwrap();
        let submitted = count_submitted(&db, |sql| {
            sql.push(r#"(l.verified AND l.status = 'active' AND l."sellerId" <> ALL("#)
                .push_bind(vec!["desk"])
                .push(r#") AND l."affiliateUrl" IS NULL AND (l."listingType" <> 'teacher' OR l.id = ANY("#)
                .push_bind(texts(&case["teachers"]))
                .push(r#")) AND (l."externalId" IS NULL OR l."externalId" LIKE 'fb:%' OR l.id = ANY("#)
                .push_bind(kept)
                .push(")))");
        })
        .await
        .unwrap();
        assert_eq!(case["submitted"], submitted);
        let kids = children("https://eno.vn", submitted);
        assert_eq!(texts(&case["locs"]), kids.locs);
        counts.push(submitted);
    }
    assert_eq!(counts, [0, 6, 7, 8, 8, 45_017]);
}

/// A failed count is a failure, never "no listings".
#[tokio::test]
async fn a_count_that_fails_is_no_number() {
    let config = DbConfig::new("postgresql://postgres@127.0.0.1:9/none")
        .unwrap()
        .role_check(RoleCheck::Off);
    let db = Db::open(&config).unwrap();
    let got = count_submitted(&db, |sql| {
        sql.push("true");
    })
    .await;
    assert!(got.is_err(), "{got:?}");
}
