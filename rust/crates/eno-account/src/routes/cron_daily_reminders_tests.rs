//! Expected values from `oracle/route.ts`: the TypeScript route on a throwaway database, with the push and the passes replaced by the
//! stand-ins below; from `oracle/real.ts` the route with its real passes.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Mutex;

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::handler::Handler;
use axum::http::{Method, header};
use axum::routing::any_service;
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};

use super::*;

const CASES: &str = concat!(
    include_str!("../../tests/fixtures/area-cron-daily-reminders-1-route-0.jsonl"),
    include_str!("../../tests/fixtures/area-cron-daily-reminders-1-route-1.jsonl"),
);
const GATE: &str = include_str!("../../tests/fixtures/area-cron-daily-reminders-1-gate-0.jsonl");

/// The fixtures with their long words written out.
fn written_out(cases: &str) -> String {
    let words = include_str!("../../tests/fixtures/area-cron-daily-reminders-1-words.json");
    let words: Vec<(String, String)> = serde_json::from_str(words).unwrap();
    words.iter().fold(cases.to_owned(), |cases, (short, long)| {
        let long = serde_json::to_string(long).unwrap();
        cases.replace(short, &long[1..long.len() - 1])
    })
}

/// `DUMP` of `oracle/route.ts`.
const DUMP: &str = r#"SELECT coalesce(string_agg(x, E'\n' ORDER BY x COLLATE "C"), '') AS x FROM (SELECT row_to_json(n)::text AS x FROM (SELECT "recipientId", type, title, body, "actorName", "conversationId", "listingId", url, read FROM "Notification") n) y"#;

/// The stand-ins of `oracle/preload.ts`.
#[derive(Default)]
struct Fake {
    fail: Vec<String>,
    /// These end in a panic instead of an error.
    panics: bool,
    push: Value,
    passes: Mutex<Vec<&'static str>>,
    pushes: Mutex<Vec<(String, Value)>>,
    /// Stops the service when this pass runs.
    stop_at: Option<(&'static str, Db)>,
}

impl Fake {
    fn pass<T>(&self, name: &'static str, answer: T) -> Done<T> {
        self.passes.lock().unwrap().push(name);
        if let Some((at, db)) = &self.stop_at
            && *at == name
        {
            db.stop_jobs();
        }
        if self.fail.iter().any(|fail| fail == name) {
            assert!(!self.panics, "a pass that panics");
            return Err(Error::Other("fails".into()));
        }
        Ok(answer)
    }
}

fn plain(text: PushText) -> String {
    match text {
        PushText::Plain(text) => text,
        PushText::Pair { .. } => panic!("two languages"),
    }
}

impl Work for Fake {
    async fn push(&self, to: Uuid, input: PushInput) -> Done<u32> {
        assert_eq!((input.badge, input.silent, input.ring), (None, None, None));
        let said = json!({
            "title": plain(input.title), "body": input.body.map(plain), "url": input.url, "tag": input.tag,
        });
        self.pushes.lock().unwrap().push((to.to_string(), said));
        match self.push[to.to_string()].as_i64().unwrap_or_default() {
            -1 => Err(Error::Other("fails".into())),
            sent => Ok(u32::try_from(sent).unwrap()),
        }
    }

    async fn teacher_check_ins(&self) -> Done<Told> {
        self.pass(
            "teachers",
            Told {
                notified: 1,
                pushed: 2,
            },
        )
    }

    async fn deal_request_reminders(&self) -> Done<Reminded> {
        self.pass(
            "deals",
            Reminded {
                reminded: 3,
                pushed: 4,
            },
        )
    }

    async fn apply_by_notices(&self) -> Done<ApplyBy> {
        self.pass(
            "applyBy",
            ApplyBy {
                notified: 5,
                due: 6,
            },
        )
    }

    async fn response_rates(&self) -> Done<u64> {
        self.pass("rates", 7)
    }

    async fn trust(&self) -> Done<Trust> {
        self.pass(
            "trust",
            Trust {
                recomputed: 8,
                scanned: 9,
            },
        )
    }

    async fn expire_job_posts(&self) -> Done<usize> {
        self.pass("expiry", 3)
    }

    async fn rerank(&self) -> Done<u64> {
        self.pass("ranks", 11)
    }

    async fn daily_stats(&self) -> Done<u64> {
        self.pass("stats", 12)
    }

