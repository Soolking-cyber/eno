//! A call from the ringing on, through the whole server on a real connection, with the service's own login and exactly the rights of
//! `scripts/db-gate/grants.toml`. What it answers, stores, sends to devices and asks of the relay was recorded from the TypeScript routes in
//! `calls/cases-*.jsonl`; there only the session, the push service and the relay were stand-ins, as here.

mod common;
mod signed_in;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use eno_calls::server_config::reset_calls_config_cache;
use serde::Deserialize;
use serde_json::Value;
use signed_in::*;
use sqlx::{AssertSqlSafe, Connection, Executor, PgConnection};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
};

const WORLD: &str = include_str!("calls/world.sql");
const LEFT: &str = include_str!("calls/left.sql");
const CASES: [&str; 5] = [
    include_str!("calls/cases-1.jsonl"),
    include_str!("calls/cases-2.jsonl"),
    include_str!("calls/cases-3.jsonl"),
    include_str!("calls/cases-4.jsonl"),
    include_str!("calls/cases-5.jsonl"),
];

#[derive(Deserialize)]
struct Step {
    who: Option<String>,
    m: Option<String>,
    p: String,
    b: Option<String>,
    sql: Option<String>,
    mint: Option<Mint>,
}

#[derive(Clone, Deserialize)]
struct Mint {
    status: u16,
    body: String,
}

impl Default for Mint {
    fn default() -> Self {
        let body = r#"{"iceServers":[{"urls":["stun:s"]},{"urls":["turn:t:3478?transport=udp","turn:t:53","turns:t:443"],"username":"u-1","credential":"c/1"}]}"#;
        Self {
            status: 200,
            body: body.to_owned(),
        }
    }
}

/// Status, body, pushes, questions to the relay, and the rows that are left.
type Expected = (u16, String, Vec<Value>, Vec<String>, String);
type Case = (String, String, Vec<Step>, Vec<Expected>);

/// The relay, with what it was asked and what it answers when a login is wanted; and Next, with the pushes it was handed.
#[derive(Default)]
struct Relay {
    known: Arc<SignIns>,
    asked: Mutex<Vec<String>>,
    mint: Mutex<Mint>,
    pushed: Mutex<Vec<Value>>,
}

impl Relay {
    async fn start(known: Arc<SignIns>) -> (String, Arc<Self>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("address"));
        let relay = Arc::new(Self {
            known,
            ..Self::default()
        });
        let own = relay.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(serve(stream, own.clone()));
            }
        });
        (base, relay)
    }

    fn asked(&self) -> Vec<String> {
        let mut asked = self.asked.lock().expect("lock").clone();
        asked.sort();
        asked
    }
}

async fn serve(stream: TcpStream, relay: Arc<Relay>) {
    let mut stream = BufReader::new(stream);
    let mut head = Vec::new();
    loop {
        let mut line = String::new();
        stream.read_line(&mut line).await.expect("line");
        match line.trim_end() {
            "" => break,
            line => head.push(line.to_owned()),
        }
    }
    let header = |name: &str| {
        let mut lines = head.iter().filter_map(|line| line.split_once(": "));
        let found = lines.find(|(key, _)| key.eq_ignore_ascii_case(name));
        found.map_or("", |(_, value)| value)
    };
    let mut body = vec![0; header("content-length").parse().unwrap_or(0)];
    stream.read_exact(&mut body).await.expect("body");
    let first = head[0].trim_end_matches(" HTTP/1.1");
    let body = String::from_utf8(body).expect("text");
    if first == "POST /api/internal/push" {
        let push = serde_json::from_str(&body).expect("json");
        relay.pushed.lock().expect("lock").push(push);
        let done = "HTTP/1.1 200 x\r\nConnection: close\r\nContent-Length: 2\r\n\r\n{}";
        let _ = stream.write_all(done.as_bytes()).await;
        return;
    }
    if first == "POST /api/internal/session" {
        // Once for each session, before it is believed. No part of the recording.
        let head = head.join("\n");
        let sent = format!("{head}{}", cookie_of(&head));
        let people = relay.known.people.lock().expect("lock").clone();
        let who = people.iter().find(|(token, _)| sent.contains(*token));
        let body = serde_json::json!({ "userId": who.map(|(_, person)| person) }).to_string();
        let length = body.len();
        let known = format!(
            "HTTP/1.1 200 x\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {length}\r\n\r\n{body}"
        );
        let _ = stream.write_all(known.as_bytes()).await;
        return;
    }
    let asked = format!("{first} {} {body}", header("authorization"));
    relay
        .asked
        .lock()
        .expect("lock")
        .push(asked.trim_end().to_owned());
    let mint = relay.mint.lock().expect("lock").clone();
    let answer = if first.ends_with("/revoke") {
        "HTTP/1.1 204 x\r\nConnection: close\r\n\r\n".to_owned()
    } else {
        let (status, length) = (mint.status, mint.body.len());
        format!(
            "HTTP/1.1 {status} x\r\nConnection: close\r\nContent-Length: {length}\r\n\r\n{}",
            mint.body
        )
    };
    let _ = stream.write_all(answer.as_bytes()).await;
}

