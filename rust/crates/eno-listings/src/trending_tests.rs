//! Expected values are the TypeScript's: `oracle/pure.ts` and `oracle/db.ts`.

use super::*;
use crate::categories::tests::{config, cx, no_database};
use crate::categories::{CategoryDemand, get_categories_by_demand};
use axum::body::Body;
use eno_db::sqlx::{AssertSqlSafe, Connection, PgConnection};
use eno_db::{DbConfig, RoleCheck};
use serde_json::json;

#[test]
fn normalizes_as_the_typescript() {
    let mut n = 0;
    for line in include_str!("../tests/fixtures/search-normalize.jsonl").lines() {
        let (raw, expected): (String, Option<String>) = serde_json::from_str(line).unwrap();
        assert_eq!(normalize_query(&raw), expected, "{line}");
        n += 1;
    }
    assert!(n > 1000, "{n}");
}

#[test]
fn a_clause_is_written_unescaped_and_bound() {
    let mut sql = QueryBuilder::<Postgres>::new("");
    let like = |col, op| Pred::Like {
        col,
        op,
        v: "a%".into(),
    };
    push_pred(
        &mut sql,
        &Pred::And(vec![
            Pred::Or(vec![
                like(Col::City, Op::Contains),
                like(Col::SearchText, Op::EndsWith),
            ]),
            Pred::Not(Box::new(like(Col::SearchText, Op::StartsWith))),
            Pred::And(Vec::new()),
            Pred::Or(Vec::new()),
        ]),
    );
    assert_eq!(
        sql.sql().as_str(),
        r#"(("city" LIKE $1 OR "searchText" LIKE $2) AND NOT ("searchText" LIKE $3) AND true AND false)"#
    );
}

#[tokio::test]
async fn a_failed_read_gives_nothing_and_a_failed_lookup_keeps_the_term() {
    let db = no_database().await;
    let trending = Trending::default();
    let scope = EditionScope::new(db.clone(), &config(&["desk@example.test"]));
    assert!(trending.get(&db, &scope, None, 6).await.is_empty());
    assert!(trending.cache().is_none());
    assert!(trending.finds(&db, None, None, "sofa").await);
    log_search(&db, "sofa", None).await;
}

#[tokio::test]
async fn the_cache_lasts_a_minute_and_ignores_the_limit_it_was_read_with() {
    let db = no_database().await;
    let trending = Trending::default();
    let scope = EditionScope::new(db.clone(), &config(&["desk@example.test"]));
    let now = Instant::now();
    let items = vec!["a1".to_owned(), "b2".to_owned(), "c3".to_owned()];
    let young = now.checked_sub(Duration::from_secs(59)).unwrap();
    *trending.cache() = Some((young, items.clone()));
    assert_eq!(trending.get(&db, &scope, None, 2).await, ["a1", "b2"]);
    assert_eq!(trending.get(&db, &scope, None, 6).await, items);
    let old = now.checked_sub(CACHE_TTL).unwrap();
    *trending.cache() = Some((old, items));
    assert!(trending.get(&db, &scope, None, 6).await.is_empty());
}

#[test]
fn the_futures_can_cross_threads() {
    fn send<T: Send>(_: &T) {}
    fn check(db: &Db, scope: &EditionScope, t: &Trending, c: &CategoryDemand, ip: &ClientIp) {
        send(&t.get(db, scope, None, 6));
        send(&c.categories_by_demand(db, scope, None));
        send(&post_trending_route(db, ip, Request::new(Body::empty())));
    }
    let _ = check;
}

/// The rows and the answers of `oracle/db.ts`.
const DB_CASES: [&str; 5] = [
    include_str!("../tests/fixtures/search-db-1.jsonl"),
    include_str!("../tests/fixtures/search-db-2.jsonl"),
    include_str!("../tests/fixtures/search-db-3.jsonl"),
    include_str!("../tests/fixtures/search-db-4.jsonl"),
    include_str!("../tests/fixtures/search-db-5.jsonl"),
];

