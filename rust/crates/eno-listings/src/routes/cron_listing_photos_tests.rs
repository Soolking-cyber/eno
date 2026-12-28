//! Recorded by `w/area-cron-listing-photos-1/oracle/route.ts` and `feed.ts`: the TypeScript route on a throwaway database
//! with stand-ins for the pass and the home rails, and its home feed head.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Mutex;

use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

const ROUTE: [&str; 2] = [
    include_str!("../../tests/fixtures/area-cron-listing-photos-1-route-1.jsonl"),
    include_str!("../../tests/fixtures/area-cron-listing-photos-1-route-2.jsonl"),
];
const FEED: &str = include_str!("../../tests/fixtures/area-cron-listing-photos-1-feed.jsonl");

fn url() -> String {
    let url = std::env::var("ENO_TEST_DB").unwrap_or_default();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "ENO_TEST_DB must be the fleetdb URL"
    );
    url
}

async fn run_sql(db: &mut PgConnection, statements: &[Value]) {
    for statement in statements {
        let statement = statement.as_str().unwrap().to_owned();
        sqlx::query(AssertSqlSafe(statement))
            .execute(&mut *db)
            .await
            .unwrap();
    }
}

/// The seeds are written over a plain connection: the pool refuses a write outside a transaction.
async fn reset(db: &mut PgConnection) {
    sqlx::query(r#"TRUNCATE "Listing", "Seller", "Category", "Profile", kv_store CASCADE"#)
        .execute(&mut *db)
        .await
        .unwrap();
}

/// The stand-in for the pass and the home rails, as the recording's.
#[derive(Default)]
struct Fake {
    script: Value,
    home: Vec<String>,
    passes: Mutex<Vec<String>>,
    /// The service that is told to stop while a pass runs.
    stops: Option<Db>,
}

impl Units for Fake {
    fn home_ids(&self) -> BoxFuture<'_, Vec<String>> {
        std::future::ready(self.home.clone()).boxed()
    }

    fn pass<'a>(
        &'a self,
        id: &'a str,
        options: &'a PhotoPassOptions,
    ) -> BoxFuture<'a, PhotoPassResult> {
        async move {
            self.passes.lock().unwrap().push(id.to_owned());
            if let Some(db) = &self.stops {
                db.stop_jobs();
            }
            let script = &self.script[id];
            if let Some(skip) = script["skip"].as_str() {
                let skip = match skip {
                    "exempt" => Skip::Exempt,
                    "failed" => Skip::Failed,
                    other => panic!("{other}"),
                };
                return PhotoPassResult::Skipped { skip };
            }
            let plan: PhotoPlan =
                serde_json::from_value(script.get("plan").cloned().unwrap_or_else(|| json!({})))
                    .unwrap();
            let dry_run = options.dry_run.unwrap();
            let mut breaker = None;
            if !dry_run && (plan.hold.is_some() || plan.strip.is_some()) {
                if script["trip"]
                    .as_str()
                    .is_some_and(|seller| !options.allow.contains(seller))
                {
                    breaker = Some(Breaker::Storefront);
                } else if let Some(run) = &options.may_write
                    && !run.may_write(id, "", &plan).await.unwrap()
                {
                    breaker = Some(Breaker::Run);
                }
            }
            let mut wrote = Vec::new();
            if !dry_run && breaker.is_none() {
                wrote.extend(plan.hold.map(|_| Wrote::Held));
                wrote.extend(plan.strip.as_ref().map(|_| Wrote::Stripped));
                wrote.extend(plan.release.map(|_| Wrote::Released));
            }
            PhotoPassResult::Done {
                plan,
                dry_run,
                wrote,
                breaker,
                budget: script["budget"].as_bool(),
            }
        }
        .boxed()
    }
}

