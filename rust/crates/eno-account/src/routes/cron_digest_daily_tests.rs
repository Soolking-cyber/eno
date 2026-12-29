//! Expected values from `oracle/route.ts`: the TypeScript route with the real Prisma client on the same rows, with a scripted clock and
//! scripted answers of the mail service; from `oracle/wire.ts` what a trial puts on the wire. `DIGEST_FULL=<folder>` takes the unpacked
//! full recording.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::sync::{Arc, Mutex};

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::handler::Handler;
use axum::http::{Method, header};
use axum::routing::any_service;
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::{Fetch, HangUp};
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::*;
use crate::digest::tests::content;

const GATE: &str = include_str!("../../tests/fixtures/area-cron-digest-daily-1-gate.jsonl");
const WIRE: &str = include_str!("../../tests/fixtures/area-cron-digest-daily-1-wire.json");
const WIRE_LIST: &str =
    include_str!("../../tests/fixtures/area-cron-digest-daily-1-wire-list.json");
const ROUTE: &str = concat!(
    include_str!("../../tests/fixtures/area-cron-digest-daily-1-route-0.jsonl"),
    include_str!("../../tests/fixtures/area-cron-digest-daily-1-route-1.jsonl"),
    include_str!("../../tests/fixtures/area-cron-digest-daily-1-route-2.jsonl"),
    include_str!("../../tests/fixtures/area-cron-digest-daily-1-route-3.jsonl"),
    include_str!("../../tests/fixtures/area-cron-digest-daily-1-route-4.jsonl"),
    include_str!("../../tests/fixtures/area-cron-digest-daily-1-route-5.jsonl"),
    include_str!("../../tests/fixtures/area-cron-digest-daily-1-route-6.jsonl"),
);
/// Nothing listens here.
const NOWHERE: &str = "http://127.0.0.1:9";
const NO_DATABASE: &str = "postgresql://postgres@127.0.0.1:9/none";
/// The settings of the recording.
const SETTINGS: [(&str, &str); 4] = [
    ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
    ("HIDDEN_DESK_OWNER_EMAILS", "desk@example.test"),
    (
        "ADMIN_EMAILS",
        " Boss@Example.test ,,other@example.test,a_b@example.test,İ@example.test",
    ),
    ("SUPABASE_SECRET_KEY", ""),
];

