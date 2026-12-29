//! Replays what `oracle/x.ts` recorded from the TypeScript route: equal rows, equal requests and an equal stand-in for Azure
//! must give the same answers, the same calls to Azure, and leave the same rows, counters and limiter counts.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::HashSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::body::Body;
use axum::handler::Handler;
use axum::routing::{MethodRouter, any_service};
use eno_db::{DbConfig, RoleCheck};
use js_compat::json::stringify;
use sha1::{Digest, Sha1};
use sqlx::{Connection, PgConnection};

use super::*;

#[derive(Default)]
struct World {
    fail: bool,
    trace: Vec<Value>,
}

fn serve(stream: TcpStream, world: &Mutex<World>) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut length = 0;
    loop {
        let mut head = String::new();
        reader.read_line(&mut head).unwrap();
        if head.trim_end().is_empty() {
            break;
        }
        if let Some((name, value)) = head.trim_end().split_once(": ")
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.parse().unwrap();
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    let sent: Vec<String> = serde_json::from_slice::<Vec<Value>>(&body)
        .unwrap()
        .iter()
        .map(|t| t["Text"].as_str().unwrap().to_owned())
        .collect();
    let (status, out) = {
        let mut world = world.lock().unwrap();
        let joined: usize = sent.iter().map(|t| t.encode_utf16().count()).sum();
        world.trace.push(if sent.len() > 4 || joined > 300 {
            json!([sent.len(), joined])
        } else {
            json!(sent)
        });
        if world.fail {
            (400, "no".to_owned())
        } else {
            let out: Vec<Value> = sent
                .iter()
                .map(|t| json!({ "translations": [{ "text": format!("[az]{t}") }] }))
                .collect();
            (200, Value::from(out).to_string())
        }
    };
    let mut stream = stream;
    write!(
        stream,
        "HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{out}",
        out.len()
    )
    .unwrap();
}

fn azure_server(world: Arc<Mutex<World>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            serve(stream.unwrap(), &world);
        }
    });
    address
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

fn sha1(text: &str) -> String {
    hex(&Sha1::digest(text.as_bytes()))
}

fn number(v: &Value) -> usize {
    usize::try_from(v.as_u64().unwrap()).unwrap()
}

fn many(n: usize, length: usize) -> Vec<String> {
    (0..n)
        .map(|i| format!("{:a<length$}", format!("Item {i} ")))
        .collect()
}

fn body(spec: &Value) -> Vec<u8> {
    let repeat = |v: &Value| v[0].as_str().unwrap().repeat(number(&v[1]));
    if let Some(text) = spec.as_str() {
        text.into()
    } else if let Some(bytes) = spec["hex"].as_str() {
        unhex(bytes)
    } else if let Some(spec) = spec["many"].as_array() {
        let texts = many(number(&spec[0]), number(&spec[1]));
        stringify(&json!({ "texts": texts, "target": spec[2] }))
            .unwrap()
            .into()
    } else if spec["dup"].is_array() {
        let text = repeat(&spec["dup"]);
        stringify(&json!({ "texts": [text, text], "target": "ko" }))
            .unwrap()
            .into()
    } else {
        let mut out = spec["pre"].as_str().unwrap().to_owned();
        out.push_str(&repeat(&spec["rep"]));
        out.push_str(spec["post"].as_str().unwrap());
        out.into()
    }
}

/// A long text is recorded as its SHA-256 and its length in UTF-16 units.
fn assert_text(ours: &str, theirs: &Value, at: &str) {
    match theirs.as_str() {
        Some(theirs) => assert_eq!(ours, theirs, "{at}"),
        None => {
            let digest = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, ours.as_bytes());
            assert_eq!(
                (hex(digest.as_ref()), ours.encode_utf16().count()),
                (
                    theirs["sha256"].as_str().unwrap().to_owned(),
                    number(&theirs["length"])
                ),
                "{at}: {}",
                ours.chars().take(300).collect::<String>()
            );
        }
    }
}