/// Times near the run, as the recording names them.
fn relative(text: &str) -> String {
    let now = DbTime::now().millis();
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("Z\"") {
        let start = at.checked_sub(23).filter(|s| rest.is_char_boundary(*s));
        let found = start.and_then(|s| Some((s, js_compat::date::parse(&rest[s..=at]).ok()?)));
        match found {
            Some((s, ms)) => {
                let gap = ms as i64 - now;
                let names = [("NOW", 0), ("NOW-5M", -SKEW_MS), ("NOW-24H", -DAY_MS)];
                let name = names.iter().find(|(_, off)| (gap - off).abs() < 60_000);
                out.push_str(&rest[..s]);
                out.push_str(name.map_or(&rest[s..=at], |(name, _)| name));
                out.push('"');
            }
            None => out.push_str(&rest[..at + 2]),
        }
        rest = &rest[at + 2..];
    }
    out.push_str(rest);
    out
}

async fn state(db: &Db) -> Value {
    let rows: Vec<(String, String, i32)> = sqlx::query_as(
        r#"SELECT key, value::text, CASE WHEN expires_at IS NULL THEN 0 ELSE round(extract(epoch FROM expires_at - now()) / 86400) END::int
 FROM kv_store WHERE key LIKE 'listing-photo:%' ORDER BY key COLLATE "C""#,
    )
    .fetch_all(db)
    .await
    .unwrap();
    let rows = rows.into_iter().map(|(key, value, days)| {
        let value: Value = serde_json::from_str(&relative(&value)).unwrap();
        json!([key, value, days])
    });
    Value::Array(rows.collect())
}