    async fn dispute_windows(&self) -> Done<u32> {
        self.pass("disputes", 13)
    }
}

async fn body_of(response: Response) -> String {
    let body = to_bytes(response.into_body(), 100_000).await.unwrap();
    String::from_utf8(body.to_vec()).unwrap()
}

/// The text itself, or its SHA-256 where the recording has only that. Postgres makes the hash: this crate has no use for one.
async fn same(seed: &mut PgConnection, step: &Value, key: &str, got: &str, name: &str) {
    if let Some(expected) = step[key].as_str() {
        assert_eq!(got, expected, "{name}, {key}");
        return;
    }
    let sha: String = sqlx::query_scalar("SELECT encode(sha256(convert_to($1, 'UTF8')), 'hex')")
        .bind(got)
        .fetch_one(seed)
        .await
        .unwrap();
    let first: String = got.chars().take(400).collect();
    assert_eq!(sha, step[format!("{key}Sha")], "{name}, {key}: {first}");
}

/// Both tests with a database empty the same one.
static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn throwaway() -> String {
    let url = std::env::var("ENO_FLEET_DB_URL").expect("ENO_FLEET_DB_URL");
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the fleet's database"
    );
    url
}

/// The whole route with [`Site`], the real push (no push keys: nothing is delivered) and the real passes. No job post is away in it: the
/// re-index and the partner's event would leave this computer.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_real_passes_leave_what_typescript_leaves() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let url = throwaway();
    let mut seed = PgConnection::connect(&url).await.unwrap();
    let recorded = include_str!("../../tests/fixtures/area-cron-daily-reminders-1-real.json");
    let recorded: Value = serde_json::from_str(recorded).unwrap();
    for sql in recorded["sql"].as_array().unwrap() {
        let sql = sqlx::AssertSqlSafe(sql.as_str().unwrap().to_owned());
        sqlx::raw_sql(sql).execute(&mut seed).await.unwrap();
    }
    let env = [
        ("CRON_SECRET", "word"),
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("HIDDEN_DESK_OWNER_EMAILS", "desk@example.test"),
    ];
    let env = env.map(|(name, value)| (name.to_owned(), value.to_owned()));
    let cx = Cx {
        db: Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap(),
        config: Arc::new(Config::new(env)),
        ..cx(None)
    };
    for (night, run) in recorded["runs"].as_array().unwrap().iter().enumerate() {
        let (status, body) = ask(&cx, Method::GET, "", Some(b"Bearer word")).await;
        assert_eq!(status, 200, "{body}");
        let got: Value = serde_json::from_str(&body).unwrap();
        let expected: Value = serde_json::from_str(run["body"].as_str().unwrap()).unwrap();
        assert_eq!(got, expected, "night {night}");
        let left = sqlx::AssertSqlSafe(recorded["left"].as_str().unwrap().to_owned());
        let left: String = sqlx::query_scalar(left).fetch_one(&mut seed).await.unwrap();
        let left: Value = serde_json::from_str(&left).unwrap();
        assert_eq!(left, run["left"], "night {night}");
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn runs_as_typescript() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let url = throwaway();
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    // The pool takes prepared statements only.
    let mut seed = PgConnection::connect(&url).await.unwrap();
    let base = include_str!("../../tests/fixtures/area-cron-daily-reminders-1-base.sql");
    // `CRON_DAILY_REMINDERS_FULL=<folder>` takes the unpacked full recording.
    let cases = match std::env::var("CRON_DAILY_REMINDERS_FULL") {
        Ok(folder) => {
            written_out(&std::fs::read_to_string(format!("{folder}/route.jsonl")).unwrap())
        }
        Err(_) => written_out(CASES),
    };
    let mut steps = 0;
    for line in cases.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let name = case["name"].as_str().unwrap();
        let now = DbTime::from_millis(case["now"].as_i64().unwrap()).unwrap();
        sqlx::raw_sql(base).execute(&mut seed).await.unwrap();
        let mut before: Vec<&Value> = case["sql"].as_array().unwrap().iter().collect();
        for (at, step) in case["steps"].as_array().unwrap().iter().enumerate() {
            before.extend(step["sql"].as_array().unwrap());
            for sql in before.drain(..) {
                let sql = sqlx::AssertSqlSafe(sql.as_str().unwrap().to_owned());
                sqlx::raw_sql(sql).execute(&mut seed).await.expect(name);
            }
            // A renamed table: the prepared statements of the pool would still find it.
            let db = if name.ends_with("fails") {
                Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap()
            } else {
                db.clone()
            };
            let name = format!("{name}, step {at}");
            let work = Arc::new(Fake {
                fail: serde_json::from_value(step["fail"].clone()).unwrap(),
                panics: steps % 2 == 1,
                push: step["push"].clone(),
                ..Fake::default()
            });
            let started = DbTime::now();
            let response = answer(db, work.clone(), now).await;
            let status = u64::from(response.status().as_u16());
            assert_eq!(status, step["status"].as_u64().unwrap(), "{name}");
            let body = body_of(response).await;
            assert_eq!(body, step["body"].as_str().unwrap(), "{name}");
            assert_eq!(
                json!(*work.passes.lock().unwrap()),
                step["passes"],
                "{name}"
            );
            let mut pushes = work.pushes.lock().unwrap().clone();
            pushes.sort_by(|a, b| a.0.cmp(&b.0));
            let pushes = json!(pushes).to_string();
            same(&mut seed, step, "pushes", &pushes, &name).await;
            let dump: Result<String, _> = sqlx::query_scalar(DUMP).fetch_one(&mut seed).await;
            same(&mut seed, step, "dump", &dump.unwrap_or_default(), &name).await;
            if at == 0 && status == 200 {
                // The process's clock in UTC, not the pretended one.
                let new: i64 = sqlx::query_scalar(
                    r#"SELECT count(*) FROM "Notification" WHERE "createdAt" >= $1"#,
                )
                .bind(started)
                .fetch_one(&mut seed)
                .await
                .unwrap();
                let written = i64::try_from(work.pushes.lock().unwrap().len()).unwrap();
                assert_eq!(new, written, "{name}");
            }
            steps += 1;
        }
    }
    assert!(steps > 40, "{steps}");

    // A stop ends the run before the next pass.
    let work = Arc::new(Fake {
        stop_at: Some(("rates", db.clone())),
        ..Fake::default()
    });
    let response = answer(db, work.clone(), DbTime::now()).await;
    assert_eq!(response.status().as_u16(), 500);
    assert_eq!(body_of(response).await, r#"{"error":"internal_error"}"#);
    let passes = work.passes.lock().unwrap().clone();
    assert_eq!(passes, ["teachers", "deals", "applyBy", "rates"]);
}

