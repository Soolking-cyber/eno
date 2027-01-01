//! Every write of `/api/v1` through the whole server and everything behind it, on real tables: the same answers, refreshed pages and rows as
//! TypeScript gave. `e2e/x.ts` of the unit `v1-writes` made the cases. Outside there is nobody on either side: no model, no storage, no index.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::{
    collections::{BTreeMap, BTreeSet},
    os::unix::fs::PermissionsExt,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    Json, Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode},
    routing::{get, post},
};
use eno_db::{Db, DbConfig, DbTime, RoleCheck};
use eno_guard::Guard;
use eno_oauth::auth::hash_api_key;
use eno_server::{app, partner_writes, pilot, settings};
use serde::Deserialize;
use serde_json::Value;
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use tokio::{net::TcpListener, time::sleep};
use tower::ServiceExt;

const SECRET: &str = "edge";
/// Two tests empty the same database.
static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
/// Method, address, what `Allow` says of it.
const WRITES: [(&str, &str, &str); 11] = [
    ("POST", "/api/v1/listings", "GET, HEAD, OPTIONS, POST"),
    ("POST", "/api/v1/listings/bulk", "GET, HEAD, OPTIONS, POST"),
    ("POST", "/api/v1/listings/sync", "GET, HEAD, OPTIONS, POST"),
    (
        "PATCH",
        "/api/v1/listings/l1",
        "DELETE, GET, HEAD, OPTIONS, PATCH",
    ),
    (
        "DELETE",
        "/api/v1/listings/l1",
        "DELETE, GET, HEAD, OPTIONS, PATCH",
    ),
    ("POST", "/api/v1/listings/l1/status", "OPTIONS, POST"),
    ("POST", "/api/v1/listings/l1/confirm", "OPTIONS, POST"),
    ("POST", "/api/v1/media", "OPTIONS, POST"),
    ("PATCH", "/api/v1/shop", "GET, HEAD, OPTIONS, PATCH"),
    ("POST", "/api/v1/webhooks", "GET, HEAD, OPTIONS, POST"),
    ("DELETE", "/api/v1/webhooks/w1", "DELETE, OPTIONS"),
];

fn env(next: &str, name: &str) -> Option<String> {
    let value = match name {
        "EDGE_SECRET" => SECRET,
        "ENO_NEXT_URL" => next,
        "ENO_INTERNAL_SECRET" => "0123456789012345678901234567890123456789",
        "ENO_RS_FAKE_SERVICES" | "NEXT_PUBLIC_SUPABASE_URL" => "http://127.0.0.1:9",
        "ENO_RS_PARTNER_KEYS" | "ENO_RS_PARTNER_WRITES" => "on",
        "ENO_RS_FILES_KEY" => "files",
        "ADMIN_EMAILS" => "admin@example.test",
        "HIDDEN_DESK_OWNER_EMAILS" | "VISA_SHOP_OWNER_EMAIL" | "TRIP_DESK_OWNER_EMAIL" => {
            "desk@example.test"
        }
        "NEXT_PUBLIC_APP_REVIEW_GATES" => "",
        "NEXT_PUBLIC_APP_URL" => "https://eno.vn",
        "NEXT_PUBLIC_ENO_EDITION" => "marketplace",
        "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY" => "public",
        "NODE_ENV" => "production",
        "ENO_PHOTO_HELPER" => return Some(std::env::current_exe().unwrap().display().to_string()),
        _ => return None,
    };
    Some(value.to_owned())
}

fn server(var: impl Fn(&str) -> Option<String>, db: Db) -> Router {
    let guard = Guard::new(settings(&var).unwrap()).unwrap();
    app(guard, pilot(&var).unwrap(), Some(db)).unwrap()
}

fn open(url: &str) -> Db {
    let config = DbConfig::new(url).unwrap().role_check(RoleCheck::Off);
    Db::open(&config).unwrap()
}

fn nowhere() -> Db {
    open("postgresql://postgres@127.0.0.1:1/none")
}