struct Site {
    owner: PgConnection,
    relay: Arc<Relay>,
    address: std::net::SocketAddr,
    tokens: HashMap<String, String>,
}

impl Site {
    async fn start() -> Self {
        let stand = Stand::start().await;
        let (base, relay) = Relay::start(stand.known.clone()).await;
        let service = server_with(
            &stand,
            &[
                ("CF_TURN_KEY_ID", "key/id"),
                ("CF_TURN_KEY_API_TOKEN", "word"),
                ("ENO_RS_FAKE_SERVICES", &base),
                ("ENO_NEXT_URL", &base),
            ],
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let address = listener.local_addr().expect("address");
        tokio::spawn(async move { axum::serve(listener, service).await });
        let person = |who: &str| format!("00000000-0000-4000-8000-0000000000b{who}");
        let tokens =
            ["1", "2", "3", "5", "7", "8"].map(|who| (who.to_owned(), stand.sign_in(&person(who))));
        Self {
            owner: common::owner().await,
            relay,
            address,
            tokens: tokens.into(),
        }
    }

    async fn sql(&mut self, sql: &str) {
        let done = self
            .owner
            .execute(sqlx::raw_sql(AssertSqlSafe(sql.to_owned())))
            .await;
        done.unwrap_or_else(|error| panic!("{error}: {sql}"));
    }

    /// All that is left, and its mark in the recording.
    async fn left(&mut self) -> (String, String) {
        let sql = format!("SELECT rows, left(md5(rows), 12) FROM ({LEFT}) l (rows)");
        let left = sqlx::query_as(AssertSqlSafe(sql))
            .fetch_one(&mut self.owner)
            .await;
        left.expect("rows")
    }

    async fn ask(&self, step: &Step, by_app: bool) -> Answer {
        let mut line = Line(TcpStream::connect(self.address).await.expect("connect"));
        let token = step.who.as_ref().map(|who| self.tokens[who].as_str());
        let by = match token {
            None => By::Nobody,
            Some(token) if by_app => By::App(token),
            Some(token) => By::Browser(token),
        };
        let path = format!("/api/calls/{}", step.p);
        let method = step.m.as_deref().unwrap_or("GET");
        match &step.b {
            Some(body) => line.send_body(method, &path, by, "", body).await,
            None => line.send(method, &path, by).await,
        }
        line.answer(true).await
    }

    fn pushed(&self) -> Vec<Value> {
        self.relay.pushed.lock().expect("lock").clone()
    }
}

/// The body with `change` made to the value of a field, which is text or a number. The rest stays as it was sent, the order too.
fn with(body: &str, field: &str, change: impl Fn(&str) -> String) -> String {
    let name = format!("\"{field}\":");
    let Some((before, rest)) = body.split_once(&name) else {
        return body.to_owned();
    };
    let end = rest.find([',', '}']).unwrap_or(rest.len());
    let (value, after) = rest.split_at(end);
    format!("{before}{name}{}{after}", change(value))
}

/// Times, and what counts down, as the recorder writes them.
fn mask(body: &str) -> String {
    let mut said = body.to_owned();
    for name in ["ringingAt", "connectedAt", "expiresAt"] {
        said = with(&said, name, |value| match value {
            "null" => value.to_owned(),
            _ => r#""T""#.to_owned(),
        });
    }
    for name in ["ringRemainingMs", "capInMs"] {
        said = with(&said, name, |value| match value.parse::<u64>() {
            Ok(ms) => format!(r#""~{}""#, ms.div_ceil(10_000)),
            Err(_) => value.to_owned(),
        });
    }
    said
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_call_is_what_it_is_in_typescript() {
    let mut site = Site::start().await;
    let (mut steps, mut answered, mut wrong) = (0, 0, Vec::new());
    for line in CASES.iter().flat_map(|file| file.lines()) {
        let (name, sql, todo, expected): Case = serde_json::from_str(line).expect("case");
        site.sql(WORLD).await;
        site.sql(&sql).await;
        assert_eq!(todo.len(), expected.len());
        for (step, (status, body, pushes, asked, rows)) in todo.iter().zip(&expected) {
            if let Some(sql) = &step.sql {
                site.sql(sql).await;
            }
            reset_calls_config_cache();
            site.relay.pushed.lock().expect("lock").clear();
            site.relay.asked.lock().expect("lock").clear();
            *site.relay.mint.lock().expect("lock") = step.mint.clone().unwrap_or_default();
            let answer = site.ask(step, steps % 2 == 0).await;
            steps += 1;
            answered += usize::from(answer.status == 200);
            assert_eq!(answer.header("cache-control"), ["private, no-store"]);
            // What is owed after an answer comes a little later.
            let began = Instant::now();
            let mut left = site.left().await;
            while began.elapsed() < Duration::from_secs(4)
                && (left.1 != *rows
                    || site.pushed().len() < pushes.len()
                    || site.relay.asked().len() < asked.len())
            {
                tokio::time::sleep(Duration::from_millis(5)).await;
                left = site.left().await;
            }
            let said = mask(&answer.body);
            if answer.status != *status
                || said != *body
                || site.pushed() != *pushes
                || site.relay.asked() != *asked
                || left.1 != *rows
            {
                wrong.push(format!(
                    "{name}: {:?} {} {}\n  said     {} {said}\n  expected {status} {body}\n  pushed   {:?}\n  expected {pushes:?}\n  asked    {:?}\n  expected {asked:?}\n  rows {} {}",
                    step.who, step.p, step.b.as_deref().unwrap_or_default().chars().take(200).collect::<String>(), answer.status, site.pushed(), site.relay.asked(), left.1 == *rows, left.0
                ));
                break;
            }
        }
    }
    site.sql(WORLD).await;
    assert!(
        wrong.is_empty(),
        "{} of the cases\n{}",
        wrong.len(),
        wrong
            .iter()
            .take(12)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
    assert!(steps > 400 && answered > 150, "{steps} {answered}");
    println!("{steps} steps");
    a_long_signal_reaches_the_other_phone(&mut site).await;
    two_answers_at_once(&mut site).await;
    an_answer_waits_for_the_lock_of_next(&mut site).await;
    site.sql(WORLD).await;
}

const CALL: &str = "c1111111-1111-4111-8111-11111111111a";

fn answer_from(tab: &str) -> Step {
    Step {
        who: Some("2".to_owned()),
        m: Some("POST".to_owned()),
        p: format!("{CALL}/accept"),
        b: Some(format!(r#"{{"v":2,"tabId":"{tab}"}}"#)),
        sql: None,
        mint: None,
    }
}

/// The route takes 96 K characters, more than the guard before it lets through to most routes. Blanks between the fields count.
async fn a_long_signal_reaches_the_other_phone(site: &mut Site) {
    site.sql(WORLD).await;
    site.sql(r#"SELECT pg_temp.a_call('{"state":"accepted"}')"#)
        .await;
    reset_calls_config_cache();
    let event = format!(
        r#""v":2,"callId":"{CALL}","idempotencyKey":"k-long","tabId":"tab-b","kind":"hold","payload":{{"seq":1}}}}"#
    );
    let signal = |length: usize| Step {
        who: Some("2".to_owned()),
        m: Some("POST".to_owned()),
        p: format!("{CALL}/signal"),
        b: Some(format!("{{{}{event}", " ".repeat(length - 1 - event.len()))),
        sql: None,
        mint: None,
    };
    let too_long = site.ask(&signal(96 * 1024 + 1), true).await;
    assert_eq!(
        (too_long.status, too_long.body.as_str()),
        (400, r#"{"error":"bad_request"}"#)
    );
    let taken = site.ask(&signal(96 * 1024), true).await;
    let taken = (taken.status, taken.body.as_str());
    assert_eq!(taken, (200, r#"{"ok":true,"duplicate":false}"#));
}

/// One tab gets the call, and the login that was made for each of the others is taken back.
async fn two_answers_at_once(site: &mut Site) {
    for _ in 0..10 {
        site.sql(WORLD).await;
        site.sql("SELECT pg_temp.a_call('{}')").await;
        reset_calls_config_cache();
        site.relay.asked.lock().expect("lock").clear();
        let tabs = ["tab-1", "tab-2", "tab-3"].map(answer_from);
        let (one, two, three) = tokio::join!(
            site.ask(&tabs[0], true),
            site.ask(&tabs[1], true),
            site.ask(&tabs[2], false)
        );
        let mut statuses = [one.status, two.status, three.status];
        statuses.sort_unstable();
        assert_eq!(statuses, [200, 409, 409]);
        let began = Instant::now();
        let count = |site: &Site, what: &str| {
            let asked = site.relay.asked();
            asked.iter().filter(|line| line.contains(what)).count()
        };
        // Whoever came after the answer was there made no login.
        while count(site, "/revoke") + 1 < count(site, "/generate-ice-servers")
            && began.elapsed() < Duration::from_secs(4)
        {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(
            count(site, "/revoke") + 1,
            count(site, "/generate-ice-servers")
        );
        let held: Vec<(String, String)> = sqlx::query_as(
            "SELECT s.callee_tab, l.profile_id::text FROM call_session s JOIN call_lock l ON l.call_id = s.id WHERE s.state = 'accepted'",
        )
        .fetch_all(&mut site.owner)
        .await
        .expect("rows");
        assert_eq!(held.len(), 1, "{held:?}");
        assert!(held[0].1.ends_with("b2"));
    }
}

/// `lockPeople` of the TypeScript app holds the same lock, so a start there and an answer here cannot both find a person free.
async fn an_answer_waits_for_the_lock_of_next(site: &mut Site) {
    site.sql(WORLD).await;
    site.sql("SELECT pg_temp.a_call('{}')").await;
    reset_calls_config_cache();
    let mut next = common::owner().await;
    let mut held = next.begin().await.expect("begin");
    let lock = "SELECT pg_advisory_xact_lock(hashtextextended('eno-call-person:00000000-0000-4000-8000-0000000000b2', 0))";
    held.execute(lock).await.expect("lock");
    let answer = answer_from("tab-1");
    let mut asked = std::pin::pin!(site.ask(&answer, true));
    let early = tokio::time::timeout(Duration::from_millis(700), &mut asked).await;
    assert!(early.is_err(), "it did not wait");
    held.commit().await.expect("commit");
    assert_eq!(asked.await.status, 200);
}