fn cx(database: &str, fetch: &str, more: &[(&str, &str)]) -> Cx {
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    let settings = SETTINGS.iter().chain(more);
    let settings = settings.map(|(k, v)| (k.to_string(), v.to_string()));
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::inside(HangUp::Fails, &[fetch]).unwrap(),
        bridge: Bridge::new(NOWHERE, &"b".repeat(40)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

async fn read(response: Response) -> (u16, String) {
    let status = response.status().as_u16();
    let body = to_bytes(response.into_body(), 10_000).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

async fn ask(cx: &Cx, method: Method, query: &str, secret: Option<&str>) -> (u16, String) {
    let uri = format!("{PATH}{query}");
    let mut request = Request::builder().method(method).uri(uri);
    if let Some(value) = secret {
        // HTTP drops the space around a header's value before either server sees it.
        request = request.header(header::AUTHORIZATION, value.trim_matches([' ', '\t']));
    }
    let service = any_service(routes().with_state(cx.clone()));
    read(Handler::call(service, request.body(Body::empty()).unwrap(), ()).await).await
}

/// ⛔ HEAD would send the emails in Next.
#[tokio::test]
async fn only_get_starts_a_run() {
    let more = [("CRON_SECRET", "word"), ("RESEND_API_KEY", "key")];
    let cx = cx(NO_DATABASE, NOWHERE, &more);
    for (method, status) in [
        (Method::HEAD, 405),
        (Method::OPTIONS, 204),
        (Method::POST, 405),
        (Method::PUT, 405),
        (Method::PATCH, 405),
        (Method::DELETE, 405),
    ] {
        let got = ask(&cx, method.clone(), "", Some("Bearer word")).await;
        assert_eq!(got, (status, String::new()), "{method}");
    }
    let got = ask(&cx, Method::GET, "", Some("Bearer word")).await;
    assert_eq!(got, (500, r#"{"error":"internal_error"}"#.to_owned()));
}

/// Whoever is refused is refused without the database; the others get as far as the 500 of a database that is not there.
#[tokio::test]
async fn who_may_start_it() {
    who_may_start(NO_DATABASE).await;
}

async fn who_may_start(database: &str) {
    let mut cases = 0;
    for line in GATE.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let secret = case[0].as_str().unwrap_or_default();
        let cx = cx(database, NOWHERE, &[("CRON_SECRET", secret)]);
        let query = case[1].as_str().unwrap();
        let (status, body) = ask(&cx, Method::GET, query, case[2].as_str()).await;
        if database == NO_DATABASE && case[3] == 200 {
            assert_eq!(status, 500, "{line}");
        } else {
            assert_eq!(json!([status, body]), json!([case[3], case[4]]), "{line}");
        }
        cases += 1;
    }
    assert_eq!(cases, 108);
}

/// The key `route.test.ts` pins.
#[test]
fn one_key_for_a_batch_on_a_day() {
    let person = |id: &str| Person {
        id: id.to_owned(),
        ..Person::default()
    };
    let people = ["p000", "p001", "p002"].map(person);
    assert_eq!(
        batch_key("2026-12-01", &people),
        "weekly-digest:eno.vn:2026-12-01:fc7155f693bda928b62c7d20a415d73d"
    );
}

fn sha(text: &str) -> String {
    let hash = Sha256::digest(text);
    hash.iter().map(|b| format!("{b:02x}")).collect()
}

/// The scripted world of the recording.
struct Script {
    clock: Mutex<i64>,
    waits: Mutex<Vec<u64>>,
    sends: Mutex<Vec<Value>>,
    answers: Mutex<std::vec::IntoIter<Value>>,
    mail: bool,
    /// Everybody is due, so that there is more than one batch, which 90 a day never gives.
    whole: bool,
    /// `None`: no secret to sign with.
    key: Option<UnsubscribeKey>,
    /// Stops the service while the first batch is on its way.
    stops: Option<Db>,
}

impl Script {
    fn of(case: &Value) -> Arc<Self> {
        let answers = case["answers"].as_array().unwrap().clone();
        let secret = |name: &str| (name == "CRON_SECRET").then_some("cron-secret");
        Arc::new(Self {
            clock: Mutex::new(case["now"].as_i64().unwrap()),
            waits: Mutex::default(),
            sends: Mutex::default(),
            answers: Mutex::new(answers.into_iter()),
            mail: case["mail"] == true,
            whole: case["whole"] == true,
            key: UnsubscribeKey::from_env(secret).filter(|_| case["signed"] == true),
            stops: None,
        })
    }
}

impl World for Arc<Script> {
    fn now(&self) -> DbTime {
        DbTime::from_millis(*self.clock.lock().unwrap()).unwrap()
    }
    async fn sleep(&self, time: Duration) {
        let ms = u64::try_from(time.as_millis()).unwrap();
        self.waits.lock().unwrap().push(ms);
        *self.clock.lock().unwrap() += i64::try_from(ms).unwrap();
    }
    fn mail_enabled(&self) -> bool {
        self.mail
    }
    fn token(&self, profile: &str) -> Option<String> {
        self.key.as_ref()?.mint(profile)
    }
    async fn send(&self, messages: &[MailMessage], key: &str) -> BatchResult {
        let whole = messages.iter().map(|m| {
            let headers = m.headers.iter().map(|(name, value)| json!([name, value]));
            json!([m.to, m.subject, m.html, m.text, headers.collect::<Value>()])
        });
        let hash = sha(&js_compat::json::stringify(&whole.collect::<Value>()).unwrap());
        // The last part of a trial's key is made up anew each time.
        let key = match key.rsplit_once(':') {
            Some((start, end)) if key.starts_with("weekly-digest-trial:") => {
                assert!(end.len() > 20, "{key}");
                format!("{start}:")
            }
            _ => key.to_owned(),
        };
        let first = &messages[0];
        let now = self.now().millis();
        let sent = json!([messages.len(), first.to, first.subject, hash, key, now]);
        self.sends.lock().unwrap().push(sent);
        if let Some(db) = &self.stops {
            db.stop_jobs();
        }
        let answer = self.answers.lock().unwrap().next().unwrap_or_default();
        *self.clock.lock().unwrap() += answer["ms"].as_i64().unwrap_or(0);
        let refused = |i: usize| match &answer["no"] {
            Value::Array(rows) => rows.contains(&json!(i)),
            rows => rows == "all",
        };
        BatchResult {
            ok: (0..messages.len()).map(|i| !refused(i)).collect(),
            retryable: answer["retryable"] == true,
            retry_after_ms: answer["after"].as_f64(),
            error: answer["error"].as_str().map(str::to_owned),
        }
    }
    fn plan(&self, people: &[Person], now: DbTime, reserved: i64) -> DigestDayPlan<Person> {
        if self.whole {
            return DigestDayPlan::Started {
                cycle_days: 7,
                slot: 0,
                due: people.to_vec(),
                skipped_over_capacity: 0,
                over_capacity: false,
            };
        }
        plan_digest_day(people, |p| &p.id, now.millis(), reserved as f64)
    }
}

async fn execute(admin: &mut PgConnection, sql: &Value) {
    for sql in sql.as_array().unwrap() {
        let sql = AssertSqlSafe(sql.as_str().unwrap().to_owned());
        sqlx::raw_sql(sql).execute(&mut *admin).await.unwrap();
    }
}

fn database() -> String {
    let url = std::env::var("ENO_FLEET_DB_URL").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    url
}

/// The login the code under test uses; `DIGEST_LOGIN` names one that has only the grants of the service.
fn login(url: &str) -> String {
    let Ok(login) = std::env::var("DIGEST_LOGIN") else {
        return url.to_owned();
    };
    url.replace("://postgres@", &format!("://{login}@"))
}

/// Resend on this machine: takes every batch, and keeps what it was asked.
async fn resend() -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let asked = Arc::new(Mutex::new(Vec::new()));
    let kept = asked.clone();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut got = Vec::new();
            loop {
                let mut piece = [0; 8192];
                let size = stream.read(&mut piece).await.unwrap();
                got.extend_from_slice(&piece[..size]);
                let text = String::from_utf8_lossy(&got);
                let Some((head, body)) = text.split_once("\r\n\r\n") else {
                    continue;
                };
                let length = head.split("content-length: ").nth(1).unwrap();
                let length: usize = length.lines().next().unwrap().parse().unwrap();
                if size == 0 || body.len() >= length {
                    break;
                }
            }
            let got = String::from_utf8(got).unwrap();
            let messages: Value =
                serde_json::from_str(got.split_once("\r\n\r\n").unwrap().1).unwrap();
            kept.lock().unwrap().push(got);
            let rows = vec![json!({ "id": "x" }); messages.as_array().unwrap().len()];
            let rows = json!({ "data": rows }).to_string();
            let answer = format!(
                "HTTP/1.1 200 X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{rows}",
                rows.len()
            );
            stream.write_all(answer.as_bytes()).await.unwrap();
        }
    });
    (url, asked)
}

