//! The views of a listing, the words of a search that name a brand or a model, and what stands under an empty search: on real tables, with the
//! service's own login and exactly the rights of `scripts/db-gate/grants.toml`, through the whole server on a real connection. The heart is that
//! a view and a search count once, whichever server is asked, and that the login can do no more to a listing than add one view to it.

mod common;
mod signed_in;

use signed_in::*;
use sqlx::{AssertSqlSafe, Connection, Executor, PgConnection};
use tokio::net::TcpListener;

const PHONE: &str =
    "User-Agent: Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) Safari/604.1\r\n";
const YES: &str = r#"{"ok":true,"counted":true}"#;
const NO: &str = r#"{"ok":true,"counted":false}"#;

/// The counters and the searches of this file's address.
const ROWS: &str = r#"
    SELECT 'views ' || id || ' ' || views FROM "Listing" WHERE id LIKE 'own-%'
    UNION ALL SELECT 'limit ' || name || ' ' || key FROM rl_window WHERE key LIKE '203.0.113.9%'
    UNION ALL SELECT 'term ' || term || ' ' || count FROM search_trend WHERE term LIKE 'own%'
    UNION ALL SELECT 'searcher ' || actor || ' ' || term FROM search_trend_seen WHERE term LIKE 'own%'
    ORDER BY 1"#;

const FRESH: [&str; 5] = [
    "DELETE FROM rl_window WHERE key LIKE '203.0.113.9%'",
    "DELETE FROM search_trend WHERE term LIKE 'own%'",
    "DELETE FROM search_trend_seen WHERE term LIKE 'own%'",
    r#"UPDATE "Listing" SET views = 0, "updatedAt" = '2026-01-01' WHERE id LIKE 'own-%'"#,
    r#"DELETE FROM "Brand" WHERE slug LIKE 'own%'"#,
];

static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn serve(stand: &Stand, more: &[(&str, &str)]) -> std::net::SocketAddr {
    let app = server_with(stand, more);
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let address = listener.local_addr().expect("address");
    tokio::spawn(async move { axum::serve(listener, app).await });
    address
}

async fn seeded() -> Test {
    let mut test = Test::new(ROWS).await;
    test.address = serve(&test.stand, &[("ENO_RS_COUNT_BEACONS", "true")]).await;
    fresh(&mut test).await;
    test
}

async fn fresh(test: &mut Test) {
    for sql in FRESH {
        test.sql(sql).await;
    }
}

async fn done(mut test: Test) {
    fresh(&mut test).await;
    run(CLEAR.map(str::to_owned)).await;
}

async fn view(test: &Test, id: &str, by: By<'_>) -> (u16, String) {
    let answer = test
        .ask(
            "POST",
            &format!("/api/listings/own-{id}/view"),
            by,
            PHONE,
            "",
        )
        .await;
    (answer.status, answer.body)
}

