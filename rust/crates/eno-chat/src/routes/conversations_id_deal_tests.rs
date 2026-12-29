//! The deal and the buy-now route against `oracle/deal.ts`: answers, rows and pushes of TypeScript. There the caller was mocked; here a
//! token carries the same person, and a stand-in auth server accepts it.

use std::{
    io::{Read, Write},
    net::TcpListener,
    thread,
};

use axum::{
    body::{Body, to_bytes},
    handler::Handler,
    http::{Method, header},
    routing::any_service,
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use eno_guard::JSON_CONTENT_TYPE;
use js_compat::base64;
use serde::Deserialize;
use serde_json::json;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::{super::conversations_id_buy_now, *};

/// The routes send none here: they are kept for the test.
pub(super) mod stand_in {
    use std::cell::RefCell;

    use super::*;

    thread_local! {
        /// A test has a thread of its own, with all of its tasks.
        pub(super) static SENT: RefCell<Vec<Value>> = const { RefCell::new(Vec::new()) };
    }

    #[allow(clippy::unused_async)]
    pub(in super::super) async fn send_push_to_profile(
        _: &Cx,
        to: Uuid,
        push: PushInput,
        _: &PushDelivery,
    ) -> Result<u32, DbError> {
        let plain = |text| match text {
            PushText::Plain(text) => text,
            PushText::Pair { .. } => String::new(),
        };
        let push = json!([
            to,
            plain(push.title),
            push.body.map(plain),
            push.url,
            push.tag
        ]);
        SENT.with_borrow_mut(|sent| sent.push(push));
        Ok(1)
    }
}

const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";
const BUYER: &str = "00000000-0000-4000-8000-000000000001";
const FAILED: &str = r#"{"error":"internal_error"}"#;
const BASE: &str = include_str!("../../tests/fixtures/area-conversations-1-base.json");
const CASES: &str = concat!(
    include_str!("../../tests/fixtures/area-conversations-1-1.jsonl"),
    include_str!("../../tests/fixtures/area-conversations-1-2.jsonl"),
    include_str!("../../tests/fixtures/area-conversations-1-3.jsonl"),
    include_str!("../../tests/fixtures/area-conversations-1-4.jsonl"),
);

/// The auth server: the account is the token's `sub`.
fn auth_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut got = Vec::new();
            let mut one = [0];
            while !got.ends_with(b"\r\n\r\n") && stream.read(&mut one).unwrap() == 1 {
                got.push(one[0]);
            }
            let head = String::from_utf8(got).unwrap();
            let token = head.split("Bearer ").nth(1).unwrap_or_default();
            let claims = token.split('.').nth(1).unwrap_or_default();
            let claims = base64::decode_lenient(claims);
            let claims: Value = serde_json::from_slice(&claims).unwrap_or_default();
            let body = json!({ "id": claims["sub"] }).to_string();
            let size = body.len();
            let answer = format!(
                "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {size}\r\n\r\n{body}"
            );
            stream.write_all(answer.as_bytes()).unwrap();
        }
    });
    base
}

