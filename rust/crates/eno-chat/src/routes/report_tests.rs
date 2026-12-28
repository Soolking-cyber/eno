//! `/api/report` and `/api/report/appeal` against what TypeScript answered and left in the tables (`oracle/route.ts`). There the caller was
//! mocked; here a token names the same person and a stand-in auth server accepts it.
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
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use js_compat::{base64, json};
use regress::Regex;
use serde::Deserialize;
use serde_json::json;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;
use crate::routes::report_appeal::{self, Appeal};

const NOWHERE: &str = "postgresql://nobody@127.0.0.1:1/none";
const P: &str = "00000000-0000-4000-8000-000000000001";

/// The auth server: the user of a token is the one it names.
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
            let head = String::from_utf8(head).unwrap();
            let named = head.split("Bearer ").nth(1);
            let named = named.and_then(|token| token.split('.').nth(1));
            let claims = base64::decode_lenient(named.unwrap_or_default());
            let claims: Value = serde_json::from_slice(&claims).unwrap_or_default();
            let id = claims["sub"]
                .as_str()
                .filter(|id| Uuid::try_parse(id).is_ok());
            let phone = &claims["phone_confirmed_at"];
            let user = json!({ "id": id.unwrap_or(P), "email": "p@example.test", "phone_confirmed_at": phone });
            let user = user.to_string();
            let size = user.len();
            let head = format!(
                "HTTP/1.1 200 X\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {size}\r\n\r\n"
            );
            stream.write_all((head + &user).as_bytes()).ok();
        }
    });
    base
}