fn said(body: &str) -> (u16, String) {
    (200, body.to_owned())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_view_counts_once_and_never_for_its_seller() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    let (alpha, beta) = (test.stand.sign_in(ALPHA), test.stand.sign_in(BETA));
    let again = "DELETE FROM rl_window WHERE key LIKE '203.0.113.9%'";
    for by in [By::App(&alpha), By::Browser(&alpha), By::Pieces(&alpha)] {
        assert_eq!(view(&test, "alphamark-mine", by).await, said(NO), "{by:?}");
        test.sql(again).await;
    }
    for (n, by) in [
        By::Nobody,
        By::App(&beta),
        By::Browser(&beta),
        By::App("no token"),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(view(&test, "alphamark-mine", by).await, said(YES), "{by:?}");
        assert_eq!(
            view(&test, "alphamark-mine", by).await,
            said(NO),
            "{by:?} again"
        );
        assert_eq!(
            test.rows_of("views own-alphamark-mine").await,
            [format!("views own-alphamark-mine {}", n + 1)]
        );
        test.sql(again).await;
    }
    // Sold, and one that nobody has.
    for id in ["alphamark-sold", "nowhere"] {
        assert_eq!(view(&test, id, By::Nobody).await, said(NO), "{id}");
    }
    test.sql(again).await;

    // A crawler is none, and leaves no mark either.
    let before = test.rows().await;
    let bot =
        "User-Agent: Mozilla/5.0 (compatible; Googlebot/2.1; +http://www.google.com/bot.html)\r\n";
    let path = "/api/listings/own-alphamark-mine/view";
    let crawler = test.ask("POST", path, By::Nobody, bot, "").await;
    assert_eq!((crawler.status, crawler.body.as_str()), (200, NO));
    assert_eq!(test.rows().await, before);

    // About to end: Next answers, and finds no mark of this visitor.
    let answer = test
        .ask(
            "POST",
            "/api/listings/own-alphamark-mine/view",
            By::Ended(&beta),
            PHONE,
            "",
        )
        .await;
    assert_eq!((answer.status, answer.body.as_str()), (200, ""));
    assert_eq!(answer.header("x-accel-redirect"), ["@eno_rs_to_next"]);
    assert_eq!(test.rows().await, before);

    // The limits of Next, by its names: a visitor it has counted, and an address with 200 of an hour behind it.
    let mark =
        "SELECT * FROM public.rl_check('listing-view', '203.0.113.9:own-betamark-mine', 1, 21600)";
    test.sql(mark).await;
    assert_eq!(view(&test, "betamark-mine", By::Nobody).await, said(NO));
    test.sql(again).await;
    test.sql("SELECT public.rl_check('listing-view-ip', '203.0.113.9', 200, 3600) FROM generate_series(1, 199)").await;
    assert_eq!(view(&test, "betamark-mine", By::Nobody).await, said(YES));
    assert_eq!(view(&test, "betamark-saved", By::Nobody).await, said(NO));
    // No limiter, no count.
    test.sql(again).await;
    test.sql(
        "REVOKE EXECUTE ON FUNCTION public.rl_check(text, text, integer, integer) FROM eno_rust",
    )
    .await;
    let blind = view(&test, "betamark-saved", By::Nobody).await;
    test.sql("GRANT EXECUTE ON FUNCTION public.rl_check(text, text, integer, integer) TO eno_rust")
        .await;
    assert_eq!(blind, said(NO));
    assert_eq!(
        test.rows_of("views own-betamark").await,
        [
            "views own-betamark-mine 1",
            "views own-betamark-saved 0",
            "views own-betamark-sold 0"
        ]
    );
    let edited: i64 = sqlx::query_scalar(
        r#"SELECT count(*) FROM "Listing" WHERE id LIKE 'own-%' AND "updatedAt" <> '2026-01-01'"#,
    )
    .fetch_one(&mut test.owner)
    .await
    .expect("edited");
    assert_eq!(edited, 0, "a view is not an edit");
    done(test).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_search_counts_once_a_day_for_a_searcher() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    let log = async |test: &Test, body: &str| {
        let answer = test
            .ask("POST", "/api/search/trending", By::Nobody, "", body)
            .await;
        assert_eq!((answer.status, answer.body.as_str()), (204, ""), "{body}");
    };
    let long = format!(r#"{{"q":"own long{}"}}"#, " ".repeat(70_000));
    let two = r#"{"q":"  Own Sofa "}"#;
    tokio::join!(log(&test, two), log(&test, two), log(&test, two));
    for body in ["", "null", "{", r#"{"q":7}"#, r#"{"q":"o"}"#, &long] {
        log(&test, body).await;
    }
    assert_eq!(test.rows_of("term").await, ["term own sofa 1"]);
    // The start of the address's sha1, as Next writes it: never the address itself.
    assert_eq!(
        test.rows_of("searcher").await,
        ["searcher a7cd483b603362ea own sofa"]
    );
    let foreign = "Origin: https://probe.invalid\r\n";
    let refused = test
        .ask(
            "POST",
            "/api/search/trending",
            By::Nobody,
            foreign,
            r#"{"q":"own chair"}"#,
        )
        .await;
    assert_eq!(refused.status, 403);
    assert_eq!(test.rows_of("term").await.len(), 1);

    // Where the counters are not mounted, a search is not taken and lost: `eno-route.sh on` sees the 405.
    let live = test.address;
    test.address = serve(&test.stand, &[("ENO_RS_COUNT_BEACONS", "")]).await;
    let nobody = test
        .ask("POST", "/api/search/trending", By::Nobody, "", two)
        .await;
    assert_eq!((nobody.status, nobody.header("allow").len()), (405, 0));
    assert_eq!(
        test.ask("PROBE", "/api/search/trending", By::Nobody, "", "")
            .await
            .header("allow"),
        ["GET, HEAD, OPTIONS"]
    );
    test.address = live;
    done(test).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn trending_terms_find_something_and_a_search_names_a_brand() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    for sql in [
        r#"INSERT INTO "Brand" (id, slug, name, normalized, aliases) VALUES ('own-b', 'ownbrand', 'Ownbrand', 'ownbrand', '["ownbrant"]'), ('own-c', 'ownhidden', 'Ownhidden', 'ownhidden', '[]')"#,
        r#"UPDATE "Brand" SET status = 'hidden' WHERE id = 'own-c'"#,
        r#"UPDATE "Listing" SET "brandSlug" = 'ownbrand', model = 'Thing Nine', "searchText" = 'owntrend' WHERE id = 'own-alphamark-mine'"#,
        r#"UPDATE "Listing" SET "brandSlug" = 'ownbrand', model = 'Desk Nine', "searchText" = 'owndesk' WHERE id = 'own-never-shown'"#,
        r#"UPDATE "Listing" SET "searchText" = 'ownfew' WHERE id = 'own-betamark-mine'"#,
        "INSERT INTO search_trend (day, term, count) SELECT (now() AT TIME ZONE 'utc')::date, t, 1000000 FROM unnest(ARRAY['owntrend', 'owndesk', 'ownnothing']) t",
        "INSERT INTO search_trend (day, term, count) VALUES ((now() AT TIME ZONE 'utc')::date, 'ownfew', 2)",
    ] {
        test.sql(sql).await;
    }
    let trending = async |test: &Test| {
        test.ask("GET", "/api/search/trending", By::Nobody, "", "")
            .await
    };
    // What was read is kept for the whole process, what failed is not. So both rights are away first, and come back one after the other.
    let terms = "EXECUTE ON FUNCTION public.trend_top(integer, integer, integer)";
    let shelf = r#"SELECT (description) ON "Category""#;
    test.sql(&format!("REVOKE {terms} FROM eno_rust")).await;
    test.sql(&format!("REVOKE {shelf} FROM eno_rust")).await;
    let neither = trending(&test).await;
    assert_eq!(
        said(r#"{"trending":[],"categories":[]}"#),
        (neither.status, neither.body)
    );
    test.sql(&format!("GRANT {terms} TO eno_rust")).await;
    let one = trending(&test).await.body;
    assert!(
        one.contains(r#""owntrend""#) && one.ends_with(r#""categories":[]}"#),
        "{one}"
    );
    test.sql(&format!("GRANT {shelf} TO eno_rust")).await;
    let answer = trending(&test).await;
    assert_eq!(
        answer.header("cache-control"),
        ["public, s-maxage=300, stale-while-revalidate=600"]
    );
    let body: serde_json::Value = serde_json::from_str(&answer.body).expect("json");
    // A desk's listing and nothing at all are no find, and two searches are no trend.
    assert_eq!(body["trending"][0], "owntrend", "{body}");
    for absent in ["owndesk", "ownnothing", "ownfew"] {
        assert!(!answer.body.contains(absent), "{absent}: {body}");
    }
    let first = body["categories"][0].as_object().expect("a category");
    assert_eq!(first.keys().collect::<Vec<_>>(), ["slug", "name", "nameVi"]);

    let named = async |test: &Test, q: &str| {
        let answer = test
            .ask(
                "GET",
                &format!("/api/search/resolve?q={q}"),
                By::Nobody,
                "",
                "",
            )
            .await;
        (answer.status, answer.body)
    };
    let brand = r#"{"brand":"ownbrand","model":null,"category":"electronics"}"#;
    let model = r#"{"brand":"ownbrand","model":"Thing Nine","category":"electronics"}"#;
    let nothing = r#"{"brand":null}"#;
    for (q, body) in [
        ("Ownbrand", brand),
        ("ownbrant", brand),
        ("ownbrend", brand),
        ("ownbrand+thing", model),
        ("thing+nine", model),
        ("desk+nine", nothing),
        ("ownhidden", nothing),
        ("one+two+three+four+five+six", nothing),
        ("o", nothing),
    ] {
        assert_eq!(named(&test, q).await, said(body), "{q}");
    }
    // Two of these cost no turn: a sentence and a single letter. The limit is Next's, by its name.
    let used: i64 = sqlx::query_scalar("SELECT coalesce(sum(count), 0)::bigint FROM rl_window WHERE name = 'search-resolve' AND key = '203.0.113.9'")
        .fetch_one(&mut test.owner)
        .await
        .expect("used");
    assert_eq!(used, 7);
    test.sql("SELECT public.rl_check('search-resolve', '203.0.113.9', 120, 60) FROM generate_series(1, 200)").await;
    assert_eq!(named(&test, "Ownbrand").await, said(nothing));
    test.sql("DELETE FROM rl_window WHERE key LIKE '203.0.113.9%'")
        .await;

    let whole = named(&test, "ownbrant").await;
    test.sql(r#"REVOKE SELECT (aliases) ON "Brand" FROM eno_rust"#)
        .await;
    let without = named(&test, "ownbrant").await;
    test.sql(r#"GRANT SELECT (aliases) ON "Brand" TO eno_rust"#)
        .await;
    assert_eq!(without.0, 500, "{without:?}");
    assert_eq!(named(&test, "ownbrant").await, whole);
    for (function, path, body) in [
        (
            "count_listing_view(text, uuid)",
            "/api/listings/own-betamark-mine/view",
            "",
        ),
        (
            "trend_log(text, text)",
            "/api/search/trending",
            r#"{"q":"own lamp"}"#,
        ),
    ] {
        test.sql(&format!(
            "REVOKE EXECUTE ON FUNCTION public.{function} FROM eno_rust"
        ))
        .await;
        let answer = test.ask("POST", path, By::Nobody, PHONE, body).await;
        test.sql(&format!(
            "GRANT EXECUTE ON FUNCTION public.{function} TO eno_rust"
        ))
        .await;
        // A search is never refused because it was not counted.
        assert_eq!(
            answer.status,
            if path.ends_with("view") { 500 } else { 204 },
            "{function}"
        );
    }
    assert_eq!(
        test.rows_of("views own-betamark-mine").await,
        ["views own-betamark-mine 0"]
    );
    assert!(test.rows_of("term own lamp").await.is_empty());
    done(test).await;
}

/// Past the service, with its own login.
#[tokio::test(flavor = "multi_thread")]
async fn the_login_itself_adds_one_view_and_no_more() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    let mut db = PgConnection::connect(&common::url("eno_rust"))
        .await
        .expect("login");
    for closed in [
        r#"UPDATE "Listing" SET views = 1000"#,
        r#"UPDATE "Listing" SET title = 'x'"#,
        r#"UPDATE "Brand" SET aliases = '[]'"#,
        "SELECT * FROM search_trend",
        "SELECT * FROM search_trend_seen",
        "UPDATE search_trend SET count = 9",
    ] {
        let refused = db.execute(closed).await.expect_err(closed);
        let code = refused.as_database_error().and_then(|e| e.code());
        assert_eq!(code.as_deref(), Some("42501"), "{closed}");
    }
    test.sql(r#"UPDATE "Listing" SET verified = false WHERE id = 'own-betamark-saved'"#)
        .await;
    for (id, viewer, counted) in [
        ("own-alphamark-mine", "NULL".to_owned(), true),
        ("own-alphamark-mine", format!("'{BETA}'"), true),
        ("own-alphamark-mine", format!("'{ALPHA}'"), false),
        ("own-alphamark-sold", "NULL".to_owned(), false),
        // Active, and not shown.
        ("own-betamark-saved", "NULL".to_owned(), false),
        ("own-nowhere", "NULL".to_owned(), false),
    ] {
        let sql = format!("SELECT public.count_listing_view('{id}', {viewer})");
        let moved: bool = sqlx::query_scalar(AssertSqlSafe(sql))
            .fetch_one(&mut db)
            .await
            .expect("view");
        assert_eq!(moved, counted, "{id} {viewer}");
    }
    assert_eq!(
        test.rows_of("views own-alphamark-mine").await,
        ["views own-alphamark-mine 2"]
    );
    for role in ["anon", "authenticated", "service_role", "public"] {
        let sql = format!(
            "SELECT has_function_privilege('{role}', 'public.count_listing_view(text, uuid)', 'EXECUTE')"
        );
        let may: bool = sqlx::query_scalar(AssertSqlSafe(sql))
            .fetch_one(&mut test.owner)
            .await
            .expect("may");
        assert!(!may, "{role}");
    }
    done(test).await;
}
