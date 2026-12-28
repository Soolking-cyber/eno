use std::{
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{
    body::{Body, to_bytes},
    extract::Request,
    handler::Handler,
    routing::any_service,
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use eno_guard::as_next_sends;

use super::*;

/// The recordings of `w/area-price-guidance-1/oracle/rec.ts`, which runs the TypeScript handler on the rows of the seed.
const SEED: &str = include_str!("../../tests/fixtures/area-price-guidance-1-seed.sql");
const CASES: &str = include_str!("../../tests/fixtures/area-price-guidance-1-cases-1.jsonl");
const BROKEN: &str = include_str!("../../tests/fixtures/area-price-guidance-1-broken.jsonl");
const LIMITED: &str = include_str!("../../tests/fixtures/area-price-guidance-1-limited.jsonl");

/// `[query, has the cache header, body, attempts counted]`.
type Case = (String, u8, String, i32);

fn cases(text: &str) -> Vec<Case> {
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

/// Cache header and body; the status and the content type are the same for every answer.
async fn shown(response: Response) -> (u8, String) {
    assert_eq!(response.status(), 200);
    assert_eq!(
        response.headers()["content-type"],
        "application/json;charset=utf-8"
    );
    let cache = response.headers().get("cache-control");
    let cached = u8::from(cache.is_some());
    assert!(cache.is_none_or(|value| value == CACHE));
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (cached, String::from_utf8(body.to_vec()).unwrap())
}

/// Nobody listens there.
fn no_database() -> Db {
    let config = DbConfig::new("postgresql://nobody@127.0.0.1:9/none").unwrap();
    Db::open(&config.role_check(RoleCheck::Off)).unwrap()
}

#[tokio::test]
async fn without_a_database_the_answers_are_empty() {
    let db = no_database();
    // What TypeScript refused without spending anything never reaches the database here either.
    let free: Vec<Case> = cases(CASES).into_iter().filter(|c| c.3 == 0).collect();
    assert!(free.len() > 20);
    for (query, cached, body, _) in free {
        let got = shown(answer(&db, "a", Some(&query)).await).await;
        assert_eq!(got, (cached, body), "{query}");
    }
    // The brand cannot be read: no header.
    let query = "brand=Apple&model=x&category=electronics&subcategory=phones-tablets";
    let got = shown(answer(&db, "a", Some(query)).await).await;
    assert_eq!(got, (0, EMPTY.to_owned()));
    // The limiter lets it pass and the band read fails inside the reader: the header stays.
    let query = "category=fashion-beauty&subcategory=womens";
    let got = shown(answer(&db, "a", Some(query)).await).await;
    assert_eq!(got, (1, EMPTY.to_owned()));
    let got = shown(answer(&db, "a", None).await).await;
    assert_eq!(got, (0, EMPTY.to_owned()));
}

#[tokio::test]
async fn the_methods_are_those_of_next() {
    let cx = Cx {
        db: no_database(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::default()),
    };
    let router = as_next_sends(routes())
        .layer(axum::Extension(ClientIp("203.0.113.7".into())))
        .with_state(cx);
    for (method, status) in [
        ("GET", 200),
        ("HEAD", 200),
        ("OPTIONS", 204),
        ("POST", 405),
        ("PUT", 405),
        ("PATCH", 405),
        ("DELETE", 405),
    ] {
        let request = Request::builder()
            .method(method)
            .uri("/api/price-guidance?category=jobs&subcategory=teaching")
            .body(Body::empty())
            .unwrap();
        let answer = Handler::call(any_service(router.clone()), request, ()).await;
        assert_eq!(answer.status().as_u16(), status, "{method}");
        let allow = answer.headers().get("allow");
        let allow = allow.map(|allow| allow.to_str().unwrap());
        assert_eq!(allow, (status == 204).then_some("GET, HEAD, OPTIONS"));
        if method == "GET" {
            assert_eq!(shown(answer).await, (0, EMPTY.to_owned()));
        }
    }
}

async fn counted(db: &Db, ip: &str) -> i32 {
    sqlx::query_scalar(
        "SELECT coalesce(sum(count), 0)::int FROM rl_window WHERE name = 'price-guidance' AND key = $1",
    )
    .bind(ip)
    .fetch_one(db)
    .await
    .unwrap()
}

async fn same(admin: &Db, db: &Db, ip: &str, (query, cached, body, spent): &Case) {
    let got = shown(answer(db, ip, Some(query)).await).await;
    assert_eq!(got, (*cached, body.clone()), "{query}");
    assert_eq!(counted(admin, ip).await, *spent, "{query}");
}

async fn run(db: &Db, sql: &'static str) {
    db.transaction(move |tx| {
        Box::pin(async move {
            sqlx::raw_sql(sql).execute(&mut **tx).await?;
            Ok::<_, DbError>(())
        })
    })
    .await
    .unwrap();
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_database_answers_as_it_does_to_the_typescript() {
    let url = std::env::var("ENO_TEST_DB").unwrap();
    assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
    // The rows are written and counted by the owner; the service's side is `ENO_TEST_LOGIN`, the same database with the login that
    // `role.mjs --apply` makes of `oracle/grants.toml`: then a grant that is missing there fails the test.
    let login = std::env::var("ENO_TEST_LOGIN").unwrap_or_else(|_| url.clone());
    assert_eq!(
        login.split_once('@').unwrap().1,
        url.split_once('@').unwrap().1
    );
    let connect = async |url: &str| {
        let config = DbConfig::new(url).unwrap().role_check(RoleCheck::Off);
        Db::connect(&config).await.unwrap()
    };
    let (admin, db) = (connect(&url).await, connect(&login).await);
    run(&admin, SEED).await;

    let mut visitor = 0;
    let all = cases(CASES);
    assert!(all.len() > 500);
    for case in &all {
        visitor += 1;
        same(&admin, &db, &format!("ip-{visitor}"), case).await;
    }

    let mut broken = 0;
    for (away, back, table) in [
        (
            r#"ALTER TABLE "PriceStat" RENAME TO "PriceStat_away""#,
            r#"ALTER TABLE "PriceStat_away" RENAME TO "PriceStat""#,
            "PriceStat",
        ),
        (
            r#"ALTER TABLE "Brand" RENAME TO "Brand_away""#,
            r#"ALTER TABLE "Brand_away" RENAME TO "Brand""#,
            "Brand",
        ),
    ] {
        run(&admin, away).await;
        for line in BROKEN.lines() {
            let (of, query, cached, body, spent): (String, String, u8, String, i32) =
                serde_json::from_str(line).unwrap();
            if of == table {
                visitor += 1;
                broken += 1;
                same(
                    &admin,
                    &db,
                    &format!("ip-{visitor}"),
                    &(query, cached, body, spent),
                )
                .await;
            }
        }
        run(&admin, back).await;
    }
    assert_eq!(broken, 12);

    // 70 calls of one visitor inside one minute.
    let second = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
        % 60;
    if second > 40 {
        tokio::time::sleep(std::time::Duration::from_secs(61 - second)).await;
    }
    let limited = cases(LIMITED);
    assert_eq!(limited.len(), 70);
    assert_eq!(limited.iter().filter(|c| c.1 == 1).count(), 60);
    for case in &limited {
        same(&admin, &db, "one-visitor", case).await;
    }

    // Two casings of one model: the first by the database's order, where TypeScript takes any.
    run(
        &admin,
        r#"INSERT INTO "PriceStat" ("brandSlug", model, segment, n, p25, median, p75) VALUES
            ('apple', 'zed', 'electronics/phones-tablets|any', 6, 1, 1, 1),
            ('apple', 'ZED', 'electronics/phones-tablets|any', 7, 2, 2, 2)"#,
    )
    .await;
    let first: String = sqlx::query_scalar(
        r#"SELECT model FROM "PriceStat" WHERE lower(model) = 'zed' ORDER BY model LIMIT 1"#,
    )
    .fetch_one(&admin)
    .await
    .unwrap();
    let n = if first == "zed" { 6 } else { 7 };
    let query = "brandSlug=apple&model=Zed&category=electronics&subcategory=phones-tablets";
    let (_, body) = shown(answer(&db, "casing", Some(query)).await).await;
    assert!(body.starts_with(&format!(r#"{{"n":{n},"#)), "{body}");
}