fn cx(database: &str, base: &str, gates: &str) -> Cx {
    let settings = [
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("NEXT_PUBLIC_SUPABASE_URL", base),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
        ("NEXT_PUBLIC_APP_REVIEW_GATES", gates),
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
    token_of(sub, &Value::Null)
}

fn token_of(sub: &str, phone_confirmed_at: &Value) -> String {
    let part = |value: Value| base64::encode_url(value.to_string().as_bytes());
    let head = part(json!({ "alg": "HS256" }));
    let claims = part(
        json!({ "exp": 4_102_444_800_u64, "sub": sub, "phone_confirmed_at": phone_confirmed_at }),
    );
    format!("{head}.{claims}.{}", part(json!("s")))
}

async fn send(cx: &Cx, request: Request) -> (u16, HeaderMap, String) {
    let all = routes().merge(report_appeal::routes());
    let answer = Handler::call(any_service(all.with_state(cx.clone())), request, ()).await;
    let (head, body) = answer.into_parts();
    let body = to_bytes(body, 1 << 20).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    (head.status.as_u16(), head.headers, body)
}

#[tokio::test]
async fn other_methods_answer_as_next_does() {
    let cx = cx(NOWHERE, "http://127.0.0.1:1", "");
    for path in ["/api/report", "/api/report/appeal"] {
        for (method, status, text) in [
            ("GET", 405, ""),
            ("HEAD", 405, ""),
            ("PUT", 405, ""),
            ("PATCH", 405, ""),
            ("DELETE", 405, ""),
            ("OPTIONS", 204, ""),
            ("POST", 401, r#"{"error":"auth_required"}"#),
        ] {
            let request = Request::builder().method(method).uri(path);
            let request = request.body(Body::empty()).unwrap();
            let (got, head, body) = send(&cx, request).await;
            assert_eq!((got, &*body), (status, text), "{method} {path}");
            if method == "OPTIONS" {
                assert_eq!(head[header::ALLOW], "OPTIONS, POST");
            }
        }
    }
}

#[test]
fn the_limits_are_those_of_the_typescript_code() {
    let file = include_str!("../../../../contract/rate-limits.json");
    let file: Value = serde_json::from_str(file).unwrap();
    for (path, limit) in [
        ("src/app/api/report/route.ts", PER_REPORTER),
        (
            "src/app/api/report/appeal/route.ts",
            report_appeal::PER_PERSON,
        ),
    ] {
        let mut sites = file["sites"].as_array().unwrap().iter();
        let site = sites.find(|site| site["file"] == path).unwrap();
        assert_eq!((&site["window"], limit.window_sec), (&json!("1 h"), 3600));
        let theirs = json!([site["bucket"], site["limit"], site["strict"]]);
        assert_eq!(theirs, json!([limit.bucket, limit.max, limit.strict]));
    }
}

// ── The recording ──

#[derive(Deserialize)]
struct Recorded {
    name: String,
    /// What differs from the ordinary case of the base.
    #[serde(default)]
    sql: String,
    gates: Option<String>,
    /// What takes something away before each step, and what brings it back.
    away: Option<[String; 2]>,
    steps: Vec<Step>,
    answers: Vec<Outcome>,
}

#[derive(Deserialize)]
struct Step {
    r: String,
    /// Not there: P. `null`: nobody.
    #[serde(default = "reporter")]
    who: Option<String>,
    body: String,
    /// A second one at the same time.
    both: Option<Both>,
    /// Where this service answers otherwise on purpose: decision 27.
    own: Option<(u16, String)>,
}

#[derive(Deserialize)]
struct Both {
    who: Option<String>,
    body: String,
}

#[derive(Debug, PartialEq, Deserialize)]
struct Outcome {
    got: Vec<(u16, String)>,
    state: Vec<String>,
}

fn reporter() -> Option<String> {
    Some(P.to_owned())
}

fn recording() -> impl Iterator<Item = Recorded> {
    let files = [
        include_str!("../../tests/fixtures/report-1.jsonl"),
        include_str!("../../tests/fixtures/report-2.jsonl"),
        include_str!("../../tests/fixtures/report-3.jsonl"),
        include_str!("../../tests/fixtures/report-4.jsonl"),
        include_str!("../../tests/fixtures/report-5.jsonl"),
        include_str!("../../tests/fixtures/report-6.jsonl"),
    ];
    let lines = files.into_iter().flat_map(str::lines);
    lines.map(|line| serde_json::from_str(line).unwrap())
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

/// Which bodies are taken at all, for those who may ask. The rest needs the database.
#[test]
fn bodies_are_read_as_typescript_reads_them() {
    let (mut taken, mut refused) = (0, 0);
    for case in recording() {
        for (step, answer) in case.steps.iter().zip(&case.answers) {
            let (status, text) = step.own.as_ref().unwrap_or(&answer.got[0]);
            let Ok(body) = json::parse_bytes(&bytes(&step.body, "")) else {
                continue;
            };
            if matches!(status, 401 | 429 | 500) || text.contains("reporting_blocked") {
                continue;
            }
            let (read, theirs) = if step.r == "report" {
                // Known, but not for a review or a help text.
                let known = body["reason"]
                    .as_str()
                    .is_some_and(|r| REASONS.contains(&r));
                let theirs = known || !text.contains("Invalid reason");
                (Said::read(&body).is_ok(), theirs)
            } else if body.get("images").is_some() {
                continue;
            } else {
                let theirs = !text.contains("missing_fields") && !text.contains("bad_request");
                (Appeal::read(&body, "").is_ok(), theirs)
            };
            assert_eq!(read, theirs, "{} {}", case.name, step.body);
            *if read { &mut taken } else { &mut refused } += 1;
        }
    }
    assert!(taken > 250 && refused > 35, "{taken} {refused}");
}

const BASE: &str = include_str!("../../tests/fixtures/report.sql");
const STATE: &str = include_str!("../../tests/fixtures/report-state.sql");

/// A connection of the owner's. `REPORT_DB` is `W/bin/fleetdb area-report-1`; it is emptied.
async fn owner() -> PgConnection {
    let url = std::env::var("REPORT_DB").unwrap();
    assert!(
        url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    PgConnection::connect(&url).await.unwrap()
}

/// The address for the routes and a connection of the owner's. `REPORT_APP_DB` is the same database with the login of `oracle/role.sh`,
/// which has the rights of the service and no more. One test at a time: the lock goes with the connection.
async fn database() -> (String, PgConnection) {
    let mut owner = owner().await;
    run(&mut owner, "SELECT pg_advisory_lock(1)").await;
    let own = std::env::var("REPORT_DB").unwrap();
    let url = std::env::var("REPORT_APP_DB").unwrap_or_else(|_| own.clone());
    let place = |url: &str| url.split_once('@').unwrap().1.to_owned();
    assert_eq!(place(&url), place(&own), "another database");
    (url, owner)
}

async fn run(owner: &mut PgConnection, sql: &str) {
    let sql = sqlx::raw_sql(AssertSqlSafe(sql.to_owned()));
    sql.execute(owner).await.unwrap();
}

fn request(r: &str, who: Option<&str>, body: Vec<u8>) -> Request {
    let path = if r == "report" {
        "report"
    } else {
        "report/appeal"
    };
    let mut request = Request::builder()
        .method("POST")
        .uri(format!("/api/{path}"));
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

#[tokio::test]
#[ignore = "needs a throwaway database and reported_content (gap:lib#5)"]
async fn answers_and_rows_as_typescript() {
    let (url, mut owner) = database().await;
    let base = auth_server();
    let id = Regex::new(r"\bc[a-z0-9]{24}\b").unwrap();
    let plain = |text: &str| id.replace_all(&text.replace(&base, "ORIGIN"), "<id>");
    let (mut steps, mut wrong) = (0, Vec::new());
    for case in recording() {
        let cx = cx(&url, &base, case.gates.as_deref().unwrap_or("ugc-safety"));
        run(&mut owner, &format!("{BASE}{}", case.sql)).await;
        assert_eq!(case.steps.len(), case.answers.len());
        for (i, (step, mut theirs)) in case.steps.iter().zip(case.answers).enumerate() {
            if let Some([away, _]) = &case.away {
                run(&mut owner, away).await;
            }
            let who = step.who.as_deref();
            let one = ask(&cx, request(&step.r, who, bytes(&step.body, &base)));
            let mut got = if let Some(both) = &step.both {
                let who = both.who.as_deref().or(who);
                let two = ask(&cx, request(&step.r, who, bytes(&both.body, &base)));
                let (one, two) = tokio::join!(one, two);
                vec![one, two]
            } else {
                vec![one.await]
            };
            if let Some([_, back]) = &case.away {
                run(&mut owner, back).await;
            }
            got.sort_by_key(|(status, _)| *status);
            for (_, text) in &mut got {
                *text = plain(text);
            }
            let state: Vec<String> = sqlx::query_scalar(AssertSqlSafe(STATE))
                .fetch_one(&mut owner)
                .await
                .unwrap();
            let mut state: Vec<_> = state.iter().map(|row| plain(row)).collect();
            // As JavaScript sorts, by UTF-16 units.
            state.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
            if let Some(own) = &step.own {
                theirs.got = vec![own.clone()];
            }
            if step.both.is_some() {
                // Which of two at once is first is chance, and so are its reason and its weight.
                let word = Regex::new(r"\|(scam\|severe|other\|minor)\|").unwrap();
                for state in [&mut state, &mut theirs.state] {
                    for row in state {
                        *row = word.replace_all(row, "|_|");
                    }
                }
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
    assert!(steps > 400);
}

/// TypeScript names no limit (decision 25).
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_long_body() {
    let (url, mut owner) = database().await;
    let cx = cx(&url, &auth_server(), "");
    run(&mut owner, BASE).await;
    for (r, size, text) in [
        ("report", 10 << 20, r#"{"error":"Invalid reason"}"#),
        ("report", (10 << 20) + 1, r#"{"error":"Invalid body"}"#),
        ("appeal", 10 << 20, r#"{"error":"missing_fields"}"#),
        ("appeal", (10 << 20) + 1, r#"{"error":"bad_request"}"#),
    ] {
        let body = [b"{}", &vec![b' '; size - 2][..]].concat();
        let got = ask(&cx, request(r, Some(P), body)).await;
        assert_eq!(got, (400, text.to_owned()), "{r} {size}");
    }
}

/// The visitor leaves while the case waits for a lock; it is kept all the same, and both sides are told.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_visitor_who_leaves() {
    let (url, mut owner) = database().await;
    let cx = cx(&url, &auth_server(), "");
    run(&mut owner, BASE).await;
    let mut other = self::owner().await;
    run(&mut other, r#"BEGIN; LOCK TABLE "Report" IN SHARE MODE"#).await;
    let body = br#"{"listingId":"l1","reason":"scam"}"#.to_vec();
    let gone = send(&cx, request("report", Some(P), body));
    let gone = tokio::time::timeout(Duration::from_millis(900), gone).await;
    assert!(gone.is_err());
    run(&mut other, "COMMIT").await;
    let mut told = 0_i64;
    for _ in 0..200 {
        told = sqlx::query_scalar(r#"SELECT count(*) FROM "Notification""#)
            .fetch_one(&mut owner)
            .await
            .unwrap();
        if told > 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(told, 2);
}

/// The listing is taken away between the look at it and the INSERT, which waits for the one who deletes.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_listing_that_goes_meanwhile() {
    let (url, mut owner) = database().await;
    let cx = cx(&url, &auth_server(), "");
    run(&mut owner, BASE).await;
    let mut other = self::owner().await;
    run(
        &mut other,
        r#"BEGIN; DELETE FROM "Listing" WHERE id = 'l1'"#,
    )
    .await;
    let body = br#"{"listingId":"l1","reason":"scam"}"#.to_vec();
    let (own, asked) = (cx.clone(), request("report", Some(P), body));
    let answer = tokio::spawn(async move { ask(&own, asked).await });
    let mut waits = false;
    for _ in 0..500 {
        waits = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_locks l JOIN pg_stat_activity a USING (pid)
               WHERE NOT l.granted AND l.locktype = 'transactionid' AND a.datname = current_database())",
        )
        .fetch_one(&mut owner)
        .await
        .unwrap();
        if waits {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(waits, "the INSERT did not wait for the deletion");
    run(&mut other, "COMMIT").await;
    let gone = r#"{"error":"Listing not found"}"#;
    assert_eq!(answer.await.unwrap(), (404, gone.to_owned()));
    let left: i64 = sqlx::query_scalar(
        r#"SELECT (SELECT count(*) FROM "Report") + (SELECT count(*) FROM "Notification")"#,
    )
    .fetch_one(&mut owner)
    .await
    .unwrap();
    assert_eq!(left, 0);
}

/// Next as far as these routes ask it: about a token it makes the account of N and says whose it is.
async fn next_app(mut owner: PgConnection) -> (Bridge, PgConnection) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    run(&mut owner, BASE).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = format!("http://{}", listener.local_addr().unwrap());
    let mut own = self::owner().await;
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            head.push(stream.read_u8().await.unwrap());
        }
        assert!(head.starts_with(b"POST /api/internal/session "));
        let row = r#"INSERT INTO "Profile" (id, email, "unsubscribeToken", "updatedAt") VALUES ('N', 'n@example.test', 'N', now())"#;
        run(&mut own, &row.replace("'N'", &format!("'{N}'"))).await;
        let body = json!({ "userId": N }).to_string();
        let size = body.len();
        let answer = format!("HTTP/1.1 200 X\r\nContent-Length: {size}\r\n\r\n{body}");
        stream.write_all(answer.as_bytes()).await.unwrap();
    });
    (Bridge::new(&at, &"s".repeat(32)).unwrap(), owner)
}

const N: &str = "00000000-0000-4000-8000-0000000000aa";

/// Somebody signed in without a row in `Profile`: Next makes it, and the report is that person's. While Next is away nothing is stored.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn an_account_without_a_profile() {
    let (url, owner) = database().await;
    let mut cx = cx(&url, &auth_server(), "");
    let (next, mut owner) = next_app(owner).await;
    let body = br#"{"listingId":"l1","reason":"scam"}"#.to_vec();
    let away = ask(&cx, request("report", Some(N), body.clone())).await;
    assert_eq!(away, (500, r#"{"error":"internal_error"}"#.to_owned()));
    let whose = r#"SELECT "reporterProfileId"::text FROM "Report""#;
    let stored: Vec<String> = sqlx::query_scalar(whose)
        .fetch_all(&mut owner)
        .await
        .unwrap();
    assert!(stored.is_empty());
    cx.bridge = next;
    let (status, _) = ask(&cx, request("report", Some(N), body)).await;
    assert_eq!(status, 201);
    let stored: Vec<String> = sqlx::query_scalar(whose)
        .fetch_all(&mut owner)
        .await
        .unwrap();
    assert_eq!(stored, [N]);
}

/// Whoever confirmed a phone after the account was made gets the points once, after the answer to a report. The appeal
/// asks only for the id (`auth: 'userId'` in TypeScript) and gives none.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_confirmed_phone_gives_its_points_once() {
    let (url, mut owner) = database().await;
    let cx = cx(&url, &auth_server(), "");
    for (r, at, times) in [
        ("report", json!("2025-01-02T03:04:05Z"), 1),
        ("appeal", json!("2025-01-02T03:04:05Z"), 0),
        ("report", Value::Null, 0),
    ] {
        run(&mut owner, BASE).await;
        // The default is 100, and nobody above 69 has points to come.
        run(&mut owner, r#"UPDATE "Profile" SET "trustScore" = 60"#).await;
        for _ in 0..2 {
            let mut asked = request(r, None, b"{}".to_vec());
            let bearer = format!("Bearer {}", token_of(P, &at)).parse().unwrap();
            asked.headers_mut().insert(header::AUTHORIZATION, bearer);
            assert_eq!(ask(&cx, asked).await.0, 400);
            let mut given = 0_i64;
            for _ in 0..50 {
                given = sqlx::query_scalar(
                    r#"SELECT count(*) FROM "TrustEvent" WHERE reason = 'phone_verified' AND "subjectProfileId"::text = $1"#,
                )
                .bind(P)
                .fetch_one(&mut owner)
                .await
                .unwrap();
                if given > times {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            assert_eq!(given, times, "{r} {at}");
        }
    }
}