async fn ask(app: &Router, method: &str, path: &str, credential: Option<&str>) -> (u16, String) {
    let mut request = Request::builder().method(method).uri(path);
    request = request
        .header("host", "eno.vn")
        .header("x-eno-edge", SECRET);
    if let Some(credential) = credential {
        request = request.header("authorization", credential);
    }
    let request = request.body(Body::empty()).unwrap();
    let answer = app.clone().oneshot(request).await.unwrap();
    let said = ["allow", "x-accel-redirect"]
        .into_iter()
        .find_map(|name| answer.headers().get(name));
    let said = said.map_or("", |said| said.to_str().unwrap()).to_owned();
    (answer.status().as_u16(), said)
}

/// The reads stay as they are beside the writes, and an access token goes on to Next before anything is asked of the database.
#[tokio::test]
async fn the_writes_stand_beside_the_reads() {
    let app = server(|name| env("http://127.0.0.1:1", name), nowhere());
    for (method, path, allow) in WRITES {
        for asked in ["OPTIONS", "PROBE"] {
            let (status, said) = ask(&app, asked, path, None).await;
            let expected = if asked == "OPTIONS" { 204 } else { 405 };
            assert_eq!((status, &*said), (expected, allow), "{asked} {path}");
        }
        assert_eq!(
            ask(&app, method, path, None).await.0,
            401,
            "{method} {path}"
        );
        let token = ask(&app, method, path, Some("Bearer a.b.c")).await;
        let next = (200, "@eno_rs_to_next".to_owned());
        assert_eq!(token, next, "{method} {path}");
    }
    for path in ["/api/v1/listings", "/api/v1/shop", "/api/v1/webhooks"] {
        assert_eq!(ask(&app, "GET", path, None).await.0, 401, "{path}");
    }
    assert_eq!(ask(&app, "PUT", "/api/v1/listings/l1", None).await.0, 405);
}

/// Without the switch, a setting or the reads only the reads are there.
#[tokio::test]
async fn the_writes_wait_for_their_switch_and_every_setting() {
    let with = |changed: &'static str, to: Option<&'static str>| {
        move |name: &str| {
            if name == changed {
                to.map(str::to_owned)
            } else {
                env("http://127.0.0.1:1", name)
            }
        }
    };
    assert!(partner_writes(with("", None)).unwrap().is_some());
    for off in [None, Some(""), Some("off")] {
        let off = partner_writes(with("ENO_RS_PARTNER_WRITES", off));
        assert!(off.unwrap().is_none());
    }
    for (changed, to) in [
        ("ENO_RS_PARTNER_WRITES", Some("true")),
        ("ENO_RS_PARTNER_KEYS", None),
        ("ENO_NEXT_URL", None),
        ("ENO_INTERNAL_SECRET", None),
        ("ENO_RS_FILES_KEY", None),
        ("ADMIN_EMAILS", None),
        ("HIDDEN_DESK_OWNER_EMAILS", Some(" , ")),
        ("NEXT_PUBLIC_APP_URL", Some("")),
        ("NEXT_PUBLIC_ENO_EDITION", None),
        ("NEXT_PUBLIC_SUPABASE_URL", None),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", None),
        ("ENO_PHOTO_HELPER", Some("/no/such/program")),
    ] {
        let error = partner_writes(with(changed, to)).err().unwrap();
        let named = if changed == "ENO_PHOTO_HELPER" {
            "photo process"
        } else {
            changed
        };
        assert!(error.contains(named), "{changed}: {error}");
        let app = server(with(changed, to), nowhere());
        let there = ask(&app, "PROBE", "/api/v1/listings/l1/status", None).await;
        assert_eq!(there.0, 404, "{changed}");
        if changed == "ENO_RS_FILES_KEY" {
            let post = ask(&app, "POST", "/api/v1/listings", None).await;
            assert_eq!(post.0, 405);
            assert_eq!(ask(&app, "GET", "/api/v1/listings", None).await.0, 401);
        }
    }
}

#[derive(Deserialize)]
struct Start {
    setup: Vec<String>,
    state: String,
    headers: Vec<String>,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    steps: Vec<Step>,
    answers: Vec<Answer>,
    left: String,
}

#[derive(Deserialize)]
struct Step {
    m: String,
    p: String,
    h: BTreeMap<String, String>,
    b: Option<String>,
    #[serde(default)]
    sql: Vec<String>,
}

/// Status, headers, body, refreshed pages.
type Answer = (u16, BTreeMap<String, String>, String, BTreeSet<String>);