async fn run(admin: &mut PgConnection, sql: &str) {
    eno_db::sqlx::raw_sql(AssertSqlSafe(sql.to_owned()))
        .execute(admin)
        .await
        .unwrap_or_else(|e| panic!("{e}: {sql}"));
}

async fn left(admin: &mut PgConnection) -> (Value, Value) {
    let trend: Vec<(i32, String, i32)> = eno_db::sqlx::query_as(
        r#"SELECT (day - (now() at time zone 'utc')::date)::int, term, count FROM search_trend ORDER BY 1, term COLLATE "C""#,
    )
    .fetch_all(&mut *admin)
    .await
    .unwrap();
    let seen: Vec<(String, String)> = eno_db::sqlx::query_as(
        r#"SELECT actor, term FROM search_trend_seen ORDER BY actor COLLATE "C", term COLLATE "C""#,
    )
    .fetch_all(admin)
    .await
    .unwrap();
    (
        trend
            .into_iter()
            .map(|(d, term, count)| json!({"d": d, "term": term, "count": count}))
            .collect(),
        seen.into_iter()
            .map(|(actor, term)| json!({"actor": actor, "term": term}))
            .collect(),
    )
}

/// The service's side of the database. `AREA_SEARCH_2_LOGIN` is the same database with the login that `role.mjs --apply` makes of
/// `oracle/grants.toml`: then a grant that is missing there fails the test, which `postgres` cannot notice.
async fn service(url: &str) -> Db {
    let login = std::env::var("AREA_SEARCH_2_LOGIN").unwrap_or_else(|_| url.to_owned());
    assert_eq!(
        login.split_once('@').unwrap().1,
        url.split_once('@').unwrap().1
    );
    let config = DbConfig::new(&login).unwrap().role_check(RoleCheck::Off);
    Db::connect(&config).await.unwrap()
}