/// The settings of the recording.
fn cx(database: &str, auth: &str, gates: &str) -> Cx {
    let settings = [
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("NEXT_PUBLIC_APP_REVIEW_GATES", gates),
        ("HIDDEN_DESK_OWNER_EMAILS", "desk@example.test"),
        ("ADMIN_EMAILS", "admin@example.test"),
        ("VISA_THREADS_ENABLED", "true"),
        ("ITINERARY_THREADS_ENABLED", "true"),
        ("VISA_SHOP_OWNER_EMAIL", "visa@example.test"),
        ("TRIP_DESK_OWNER_EMAIL", "visa@example.test"),
        ("IDENTITY_HASH_PEPPER", "pepper"),
        ("NEXT_PUBLIC_SUPABASE_URL", auth),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
    ];
    let settings = settings.map(|(name, value)| (name.to_owned(), value.to_owned()));
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"s".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

/// A token only the auth server can judge (no key id), made here so that no key-shaped text is kept in a file.
fn token(sub: &str) -> String {
    let part = |value: Value| base64::encode_url(value.to_string().as_bytes());
    let claims = part(json!({ "exp": 4_102_444_800_u64, "sub": sub }));
    format!("{}.{claims}.c2ln", part(json!({ "alg": "HS256" })))
}

async fn send(cx: &Cx, method: Method, path: &str, step: &Step) -> (u16, String, String) {
    let mut request = Request::builder().method(method).uri(path);
    if let Some(who) = &step.who {
        request = request.header("authorization", format!("Bearer {}", token(who)));
    }
    let body = step.body.clone().map_or_else(Body::empty, Body::from);
    let all = routes().merge(conversations_id_buy_now::routes());
    let service = any_service(all.with_state(cx.clone()));
    let answer = Handler::call(service, request.body(body).unwrap(), ()).await;
    let (head, body) = answer.into_parts();
    let header = |name| head.headers.get(name).map(|value| value.to_str().unwrap());
    let body = to_bytes(body, 1 << 20).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    let kind = (!body.is_empty()).then_some(JSON_CONTENT_TYPE);
    assert_eq!(header(header::CONTENT_TYPE), kind);
    let waits = body.contains("retryAfterSeconds");
    assert_eq!(header(header::RETRY_AFTER).is_some(), waits, "{body}");
    let allow = header(header::ALLOW).unwrap_or_default().to_owned();
    (head.status.as_u16(), body, allow)
}

fn path_of(step: &Step) -> String {
    let id: String = step.id.bytes().map(|byte| format!("%{byte:02X}")).collect();
    let route = if step.buy { "buy-now" } else { "deal" };
    format!("/api/conversations/{id}/{route}")
}

#[tokio::test]
async fn the_methods_and_what_needs_no_database() {
    let cx = cx(NOWHERE, &auth_server(), "");
    for buy in [false, true] {
        let mut step = Step {
            buy,
            ..serde_json::from_str("{}").unwrap()
        };
        let path = path_of(&step);
        for (method, status, allow) in [
            (Method::OPTIONS, 204, "OPTIONS, POST"),
            (Method::GET, 405, ""),
            (Method::DELETE, 405, ""),
        ] {
            let got = send(&cx, method, &path, &step).await;
            assert_eq!(got, (status, String::new(), allow.to_owned()));
        }
        let got = send(&cx, Method::POST, &path, &step).await;
        assert_eq!((got.0, &*got.1), (500, FAILED));
        step.who = None;
        let got = send(&cx, Method::POST, &path, &step).await;
        assert_eq!((got.0, &*got.1), (401, r#"{"error":"auth_required"}"#));
    }
}

#[derive(Deserialize)]
struct Recorded {
    base: String,
    state: String,
    /// What the SQL of the cases repeats: `@0;` stands for the first.
    parts: Vec<String>,
}

impl Recorded {
    fn case(&self, line: &str) -> Case {
        let mut line = line.replace("@P", "00000000-0000-4000-8000-0000000000");
        for (i, part) in self.parts.iter().enumerate() {
            line = line.replace(&format!("@{i};"), part);
        }
        serde_json::from_str(&line).unwrap()
    }
}

#[derive(Deserialize)]
struct Case {
    name: String,
    #[serde(default)]
    variant: String,
    sql: String,
    /// A table that is missing during each step.
    away: Option<String>,
    steps: Vec<Step>,
    answers: Vec<Answers>,
}

#[derive(Debug, Deserialize)]
struct Step {
    /// Not there: the buyer. `null`: nobody.
    #[serde(default = "buyer")]
    who: Option<String>,
    #[serde(default = "thread")]
    id: String,
    body: Option<String>,
    #[serde(default)]
    buy: bool,
    sql: Option<String>,
    /// Another session holds this until the request has waited for it.
    hold: Option<String>,
    wait: Option<u64>,
    #[serde(default)]
    twice: bool,
    times: Option<usize>,
    /// Decision 27.
    own: Option<(u16, String)>,
}

/// The answers, the pushes, the rows.
type Answers = (Vec<(u16, String)>, Vec<Value>, String);

#[allow(clippy::unnecessary_wraps)]
fn buyer() -> Option<String> {
    Some(BUYER.to_owned())
}

fn thread() -> String {
    "c1".to_owned()
}

/// `#{n}` is `start` plus n milliseconds.
fn fill(text: &str, start: i64) -> String {
    let mut parts = text.split("#{");
    let mut out = parts.next().unwrap().to_owned();
    for part in parts {
        let (n, rest) = part.split_once('}').unwrap();
        let at = DbTime::from_millis(start + n.parse::<i64>().unwrap()).unwrap();
        out += at.to_string().trim_end_matches('Z');
        out += rest;
    }
    out
}

/// Puts what `new` says in the place of each value after `key`, up to `end`.
fn values(text: &str, key: &str, end: char, new: impl Fn(&str) -> String) -> String {
    let mut parts = text.split(key);
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let to = part.find(end).unwrap();
        out = out + key + &new(&part[..to]) + &part[to..];
    }
    out
}

/// Moments to ten seconds, and no new ids.
fn plain(body: &str, start: i64) -> String {
    let moment = |at: &str| {
        let format = &time::format_description::well_known::Rfc3339;
        let at = DbTime::from(time::OffsetDateTime::parse(at, format).unwrap());
        #[allow(clippy::cast_precision_loss)]
        let tens = ((at.millis() - start) as f64 / 10_000.0).round();
        format!("~{}", tens * 10.0)
    };
    let body = values(body, r#""withdrawUntil":""#, '"', moment);
    let body = values(&body, r#""createdAt":""#, '"', moment);
    let body = values(&body, r#""id":""#, '"', |_| "new".to_owned());
    values(&body, r#""retryAfterSeconds":"#, '}', |_| "0".to_owned())
}

async fn run(on: &mut PgConnection, sql: String) {
    let sql = sqlx::raw_sql(AssertSqlSafe(sql));
    sql.execute(on).await.unwrap();
}

/// `AREA_CONVERSATIONS_1_DB` is `W/bin/fleetdb area-conversations-1`; its tables are emptied.
fn checked(name: &str) -> Option<String> {
    let url = std::env::var(name).ok()?;
    let throwaway = url.contains("@127.0.0.1:5571/eno_gate_u_");
    assert!(throwaway, "not the throwaway database");
    Some(url)
}

struct Bench {
    /// What the routes use: the owner, or the login of `oracle/grants.toml` in `AREA_CONVERSATIONS_1_LOGIN`.
    login: String,
    auth: String,
    owner: PgConnection,
    state: String,
}

impl Bench {
    async fn ask(&self, cx: &Cx, step: &Step, start: i64) -> (u16, String) {
        let (status, body, _) = send(cx, Method::POST, &path_of(step), step).await;
        (status, plain(&body, start))
    }

    /// `other` is a session of its own, for what the request has to wait for.
    async fn step(
        &mut self,
        other: &mut PgConnection,
        step: &Step,
        gates: &str,
        start: i64,
    ) -> (Vec<(u16, String)>, Vec<Value>) {
        if let Some(sql) = &step.sql {
            run(&mut self.owner, fill(sql, start)).await;
        }
        let cx = cx(&self.login, &self.auth, gates);
        for _ in 1..step.times.unwrap_or(1) {
            self.ask(&cx, step, start).await;
        }
        let got = if let Some(hold) = &step.hold {
            let hold = format!("BEGIN; SET LOCAL session_replication_role = replica; {hold}");
            run(other, fill(&hold, start)).await;
            let mut asked = std::pin::pin!(async {
                if step.twice {
                    let (one, two) =
                        tokio::join!(self.ask(&cx, step, start), self.ask(&cx, step, start));
                    vec![one, two]
                } else {
                    vec![self.ask(&cx, step, start).await]
                }
            });
            let wait = Duration::from_millis(step.wait.unwrap_or(500));
            let early = tokio::time::timeout(wait, &mut asked).await;
            assert!(early.is_err(), "it did not wait: {early:?}");
            run(other, "COMMIT".to_owned()).await;
            asked.await
        } else {
            vec![self.ask(&cx, step, start).await]
        };
        // The work after the answer.
        assert!(cx.db.shutdown(Duration::from_secs(10)).await);
        (got, stand_in::SENT.take())
    }

    async fn state(&mut self, start: i64) -> String {
        let state = AssertSqlSafe(fill(&self.state, start));
        let state = sqlx::query_scalar(state).fetch_one(&mut self.owner).await;
        state.unwrap()
    }
}

/// `AREA_CONVERSATIONS_1_FULL`: the folder of the whole recording, `oracle/full`.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_rows_and_pushes_as_typescript() {
    let url = checked("AREA_CONVERSATIONS_1_DB").unwrap();
    let recorded: Recorded = serde_json::from_str(BASE).unwrap();
    let mut bench = Bench {
        login: checked("AREA_CONVERSATIONS_1_LOGIN").unwrap_or_else(|| url.clone()),
        auth: auth_server(),
        owner: PgConnection::connect(&url).await.unwrap(),
        state: recorded.state.clone(),
    };
    let mut other = PgConnection::connect(&url).await.unwrap();
    let full = std::env::var("AREA_CONVERSATIONS_1_FULL").map(|folder| {
        ["deal.jsonl", "dealon.jsonl"]
            .map(|name| std::fs::read_to_string(format!("{folder}/{name}")).unwrap())
            .concat()
    });
    let (mut steps, mut wrong) = (0, Vec::new());
    for line in full.as_deref().unwrap_or(CASES).lines() {
        let case = recorded.case(line);
        let gates = if case.variant == "on" {
            "ugc-safety"
        } else {
            ""
        };
        let start = DbTime::now().millis();
        let sql = fill(&format!("{}{}", recorded.base, case.sql), start);
        run(&mut bench.owner, sql).await;
        assert_eq!(case.steps.len(), case.answers.len());
        for (step, mut expected) in case.steps.iter().zip(case.answers) {
            if let Some(own) = &step.own {
                expected.0 = vec![own.clone()];
            }
            if let Some(table) = &case.away {
                let away = format!(r#"ALTER TABLE "{table}" RENAME TO away"#);
                run(&mut bench.owner, away).await;
            }
            let (answers, pushes) = bench.step(&mut other, step, gates, start).await;
            if let Some(table) = &case.away {
                let back = format!(r#"ALTER TABLE away RENAME TO "{table}""#);
                run(&mut bench.owner, back).await;
            }
            let mut got = (answers, pushes, bench.state(start).await);
            // Of two at once either may win.
            got.0.sort();
            expected.0.sort();
            if got != expected {
                let name = &case.name;
                wrong.push(format!("{name}: {step:?}\n{got:#?}\nnot\n{expected:#?}"));
            }
            steps += 1;
        }
    }
    println!("{steps} steps, {} wrong", wrong.len());
    wrong.truncate(12);
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
    assert!(steps > 200, "{steps}");
}

/// The visitor leaves while the request waits: the deal is saved all the same, with its line in the chat and the notice for the seller.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_request_is_finished_when_the_visitor_leaves() {
    let url = checked("AREA_CONVERSATIONS_1_DB").unwrap();
    let recorded: Recorded = serde_json::from_str(BASE).unwrap();
    let mut owner = PgConnection::connect(&url).await.unwrap();
    let case = CASES.lines().find(|line| line.contains("reads Vietnamese"));
    let case = recorded.case(case.unwrap());
    let start = DbTime::now().millis();
    let sql = format!("{}{}", recorded.base, case.sql);
    run(&mut owner, fill(&sql, start)).await;
    let hold = r#"BEGIN; SELECT 1 FROM "Conversation" FOR UPDATE"#;
    run(&mut owner, hold.to_owned()).await;
    let cx = cx(&url, &auth_server(), "");
    let step = &case.steps[0];
    let path = path_of(step);
    let sending = send(&cx, Method::POST, &path, step);
    let left = tokio::time::timeout(Duration::from_millis(700), sending).await;
    assert!(left.is_err());
    run(&mut owner, "COMMIT".to_owned()).await;
    assert!(cx.db.shutdown(Duration::from_secs(10)).await);
    let state = AssertSqlSafe(fill(&recorded.state, start));
    let state: String = sqlx::query_scalar(state)
        .fetch_one(&mut owner)
        .await
        .unwrap();
    assert_eq!(state, case.answers[0].2);
    assert_eq!(stand_in::SENT.take(), case.answers[0].1);
}
