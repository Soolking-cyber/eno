//! Expected values from `oracle/route.ts`: the TypeScript route, first with a stand-in for the sweep, then with the real sweep on a
//! throwaway database.
#![allow(clippy::unwrap_used, clippy::panic)]

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::handler::Handler;
use axum::http::{Method, header};
use axum::response::Response;
use axum::routing::any_service;
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::sqlx::{self, AssertSqlSafe, Connection, PgConnection};
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use serde_json::json;

use super::*;

const GATE: &str = include_str!("../../tests/fixtures/area-cron-calls-sweep-1-gate.jsonl");
const RUNS: &str = include_str!("../../tests/fixtures/area-cron-calls-sweep-1-db.jsonl");

/// A test and all its tasks run on one thread, so each test has its own.
pub(super) mod stand_ins {
    use std::cell::RefCell;

    use eno_base::calls_types::CallEndReason;

    use super::*;
    use crate::server_config::{CallsConfig, RelayProvider};
    use crate::server_session::EndedCallRow;

    #[derive(Default)]
    pub(crate) struct World {
        /// What the read finds: the word of the mode and `readOk`.
        pub switch: (String, bool),
        forgotten: bool,
        /// How long the work after a call takes.
        pub slow: Duration,
        now: usize,
        pub most: usize,
        pub owed: Vec<Value>,
    }

    thread_local! {
        static WORLD: RefCell<World> = RefCell::default();
    }

    pub(crate) fn world<T>(look: impl FnOnce(&mut World) -> T) -> T {
        WORLD.with_borrow_mut(look)
    }

    pub(crate) fn reset_calls_config_cache() {
        world(|world| world.forgotten = true);
    }

    pub(crate) async fn read_calls_config(_: &Db) -> Arc<CallsConfig> {
        let (mode, read_ok) = world(|world| {
            assert!(std::mem::take(&mut world.forgotten), "a cached switch");
            world.switch.clone()
        });
        Arc::new(CallsConfig {
            mode: match mode.as_str() {
                "off" => CallsMode::Off,
                "staff" => CallsMode::Staff,
                "beta" => CallsMode::Beta,
                "all" => CallsMode::All,
                other => panic!("{other}"),
            },
            cohort: Default::default(),
            video: false,
            relay: RelayProvider::Cloudflare,
            read_ok,
        })
    }

    pub(crate) async fn after_call_ended(_: &Cx, before: EndedCallRow, reason: CallEndReason) {
        let slow = world(|world| {
            world.now += 1;
            world.most = world.most.max(world.now);
            world.slow
        });
        if !slow.is_zero() {
            tokio::time::sleep(slow).await;
        }
        let row = before.row;
        #[allow(clippy::cast_possible_truncation)]
        let tens = before.connected_secs.map(|secs| (secs / 10.0) as i64);
        world(|world| {
            world.now -= 1;
            world.owed.push(json!([
                row.id,
                row.state,
                reason,
                row.end_reason,
                row.caller_relay_user,
                row.callee_relay_user,
                tens
            ]));
        });
    }
}
use stand_ins::world;

fn lines(file: &str) -> impl Iterator<Item = Value> {
    file.lines().map(|line| serde_json::from_str(line).unwrap())
}

fn cx(database: &str, secret: Option<&str>) -> Cx {
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    let secret = secret.map(|secret| ("CRON_SECRET".to_owned(), secret.to_owned()));
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"b".repeat(40)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(secret)),
    }
}

/// A service whose database is not there.
fn without_database(secret: Option<&str>) -> Cx {
    cx("postgresql://postgres@127.0.0.1:9/none", secret)
}

async fn told(response: Response) -> (u16, String, String) {
    let status = response.status().as_u16();
    let kind = response.headers().get(header::CONTENT_TYPE);
    let kind = kind.map_or("", |kind| kind.to_str().unwrap()).to_owned();
    let body = to_bytes(response.into_body(), 10_000).await.unwrap();
    (status, kind, String::from_utf8(body.to_vec()).unwrap())
}

async fn ask(
    cx: &Cx,
    method: Method,
    query: Option<&str>,
    secret: Option<&str>,
) -> (u16, String, String) {
    let uri = query.map_or_else(|| PATH.to_owned(), |query| format!("{PATH}?{query}"));
    let mut request = Request::builder().method(method).uri(uri);
    if let Some(value) = secret {
        request = request.header(header::AUTHORIZATION, value);
    }
    let service = any_service(routes().with_state(cx.clone()));
    told(Handler::call(service, request.body(Body::empty()).unwrap(), ()).await).await
}