/// `{K:a}` is the key of the letter a, `{H:a}` its hash, `{PAD:n}` n times x.
fn fill(text: &str) -> String {
    let mut out = text.to_owned();
    while let Some((before, rest)) = out.split_once("{PAD:") {
        let (many, after) = rest.split_once('}').unwrap();
        out = format!("{before}{}{after}", "x".repeat(many.parse().unwrap()));
    }
    for letter in 'a'..='z' {
        let key = format!("eno_live_{}", letter.to_string().repeat(32));
        out = out.replace(&format!("{{K:{letter}}}"), &key);
        out = out.replace(&format!("{{H:{letter}}}"), &hash_api_key(&key));
    }
    out
}

/// What stands between each `before` and the first character after it that `goes` refuses is `word`.
fn replaced(text: &str, before: &str, goes: fn(char) -> bool, word: &str) -> String {
    let mut pieces = text.split(before);
    let mut out = pieces.next().unwrap_or_default().to_owned();
    for piece in pieces {
        out += before;
        out += word;
        out += piece.trim_start_matches(goes);
    }
    out
}

/// Without what is made at random or is a moment of now.
fn plain(text: &str) -> String {
    let quoted = |c: char| c != '"';
    let text = replaced(text, "whsec_", quoted, "");
    let text = replaced(&text, "\"created_at\":\"", quoted, "NOW");
    let text = replaced(&text, "reset=", |c| c.is_ascii_digit(), "R");
    // The limit of a day stands under that day.
    let day = |c: char| c.is_ascii_digit() || c == '-';
    let text = replaced(&text, "marketplace:", day, "DAY");
    let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let words = text.split_inclusive(|c: char| !is_word(c));
    let words = words.map(|word| {
        let (id, rest) = word.split_at(word.trim_end_matches(|c| !is_word(c)).len());
        let small = id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
        let new = id.len() == 25 && id.starts_with('c') && small;
        if new {
            format!("NEW{rest}")
        } else {
            word.to_owned()
        }
    });
    words.collect()
}

/// The rows by what they hold: the ids that ordered them are made at random.
fn in_order(rows: &Value) -> Vec<String> {
    let mut rows: Vec<String> = rows
        .as_array()
        .unwrap()
        .iter()
        .map(Value::to_string)
        .collect();
    rows.sort();
    rows
}

type Pages = Arc<Mutex<BTreeSet<String>>>;

/// Next's side of the page refresh.
async fn next(pages: Pages) -> String {
    let purge = async move |Json(asked): Json<Value>| {
        let paths = asked["paths"].as_array().cloned().unwrap_or_default();
        let paths = paths.iter().filter_map(Value::as_str).map(plain);
        pages.lock().unwrap().extend(paths);
        (StatusCode::OK, Json(serde_json::json!({ "ok": true })))
    };
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let next = Router::new().route("/api/internal/purge", post(purge));
    tokio::spawn(async move { axum::serve(listener, next).await });
    base
}

fn recorded() -> (Start, Vec<Case>) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let read = |n: usize| std::fs::read_to_string(dir.join(format!("partner-writes-{n}.jsonl")));
    let all: String = (1..).map_while(|n| read(n).ok()).collect();
    let (start, cases) = all.split_once('\n').unwrap();
    let cases = cases
        .lines()
        .map(|line| serde_json::from_str(line).unwrap());
    (serde_json::from_str(start).unwrap(), cases.collect())
}

async fn run(admin: &mut PgConnection, statements: &[String]) {
    for sql in statements {
        let sql = AssertSqlSafe(fill(sql));
        sqlx::raw_sql(sql).execute(&mut *admin).await.unwrap();
    }
}

