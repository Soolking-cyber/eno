//! The routes against the TypeScript's answers over equal rows: `oracle/record.ts`.

use super::*;
use crate::categories::tests::{cx, no_database};
use crate::search_suggest_aisle_db::{count_aisles, is_statement_timeout};
use crate::search_suggest_suggest_entities::{read_line, settled};
use eno_db::sqlx::{AssertSqlSafe, Connection, PgConnection};
use eno_db::{DbConfig, RoleCheck};

const SETTINGS: [(&str, &str); 2] = [
    ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
    ("HIDDEN_DESK_OWNER_EMAILS", "desk@example.test"),
];
const ROUTES: [&str; 2] = [
    include_str!("../../tests/fixtures/area-search-1-routes-1.jsonl"),
    include_str!("../../tests/fixtures/area-search-1-routes-2.jsonl"),
];

async fn body(response: Response) -> String {
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

async fn ask(cx: &Cx, site: &Arc<Site>, ip: &str, query: &str) -> Response {
    get(
        State(cx.clone()),
        Extension(Arc::clone(site)),
        Extension(ClientIp(ip.into())),
        RawQuery(Some(query.to_owned())),
    )
    .await
}

#[tokio::test]
async fn one_letter_is_the_uncached_empty_answer_and_a_dead_database_a_500() {
    let cx = cx(no_database().await, &SETTINGS);
    let site = Arc::<Site>::default();
    let response = ask(&cx, &site, "203.0.113.1", "q=+i+").await;
    assert!(response.headers().get("cache-control").is_none());
    assert_eq!(
        body(response).await,
        r#"{"q":"i","listings":[],"categories":[],"brands":[],"lines":[],"scope":null,"didYouMean":null}"#
    );
    let response = ask(&cx, &site, "203.0.113.1", "q=sofa").await;
    assert_eq!(response.status(), 500);
    assert_eq!(body(response).await, r#"{"error":"internal_error"}"#);
}

fn compact(value: &str) -> Value {
    serde_json::from_str(value).unwrap()
}

/// `AREA_SEARCH_1_DB="$(fleetdb area-search-1)"`. The database is emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_as_the_typescript() {
    let url = std::env::var("AREA_SEARCH_1_DB").expect("AREA_SEARCH_1_DB");
    assert!(
        url.starts_with("postgresql://postgres@127.0.0.1:") && url.contains("/eno_gate_u_"),
        "not a throwaway database"
    );
    let mut admin = PgConnection::connect(&url).await.unwrap();
    for sql in include_str!("../../tests/fixtures/area-search-1-seed.sql").lines() {
        eno_db::sqlx::query(AssertSqlSafe(sql))
            .execute(&mut admin)
            .await
            .unwrap();
    }
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let cx = cx(Db::connect(&config).await.unwrap(), &SETTINGS);
    let site = Arc::<Site>::default();
    let resolve = Scope::default();

    let (mut n, mut with_lines, mut wrong, mut refused) = (0, 0, Vec::new(), [0, 0]);
    for line in ROUTES.iter().flat_map(|file| file.lines()) {
        let (path, query, status, cache, expected): (String, String, u16, Option<String>, String) =
            serde_json::from_str(line).unwrap();
        // A NUL that reaches Postgres is the one 500 of the recording: here it is the route's empty answer (DECISIONS-2 27).
        let (status, cache, expected) = if status == 500 {
            assert!(query.contains("%00"), "{line}");
            refused[usize::from(path.ends_with("resolve"))] += 1;
            if path.ends_with("resolve") {
                let cache = Some("public, max-age=120, stale-while-revalidate=600".to_owned());
                (200, cache, r#"{"brand":null}"#.to_owned())
            } else {
                let q = Query::parse(&query).get("q").unwrap().to_owned();
                let empty = Suggestions {
                    q,
                    ..Suggestions::default()
                };
                (200, None, serde_json::to_string(&empty).unwrap())
            }
        } else {
            (status, cache, expected)
        };
        n += 1;
        let ip = format!("198.51.100.{}-{n}", n % 250);
        let response = if path.ends_with("resolve") {
            crate::routes::search_resolve::get(
                State(cx.clone()),
                Extension(Arc::clone(&resolve)),
                Extension(ClientIp(ip.as_str().into())),
                RawQuery(Some(query.clone())),
            )
            .await
        } else {
            // The first keystroke fills the memos; the second has them whatever the machine's load.
            let _ = ask(&cx, &site, &ip, &query).await;
            tokio::time::sleep(Duration::from_millis(5)).await;
            ask(&cx, &site, &ip, &query).await
        };
        let head = |status: u16, cache: Option<&str>| format!("{status} {cache:?}");
        let expected_head = head(status, cache.as_deref());
        let ours_head = head(
            response.status().as_u16(),
            response
                .headers()
                .get("cache-control")
                .map(|v| v.to_str().unwrap()),
        );
        let expected = compact(&expected);
        let ours = compact(&body(response).await);
        if expected
            .get("lines")
            .and_then(Value::as_array)
            .is_some_and(|lines| !lines.is_empty())
        {
            with_lines += 1;
        }
        // Text for text, so that the order of the keys and the form of a number count.
        let (ours, expected) = (
            format!("{ours_head} {ours}"),
            format!("{expected_head} {expected}"),
        );
        if ours != expected {
            wrong.push(format!("{path}?{query}\n  want {expected}\n  rust {ours}"));
        }
    }
    let shown: Vec<&String> = wrong.iter().take(6).collect();
    assert!(
        wrong.is_empty(),
        "{} of {n} differ: {shown:#?}",
        wrong.len()
    );
    assert!(n > 240, "{n}");
    assert!(refused.iter().all(|n| *n > 5), "{refused:?}");
    assert!(with_lines > 0, "no answer had a line row");
    println!("{n} compared, {with_lines} of them with line rows");

    // The 121st keystroke of a minute gets the empty answers, never a 429.
    for _ in 0..120 {
        cx.db
            .rate_limit("search-suggest", "203.0.113.9", 120, Window::minutes(1))
            .await;
        cx.db
            .rate_limit("search-resolve", "203.0.113.9", 120, Window::minutes(1))
            .await;
    }
    let response = ask(&cx, &site, "203.0.113.9", "q=sofa").await;
    assert!(response.headers().get("cache-control").is_none());
    assert!(
        body(response)
            .await
            .starts_with(r#"{"q":"sofa","listings":[],"#)
    );
    let response = crate::routes::search_resolve::get(
        State(cx.clone()),
        Extension(Arc::clone(&resolve)),
        Extension(ClientIp("203.0.113.9".into())),
        RawQuery(Some("q=huawei".to_owned())),
    )
    .await;
    assert!(response.headers().get("cache-control").is_some());
    assert_eq!(body(response).await, r#"{"brand":null}"#);

    // A line's count: all live rows of the filter, and the category most of them are in.
    let brand = |slug: &str| {
        let of = ListingWhere::Is(
            Column::BrandSlug,
            Test::Equals(Scalar::Text(slug.to_owned())),
        );
        live_with(vec![of])
    };
    let stats = read_line(&cx, &brand("honda"), "honda")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (
            stats.brand_name.as_str(),
            stats.category_id.as_str(),
            stats.count
        ),
        ("Honda", "c03", 7)
    );
    for (slug, shown) in [
        ("vuitton", "one row"),
        ("hidden-brand", "hidden"),
        ("jbl", "none"),
    ] {
        let stats = read_line(&cx, &brand(slug), slug).await.unwrap();
        assert!(stats.is_none(), "{shown}");
    }

    // The aisle count against a table that is held: cancelled after its budget, remembered as no row.
    let everything = live_with(Vec::new());
    assert!(
        !count_aisles(&cx.db, everything.clone())
            .await
            .unwrap()
            .is_empty()
    );
    let mut held = admin.begin().await.unwrap();
    eno_db::sqlx::query(r#"LOCK TABLE "Listing" IN ACCESS EXCLUSIVE MODE"#)
        .execute(&mut *held)
        .await
        .unwrap();
    let error = count_aisles(&cx.db, everything.clone()).await.unwrap_err();
    assert!(is_statement_timeout(&error), "{error}");
    let entities = Entities::default();
    let other = live_with(vec![ListingWhere::And(Vec::new())]);
    let first = entities.scope_groups(&cx, &everything).unwrap();
    let second = entities.scope_groups(&cx, &other).unwrap();
    // Two are under way: a third is not started.
    let third = live_with(vec![ListingWhere::And(vec![ListingWhere::And(Vec::new())])]);
    assert!(entities.scope_groups(&cx, &third).is_none());
    assert_eq!(settled(first).await, Some(Vec::new()));
    assert_eq!(settled(second).await, Some(Vec::new()));
    held.rollback().await.unwrap();
    // Memoised: the empty answer stays although the table is free again.
    let kept = entities.scope_groups(&cx, &everything).unwrap();
    assert_eq!(settled(kept).await, Some(Vec::new()));
}