fn expected(case: &Value) -> (u16, String, String) {
    let text = |name: &str| case[name].as_str().unwrap().to_owned();
    let status = u16::try_from(case["status"].as_u64().unwrap()).unwrap();
    (status, text("type"), text("body"))
}

/// Where TypeScript ran a stand-in that throws, the sweep fails here on its first question: it has no database.
#[tokio::test]
async fn only_the_timer_starts_a_run_and_never_a_dry_one() {
    world(|world| world.switch = ("staff".to_owned(), true));
    let (mut cases, mut swept) = (0, 0);
    for case in lines(GATE) {
        let cx = without_database(case["secret"].as_str());
        let (query, header) = (case["query"].as_str(), case["header"].as_str());
        let got = ask(&cx, Method::GET, query, header).await;
        assert_eq!(got, expected(&case), "{case}");
        cases += 1;
        swept += usize::from(case["swept"] == true);
    }
    assert_eq!(cases, 244);
    assert!(swept > 30 && swept < 100, "{swept}");
}

#[tokio::test]
async fn only_get_starts_a_run() {
    let cx = without_database(Some("word"));
    for (method, status) in [
        (Method::HEAD, 405),
        (Method::OPTIONS, 204),
        (Method::POST, 405),
        (Method::PUT, 405),
        (Method::PATCH, 405),
        (Method::DELETE, 405),
    ] {
        // Without a switch to read, a run would panic.
        let got = ask(&cx, method.clone(), None, Some("Bearer word")).await;
        assert_eq!(got, (status, String::new(), String::new()), "{method}");
    }
}

fn throwaway() -> String {
    let url = std::env::var("ENO_CALLS_SWEEP_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    url
}

async fn run(admin: &mut PgConnection, sql: &Value) {
    let sql = sql.as_array().unwrap().iter();
    for sql in sql.map(|sql| sql.as_str().unwrap().to_owned()) {
        let done = sqlx::raw_sql(AssertSqlSafe(sql)).execute(&mut *admin).await;
        done.unwrap();
    }
}

async fn left(admin: &mut PgConnection, sql: &Value) -> Value {
    let sql = AssertSqlSafe(sql.as_str().unwrap().to_owned());
    let left: String = sqlx::query_scalar(sql).fetch_one(admin).await.unwrap();
    serde_json::from_str(&left).unwrap()
}

fn set_switch(run: &Value) {
    let mode = run["config"]["mode"].as_str().unwrap().to_owned();
    world(|world| world.switch = (mode, run["config"]["readOk"] == true));
}

/// What was owed, in the order of the ids: the places take the calls side by side.
fn sorted(owed: &Value) -> Vec<Value> {
    let mut owed = owed.as_array().unwrap().clone();
    owed.sort_by_key(Value::to_string);
    owed
}

/// `ENO_CALLS_SWEEP_DB="$(fleetdb …)"`; its tables of calls are emptied. One after the other, because they share them.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn on_a_database() {
    answers_and_leaves_what_typescript_does().await;
    the_run_ends_when_the_caller_has_gone().await;
}

