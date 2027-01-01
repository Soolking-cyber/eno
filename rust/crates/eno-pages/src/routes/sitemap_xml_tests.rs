#![allow(clippy::unwrap_used)]

use std::{io::Read, sync::Arc};

use axum::{
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode, header},
    response::Response,
};
use eno_base::edition::EditionConfig;
use eno_bridge::Bridge;
use eno_core::{cx::Config, edition_scope::EditionScope};
use eno_db::{
    Db, DbConfig, RoleCheck,
    sqlx::{self, Connection, PgConnection},
};
use eno_fetch::Fetch;
use eno_guard::as_next_sends;
use flate2::read::GzDecoder;
use serde_json::Value;
use tower::ServiceExt;

use super::*;

const SETTINGS: [(&str, &str); 3] = [
    ("NEXT_PUBLIC_APP_URL", "https://eno.vn"),
    ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
    ("HIDDEN_DESK_OWNER_EMAILS", "support@eno.forum"),
];

fn cx(db: Db) -> Cx {
    Cx {
        db,
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"b".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(
            SETTINGS.map(|(k, v)| (k.to_owned(), v.to_owned())),
        )),
    }
}

fn open(url: &str) -> Db {
    Db::open(&DbConfig::new(url).unwrap().role_check(RoleCheck::Off)).unwrap()
}

/// The route as after a start: without a copy.
fn started(url: &str) -> Router {
    let cx = cx(open(url));
    let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned));
    let scope = EditionScope::new(cx.db.clone(), &edition.unwrap());
    as_next_sends(routes(&SitemapReads::new(cx.clone(), scope))).with_state(cx)
}

async fn ask(router: &Router, method: Method, uri: &str) -> Response {
    let request = Request::builder().method(method).uri(uri);
    let request = request.body(Body::empty()).unwrap();
    router.clone().oneshot(request).await.unwrap()
}