/// The whole route with [`Live`]: the settings, the clock, the token and the request to Resend.
async fn a_trial_on_the_wire(url: &str, admin: &mut PgConnection) {
    let (there, asked) = resend().await;
    let more = [
        ("CRON_SECRET", "word"),
        ("RESEND_API_KEY", "key"),
        ("RESEND_BASE_URL", there.as_str()),
    ];
    let cx = cx(&login(url), &there, &more);
    let wire: Value = serde_json::from_str(WIRE).unwrap();
    execute(admin, &wire["sql"]).await;
    for run in wire["runs"].as_array().unwrap() {
        let query = format!("?trial={}@example.test", run["who"].as_str().unwrap());
        let got = ask(&cx, Method::GET, &query, Some("Bearer word")).await;
        assert_eq!(json!([got.0, got.1]), json!([run["status"], run["answer"]]));
        the_same_request(&asked, &run["asked"]);
    }

    // The list goes the same way, on the day of the recording.
    let wire: Value = serde_json::from_str(WIRE_LIST).unwrap();
    execute(admin, &wire["sql"]).await;
    let run = &wire["run"];
    let live = Live {
        mailer: Mailer::of(&cx),
        key: UnsubscribeKey::from_env(|name| cx.config.get(name)),
    };
    let day = OnADay(
        live,
        DbTime::from_millis(run["now"].as_i64().unwrap()).unwrap(),
    );
    let got = read(serve(cx, day, "").await).await;
    assert_eq!(json!([got.0, got.1]), json!([run["status"], run["answer"]]));
    the_same_request(&asked, &run["asked"]);
    assert!(asked.lock().unwrap().is_empty());
}