async fn answers_and_leaves_what_typescript_does() {
    let database = throwaway();
    let mut admin = PgConnection::connect(&database).await.unwrap();
    let mut recorded = lines(RUNS);
    let sql = recorded.next().unwrap();
    let mut cases = 0;
    let mut wrong = Vec::new();
    for case in recorded {
        // A new pool each time: a prepared statement does not outlive a table that was moved away.
        let cx = cx(&database, Some("cron-secret"));
        run(&mut admin, &json!([sql["clear"]])).await;
        run(&mut admin, &case["sql"]).await;
        let runs = case["runs"].as_array().unwrap();
        for (at, one) in runs.iter().enumerate() {
            set_switch(one);
            let got = ask(&cx, Method::GET, None, Some("Bearer cron-secret")).await;
            if at + 1 == runs.len() {
                assert!(cx.db.shutdown(Duration::from_secs(10)).await);
                run(&mut admin, &case["undo"]).await;
            } else {
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
            let mut owed = sorted(&world(|world| std::mem::take(&mut world.owed)).into());
            if owed.len() > 20 {
                owed = vec![owed.len().into(), owed[0].clone(), owed.pop().unwrap()];
            }
            let mut answer = expected(one);
            if case["other"] == "500" {
                answer.0 = 500;
                r#"{"error":"internal_error"}"#.clone_into(&mut answer.2);
            }
            let there = one["owed"].as_array().unwrap();
            let owed_there = match there.first() {
                Some(Value::Number(_)) => there.clone(),
                _ => sorted(&one["owed"]),
            };
            let left = left(&mut admin, &sql["left"]).await;
            if (&got, &owed, &left) != (&answer, &owed_there, &one["left"]) {
                wrong.push(format!(
                    "{} {at}:\n{got:?} {owed:?} {left}\nis not\n{one}",
                    case["name"]
                ));
            }
        }
        cases += 1;
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
    assert_eq!(cases, 23);
}

/// The caller hangs up while somebody holds the row of the call: the call still ends, what is owed is done and the run is stamped.
async fn the_run_ends_when_the_caller_has_gone() {
    let database = throwaway();
    let mut admin = PgConnection::connect(&database).await.unwrap();
    let mut recorded = lines(RUNS);
    let sql = recorded.next().unwrap();
    let case = recorded.find(|case| case["name"] == "no row of settings");
    let case = case.unwrap();
    run(&mut admin, &json!([sql["clear"]])).await;
    run(&mut admin, &case["sql"]).await;
    let hold = "BEGIN; SELECT 1 FROM public.call_session FOR UPDATE";
    run(&mut admin, &json!([hold])).await;
    set_switch(&case["runs"][0]);
    let cx = cx(&database, Some("word"));
    let request = ask(&cx, Method::GET, None, Some("Bearer word"));
    let gone = tokio::time::timeout(Duration::from_millis(1000), request).await;
    assert!(gone.is_err(), "the row holds the run");
    assert_eq!(world(|world| world.owed.len()), 0);
    run(&mut admin, &json!(["COMMIT"])).await;
    assert!(cx.db.shutdown(Duration::from_secs(10)).await);
    let owed = world(|world| std::mem::take(&mut world.owed));
    assert_eq!(json!(owed), case["runs"][0]["owed"]);
    assert_eq!(
        left(&mut admin, &sql["left"]).await,
        case["runs"][0]["left"]
    );
}

fn ended(last: u128) -> Ended {
    use crate::server_config::RelayProvider;
    use crate::server_session::{CallSessionRow, EndedCallRow};
    use eno_base::calls_types::{CallEndReason, CallMedia, CallState};
    let row = CallSessionRow {
        id: uuid::Uuid::from_u128(last),
        conversation_id: "c".to_owned(),
        caller_id: None,
        callee_id: None,
        media: CallMedia::Audio,
        state: CallState::Ringing,
        end_reason: None,
        protocol_version: 2,
        relay_provider: RelayProvider::Cloudflare,
        caller_tab: "t".to_owned(),
        callee_tab: None,
        caller_hold: None,
        caller_hold_seq: None,
        callee_hold: None,
        callee_hold_seq: None,
        caller_relay_user: None,
        callee_relay_user: None,
        caller_caps: None,
        callee_caps: None,
        ringing_at: eno_db::DbTime::now(),
        accepted_at: None,
        connected_at: None,
        ended_at: None,
    };
    Ended {
        call: EndedCallRow {
            row,
            connected_secs: None,
        },
        reason: CallEndReason::Missed,
    }
}

#[tokio::test]
async fn four_calls_at_once_and_a_stop_waits_for_all() {
    world(|world| world.slow = Duration::from_millis(20));
    for (calls, at_once) in [(0, 0), (3, 3), (11, 4)] {
        let cx = without_database(None);
        world(|world| (world.most, world.owed) = (0, Vec::new()));
        follow_up(&cx, (0..calls).map(ended).collect());
        assert!(cx.db.shutdown(Duration::from_secs(10)).await);
        let (most, owed) = world(|world| (world.most, sorted(&world.owed.clone().into())));
        assert_eq!((most, owed.len() as u128), (at_once, calls));
        let ids = owed.iter().map(|one| one[0].as_str().unwrap());
        assert!(ids.eq((0..calls).map(|n| uuid::Uuid::from_u128(n).to_string())));
    }
}
