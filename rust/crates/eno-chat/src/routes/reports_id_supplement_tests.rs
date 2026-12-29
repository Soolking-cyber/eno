//! The route against what TypeScript answered and left in the tables (`oracle/supplement.ts`). There the caller was mocked; here a token names
//! the same person and a stand-in auth server accepts it.
#![allow(clippy::unwrap_used)]

use std::{
    io::{Read, Write},
    net::TcpListener,
    thread,
    time::Duration,
};

use axum::{
    body::{Body, to_bytes},
    handler::Handler,
    http::{HeaderMap, header},
    routing::any_service,
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use js_compat::{base64, json};
use serde::Deserialize;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;
use crate::routes::messages_id_reactions::tests::SESSIONS;

const NOWHERE: &str = "postgresql://nobody@127.0.0.1:1/none";
const P: &str = "00000000-0000-4000-8000-000000000001";

/// The auth server: every token is good, the claims stand in the token.
fn auth_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let (mut head, mut one) = (Vec::new(), [0]);
            while !head.ends_with(b"\r\n\r\n") && stream.read(&mut one).unwrap_or(0) > 0 {
                head.push(one[0]);
            }
            let user = json!({ "id": P, "email": "p@example.test" }).to_string();
            let size = user.len();
            let head = format!(
                "HTTP/1.1 200 X\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {size}\r\n\r\n"
            );
            stream.write_all((head + &user).as_bytes()).ok();
        }
    });
    base
}