/// `PARTNER_WRITES_DB="$(fleetdb …)"`; `PARTNER_WRITES_CASES` picks those whose name begins with one of these, and `PARTNER_WRITES_LOGIN` is the
/// login the server has there instead of the owner's.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_answers_pages_and_rows_as_typescript() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let url = std::env::var("PARTNER_WRITES_DB").unwrap();
    let ours = "postgresql://postgres@127.0.0.1:5571/eno_gate_u_";
    assert!(url.starts_with(ours), "not a throwaway database");
    let picked = std::env::var("PARTNER_WRITES_CASES").unwrap_or_default();
    let is_picked = |case: &&Case| picked.split(',').any(|name| case.name.starts_with(name));
    let login = std::env::var("PARTNER_WRITES_LOGIN").unwrap_or_else(|_| "postgres".to_owned());
    let served = url.replacen("//postgres@", &format!("//{login}@"), 1);
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let pages = Pages::default();
    let base = next(pages.clone()).await;
    let (start, cases) = recorded();
    let (mut wrong, mut steps) = (Vec::new(), 0);
    for case in cases.iter().filter(is_picked) {
        // The limits count by the minute.
        while DbTime::now().millis() % 60_000 > 45_000 {
            sleep(Duration::from_millis(500)).await;
        }
        run(&mut admin, &start.setup).await;
        let db = open(&served);
        let app = server(|name| env(&base, name), db.clone());
        for (n, (step, expected)) in case.steps.iter().zip(&case.answers).enumerate() {
            run(&mut admin, &step.sql).await;
            pages.lock().unwrap().clear();
            let mut request = Request::builder().method(&*step.m);
            request = request
                .uri(format!("/api/v1/{}", step.p))
                .header("host", "eno.vn");
            for (name, value) in &step.h {
                request = request.header(name, fill(value));
            }
            let body = fill(step.b.as_deref().unwrap_or_default());
            let answer = app.clone().oneshot(request.body(Body::from(body)).unwrap());
            let (parts, body) = answer.await.unwrap().into_parts();
            let body = to_bytes(body, 1 << 20).await.unwrap();
            let headers = start.headers.iter().filter_map(|name| {
                let value = parts.headers.get(name)?;
                Some((name.clone(), plain(value.to_str().unwrap())))
            });
            // What is left for after the answer belongs to this step.
            sleep(Duration::from_millis(100)).await;
            let got: Answer = (
                parts.status.as_u16(),
                headers.collect(),
                plain(std::str::from_utf8(&body).unwrap()),
                pages.lock().unwrap().clone(),
            );
            if got != *expected {
                let place = format!("{} {n}: {} {} {:?}", case.name, step.m, step.p, step.b);
                wrong.push(format!(
                    "{place}\n  got      {got:?}\n  expected {expected:?}"
                ));
            }
            steps += 1;
        }
        assert!(db.shutdown(Duration::from_secs(60)).await, "{}", case.name);
        let left: String = sqlx::query_scalar(AssertSqlSafe(start.state.clone()))
            .fetch_one(&mut admin)
            .await
            .unwrap();
        let [left, expected]: [Value; 2] =
            [&plain(&left), &case.left].map(|left| serde_json::from_str(left).unwrap());
        for (name, rows) in expected.as_object().unwrap() {
            let (got, rows) = (in_order(&left[name]), in_order(rows));
            if got != rows {
                let (got, rows) = (got.join("\n    "), rows.join("\n    "));
                wrong.push(format!(
                    "{}: {name}\n  got\n    {got}\n  expected\n    {rows}",
                    case.name
                ));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} wrong\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    assert!(steps > 0);
    println!("compared {steps}");
}

/// Every small JPEG that [`SMALL_JPEG`] makes.
const SMALL: &str = "a small photo";
/// In the place of the photo process: whatever is asked, the same picture of one pixel.
const SMALL_JPEG: &str = r#"#!/bin/sh
cat >/dev/null
printf '\055\000\000\000{"Drawn":{"width":1,"height":1,"channels":3}}a small photo'
"#;

/// Storage, model and Next in one. The model finds a weapon in every photo it is shown, and nothing in words alone.
async fn outside() -> String {
    let photo = async || ([("content-type", "image/webp")], "a photo");
    let model = async |Json(asked): Json<Value>| {
        let shown = asked["messages"].to_string();
        let seen = shown.contains(&js_compat::base64::encode(SMALL.as_bytes()));
        let verdict = serde_json::json!({
            "prohibited": seen, "category": if seen { "weapon" } else { "none" }, "confidence": 0.99, "reason": "",
        });
        Json(serde_json::json!({
            "type": "message", "role": "assistant", "model": asked["model"], "stop_reason": "end_turn",
            "content": [{ "type": "text", "text": verdict.to_string() }],
            "usage": { "input_tokens": 1, "output_tokens": 1 },
        }))
    };
    let purge = async || Json(serde_json::json!({ "ok": true }));
    let all = Router::new()
        .route("/storage/v1/object/public/listings/{name}", get(photo))
        .route("/v1/messages", post(model))
        .route("/api/internal/purge", post(purge));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, all).await });
    base
}