/// JavaScript writes 7 and serde 7.0: numbers are compared as numbers.
fn numbers(value: Value) -> Value {
    match value {
        Value::Number(n) => json!(n.as_f64().unwrap()),
        Value::Array(list) => list.into_iter().map(numbers).collect(),
        Value::Object(map) => {
            Value::Object(map.into_iter().map(|(k, v)| (k, numbers(v))).collect())
        }
        other => other,
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_route_answers_and_leaves_what_the_type_script_does() {
    let config = DbConfig::new(&url()).unwrap();
    let db = Db::open(&config.role_check(RoleCheck::Off)).unwrap();
    let mut seeds = PgConnection::connect(&url()).await.unwrap();
    let mut steps = 0;
    let mut differs: Vec<String> = Vec::new();
    for line in ROUTE.iter().flat_map(|file| file.lines()) {
        let scenario: Value = serde_json::from_str(line).unwrap();
        let name = scenario["name"].as_str().unwrap();
        reset(&mut seeds).await;
        run_sql(&mut seeds, scenario["seed"].as_array().unwrap()).await;
        for (at, step) in scenario["steps"].as_array().unwrap().iter().enumerate() {
            let context = format!("{name} step {at} ?{}", step["query"]);
            run_sql(&mut seeds, step["before"].as_array().unwrap()).await;
            let fake = Fake {
                script: step["script"].clone(),
                home: serde_json::from_value(step["home"].clone()).unwrap(),
                ..Fake::default()
            };
            let live = step["live"].as_bool().unwrap();
            let got = match params(step["query"].as_str().unwrap()) {
                None => (400, json!({ "error": "bad_request" }).to_string()),
                Some(p) => match locked(&fake, &db, &p, live).await {
                    Ok((status, answer)) => {
                        (status.as_u16(), serde_json::to_string(&answer).unwrap())
                    }
                    Err(_) => (500, json!({ "error": "internal_error" }).to_string()),
                },
            };
            // The text of the body, so that the order of the keys counts.
            let passes = fake.passes.lock().unwrap().clone();
            let pairs = [
                ("status", json!(got.0), step["status"].clone()),
                ("body", json!(relative(&got.1)), step["body"].clone()),
                ("passes", json!(passes), step["passes"].clone()),
                ("kv", numbers(state(&db).await), numbers(step["kv"].clone())),
            ];
            for (what, ours, theirs) in pairs {
                if ours != theirs {
                    differs.push(format!("{context} {what}\n ours {ours}\n  ts  {theirs}"));
                }
            }
            steps += 1;
        }
    }
    differs.extend(stops(&mut seeds).await);
    differs.extend(feed_head(&db, &mut seeds).await);
    assert!(differs.is_empty(), "{}", differs.join("\n"));
    assert!(steps > 60, "{steps}");
}

/// Run from the test above. A stop during the first batch of four: the run is an error, its lock is gone, its cursor is saved
/// and the next run goes on from there.
async fn stops(seeds: &mut PgConnection) -> Vec<String> {
    let mut differs = Vec::new();
    let budget = ROUTE.iter().flat_map(|file| file.lines());
    let budget = budget.map(|line| serde_json::from_str::<Value>(line).unwrap());
    let budget = budget.into_iter().find(|s| s["name"] == "budget").unwrap();
    // The timer's run after the stop checks the rows of the recent part, and the walk the others.
    for (query, rest) in [
        ("scope=backfill", "EF"),
        ("scope=recent", "EF"),
        ("", "EFABCD"),
    ] {
        reset(seeds).await;
        run_sql(seeds, budget["seed"].as_array().unwrap()).await;
        let fresh = json!([r#"UPDATE "Listing" SET "updatedAt" = now() - interval '1 hour'"#]);
        run_sql(seeds, fresh.as_array().unwrap()).await;
        for (stop, passes) in [(true, "ABCD"), (false, rest)] {
            let config = DbConfig::new(&url()).unwrap().role_check(RoleCheck::Off);
            let db = Db::open(&config).unwrap();
            let fake = Fake {
                stops: stop.then(|| db.clone()),
                ..Fake::default()
            };
            let answer = locked(&fake, &db, &params(query).unwrap(), false).await;
            let answer = answer.map_or_else(|error| error.to_string(), |(s, _)| s.to_string());
            let expected = if stop {
                "cut short by a stop of the service"
            } else {
                "200 OK"
            };
            let kv = state(&db).await.to_string();
            let locks = kv.matches("listing-photo:run:").count();
            let walks = kv.matches("listing-photo:walk:").count();
            let walked = usize::from(query == "scope=backfill" || (query.is_empty() && !stop));
            let got = (
                answer.as_str(),
                fake.passes.lock().unwrap().concat(),
                locks,
                walks,
            );
            if got != (expected, passes.to_owned(), 0, walked) {
                differs.push(format!("?{query} stop={stop}: {got:?}"));
            }
        }
    }
    differs
}

/// Run from the test above: both fill the same database.
async fn feed_head(db: &Db, seeds: &mut PgConnection) -> Vec<String> {
    let mut differs = Vec::new();
    let config = EditionConfig::from_env(|name| {
        (name == "NEXT_PUBLIC_ENO_EDITION").then(|| "marketplace".to_owned())
    })
    .unwrap();
    for (round, line) in FEED.lines().enumerate() {
        let case: Value = serde_json::from_str(line).unwrap();
        reset(seeds).await;
        run_sql(seeds, case["seed"].as_array().unwrap()).await;
        let scope = EditionScope::new(db.clone(), &config);
        let got = feed_head_ids(db, &scope).await.unwrap();
        if json!(got) != case["ids"] {
            differs.push(format!("feed round {round}: {got:?} ts {}", case["ids"]));
        }
    }
    differs
}

#[test]
fn a_stop_names_the_storefronts_held_in_mass() {
    let said = |tripped: &[&str], capped| {
        let tripped = tripped.iter().map(|id| (*id).to_owned()).collect();
        cut_short(&tripped, capped).to_string()
    };
    let plain = "cut short by a stop of the service";
    assert_eq!(said(&[], false), plain);
    assert_eq!(
        said(&["s1", "s2"], true),
        format!("{plain}; mass hold at s1, s2; the run's cap on holds was reached")
    );
}

#[test]
fn outcomes_and_picture_counts() {
    assert_eq!(image_count(r#"["a",{"b":[1]},3]"#), 3);
    assert_eq!(image_count("[1e999]"), 1);
    assert_eq!(image_count(r#"{"a":1}"#), 0);
    assert_eq!(image_count("\u{feff}[1]"), 0);
    let held = PhotoPassResult::Done {
        plan: PhotoPlan {
            hold: Some(true),
            ..PhotoPlan::default()
        },
        dry_run: false,
        wrote: Vec::new(),
        breaker: None,
        budget: None,
    };
    assert_eq!(outcomes_of(&held), ["not_written"]);
}

/// Nobody listens on the address: a run that gets as far as the lock is a 500.
fn nowhere() -> Cx {
    cx("postgresql://postgres@127.0.0.1:1/none")
}

fn cx(database: &str) -> Cx {
    let config = DbConfig::new(database).unwrap();
    let config = config.role_check(RoleCheck::Off);
    let settings = [
        ("CRON_SECRET", "s"),
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
    ];
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(
            settings.map(|(k, v)| (k.to_owned(), v.to_owned())),
        )),
    }
}

async fn ask(cx: &Cx, header: Option<&str>, query: &str) -> (StatusCode, String) {
    let mut headers = HeaderMap::new();
    if let Some(header) = header {
        headers.insert("authorization", header.parse().unwrap());
    }
    let query = RawQuery(Some(query.to_owned()));
    let answer = get(
        State(cx.clone()),
        Extension(Scope::default()),
        query,
        headers,
    )
    .await
    .into_response();
    let status = answer.status();
    let body = axum::body::to_bytes(answer.into_body(), 10_000).await;
    (status, String::from_utf8(body.unwrap().to_vec()).unwrap())
}

/// Beside the recorded requests, which need a database.
#[test]
fn a_second_question_mark_is_part_of_the_first_name() {
    for query in ["?dry=0", "?dry=1"] {
        assert_eq!(params(query), None, "{query}");
    }
    for query in ["?limit=0", "?scope=junk", "?allow=a.b"] {
        assert_eq!(params(query), params(""), "{query}");
    }
}

/// The line goes to the stderr of the process, so the test starts itself again and reads it there.
#[tokio::test]
async fn an_error_is_logged_when_the_caller_has_left() {
    const NAME: &str =
        "routes::cron_listing_photos::tests::an_error_is_logged_when_the_caller_has_left";
    const CHILD: &str = "ENO_CRON_CALLER_LEFT";
    if std::env::var_os(CHILD).is_none() {
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([NAME, "--exact"])
            .env(CHILD, "1")
            .output()
            .unwrap();
        let (said, log) = (
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr),
        );
        assert!(said.contains("1 passed"), "{said}{log}");
        assert_eq!(log.matches("route.unhandled").count(), 1, "{log}");
        return;
    }
    // A database that takes the call and breaks it off once the caller has left.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let (left, gone) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        let call = listener.accept();
        let _ = gone.recv();
        drop(call);
    });
    let cx = cx(&format!("postgresql://postgres@{address}/none"));
    let call = ask(&cx, Some("Bearer s"), "");
    let answer = tokio::time::timeout(Duration::from_millis(300), call).await;
    assert!(answer.is_err());
    left.send(()).unwrap();
    assert!(cx.db.shutdown(Duration::from_secs(20)).await);
}

#[tokio::test]
async fn the_secret_is_asked_first_then_the_query() {
    let forbidden = (StatusCode::UNAUTHORIZED, r#"{"error":"forbidden"}"#);
    for header in [None, Some("bearer s"), Some("Bearer t"), Some("Bearer ss")] {
        let (status, body) = ask(&nowhere(), header, "limit=x").await;
        assert_eq!((status, body.as_str()), forbidden, "{header:?}");
    }
    let (status, body) = ask(&nowhere(), Some("Bearer s"), "limit=x").await;
    assert_eq!(
        (status, body.as_str()),
        (StatusCode::BAD_REQUEST, r#"{"error":"bad_request"}"#)
    );
    let (status, body) = ask(&nowhere(), Some("Bearer s"), "").await;
    assert_eq!(
        (status, body.as_str()),
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            r#"{"error":"internal_error"}"#
        )
    );
    // The routes build.
    let _ = routes();
}