fn cx(database: &str, base: &str) -> Cx {
    let settings = [
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("NEXT_PUBLIC_SUPABASE_URL", base),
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
    let head = part(json!({ "alg": "HS256" }));
    let claims = part(json!({ "exp": 4_102_444_800_u64, "sub": sub, "session_id": sub }));
    format!("{head}.{claims}.{}", part(json!("s")))
}

async fn send(cx: &Cx, request: Request) -> (u16, HeaderMap, String) {
    let routes = any_service(routes().with_state(cx.clone()));
    let answer = Handler::call(routes, request, ()).await;
    let (head, body) = answer.into_parts();
    let body = to_bytes(body, 1 << 20).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    (head.status.as_u16(), head.headers, body)
}

#[tokio::test]
async fn other_methods_answer_as_next_does() {
    let cx = cx(NOWHERE, "http://127.0.0.1:1");
    for (method, status, text) in [
        ("GET", 405, ""),
        ("HEAD", 405, ""),
        ("PUT", 405, ""),
        ("PATCH", 405, ""),
        ("DELETE", 405, ""),
        ("OPTIONS", 204, ""),
        ("POST", 401, r#"{"error":"auth_required"}"#),
    ] {
        let request = Request::builder()
            .method(method)
            .uri("/api/reports/r1/supplement");
        let (got, head, body) = send(&cx, request.body(Body::empty()).unwrap()).await;
        assert_eq!((got, &*body), (status, text), "{method}");
        if method == "OPTIONS" {
            assert_eq!(head[header::ALLOW], "OPTIONS, POST");
        }
    }
}

#[test]
fn the_limit_is_that_of_the_typescript_code() {
    let file = include_str!("../../../../contract/rate-limits.json");
    let file: Value = serde_json::from_str(file).unwrap();
    let mut sites = file["sites"].as_array().unwrap().iter();
    let site = sites
        .find(|site| site["file"] == "src/app/api/reports/[id]/supplement/route.ts")
        .unwrap();
    assert_eq!(
        (&site["window"], PER_PERSON.window_sec),
        (&json!("1 h"), 3600)
    );
    let theirs = json!([site["bucket"], site["limit"], site["strict"]]);
    let ours = json!([PER_PERSON.bucket, PER_PERSON.max, PER_PERSON.strict]);
    assert_eq!(theirs, ours);
}

#[test]
fn the_added_lines_are_those_of_typescript() {
    let lines = include_str!("../../tests/fixtures/supplement-additions.jsonl").lines();
    let mut count = 0;
    for line in lines {
        let (text, images, now, theirs): (String, Vec<String>, i64, String) =
            serde_json::from_str(line).unwrap();
        let more = Supplement { text, images };
        assert_eq!(more.addition(now).unwrap(), theirs, "{line}");
        count += 1;
    }
    assert_eq!(count, 225);
}

/// The other side of a case never reads what was added.
#[test]
fn the_reported_side_reads_only_what_was_filed() {
    use eno_trust::dispute::detail_for_reported_side as theirs;
    let more = Supplement {
        text: "abc".to_owned(),
        images: vec!["u".to_owned()],
    };
    let more = more.addition(1_798_189_559_999).unwrap();
    for (filed, reads) in [(None, None), (Some(""), None), (Some("old"), Some("old"))] {
        let joined = |filed: &str| format!("{filed}\n\n{more}");
        let once = filed
            .filter(|filed| !filed.is_empty())
            .map_or_else(|| more.clone(), joined);
        let twice = joined(&once);
        assert_eq!((theirs(&once), theirs(&twice)), (reads, reads));
    }
}

// ── The recording ──

#[derive(Deserialize)]
struct Recorded {
    name: String,
    /// What differs from the ordinary case of the base.
    #[serde(default)]
    sql: String,
    /// What takes something away or comes in between before each step, and what brings it back.
    away: Option<[String; 2]>,
    steps: Vec<Step>,
    answers: Vec<Outcome>,
}

#[derive(Deserialize)]
struct Step {
    /// As it stands in the path.
    #[serde(default = "first")]
    id: String,
    /// Not there: P. `null`: nobody.
    #[serde(default = "reporter")]
    who: Option<String>,
    body: String,
    /// A second one at the same time.
    both: Option<String>,
    /// Where this service answers otherwise on purpose: decision 27.
    own: Option<(u16, String)>,
}

#[derive(Debug, PartialEq, Deserialize)]
struct Outcome {
    got: Vec<(u16, String)>,
    state: Vec<String>,
}

fn first() -> String {
    "r1".to_owned()
}

fn reporter() -> Option<String> {
    Some(P.to_owned())
}

fn recording() -> impl Iterator<Item = Recorded> {
    let files = [
        include_str!("../../tests/fixtures/supplement-1.jsonl"),
        include_str!("../../tests/fixtures/supplement-2.jsonl"),
        include_str!("../../tests/fixtures/supplement-3.jsonl"),
        include_str!("../../tests/fixtures/supplement-4.jsonl"),
    ];
    let lines = files.into_iter().flat_map(str::lines);
    lines.map(|line| serde_json::from_str(line).unwrap())
}

impl Recorded {
    fn is_changed_meanwhile(&self) -> bool {
        self.name.starts_with("lost ") || self.name.starts_with("meanwhile ")
    }
}

fn is_person(who: &str) -> bool {
    Uuid::parse_str(who).is_ok_and(|id| id.to_string() == who)
}

/// `§n§` stands for n letters; each other character is one byte.
fn bytes(text: &str, base: &str) -> Vec<u8> {
    let plain =
        |text: &str| -> Vec<u8> { text.chars().map(|c| u8::try_from(c).unwrap()).collect() };
    let text = text.replace("ORIGIN", base);
    let mut parts = text.split('§');
    let mut out = plain(parts.next().unwrap());
    while let (Some(n), Some(rest)) = (parts.next(), parts.next()) {
        out.resize(out.len() + n.parse::<usize>().unwrap(), b'x');
        out.extend(plain(rest));
    }
    out
}

/// Which bodies are taken at all, for those who may ask, and what is added. The rest needs the database.
#[test]
fn bodies_are_read_as_typescript_reads_them() {
    const HOST: &str = "http://127.0.0.1:54397";
    let (mut taken, mut refused, mut added) = (0, 0, 0);
    for case in recording() {
        for (step, answer) in case.steps.iter().zip(&case.answers) {
            let (status, text) = step.own.as_ref().unwrap_or(&answer.got[0]);
            if matches!(status, 401 | 429 | 500) {
                continue;
            }
            let Ok(body) = json::parse_bytes(&bytes(&step.body, HOST)) else {
                assert!(text.contains("bad_request"), "{}", case.name);
                continue;
            };
            let theirs = !text.contains("missing_fields") && !text.contains("bad_request");
            let ours = Supplement::read(&body, HOST);
            assert_eq!(ours.is_ok(), theirs, "{} {}", case.name, step.body);
            *if theirs { &mut taken } else { &mut refused } += 1;
            let row = answer.state.iter().find(|row| row.starts_with("r1|"));
            if let (Ok(more), Some(row), 200, None) = (ours, row, status, &step.both) {
                let more = more.addition(0).unwrap().replace(HOST, "ORIGIN");
                let more = more.replace("1970-01-01 00:00", "<now>");
                // A long text is in the recording only as its hash.
                let size = row.split('|').nth(3).and_then(|d| d.split(' ').next());
                if size.unwrap().parse::<usize>().unwrap() < 700 {
                    assert!(row.ends_with(&more), "{}: {row}\nnot\n{more}", case.name);
                    added += 1;
                }
            }
        }
    }
    assert!(
        taken > 120 && refused > 120 && added > 60,
        "{taken} {refused} {added}"
    );
}

#[test]
fn a_thing_made_by_hand_is_a_text_here() {
    // JavaScript finds no way to a text and throws.
    let body = json!({ "text": { "toString": 1 } });
    let more = Supplement::read(&body, "").unwrap();
    assert_eq!(more.text, "[object Object]");
}

const BASE: &str = include_str!("../../tests/fixtures/supplement.sql");
const STATE: &str = include_str!("../../tests/fixtures/supplement-state.sql");

/// A connection of the owner's. `SUPPLEMENT_DB` is `W/bin/fleetdb area-reports-1`; it is emptied.
async fn owner() -> PgConnection {
    let url = std::env::var("SUPPLEMENT_DB").unwrap();
    assert!(
        url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    PgConnection::connect(&url).await.unwrap()
}

/// The address for the route and a connection of the owner's. `SUPPLEMENT_APP_DB` is the same database with the login of `oracle/role.sh`,
/// which has the rights of the service and no more. One test at a time: the lock goes with the connection.
async fn database() -> (String, PgConnection) {
    let mut owner = owner().await;
    run(&mut owner, "SELECT pg_advisory_lock(1)").await;
    let own = std::env::var("SUPPLEMENT_DB").unwrap();
    let url = std::env::var("SUPPLEMENT_APP_DB").unwrap_or_else(|_| own.clone());
    let place = |url: &str| url.split_once('@').unwrap().1.to_owned();
    assert_eq!(place(&url), place(&own), "another database");
    (url, owner)
}

async fn run(owner: &mut PgConnection, sql: &str) {
    let sql = sqlx::raw_sql(AssertSqlSafe(sql.to_owned()));
    sql.execute(owner).await.unwrap();
}

fn request(id: &str, who: Option<&str>, body: Vec<u8>) -> Request {
    let mut request = Request::builder()
        .method("POST")
        .uri(format!("/api/reports/{id}/supplement"));
    if let Some(who) = who {
        request = request.header(header::AUTHORIZATION, format!("Bearer {}", token(who)));
    }
    request.body(body.into()).unwrap()
}

/// The answer, with the seconds to wait as 0 once the header has said the same.
async fn ask(cx: &Cx, request: Request) -> (u16, String) {
    let (status, head, text) = send(cx, request).await;
    let kind = head[header::CONTENT_TYPE].to_str().unwrap();
    assert!(kind.starts_with("application/json"));
    let said: Value = serde_json::from_str(&text).unwrap();
    let seconds = said.get("retryAfterSeconds").map(Value::to_string);
    let header = head.get(header::RETRY_AFTER);
    assert_eq!(header.map(|h| h.to_str().unwrap()), seconds.as_deref());
    let text = match seconds {
        Some(n) => text.replace(&format!(":{n}}}"), ":0}"),
        None => text,
    };
    (status, text)
}

async fn state(owner: &mut PgConnection, base: &str) -> Vec<String> {
    let sql = STATE.replace("ORIGIN_NOW", base);
    let state = sqlx::query_scalar(AssertSqlSafe(sql));
    state.fetch_one(owner).await.unwrap()
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_rows_as_typescript() {
    let (url, mut owner) = database().await;
    let base = auth_server();
    let cx = cx(&url, &base);
    let (mut steps, mut wrong) = (0, Vec::new());
    // Where TypeScript tries again, because the row changed under it, nothing changes here: the row is locked. rust/db-tests has a decision
    // that comes first.
    for case in recording().filter(|case| !case.is_changed_meanwhile()) {
        run(&mut owner, &format!("{BASE}{}{SESSIONS}", case.sql)).await;
        assert_eq!(case.steps.len(), case.answers.len());
        for (i, (step, mut theirs)) in case.steps.iter().zip(case.answers).enumerate() {
            if let Some([away, _]) = &case.away {
                // The function that writes looks for no name in `public`.
                run(&mut owner, &away.replace("nextval('", "nextval('public.")).await;
            }
            let who = step.who.as_deref();
            let one = ask(&cx, request(&step.id, who, bytes(&step.body, &base)));
            let mut got = if let Some(both) = &step.both {
                let two = ask(&cx, request(&step.id, who, bytes(both, &base)));
                let (one, two) = tokio::join!(one, two);
                vec![one, two]
            } else {
                vec![one.await]
            };
            if let Some([_, back]) = &case.away {
                run(&mut owner, back).await;
            }
            got.sort_by_key(|(status, _)| *status);
            let state = state(&mut owner, &base).await;
            if let Some(own) = &step.own {
                theirs.got = vec![own.clone()];
            }
            // The recording has people without an id of the auth server. Those have no session, so they add nothing.
            if who.is_some_and(|who| !is_person(who)) {
                assert_eq!(got, [(401, r#"{"error":"auth_required"}"#.to_owned())]);
                assert_eq!(state, theirs.state);
                steps += 1;
                continue;
            }
            let ours = Outcome { got, state };
            if ours != theirs {
                let name = &case.name;
                wrong.push(format!("{name} {i}:\n{ours:?}\nnot\n{theirs:?}"));
            }
            steps += 1;
        }
    }
    println!("{steps} steps");
    let first = wrong.iter().take(8).cloned().collect::<Vec<_>>();
    assert!(
        wrong.is_empty(),
        "{}\n\n{}",
        wrong.len(),
        first.join("\n\n")
    );
    assert!(steps > 300);
}

/// 64 KB, as every route here.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_long_body() {
    let (url, mut owner) = database().await;
    let cx = cx(&url, &auth_server());
    run(&mut owner, &format!("{BASE}{SESSIONS}")).await;
    for (size, status, text) in [
        (65_536, 400, r#"{"error":"missing_fields"}"#),
        (65_537, 413, r#"{"error":"payload_too_large"}"#),
    ] {
        let body = [b"{}", &vec![b' '; size - 2][..]].concat();
        let got = ask(&cx, request("r2", Some(P), body)).await;
        assert_eq!(got, (status, text.to_owned()), "{size}");
    }
}

/// The visitor leaves while the text waits for a lock; it is kept all the same.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_visitor_who_leaves() {
    let (url, mut owner) = database().await;
    let base = auth_server();
    let cx = cx(&url, &base);
    run(&mut owner, &format!("{BASE}{SESSIONS}")).await;
    let mut other = self::owner().await;
    run(&mut other, r#"BEGIN; LOCK TABLE "Report" IN SHARE MODE"#).await;
    let body = br#"{"text":"some more"}"#.to_vec();
    let gone = send(&cx, request("r2", Some(P), body));
    let gone = tokio::time::timeout(Duration::from_millis(900), gone).await;
    assert!(gone.is_err());
    run(&mut other, "COMMIT").await;
    let mut kept = false;
    for _ in 0..200 {
        let state = state(&mut owner, &base).await;
        kept = state.iter().any(|row| row.ends_with("]\nsome more"));
        if kept {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(kept);
}