/// The check for prohibited goods sees the photos of a listing that a partner posts, changes or imports, and hides what only a photo shows.
/// The checks find the photo process by the setting of the process itself, so the test starts itself once more with a stand-in for it.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn what_only_a_photo_shows_is_hidden() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let name = "what_only_a_photo_shows_is_hidden";
    if std::env::var_os("ENO_PHOTO_HELPER").is_none() {
        let program = std::env::temp_dir().join(format!("eno-photo-{}", std::process::id()));
        std::fs::write(&program, SMALL_JPEG).unwrap();
        std::fs::set_permissions(&program, PermissionsExt::from_mode(0o700)).unwrap();
        let again = std::process::Command::new(std::env::current_exe().unwrap())
            .args([name, "--exact", "--ignored", "--nocapture"])
            .env("ENO_PHOTO_HELPER", &program)
            .output()
            .unwrap();
        std::fs::remove_file(&program).unwrap();
        let said = String::from_utf8_lossy(&again.stdout);
        let why = String::from_utf8_lossy(&again.stderr);
        assert!(
            again.status.success() && said.contains("1 passed"),
            "{said}{why}"
        );
        return;
    }
    let url = std::env::var("PARTNER_WRITES_DB").unwrap();
    let ours = "postgresql://postgres@127.0.0.1:5571/eno_gate_u_";
    assert!(url.starts_with(ours), "not a throwaway database");
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let (start, cases) = recorded();
    run(&mut admin, &start.setup).await;
    let change = cases.iter().find(|case| case.name == "change").unwrap();
    run(&mut admin, &change.steps[0].sql).await;

    let base = outside().await;
    let db = open(&url);
    let var = |name: &str| match name {
        "ENO_RS_FAKE_SERVICES" | "NEXT_PUBLIC_SUPABASE_URL" | "ANTHROPIC_BASE_URL" => {
            Some(base.clone())
        }
        "ANTHROPIC_API_KEY" => Some("model".to_owned()),
        name => env(&base, name),
    };
    let app = server(var, db.clone());
    let photos = |name: &str| {
        let photo = |n| format!("{base}/storage/v1/object/public/listings/{name}{n}.webp");
        [photo(1), photo(2), photo(3)]
    };
    let sofa = |name: &str| {
        serde_json::json!({
            "categorySlug": "furniture-appliances", "title": format!("Blue sofa {name}"), "description": "Two years old and clean.",
            "price": 2_500_000, "images": photos(name), "district": "Quận 1", "condition": "used", "externalId": name,
        })
    };
    let bulk = serde_json::json!({ "listings": [sofa("imported")] });
    let change = serde_json::json!({ "images": photos("changed") });
    for (method, path, body) in [
        ("POST", "listings", sofa("posted")),
        ("PATCH", "listings/L1", change),
        ("POST", "listings/bulk", bulk),
    ] {
        let request = Request::builder().method(method);
        let request = request
            .uri(format!("/api/v1/{path}"))
            .header("host", "eno.vn")
            .header("authorization", fill("Bearer {K:a}"))
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let answer = app.clone().oneshot(request).await.unwrap();
        let good = answer.status().is_success();
        let body = to_bytes(answer.into_body(), 1 << 20).await.unwrap();
        assert!(good, "{method} {path}: {}", String::from_utf8_lossy(&body));
    }
    assert!(db.shutdown(Duration::from_secs(60)).await);
    let held: Vec<String> = sqlx::query_scalar(
        r#"SELECT l.title FROM "Listing" l JOIN "Report" r ON r."listingId" = l.id
           WHERE l.status = 'hidden' AND NOT l.verified AND r.reason = 'prohibited' AND r.detail LIKE 'AI moderation: weapon%' ORDER BY 1"#,
    )
    .fetch_all(&mut admin)
    .await
    .unwrap();
    assert_eq!(
        held,
        ["Blue sofa imported", "Blue sofa posted", "Old sofa L1"]
    );
}