async fn text(answer: Response) -> String {
    let bytes = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

/// No copy and no database: a 500 that nothing keeps, and the other methods as Next answers them.
#[tokio::test]
async fn without_a_copy_a_failed_build_is_a_bare_500() {
    let router = started("postgresql://postgres@127.0.0.1:9/none");
    for uri in ["/sitemap.xml", "/sitemap.xml?x=1"] {
        let answer = ask(&router, Method::GET, uri).await;
        assert_eq!(answer.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let cache = answer.headers().get(header::CACHE_CONTROL);
        assert!(cache.is_none_or(|v| !v.to_str().unwrap().contains("public")));
    }
    let options = ask(&router, Method::OPTIONS, "/sitemap.xml").await;
    assert_eq!(options.status(), StatusCode::NO_CONTENT);
    assert_eq!(options.headers()[header::ALLOW], "GET, HEAD, OPTIONS");
    let post = ask(&router, Method::POST, "/sitemap.xml").await;
    assert_eq!(post.status(), StatusCode::METHOD_NOT_ALLOWED);
}

#[test]
fn the_log_keeps_what_failed() {
    let pages = logged(RootSitemapError::Pages(
        PagesSitemapError::RentIndexUnavailable,
    ));
    assert!(matches!(pages, PagesSitemapError::RentIndexUnavailable));
}

fn unzip(bytes: &[u8]) -> Value {
    let mut out = String::new();
    GzDecoder::new(bytes).read_to_string(&mut out).unwrap();
    serde_json::from_str(&out).unwrap()
}

/// The lines. Only the page of the rent index loses its day: that is the clock's.
fn lines(xml: &str) -> Vec<String> {
    xml.split('\n')
        .map(|line| match line.split_once("<lastmod>") {
            Some((page, _)) if page.contains("/hcmc-rent-index<") => page.to_owned(),
            _ => line.to_owned(),
        })
        .collect()
}

fn sorted(mut lines: Vec<String>) -> Vec<String> {
    lines.sort_unstable();
    lines
}

/// Without the help answers and the district pages: TypeScript takes those rows as the database gives them, here they come by id.
fn ordered(mut lines: Vec<String>) -> Vec<String> {
    lines.retain(|line| {
        let path = line.split("https://eno.vn/").nth(1).unwrap_or_default();
        let path = path.split('<').next().unwrap_or_default();
        !path.contains("help/") && !path.contains("c/")
    });
    lines
}

/// `oracle/x.ts` called the TypeScript `GET` with 45,001 more listings than the flat form takes: the index, byte for byte.
/// The rows are not loaded here: they do not fit the shared throwaway database. The route's own index is in the test below.
#[test]
fn the_index_is_the_typescripts() {
    let want = unzip(include_bytes!(
        "../../tests/fixtures/area-page-sitemap_xml-1.json.gz"
    ));
    // Twenty-one listing children: 45,001 listings, a child for every 2,173.
    let mut locs = vec![format!(
        "https://eno.vn{}",
        eno_listings::sitemap::PAGES_SITEMAP_PATH
    )];
    locs.extend(
        (0..eno_listings::sitemap::listing_sitemap_count(45_001)).map(|k| {
            format!(
                "https://eno.vn{}",
                eno_listings::sitemap::listing_sitemap_path(k)
            )
        }),
    );
    let got = eno_listings::sitemap::sitemap_index_xml(&locs);
    assert_eq!(want["cases"][1]["body"], got.as_str());
}

/// `oracle/x.ts` called the TypeScript `GET` over the rows of the pages builder's recording (the flat form). Here the route
/// answers over the same rows, then over 45,001 submitted listings (a view that repeats one), and then a count that fails.
/// `SITEMAP_ROUTE_DB` is a database of `fleetdb` with the functions of `scripts/rust-login-reads.sql`.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_as_the_typescript_get() {
    let url = std::env::var("SITEMAP_ROUTE_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let rows = unzip(include_bytes!(
        "../../tests/fixtures/shared-pages-xml-whole.json.gz"
    ));
    let want = unzip(include_bytes!(
        "../../tests/fixtures/area-page-sitemap_xml-1.json.gz"
    ));
    let mut admin = PgConnection::connect(&url).await.unwrap();
    // Parents first.
    let tables = [
        "Category",
        "Profile",
        "Brand",
        "Seller",
        "Handle",
        "ForumCommunity",
        "ForumPost",
        "Listing",
        "PriceChange",
        "School",
        "SchoolAwardYear",
        "SchoolAward",
        "Translation",
    ];
    let all = tables.map(|t| format!("\"{t}\"")).join(", ");
    sqlx::query(sqlx::AssertSqlSafe(format!("TRUNCATE {all} CASCADE")))
        .execute(&mut admin)
        .await
        .unwrap();
    for t in tables {
        let sql = format!(
            r#"INSERT INTO "{t}" SELECT * FROM json_populate_recordset(NULL::"{t}", $1::text::json)"#
        );
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(rows["tables"][t].to_string())
            .execute(&mut admin)
            .await
            .unwrap();
    }
    // The recording's day is the rent stamp's; a run on another day stamps its own.
    let case = &want["cases"][0];
    let answer = ask(&started(&url), Method::GET, "/sitemap.xml").await;
    assert_eq!(u64::from(answer.status().as_u16()), case["status"]);
    for (name, value) in case["headers"].as_object().unwrap() {
        assert_eq!(&answer.headers()[name.as_str()], value.as_str().unwrap());
    }
    let got = text(answer).await;
    let theirs = case["body"].as_str().unwrap();
    assert_eq!(got.len(), theirs.len());
    let (got, theirs) = (lines(&got), lines(theirs));
    assert_eq!(sorted(got.clone()), sorted(theirs.clone()));
    let (got, theirs) = (ordered(got), ordered(theirs));
    let listings = got.iter().filter(|line| line.contains("/listings/"));
    assert!(listings.count() > 1);
    assert_eq!(got, theirs);

    let mut run = async |sql: &'static str| {
        sqlx::raw_sql(sql).execute(&mut admin).await.unwrap();
    };
    run(r#"UPDATE "Listing" SET status = 'active', verified = true, "listingType" = 'sell', "affiliateUrl" = NULL
             WHERE id = (SELECT id FROM "Listing" WHERE "categoryId" = 'cf' ORDER BY id LIMIT 1);
           ALTER TABLE "Listing" RENAME TO listing_rows;
           CREATE VIEW "Listing" AS SELECT l.* FROM generate_series(1, 45001) g,
             (SELECT * FROM listing_rows WHERE "categoryId" = 'cf' ORDER BY id LIMIT 1) l"#)
    .await;
    let answer = ask(&started(&url), Method::GET, "/sitemap.xml").await;
    assert_eq!(answer.status(), StatusCode::OK);
    assert_eq!(want["cases"][1]["body"], text(answer).await.as_str());

    // TypeScript's GET throws here, and Next answers 500 without a copy. The failure is not kept.
    run(r#"ALTER VIEW "Listing" RENAME COLUMN "verified" TO "gone""#).await;
    let router = started(&url);
    let answer = ask(&router, Method::GET, "/sitemap.xml").await;
    assert_eq!(answer.status(), StatusCode::INTERNAL_SERVER_ERROR);
    run(r#"ALTER VIEW "Listing" RENAME COLUMN "gone" TO "verified""#).await;
    let answer = ask(&router, Method::GET, "/sitemap.xml").await;
    assert_eq!(answer.status(), StatusCode::OK);
    run(r#"DROP VIEW "Listing"; ALTER TABLE listing_rows RENAME TO "Listing""#).await;
    sqlx::query(sqlx::AssertSqlSafe(format!("TRUNCATE {all} CASCADE")))
        .execute(&mut admin)
        .await
        .unwrap();
}