/// Equal neighbours are stored once, with their number.
fn runs(stored: &Value) -> Vec<Value> {
    stored
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|run| std::iter::repeat_n(run[1].clone(), number(&run[0])))
        .collect()
}

/// On a connection of its own: the pool's one-statement writes refuse a change of the tables.
async fn run(admin: &mut PgConnection, sql: &'static str) {
    sqlx::query(sql).execute(admin).await.unwrap();
}

fn fault(name: &str) -> (&'static str, &'static str) {
    match name {
        "kv" => (
            "ALTER TABLE kv_store RENAME TO kv_store_x",
            "ALTER TABLE kv_store_x RENAME TO kv_store",
        ),
        "rl" => (
            "ALTER TABLE rl_window RENAME TO rl_window_x",
            "ALTER TABLE rl_window_x RENAME TO rl_window",
        ),
        "read" => (
            r#"ALTER TABLE "Translation" RENAME TO "Translation_x""#,
            r#"ALTER TABLE "Translation_x" RENAME TO "Translation""#,
        ),
        "write" => (
            r#"ALTER TABLE "Translation" ADD CONSTRAINT nope CHECK (false) NOT VALID"#,
            r#"ALTER TABLE "Translation" DROP CONSTRAINT nope"#,
        ),
        other => panic!("{other}"),
    }
}