/// `AREA_SEARCH_2_DB="$(fleetdb area-search-2)"`. The database is emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_leaves_what_the_typescript_does() {
    let url = std::env::var("AREA_SEARCH_2_DB").expect("AREA_SEARCH_2_DB");
    assert!(
        url.starts_with("postgresql://postgres@127.0.0.1:") && url.contains("/eno_gate_u_"),
        "not a throwaway database"
    );
    let mut admin = PgConnection::connect(&url).await.unwrap();
    for sql in include_str!("../tests/fixtures/search-seed.sql").lines() {
        run(&mut admin, sql).await;
    }
    let db = service(&url).await;
    let scope = EditionScope::new(db.clone(), &config(&["desk@example.test"]));
    let mut done = [0; 4];
    for line in DB_CASES.iter().flat_map(|f| f.lines()) {
        let case: Value = serde_json::from_str(line).unwrap();
        for sql in case["sql"].as_array().unwrap() {
            run(&mut admin, sql.as_str().unwrap()).await;
        }
        match case["kind"].as_str().unwrap() {
            "categories" => {
                let got = CategoryDemand::default()
                    .categories_by_demand(&db, &scope, None)
                    .await
                    .unwrap();
                assert_eq!(serde_json::to_value(got).unwrap(), case["out"], "{line}");
                done[0] += 1;
            }
            "trending" => {
                let limit = usize::try_from(case["limit"].as_u64().unwrap()).unwrap();
                let got = Trending::default().get(&db, &scope, None, limit).await;
                assert_eq!(json!(got), case["out"], "{line}");
                done[1] += 1;
            }
            "log" => {
                for call in case["calls"].as_array().unwrap() {
                    log_search(&db, call[0].as_str().unwrap(), call[1].as_str()).await;
                }
                let (trend, seen) = left(&mut admin).await;
                assert_eq!((&trend, &seen), (&case["trend"], &case["seen"]));
                done[2] += 1;
            }
            "post" => {
                for post in case["posts"].as_array().unwrap() {
                    let headers = &post["headers"];
                    // `clientIp` for these headers without an edge secret: the guard's work.
                    let ip = ["cf-connecting-ip", "x-real-ip"]
                        .iter()
                        .find_map(|h| headers[*h].as_str())
                        .or_else(|| headers["x-forwarded-for"].as_str().map(|_| "198.51.100.4"))
                        .unwrap_or("anon");
                    let body = post["body"].as_str().map_or_else(Body::empty, |body| {
                        Body::from(match body.split_once("@PAD") {
                            Some((head, rest)) => {
                                let (n, tail) = rest.split_once('@').unwrap();
                                format!("{head}{}{tail}", "p".repeat(n.parse().unwrap()))
                            }
                            None => body.to_owned(),
                        })
                    });
                    let status =
                        post_trending_route(&db, &ClientIp(ip.into()), Request::new(body)).await;
                    assert_eq!(status, StatusCode::NO_CONTENT);
                }
                let (trend, seen) = left(&mut admin).await;
                assert_eq!((&trend, &seen), (&case["trend"], &case["seen"]));
                done[3] += 1;
            }
            kind => panic!("{kind}"),
        }
    }
    assert_eq!(done, [14, 160, 1, 1]);

    // The same rows for a site with an allow-list: only the shop it names (`oracle/allow.ts`).
    for sql in include_str!("../tests/fixtures/search-seed.sql")
        .lines()
        .chain(include_str!("../tests/fixtures/search-allow.sql").lines())
    {
        run(&mut admin, sql).await;
    }
    let mut allow = config(&["desk@example.test"]);
    allow.allowed_emails = vec!["shop@example.test".to_owned()];
    let scope = EditionScope::new(db.clone(), &allow);
    let mut outs = include_str!("../tests/fixtures/search-allow.jsonl").lines();
    let (mut categories, mut terms, mut last_limit, mut other) = (json!(null), json!(null), 0, 0);
    for line in DB_CASES.iter().flat_map(|f| f.lines()) {
        let case: Value = serde_json::from_str(line).unwrap();
        let kind = case["kind"].as_str().unwrap();
        if !matches!(kind, "categories" | "trending") {
            continue;
        }
        for sql in case["sql"].as_array().unwrap() {
            run(&mut admin, sql.as_str().unwrap()).await;
        }
        let out: Value = serde_json::from_str(outs.next().unwrap()).unwrap();
        other += usize::from(out != case["out"]);
        if kind == "categories" {
            let got = CategoryDemand::default()
                .categories_by_demand(&db, &scope, None)
                .await
                .unwrap();
            assert_eq!(serde_json::to_value(got).unwrap(), out, "{line}");
            categories = out;
        } else {
            last_limit = usize::try_from(case["limit"].as_u64().unwrap()).unwrap();
            let got = Trending::default().get(&db, &scope, None, last_limit).await;
            assert_eq!(json!(got), out, "{line}");
            terms = out;
        }
    }
    assert_eq!(outs.next(), None);
    assert!(other > 50, "{other}");

    // What a handler calls: the same answers from the settings, and then from the process's caches.
    let cx = cx(
        db,
        &[
            ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
            ("HIDDEN_DESK_OWNER_EMAILS", "desk@example.test"),
            ("MARKETPLACE_ALLOWED_OWNER_EMAILS", "shop@example.test"),
        ],
    );
    assert_ne!(terms, json!([]));
    for sql in ["", "DELETE FROM search_trend", r#"DELETE FROM "Listing""#] {
        run(&mut admin, sql).await;
        let got = get_categories_by_demand(&cx).await.unwrap();
        assert_eq!(serde_json::to_value(got).unwrap(), categories, "{sql}");
        assert_eq!(json!(get_trending(&cx, last_limit).await), terms, "{sql}");
    }
}
