//! `oracle/route.ts`: the real TypeScript route on the same rows. The admin check was mocked there (another unit's); here a stand-in auth
//! server knows each person by the token. `checkSuggestion` is answered from what TypeScript answered; the site's own is compared with those
//! answers by itself.

use std::{
    collections::BTreeSet,
    sync::{LazyLock, Mutex},
    time::Duration,
};

use axum::{
    body::{Body, to_bytes},
    http::{Method, Request as HttpRequest},
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use time::OffsetDateTime;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use tower::ServiceExt;

use super::*;

macro_rules! fixture {
    ($name:literal) => {
        include_str!(concat!("../../tests/fixtures/area-admin-schools-1-", $name))
    };
}

const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";
const ANSWERS: &str = fixture!("answers.json");
const BODIES: [&str; 5] = [
    fixture!("body-0.jsonl"),
    fixture!("body-1.jsonl"),
    fixture!("body-2.jsonl"),
    fixture!("body-3.jsonl"),
    fixture!("body-4.jsonl"),
];
const DB_CASES: [&str; 5] = [
    fixture!("db0-0.jsonl"),
    fixture!("db0-1.jsonl"),
    fixture!("db0-2.jsonl"),
    fixture!("db0-3.jsonl"),
    fixture!("db1-0.jsonl"),
];
const CLOSED_YEAR: &str = "2027-02-01T00:00:00.000Z";

static CHECKED: LazyLock<Vec<(Value, Value)>> = LazyLock::new(|| {
    [fixture!("checked0.json"), fixture!("checked1.json")]
        .iter()
        .flat_map(|file| serde_json::from_str::<Map<String, Value>>(file).unwrap())
        .map(|(key, answer)| (serde_json::from_str(&key).unwrap(), answer))
        .collect()
});

/// What TypeScript's `checkSuggestion` answered for this input.
fn recorded(input: &SuggestionInput<'_>) -> Result<CheckedSuggestion, SuggestionRefusal> {
    let key = json!([input.name, input.kind, input.website, input.districts]);
    let (_, answer) = CHECKED
        .iter()
        .find(|(asked, _)| *asked == key)
        .unwrap_or_else(|| panic!("TypeScript never checked {key}"));
    match answer["no"].as_str() {
        Some("website_invalid") => Err(SuggestionRefusal::WebsiteInvalid),
        Some("district_invalid") => Err(SuggestionRefusal::DistrictInvalid),
        Some("contact_in_text") => Err(SuggestionRefusal::ContactInText),
        Some("banned_words") => Err(SuggestionRefusal::BannedWords),
        Some("school_name_invalid") => Err(SuggestionRefusal::SchoolNameInvalid),
        _ => {
            let ok = &answer["ok"];
            Ok(CheckedSuggestion {
                row: ok["row"].clone(),
                name_key: ok["nameKey"].as_str().unwrap().to_owned(),
                host: ok["host"].as_str().map(str::to_owned),
                note: ok["note"].as_str().unwrap().to_owned(),
            })
        }
    }
}

async fn server(answer: impl Fn(&str) -> String + Send + 'static, end: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut got = Vec::new();
            while !got.ends_with(end.as_bytes()) {
                got.push(stream.read_u8().await.unwrap());
            }
            let answer = answer(&String::from_utf8_lossy(&got));
            stream.write_all(answer.as_bytes()).await.unwrap();
        }
    });
    base
}

fn reply_with(status: &str, body: &str) -> String {
    let size = body.len();
    format!("HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {size}\r\n\r\n{body}")
}

/// The auth server: the token is the name before `@eno.vn`.
async fn auth_server() -> String {
    server(
        |head| {
            let token = head
                .lines()
                .find_map(|line| line.strip_prefix("authorization: Bearer "))
                .unwrap();
            let user = json!({ "id": "00000000-0000-4000-8000-000000000001", "email": format!("{token}@ENO.vn") });
            reply_with("200 OK", &user.to_string())
        },
        "\r\n\r\n",
    )
    .await
}

type Asked = Arc<Mutex<Vec<String>>>;

/// Next's purge endpoint: keeps the bodies.
async fn next_server(asked: Asked) -> String {
    server(
        move |request| {
            let (_, body) = request.split_once("\r\n\r\n").unwrap();
            asked.lock().unwrap().push(body.to_owned());
            reply_with("200 OK", "")
        },
        "]}",
    )
    .await
}