/// [`Live`] with a clock that stands still.
struct OnADay(Live, DbTime);

impl World for OnADay {
    fn now(&self) -> DbTime {
        self.1
    }
    async fn sleep(&self, time: Duration) {
        self.0.sleep(time).await;
    }
    fn mail_enabled(&self) -> bool {
        self.0.mail_enabled()
    }
    fn token(&self, profile: &str) -> Option<String> {
        self.0.token(profile)
    }
    async fn send(&self, messages: &[MailMessage], key: &str) -> BatchResult {
        self.0.send(messages, key).await
    }
}

fn the_same_request(asked: &Mutex<Vec<String>>, expected: &Value) {
    let request = asked.lock().unwrap().pop().unwrap();
    let (head, body) = request.split_once("\r\n\r\n").unwrap();
    let method = expected["method"].as_str().unwrap();
    let path = expected["path"].as_str().unwrap();
    assert!(head.starts_with(&format!("{method} {path} ")), "{head}");
    for (name, value) in expected["headers"].as_object().unwrap() {
        let line = format!("\r\n{name}: {}", value.as_str().unwrap());
        assert!(head.contains(&line), "{line} in {head}");
    }
    // Without a link to stop the mails TypeScript sends an empty object of headers, Rust none.
    let expected = expected["body"].as_str().unwrap();
    assert_eq!(body, expected.replace(r#""headers":{},"#, ""));
}

/// One test, since all of it empties the same tables.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn as_typescript_on_equal_rows() {
    let url = database();
    let login = login(&url);
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let text = std::env::var("DIGEST_FULL").map_or_else(
        |_| ROUTE.to_owned(),
        |folder| std::fs::read_to_string(format!("{folder}/route.jsonl")).unwrap(),
    );
    let mut lines = text.lines().map(|line| serde_json::from_str(line).unwrap());
    let head: Value = lines.next().unwrap();
    let cases: Vec<Value> = lines.collect();
    let cx = cx(&login, NOWHERE, &[("CRON_SECRET", "cron-secret")]);
    let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned)).unwrap();
    for case in &cases {
        let name = &case["name"];
        execute(&mut admin, &head["empty"]).await;
        execute(&mut admin, &case["rows"]).await;
        let script = Script::of(case);
        let scope = EditionScope::new(cx.db.clone(), &edition);
        let shown = get_digest_content(&cx.db, &scope, None, script.now()).await;
        let expected = Some(&case["content"]).filter(|shown| !shown.is_null());
        assert_eq!(shown.ok(), expected.map(content), "{name}");

        let query = case["query"].as_str().unwrap();
        let query = query.strip_prefix('?').unwrap_or_default();
        let got = read(serve(cx.clone(), script.clone(), query).await).await;
        assert_eq!(
            json!([got.0, got.1]),
            json!([case["status"], case["body"]]),
            "{name}"
        );
        assert_eq!(
            json!(*script.sends.lock().unwrap()),
            case["sends"],
            "{name}"
        );
        // TypeScript hands `setTimeout` a fraction, which that cuts off.
        let waits = case["waits"].as_array().unwrap().iter();
        let waits: Vec<u64> = waits.map(|ms| ms.as_f64().unwrap() as u64).collect();
        assert_eq!(*script.waits.lock().unwrap(), waits, "{name}");
    }
    assert!(cases.len() >= 136, "{}", cases.len());

    execute(&mut admin, &head["empty"]).await;
    who_may_start(&login).await;
    a_trial_on_the_wire(&url, &mut admin).await;

    // Resend is down and the service stops: no second try, no second batch, and the answer says who got nothing.
    let case = cases.iter().find(|case| case["name"] == "250 people");
    let mut case = case.unwrap().clone();
    execute(&mut admin, &head["empty"]).await;
    execute(&mut admin, &case["rows"]).await;
    case["answers"] = json!([{ "no": "all", "retryable": true, "error": "network" }]);
    let mut script = Script::of(&case);
    Arc::get_mut(&mut script).unwrap().stops = Some(cx.db.clone());
    let (status, body) = read(serve(cx.clone(), script.clone(), "").await).await;
    let body: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(
        (status, &body["sent"], &body["failed"]),
        (500, &json!(0), &json!(250))
    );
    assert_eq!(body["errors"], json!(["network", "service_stop"]));
    assert_eq!(script.sends.lock().unwrap().len(), 1);
}
