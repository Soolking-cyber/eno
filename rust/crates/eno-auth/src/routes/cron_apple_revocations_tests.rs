//! Expected values from the TypeScript route: `oracle/route.ts` with a stand-in for its library, `oracle/db.ts` with the real one on a
//! throwaway database.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::cast_precision_loss,
    reason = "test code"
)]

use std::{borrow::Cow, error::Error as StdError, fmt, sync::Mutex};

use axum::{
    body::{Body, to_bytes},
    extract::Request,
    http::{Method, header},
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::{Fetch, HangUp};
use sqlx::error::{DatabaseError, ErrorKind};
use tower::ServiceExt;
use uuid::Uuid;

use super::*;
use crate::apple_siwa::tests::{Bench, Seals, logged, private_key, seals};

const GATE: &str = "area-cron-apple-revocations-1-gate.jsonl";
const RUNS: &str = "area-cron-apple-revocations-1-runs.jsonl";
const NIGHTS: &str = "area-cron-apple-revocations-1-db.json";
/// Nothing listens here.
const NOWHERE: &str = "http://127.0.0.1:9";
const WEB: &str = "vn.eno.web";
const APP: &str = "vn.eno.app";

/// `ENO_APPLE_CASES`: the folder of a full recording.
fn fixture(name: &str) -> String {
    let home = std::env::var("ENO_APPLE_CASES")
        .unwrap_or_else(|_| concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures").to_owned());
    let text = std::fs::read_to_string(format!("{home}/{name}")).unwrap();
    text.replace('@', "00000000-0000-4000-8000-0000000000")
}

fn list(v: &Value) -> &[Value] {
    v.as_array().unwrap()
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap()
}

/// Status and body, with `NOW` for a `checkedAt` of the last seconds, as the recordings have it.
async fn told(answer: Response) -> (u16, String) {
    let status = answer.status().as_u16();
    let body = to_bytes(answer.into_body(), 10_000).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    let Some((before, after)) = body.split_once(r#""checkedAt":""#) else {
        return (status, body);
    };
    let (at, rest) = after.split_once('"').unwrap();
    let age = DbTime::now().millis() as f64 - js_compat::date::parse(at).unwrap();
    assert!(age.abs() < 5000.0 && at.len() == 24, "{at}");
    (status, format!(r#"{before}"checkedAt":"NOW"{rest}"#))
}

async fn answer_of(result: Result<Response, ApiError>) -> (u16, String) {
    told(result.unwrap_or_else(IntoResponse::into_response)).await
}

// ── Who may start it ──

/// A service whose database is not there and that has no client at Apple.
fn cx(secret: Option<&str>) -> Cx {
    let config = DbConfig::new("postgresql://postgres@127.0.0.1:9/none").unwrap();
    let secret = secret.map(|secret| ("CRON_SECRET".to_owned(), secret.to_owned()));
    Cx {
        db: Db::open(&config.role_check(RoleCheck::Off)).unwrap(),
        fetch: Fetch::inside(HangUp::Fails, &[NOWHERE]).unwrap(),
        bridge: Bridge::new(NOWHERE, &"b".repeat(40)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(secret)),
    }
}

async fn ask(cx: Cx, method: Method, query: &str, authorization: Option<&str>) -> (u16, String) {
    let mut request = Request::builder()
        .method(method)
        .uri(format!("{PATH}{query}"));
    if let Some(value) = authorization {
        // HTTP drops the space around a header's value before either server sees it.
        request = request.header(header::AUTHORIZATION, value.trim_matches(' '));
    }
    let request = request.body(Body::empty()).unwrap();
    told(routes().with_state(cx).oneshot(request).await.unwrap()).await
}

#[tokio::test]
async fn only_the_timer_starts_a_run() {
    let (mut refused, mut ran) = (0, 0);
    for case in fixture(GATE).lines() {
        let case: Value = serde_json::from_str(case).unwrap();
        let query = case[5].as_str().unwrap_or_default();
        logged();
        let got = ask(cx(case[0].as_str()), Method::GET, query, case[1].as_str()).await;
        if case[2] == 200 {
            // It ran, and failed on its first question without an answer.
            assert_eq!(got, (500, r#"{"error":"internal_error"}"#.into()), "{case}");
            let context = json!({ "op": "route.unhandled", "path": PATH, "method": "GET" });
            assert_eq!(logged(), [json!(["error", context])]);
            ran += 1;
        } else {
            assert_eq!(
                (json!(got.0), got.1.as_str()),
                (case[2].clone(), text(&case[3])),
                "{case}"
            );
            assert!(logged().is_empty());
            refused += 1;
        }
    }
    assert_eq!((refused, ran), (187, 17));
}

#[tokio::test]
async fn only_get_starts_a_run() {
    for (method, status) in [
        (Method::HEAD, 405),
        (Method::OPTIONS, 204),
        (Method::POST, 405),
        (Method::PUT, 405),
        (Method::PATCH, 405),
        (Method::DELETE, 405),
    ] {
        logged();
        let got = ask(cx(Some("word")), method.clone(), "", Some("Bearer word")).await;
        assert_eq!(got, (status, String::new()), "{method}");
        assert!(logged().is_empty());
    }
}

// ── The run, with every call answered by the recording ──

/// What Postgres says, with this SQLSTATE.
#[derive(Debug)]
struct Said(String);

impl fmt::Display for Said {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("x")
    }
}

impl StdError for Said {}

impl DatabaseError for Said {
    fn message(&self) -> &'static str {
        "x"
    }

    fn code(&self) -> Option<Cow<'_, str>> {
        Some(Cow::Borrowed(&self.0))
    }

    fn as_error(&self) -> &(dyn StdError + Send + Sync + 'static) {
        self
    }

    fn as_error_mut(&mut self) -> &mut (dyn StdError + Send + Sync + 'static) {
        self
    }

    fn into_error(self: Box<Self>) -> Box<dyn StdError + Send + Sync + 'static> {
        self
    }

    fn kind(&self) -> ErrorKind {
        ErrorKind::Other
    }
}

fn ok(v: &Value) -> Result<&Value, DbError> {
    match v.get("throws") {
        None => Ok(v),
        Some(Value::String(code)) => {
            Err(sqlx::Error::Database(Box::new(Said(code.clone()))).into())
        }
        Some(_) => Err(sqlx::Error::PoolTimedOut.into()),
    }
}

#[derive(Default)]
struct Seen {
    calls: Vec<Value>,
    clock: Duration,
    settled: usize,
}

/// `USUAL` of `oracle/route.ts` with what a case changes.
struct Script {
    given: Value,
    start: Instant,
    seen: Arc<Mutex<Seen>>,
    /// The service is told to stop after so many settles.
    stop_after: usize,
}

impl Script {
    fn new(case: &Value) -> Self {
        let mut given = json!({
            "ids": [WEB, APP], "probes": ["ok", "ok"], "table": true, "orphans": [0, 0], "oldest": null, "stale": [], "due": [],
            "tables": { "flowState": "readable", "identities": "readable", "users": "readable" },
            "settles": [[[WEB, "revoked"]]], "time": [],
        });
        for (name, value) in case.as_object().unwrap() {
            given[name] = value.clone();
        }
        Self {
            given,
            start: Instant::now(),
            seen: Arc::default(),
            stop_after: usize::MAX,
        }
    }

    /// The clock moves by `time[n]` in the n-th call, whose number it answers.
    fn said(&self, call: Value) -> usize {
        let mut seen = self.seen.lock().unwrap();
        let number = seen.calls.len();
        let time = self.given["time"][number].as_u64().unwrap_or(0);
        seen.clock += Duration::from_millis(time);
        seen.calls.push(call);
        number
    }

    fn id(&self, which: usize) -> Option<&str> {
        self.given["ids"][which].as_str()
    }
}

fn user(v: &Value) -> Uuid {
    Uuid::from_u128(0x0000_0000_0000_4000_8000_0000_0000_0000 + u128::from(v.as_u64().unwrap()))
}

fn attempts(v: &Value) -> i16 {
    i16::try_from(v.as_i64().unwrap()).unwrap()
}

fn known(word: &str) -> &'static str {
    let words = ["network", "server", "undecryptable", "invalid_client"];
    words.into_iter().find(|known| *known == word).unwrap()
}

fn outcome(v: &Value) -> SettleOutcome {
    let outcome = match text(&v[1]) {
        "revoked" => Settled::Revoked,
        "manual" => Settled::Manual,
        "dropped" => Settled::Dropped,
        "deferred" => Settled::Deferred,
        "skipped" => Settled::Skipped,
        "retried" => Settled::Retried {
            error: known(text(&v[2])),
        },
        "gave_up" => Settled::GaveUp {
            error: known(text(&v[2])),
            attempts: attempts(&v[3]).into(),
        },
        other => panic!("{other}"),
    };
    SettleOutcome {
        client_id: text(&v[0]).to_owned(),
        outcome,
    }
}

impl Outside for Script {
    fn now(&self) -> Instant {
        self.start + self.seen.lock().unwrap().clock
    }

    fn is_stopping(&self) -> bool {
        self.seen.lock().unwrap().settled >= self.stop_after
    }

    fn services_id(&self) -> Option<&str> {
        self.id(0)
    }

    fn bundle_id(&self) -> Option<&str> {
        self.id(1)
    }

    async fn probe(&self, client: Option<&str>) -> Result<ProbeResult, UnfitKey> {
        let number = self.said(json!(["probe", client]));
        Ok(match text(&self.given["probes"][number]) {
            "throws" => return Err(UnfitKey),
            "ok" => ProbeResult::Ok,
            "invalid_client" => ProbeResult::InvalidClient,
            "unconfigured" => ProbeResult::Unconfigured,
            "unreachable" => ProbeResult::Unreachable,
            "unexpected" => ProbeResult::Unexpected,
            other => panic!("{other}"),
        })
    }

    async fn auth_tables(&self) -> AuthTablesProbe {
        self.said(json!(["tables"]));
        let tables = &self.given["tables"];
        let read = |name: &str| match text(&tables[name]) {
            "readable" => AuthTableRead::Readable,
            _ => AuthTableRead::Unreadable,
        };
        AuthTablesProbe {
            flow_state: read("flowState"),
            identities: read("identities"),
            users: read("users"),
            error: tables["error"].as_str().map(str::to_owned),
        }
    }

    async fn table_present(&self) -> Result<bool, DbError> {
        self.said(json!(["present"]));
        Ok(*ok(&self.given["table"])? == true)
    }

    async fn queue_orphans(&self, limit: i64, deadline: Instant) -> Result<Orphans, DbError> {
        let left = deadline.duration_since(self.start).as_millis();
        self.said(json!(["orphans", limit, u64::try_from(left).unwrap()]));
        let found = ok(&self.given["orphans"])?;
        Ok(Orphans {
            candidates: 9,
            queued: found[0].as_u64().unwrap(),
            unconfirmed: usize::try_from(found[1].as_u64().unwrap()).unwrap(),
        })
    }

    async fn oldest_queued_ms(&self) -> Result<Option<f64>, DbError> {
        self.said(json!(["oldest"]));
        Ok(ok(&self.given["oldest"])?.as_f64())
    }

    async fn drop_stale(&self, max_age_ms: i64) -> Vec<Dropped> {
        self.said(json!(["stale", max_age_ms]));
        let rows = list(&self.given["stale"]).iter();
        rows.map(|row| Dropped {
            user_id: user(&row[0]),
            client_id: text(&row[1]).to_owned(),
            attempts: attempts(&row[2]),
        })
        .collect()
    }

    async fn due(&self, limit: i64) -> Result<Vec<AppleTokenRow>, DbError> {
        self.said(json!(["due", limit]));
        let rows = list(ok(&self.given["due"])?).iter();
        let row = |row: &Value| AppleTokenRow {
            user_id: user(&row[0]),
            client_id: text(&row[1]).to_owned(),
            apple_sub: text(&row[2]).to_owned(),
            token_enc: "x".to_owned(),
            queued_at: None,
            attempts: 0,
            last_error: None,
        };
        Ok(rows.map(row).collect())
    }

    async fn settle(
        &self,
        unit: SettleTarget,
        mut opts: SettleOpts,
    ) -> Result<Vec<SettleOutcome>, DbError> {
        // TypeScript hands over a set.
        opts.refused_clients.dedup();
        self.said(json!([
            "settle",
            unit.user_id,
            unit.apple_sub,
            unit.client_ids,
            opts.live_check,
            opts.refused_clients,
            opts.give_up_after_ms,
            opts.deadline.is_some()
        ]));
        // The caller may hang up here.
        tokio::task::yield_now().await;
        let number = {
            let mut seen = self.seen.lock().unwrap();
            seen.settled += 1;
            seen.settled - 1
        };
        let settles = list(&self.given["settles"]);
        let outcomes = list(ok(&settles[number % settles.len()])?).iter();
        Ok(outcomes.map(outcome).collect())
    }
}

#[tokio::test]
async fn a_run_goes_as_in_typescript() {
    let db = cx(None).db;
    let mut runs = 0;
    for case in fixture(RUNS).lines() {
        let case: Value = serde_json::from_str(case).unwrap();
        let script = Script::new(&case[0]);
        let seen = Arc::clone(&script.seen);
        logged();
        let (status, body) = answer_of(to_its_end(&db, script).await).await;
        assert_eq!(
            (json!(status), body.as_str()),
            (case[1].clone(), text(&case[2])),
            "{case}"
        );
        assert_eq!(json!(logged()), case[3], "{case}");
        assert_eq!(json!(seen.lock().unwrap().calls), case[4], "{case}");
        runs += 1;
    }
    assert!(runs > 90);
}

/// Three units of one row each.
fn three_units() -> Script {
    Script::new(&json!({ "due": [[1, WEB, "a"], [2, WEB, "b"], [3, WEB, "c"]] }))
}

#[tokio::test]
async fn a_service_that_stops_starts_no_new_unit() {
    let script = Script {
        stop_after: 1,
        ..three_units()
    };
    let (status, body) = answer_of(to_its_end(&cx(None).db, script).await).await;
    assert_eq!(status, 200);
    assert!(
        body.contains(r#""due":3,"revoked":1,"manual":0,"retried":0,"dropped":0,"deferred":2"#)
    );
}

#[tokio::test]
async fn a_run_ends_when_the_timer_hangs_up() {
    let (db, script) = (cx(None).db, three_units());
    let seen = Arc::clone(&script.seen);
    {
        let run = to_its_end(&db, script);
        tokio::pin!(run);
        while seen.lock().unwrap().settled == 0 {
            tokio::select! {
                biased;
                _ = &mut run => panic!("too early"),
                () = tokio::task::yield_now() => {}
            }
        }
    }
    for _ in 0..100 {
        tokio::task::yield_now().await;
    }
    assert_eq!(seen.lock().unwrap().settled, 3);
}

// ── With a database of its own: ENO_APPLE_REVOCATIONS_DB=$(fleetdb …) ──

/// Within a unit TypeScript names no order for its rows.
fn sorted(mut v: Value) -> Value {
    if let Some(all) = v.as_array_mut() {
        all.sort_by_key(Value::to_string);
    }
    v
}

/// One night with the case's rows, answers and damage: status, body, log, questions to Apple and GoTrue, rows left.
async fn night(bench: &Bench, given: &Value, seals: &Seals<'_>) -> Value {
    let mut given = given.clone();
    for client in [WEB, APP] {
        let answer = &mut given["answers"][format!("probe {client}")];
        if answer.is_null() {
            *answer = json!({ "status": 400, "body": r#"{"error":"invalid_grant"}"# });
        }
    }
    let mend = bench.prepare(&given, seals).await;
    let live = Live {
        db: bench.db.clone(),
        apple: bench.apple.clone(),
    };
    let (status, body) = answer_of(to_its_end(&bench.db, live).await).await;
    if let Some(mend) = mend {
        bench.run(mend).await;
    }
    json!([
        status,
        body,
        sorted(json!(logged())),
        sorted(json!(bench.asked())),
        bench.left().await
    ])
}

fn wanted(case: &Value) -> Value {
    json!([
        case[2],
        case[3],
        sorted(case[4].clone()),
        sorted(case[5].clone()),
        case[6]
    ])
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_night_leaves_what_typescript_leaves() {
    let url = std::env::var("ENO_APPLE_REVOCATIONS_DB").unwrap();
    let web = ("APPLE_SIWA_SERVICES_ID", " vn.eno.web\n");
    let both = Bench::on(&url, &[web, ("APPLE_SIWA_BUNDLE_ID", APP)]).await;
    let web = Bench::on(&url, &[web]).await;
    let none = Bench::on(&url, &[]).await;
    let cases: Value = serde_json::from_str(&fixture(NIGHTS)).unwrap();
    let seals = seals(&cases);
    let mut keyed = 0;
    for case in list(&cases["cases"]) {
        let own;
        let bench = match text(&case[1]["ids"]) {
            // Its own private key, by name or as it stands, which nobody has read yet.
            ids if case[1]["key"].is_string() => {
                let key = private_key(text(&case[1]["key"]));
                let mut more = vec![("APPLE_SIWA_PRIVATE_KEY", key.as_str())];
                if ids == "both" {
                    more.extend([
                        ("APPLE_SIWA_SERVICES_ID", WEB),
                        ("APPLE_SIWA_BUNDLE_ID", APP),
                    ]);
                }
                own = Bench::on(&url, &more).await;
                assert!(logged().is_empty(), "a key is read when it is needed");
                keyed += 1;
                &own
            }
            "both" => &both,
            "web" => &web,
            _ => &none,
        };
        assert_eq!(night(bench, &case[1], &seals).await, wanted(case), "{case}");
    }
    assert!(list(&cases["cases"]).len() > 60 && keyed == 6);

    // The service reads GoTrue's tables through functions: the right to one, or the function itself, can be lost while `postgres` still
    // sees the table. The night must go as when TypeScript cannot see the table.
    for (lost, table) in [
        ("identities_right", "no_identities"),
        ("identities_reader", "no_identities"),
        ("flows_right", "no_flows"),
        ("flows_reader", "no_flows"),
        ("users_right", "no_users"),
        ("users_reader", "no_users"),
    ] {
        let case = list(&cases["cases"]).iter().find(|case| case[0] == table);
        let case = case.unwrap();
        let mut given = case[1].clone();
        given["broken"] = json!(lost);
        assert_eq!(night(&both, &given, &seals).await, wanted(case), "{lost}");
    }
    // A living second account whose token was never kept: nobody asks Apple about the erased one's.
    let case = list(&cases["cases"])
        .iter()
        .find(|case| case[0] == "an identity");
    let mut given = case.unwrap()[1].clone();
    given["broken"] = json!("identities_right");
    let got = night(&both, &given, &seals).await;
    assert_eq!(got[0], 500);
    assert!(text(&got[1]).contains(r#""skipped":"identities_unreadable""#));
    assert_eq!(
        got[3],
        json!([format!("probe {APP}"), format!("probe {WEB}")])
    );
    assert_eq!(list(&got[4]).len(), 2);
}