/// A service whose database is not there: a request with the secret ends in the 500.
fn cx(secret: Option<&str>) -> Cx {
    let config = secret.map(|secret| ("CRON_SECRET".to_owned(), secret.to_owned()));
    let url = "postgresql://postgres@127.0.0.1:9/none";
    Cx {
        db: Db::open(&DbConfig::new(url).unwrap().role_check(RoleCheck::Off)).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(config)),
    }
}

async fn ask(cx: &Cx, method: Method, query: &str, header: Option<&[u8]>) -> (u16, String) {
    let uri = format!("{PATH}{query}");
    let mut request = Request::builder().method(method).uri(uri);
    if let Some(value) = header {
        request = request.header(header::AUTHORIZATION, value);
    }
    let service = any_service(routes().with_state(cx.clone()));
    let response = Handler::call(service, request.body(Body::empty()).unwrap(), ()).await;
    let status = response.status().as_u16();
    (status, body_of(response).await)
}

#[tokio::test]
async fn who_may_start_a_run_and_no_dry_one() {
    let mut cases = 0;
    for line in GATE.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let cx = cx(case["secret"].as_str());
        // HTTP drops the space around a header's value before either server sees it.
        let header = case["header"].as_str().map(str::trim);
        // What TypeScript reads as one byte a character.
        let bytes = header.map(|h| h.chars().map(|c| c as u8).collect::<Vec<u8>>());
        let got = ask(
            &cx,
            Method::GET,
            case["query"].as_str().unwrap_or_default(),
            bytes.as_deref(),
        )
        .await;
        // With the secret TypeScript ran the job; here there is no database for it.
        let expected = if case["status"] == 200 {
            (500, r#"{"error":"internal_error"}"#.to_owned())
        } else {
            let status = u16::try_from(case["status"].as_u64().unwrap()).unwrap();
            (status, case["body"].as_str().unwrap().to_owned())
        };
        assert_eq!(got, expected, "{line}");
        cases += 1;
    }
    assert_eq!(cases, 120);
}

#[tokio::test]
async fn only_get_starts_a_run() {
    let cx = cx(Some("word"));
    for (method, status) in [
        (Method::HEAD, 405),
        (Method::OPTIONS, 204),
        (Method::POST, 405),
        (Method::DELETE, 405),
    ] {
        let got = ask(&cx, method.clone(), "", Some(b"Bearer word")).await;
        assert_eq!(got.0, status, "{method}");
    }
}