async fn seed(admin: &mut PgConnection, text: &str, target: &str, value: &str, id: &str) {
    sqlx::query(r#"INSERT INTO "Translation" (id, hash, target, value) VALUES ($1, $2, $3, $4)"#)
        .bind(id)
        .bind(sha1(text))
        .bind(target)
        .bind(value)
        .execute(admin)
        .await
        .unwrap();
}

/// What a step left behind, as the oracle reads it.
async fn left(db: &Db, seeds: &HashSet<String>) -> (String, Value, Value) {
    let rows: Vec<(String, String, String, String)> =
        sqlx::query_as(r#"SELECT hash, target, value, id FROM "Translation""#)
            .fetch_all(db)
            .await
            .unwrap();
    let mut rows: Vec<[String; 4]> = rows
        .into_iter()
        .filter(|row| !seeds.contains(&row.3))
        .map(|(hashed, target, value, id)| {
            let mut engine = sha1(&format!("{hashed}|{target}"));
            engine.truncate(24);
            let id = if id == format!("c{engine}") {
                "engine".to_owned()
            } else if id.len() == 25 && id.starts_with('c') {
                "cuid".to_owned()
            } else {
                id
            };
            [hashed, target, value, id]
        })
        .collect();
    rows.sort_by_key(|row| format!("{}{}", row[0], row[1]));
    let kv: Vec<(bool, String, i32)> = sqlx::query_as(
        "SELECT key = 'translate:chars:'||to_char(now() AT TIME ZONE 'UTC','YYYY-MM-DD'), value::text,
                round(extract(epoch FROM expires_at - now())/3600)::int FROM kv_store ORDER BY key",
    )
    .fetch_all(db)
    .await
    .unwrap();
    let rl: Vec<(String, String, i32)> = sqlx::query_as(
        "SELECT name, key, sum(count)::int FROM rl_window GROUP BY name, key ORDER BY name, key",
    )
    .fetch_all(db)
    .await
    .unwrap();
    (stringify(&rows).unwrap(), json!(kv), json!(rl))
}

fn config(azure: Option<&str>) -> Arc<Config> {
    let mut values = Vec::new();
    if let Some(endpoint) = azure {
        values.push(("AZURE_TRANSLATOR_KEY".to_owned(), "k".to_owned()));
        values.push(("AZURE_TRANSLATOR_ENDPOINT".to_owned(), endpoint.to_owned()));
    }
    Arc::new(Config::new(values))
}

/// The router as the service mounts it.
fn site(db: &Db, config: Arc<Config>) -> MethodRouter {
    any_service(routes(db.clone(), config))
}

/// A request as the guard hands it on.
fn ask(method: &str, ip: &str) -> axum::http::request::Builder {
    Request::builder()
        .method(method)
        .uri("/api/translate")
        .extension(ClientIp(ip.into()))
}

async fn send(site: &MethodRouter, request: Request) -> Response {
    Handler::call(site.clone(), request, ()).await
}

async fn replay(db: &Db, admin: &mut PgConnection, case: &Value, keyed: bool) -> usize {
    let name = case["name"].as_str().unwrap();
    run(admin, r#"TRUNCATE "Translation", kv_store, rl_window"#).await;
    let mut seeds = HashSet::new();
    for row in case["rows"].as_array().into_iter().flatten() {
        let of = |i: usize| row[i].as_str().unwrap();
        seed(admin, of(0), of(1), of(2), of(3)).await;
        seeds.insert(of(3).to_owned());
    }
    if let Some(spec) = case["seedMany"].as_array() {
        let target = spec[2].as_str().unwrap();
        for (i, text) in many(number(&spec[0]), number(&spec[1])).iter().enumerate() {
            seed(admin, text, target, &format!("v{i}"), &format!("seed{i}")).await;
            seeds.insert(format!("seed{i}"));
        }
    }
    if let Some(budget) = case["budget"].as_i64() {
        sqlx::query(
            "INSERT INTO kv_store(key, value, expires_at)
             VALUES ('translate:chars:'||to_char(now() AT TIME ZONE 'UTC','YYYY-MM-DD'), to_jsonb($1::int8), now() + interval '1 day')",
        )
        .bind(budget)
        .execute(&mut *admin)
        .await
        .unwrap();
    }
    // A limiter case must not start just before its window turns.
    let second = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
        % 60;
    if case["window"] == true && second > 45 {
        tokio::time::sleep(Duration::from_secs(61 - second)).await;
    }

    let world = Arc::new(Mutex::new(World::default()));
    let endpoint = azure_server(world.clone());
    // One router a case, and with it one translator.
    let site = site(db, config(keyed.then_some(endpoint.as_str())));
    let (steps, got) = (runs(&case["steps"]), runs(&case["got"]));
    for (n, (step, want)) in steps.iter().zip(&got).enumerate() {
        let at = format!("{name} step {n}");
        {
            let mut world = world.lock().unwrap();
            world.trace.clear();
            world.fail = step["provider"] == "fail";
        }
        let ip = step["ip"].as_str().unwrap_or("203.0.113.5");
        let mut request = ask("POST", ip);
        if let Some(length) = step["length"].as_u64() {
            request = request.header("content-length", length);
        }
        let body = step
            .get("body")
            .map_or_else(Body::empty, |spec| Body::from(self::body(spec)));
        let fault = step["fault"].as_str().map(fault);
        if let Some((broken, _)) = fault {
            run(admin, broken).await;
        }
        let response = send(&site, request.body(body).unwrap()).await;
        if let Some((_, mended)) = fault {
            run(admin, mended).await;
        }
        assert_eq!(
            u64::from(response.status().as_u16()),
            want["status"].as_u64().unwrap(),
            "{at}"
        );
        let headers: Vec<(&str, &str)> = response
            .headers()
            .iter()
            .filter(|(name, _)| *name != "content-length")
            .map(|(name, value)| (name.as_str(), value.to_str().unwrap()))
            .collect();
        assert_eq!(json!(headers), want["headers"], "{at}");
        let text = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        assert_text(std::str::from_utf8(&text).unwrap(), &want["body"], &at);
        let trace = Value::from(std::mem::take(&mut world.lock().unwrap().trace));
        assert_eq!(trace, want["trace"], "{at}");
        let (rows, kv, rl) = left(db, &seeds).await;
        assert_text(&rows, &want["rows"], &at);
        assert_eq!(kv, want["kv"], "{at}");
        assert_eq!(rl, want["rl"], "{at}");
    }
    steps.len()
}

fn fixtures(mode: &str) -> Vec<Value> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");
    let mut out = Vec::new();
    for part in 0.. {
        let Ok(text) =
            std::fs::read_to_string(format!("{dir}/translate-route-{mode}-{part}.jsonl"))
        else {
            break;
        };
        out.extend(text.lines().map(|l| serde_json::from_str(l).unwrap()));
    }
    assert!(!out.is_empty(), "{mode}");
    out
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_as_typescript() {
    let url = std::env::var("ENO_FLEET_DB_URL").expect("ENO_FLEET_DB_URL");
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the fleet's database"
    );
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let (mut cases, mut steps) = (0, 0);
    for (mode, keyed) in [("keyed", true), ("keyless", false)] {
        for case in fixtures(mode) {
            steps += replay(&db, &mut admin, &case, keyed).await;
            cases += 1;
        }
    }
    println!("{cases} cases, {steps} steps");
    assert!(cases == 87 && steps > 220, "{cases} {steps}");
}

#[tokio::test]
async fn numbers_only_javascript_reads_fail_like_broken_json() {
    // TypeScript reads both of these; here they are a body that cannot be read (decision 21).
    for body in [
        r#"{"texts":[],"target":"ko","x":1e999}"#.to_owned(),
        format!(
            r#"{{"texts":[],"target":"ko","x":{}{}}}"#,
            "[".repeat(200),
            "]".repeat(200)
        ),
    ] {
        let db = Db::open(
            &DbConfig::new("postgresql://postgres@127.0.0.1:1/none")
                .unwrap()
                .role_check(RoleCheck::Off),
        )
        .unwrap();
        let translator = Translator::shared(db.clone(), &config(None));
        let request = Request::new(Body::from(body));
        let response = answer(db, translator, "1".into(), request, None).await;
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    }
}

#[test]
fn only_falsy_values_that_are_no_string_are_echoed() {
    for (value, is) in [
        (json!(null), true),
        (json!(false), true),
        (json!(0), true),
        (json!(-0.0), true),
        (json!(true), false),
        (json!(1), false),
        (json!([]), false),
        (json!({}), false),
    ] {
        assert_eq!(falsy(&value), is, "{value}");
    }
}

#[tokio::test]
async fn other_methods_are_answered_as_next_does() {
    let away = DbConfig::new("postgresql://postgres@127.0.0.1:1/none").unwrap();
    let site = site(&Db::open(&away).unwrap(), config(None));
    for (method, status, allow) in [
        ("OPTIONS", 204, Some("OPTIONS, POST")),
        ("GET", 405, None),
        ("HEAD", 405, None),
        ("PUT", 405, None),
        ("DELETE", 405, None),
    ] {
        let request = ask(method, "203.0.113.5").body(Body::empty()).unwrap();
        let response = send(&site, request).await;
        assert_eq!(response.status().as_u16(), status, "{method}");
        let got = response.headers().get("allow");
        assert_eq!(got.map(|v| v.to_str().unwrap()), allow, "{method}");
    }
}

#[tokio::test(start_paused = true)]
async fn only_large_bodies_wait_for_each_other() {
    let large = Arc::new(Semaphore::new(LARGE_AT_ONCE));
    let asks = async |length: Option<usize>| {
        let mut headers = HeaderMap::new();
        if let Some(length) = length {
            headers.insert(header::CONTENT_LENGTH, length.into());
        }
        place(large.clone(), &headers).await
    };
    let mut held = Vec::new();
    for length in [Some(JSON_BODY_CAP + 1), Some(MAX_BODY_BYTES), None, None] {
        held.push(asks(length).await.unwrap().unwrap());
    }
    for length in [0, JSON_BODY_CAP, MAX_BODY_BYTES + 1] {
        assert!(asks(Some(length)).await.unwrap().is_none(), "{length}");
    }
    let refused = asks(Some(MAX_BODY_BYTES)).await.unwrap_err();
    assert_eq!(refused.status(), StatusCode::TOO_MANY_REQUESTS);
    held.pop();
    assert!(asks(None).await.unwrap().is_some());
}