fn closed_year() -> DbTime {
    date_time(CLOSED_YEAR).unwrap()
}

struct Site {
    cx: Cx,
    asked: Asked,
}

impl Site {
    async fn new(database: &str) -> Self {
        let asked = Asked::default();
        let auth = auth_server().await;
        let next = next_server(asked.clone()).await;
        let settings = [
            ("ADMIN_EMAILS", "Boss@eno.vn"),
            ("NEXT_PUBLIC_SUPABASE_URL", auth.as_str()),
            ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
        ];
        let settings = settings.map(|(name, value)| (name.to_owned(), value.to_owned()));
        let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
        let cx = Cx {
            db: Db::open(&config).unwrap(),
            fetch: Fetch::public().unwrap(),
            bridge: Bridge::new(&next, &"s".repeat(32)).unwrap(),
            storage: None,
            config: Arc::new(Config::new(settings)),
        };
        Self { cx, asked }
    }

    fn routes(&self, proofs: bool, now: fn() -> DbTime) -> Router {
        let rules = Rules {
            check: recorded,
            proofs,
            now,
        };
        routes_with(rules).with_state(self.cx.clone())
    }
}

async fn send(routes: Router, admin: bool, method: Method, body: String) -> (u16, String) {
    let who = if admin { "boss" } else { "member" };
    let at = OffsetDateTime::now_utc().unix_timestamp() + 3600;
    let session = format!(r#"{{"access_token":"{who}","refresh_token":"r","expires_at":{at}}}"#);
    let request = HttpRequest::builder()
        .method(method)
        .uri(PATH)
        .header("cookie", format!("sb-127-auth-token={session}"))
        .body(Body::from(body))
        .unwrap();
    let answer = routes.oneshot(request).await.unwrap();
    let status = answer.status().as_u16();
    if status != 405 {
        assert_eq!(
            answer.headers()["content-type"],
            "application/json;charset=utf-8"
        );
        assert!(!answer.headers().contains_key("set-cookie"));
    }
    let bytes = to_bytes(answer.into_body(), 1 << 16).await.unwrap();
    (status, String::from_utf8(bytes.to_vec()).unwrap())
}

fn error(status: u16, code: &str) -> (u16, String) {
    (status, format!(r#"{{"error":"{code}"}}"#))
}

/// What Rust answers on purpose where the body holds a NUL (DECISIONS-2 27): the TypeScript hands the character on, or never gets so
/// far. A free text is a bad body; an id names nothing.
fn with_nul(body: &str, theirs: u16) -> Option<(u16, String)> {
    let body: Value = serde_json::from_str(body).ok()?;
    let action = body["action"].as_str()?;
    let nul = |key: &str| body[key].as_str().is_some_and(|text| text.contains('\0'));
    if Action::parse(&body).is_none() {
        let text = ["reason", "text", "name"].into_iter().any(nul);
        return text.then(|| error(400, "bad_request"));
    }
    let id = ["reviewId", "reportId", "schoolId", "proofId", "schoolSlug"]
        .into_iter()
        .any(nul);
    match action {
        _ if id => Some(error(404, "not_found")),
        // A duplicate looks its school up first: TypeScript answers 404 there, and so does Rust.
        _ if nul("suggestionId") && theirs == 500 => Some(error(409, "already_resolved")),
        _ => None,
    }
}

/// The long runs of a body are written as `\u{1}c\u{2}count\u{1}`.
fn expand(body: &str) -> String {
    let mut parts = body.split('\u{1}');
    let mut out = parts.next().unwrap_or_default().to_owned();
    while let (Some(run), Some(rest)) = (parts.next(), parts.next()) {
        let (c, count) = run.split_once('\u{2}').unwrap();
        out.push_str(&c.repeat(count.parse().unwrap()));
        out.push_str(rest);
    }
    out
}

/// The cases about the body alone: the request, whether an admin asks, and TypeScript's status and text.
fn bodies() -> Vec<(String, bool, (u16, String))> {
    let answers: Vec<String> = serde_json::from_str(ANSWERS).unwrap();
    let lines = BODIES.iter().flat_map(|file| file.lines());
    lines
        .map(|line| {
            let case: Vec<Value> = serde_json::from_str(line).unwrap();
            let body = expand(case[0].as_str().unwrap());
            let answer = &answers[usize::try_from(case[1].as_u64().unwrap()).unwrap()];
            let (status, text) = answer.split_once(' ').unwrap();
            let theirs = (status.parse().unwrap(), text.to_owned());
            let admin = case.get(2) != Some(&Value::Bool(false));
            let expected = with_nul(&body, theirs.0)
                .filter(|_| admin)
                .unwrap_or(theirs);
            (body, admin, expected)
        })
        .collect()
}

#[tokio::test]
async fn bodies_are_refused_as_typescript_refuses_them() {
    let site = Site::new(NOWHERE).await;
    let routes = site.routes(false, DbTime::now);
    let mut compared = 0;
    for (body, admin, expected) in bodies() {
        // Every one of these is decided before the database.
        if matches!(expected.0, 400 | 403 | 413) {
            let got = send(routes.clone(), admin, Method::POST, body.clone()).await;
            assert_eq!(got, expected, "{body:.300}");
            compared += 1;
        }
    }
    assert!(compared > 900, "{compared}");
    assert!(site.asked.lock().unwrap().is_empty());
    let got = send(routes.clone(), true, Method::GET, String::new()).await;
    assert_eq!(got.0, 405);
}

#[test]
fn instants_are_read_as_javascript_reads_them() {
    let at = |text| date_time(text).map(DbTime::millis);
    assert_eq!(at("1970-01-01T00:00:00Z"), Some(0));
    assert_eq!(at("1970-01-01T00:00:00.1Z"), Some(100));
    assert_eq!(at("1970-01-01T00:00:00.123999Z"), Some(123));
    assert_eq!(at("2028-02-29T23:59:59.999Z"), Some(1_835_481_599_999));
    for bad in [
        "",
        "Z",
        "2026-02-29T00:00:00Z",
        "2026-01-01T00:00Z",
        "2026-01-01T00:00:00",
        "2026-01-01T00:00:00.Z",
        "2026-01-01T24:00:00Z",
        "2026-01-01T00:00:00+07:00",
        "\u{ff12}026-01-01T00:00:00Z",
    ] {
        assert_eq!(at(bad), None, "{bad}");
    }
}

/// The paths and patterns TypeScript revalidated, each once.
fn expected_pages(purged: &Value) -> (Vec<String>, BTreeSet<String>) {
    let (mut paths, mut patterns) = (Vec::new(), BTreeSet::new());
    for entry in purged.as_array().unwrap() {
        let entry = entry.as_str().unwrap();
        match entry.split_once(' ') {
            Some((path, kind)) => {
                patterns.insert(format!("{path} {kind}"));
            }
            None if !paths.iter().any(|p| p == entry) => paths.push(entry.to_owned()),
            None => {}
        }
    }
    (paths, patterns)
}

fn asked_pages(asked: &Asked) -> (Vec<String>, BTreeSet<String>) {
    let (mut paths, mut patterns) = (Vec::new(), BTreeSet::new());
    let batches = std::mem::take(&mut *asked.lock().unwrap());
    assert!(batches.len() <= 1, "{batches:?}");
    for batch in batches {
        let batch: Value = serde_json::from_str(&batch).unwrap();
        let list = |key: &str| batch[key].as_array().unwrap().clone();
        paths.extend(list("paths").iter().map(|p| p.as_str().unwrap().to_owned()));
        patterns.extend(list("patterns").iter().map(|p| {
            format!(
                "{} {}",
                p["path"].as_str().unwrap(),
                p["type"].as_str().unwrap()
            )
        }));
        assert!(list("tags").is_empty());
    }
    (paths, patterns)
}

async fn run(sql: &mut PgConnection, statement: &str) {
    let statement = AssertSqlSafe(statement.to_owned());
    sqlx::raw_sql(statement).execute(sql).await.unwrap();
}

fn statements(list: &Value) -> impl Iterator<Item = &str> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

/// Send while another transaction holds rows the request needs, and commit once the request waits for them.
async fn send_held(url: &str, case: &Value, routes: Router) -> (u16, String) {
    let mut other = PgConnection::connect(url).await.unwrap();
    run(&mut other, "BEGIN").await;
    for statement in statements(&case["hold"]) {
        run(&mut other, statement).await;
    }
    let body = case["body"].as_str().unwrap().to_owned();
    let answer = tokio::spawn(send(routes, true, Method::POST, body));
    let mut watch = PgConnection::connect(url).await.unwrap();
    let waiting = r#"select count(*) from pg_stat_activity where datname = current_database() and wait_event_type = 'Lock'"#;
    let mut turns = 0;
    loop {
        let n: i64 = sqlx::query_scalar(waiting)
            .fetch_one(&mut watch)
            .await
            .unwrap();
        if n > 0 {
            break;
        }
        turns += 1;
        assert!(turns < 300, "nobody waited: {case}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    run(&mut other, "COMMIT").await;
    answer.await.unwrap()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a throwaway database"]
async fn answers_and_rows_as_typescript() {
    let url = std::env::var("AREA_ADMIN_SCHOOLS_1_DB").unwrap();
    assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
    let head: Value = serde_json::from_str(fixture!("head.json")).unwrap();
    let dump = head["dump"].as_str().unwrap();
    let site = Site::new(&url).await;
    let mut sql = PgConnection::connect(&url).await.unwrap();
    let mut rows = Value::Null;
    let (mut compared, mut dumps) = (0, 0);
    for line in DB_CASES.iter().flat_map(|file| file.lines()) {
        let case: Value = serde_json::from_str(line).unwrap();
        if case["reset"] == true {
            for statement in statements(&head["seed"]) {
                run(&mut sql, statement).await;
            }
        }
        for statement in statements(&case["before"]) {
            run(&mut sql, statement).await;
        }
        let body = case["body"].as_str().unwrap();
        let now = if case["at"] == CLOSED_YEAR {
            closed_year
        } else {
            DbTime::now
        };
        let routes = site.routes(case["proofs"] == true, now);
        let got = if case["hold"].is_array() {
            send_held(&url, &case, routes).await
        } else {
            let admin = case["admin"] != false;
            send(routes, admin, Method::POST, body.to_owned()).await
        };
        let theirs = (
            u16::try_from(case["status"].as_u64().unwrap()).unwrap(),
            case["text"].as_str().unwrap().to_owned(),
        );
        let differs = with_nul(body, theirs.0);
        let nul_differs = differs.is_some();
        assert_eq!(got, differs.unwrap_or(theirs), "{case}");
        let pages = asked_pages(&site.asked);
        if !nul_differs {
            assert_eq!(pages, expected_pages(&case["purged"]), "{case}");
        }
        for statement in statements(&case["before"]) {
            if let Some(rest) = statement.strip_prefix(r#"ALTER TABLE ""#) {
                let name = rest.split('"').next().unwrap();
                run(
                    &mut sql,
                    &format!(r#"ALTER TABLE "{name}_x" RENAME TO "{name}""#),
                )
                .await;
            }
        }
        if !case["dump"].is_null() {
            rows = case["dump"].clone();
        }
        let ours: String = sqlx::query_scalar(AssertSqlSafe(dump.to_owned()))
            .fetch_one(&mut sql)
            .await
            .unwrap();
        let ours: Value = serde_json::from_str(&ours).unwrap();
        assert_eq!(ours, rows, "{case}");
        compared += 1;
        dumps += usize::from(!case["dump"].is_null());
    }
    assert!(compared > 150 && dumps > 50, "{compared} {dumps}");
    // The body cases that reach the database: none of them names a row.
    for statement in statements(&head["seed"]) {
        run(&mut sql, statement).await;
    }
    let routes = site.routes(false, DbTime::now);
    let mut bodies_compared = 0;
    for (body, admin, expected) in bodies() {
        let got = send(routes.clone(), admin, Method::POST, body.clone()).await;
        assert_eq!(got, expected, "{body:.300}");
        bodies_compared += 1;
    }
    assert!(site.asked.lock().unwrap().is_empty());
    println!("compared {compared} cases with rows, {dumps} changes, {bodies_compared} bodies");
}

/// The same suggestions with the site's own `checkSuggestion`.
#[test]
fn suggestions_with_the_real_rules() {
    for (key, answer) in CHECKED.iter() {
        let text = |at: usize| key[at].as_str();
        let districts: Vec<String> = serde_json::from_value(key[3].clone()).unwrap();
        let got = check_suggestion(&SuggestionInput {
            name: text(0).unwrap(),
            kind: text(1).unwrap(),
            website: text(2),
            districts: Some(&districts),
            note: Some(""),
        });
        let theirs = recorded(&SuggestionInput {
            name: text(0).unwrap(),
            kind: text(1).unwrap(),
            website: text(2),
            districts: Some(&districts),
            note: Some(""),
        });
        assert_eq!(got, theirs, "{key} {answer}");
    }
}
