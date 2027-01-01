//! Answers recorded from TypeScript by `oracle/account.ts`: the real route, `lib/admin` and `lib/serialize`. A stand-in auth server gives
//! both the same answer.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::{
    collections::{BTreeMap, BTreeSet},
    io::{Read, Write},
    net::TcpListener,
    sync::Mutex,
    thread,
    time::Duration,
};

use axum::{
    body::{Body, to_bytes},
    http::{HeaderMap, Method, header},
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use js_compat::base64;
use serde_json::{Map, Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection, SqlSafeStr};
use tower::ServiceExt;

use super::*;

pub(in crate::routes) const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";
const CLOSED: &str = "http://127.0.0.1:1";
const P: &str = "00000000-0000-4000-8000-00000000abcd";
const SESSION: &str = "00000000-0000-4000-8000-0000000000aa";

/// The tests with a database share it.
pub(in crate::routes) static ONE_AT_A_TIME: tokio::sync::Mutex<()> =
    tokio::sync::Mutex::const_new(());

/// A server on this machine: `answer` gets the head of a request and gives a status and a JSON body.
pub(in crate::routes) fn server(answer: impl Fn(&str) -> (u64, Value) + Send + 'static) -> String {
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
            let head = String::from_utf8_lossy(&got).to_ascii_lowercase();
            let length = head
                .lines()
                .find_map(|line| line.strip_prefix("content-length: ")?.parse().ok());
            // Read, although nobody looks at it: a connection closed before that is reset.
            stream
                .read_exact(&mut vec![0; length.unwrap_or(0)])
                .unwrap();
            let (status, body) = answer(&String::from_utf8_lossy(&got));
            let body = body.to_string();
            let size = body.len();
            let answer = format!(
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {size}\r\n\r\n{body}"
            );
            stream.write_all(answer.as_bytes()).unwrap();
        }
    });
    base
}

/// `auth`: None for settings without a sign-in service.
pub(in crate::routes) fn cx(database: &str, auth: Option<&str>) -> Cx {
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    let settings = auth.map(|auth| {
        [
            ("NEXT_PUBLIC_SUPABASE_URL".to_owned(), auth.to_owned()),
            (
                "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY".to_owned(),
                "k".to_owned(),
            ),
        ]
    });
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new(CLOSED, &"s".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings.into_iter().flatten())),
    }
}

/// Of the kind only the auth server can judge. Made here, so that no file holds text in the shape of a session.
pub(in crate::routes) fn token(claims: &Value) -> String {
    let part = |value: &Value| base64::encode_url(value.to_string().as_bytes());
    let mut claims = claims.clone();
    claims["exp"] = json!(4_102_444_800_u64);
    format!(
        "{}.{}.c2ln",
        part(&json!({ "alg": "HS256" })),
        part(&claims)
    )
}

/// The header a session comes in: `way` is `bearer` or `cookie`.
pub(in crate::routes) fn signed_in(way: &str, claims: &Value) -> (header::HeaderName, String) {
    let token = token(claims);
    if way == "bearer" {
        return (header::AUTHORIZATION, format!("Bearer {token}"));
    }
    let session = json!({
        "access_token": token, "refresh_token": "r", "token_type": "bearer", "expires_in": 3600,
        "expires_at": 4_102_444_800_u64, "user": { "id": P }
    });
    let session = base64::encode_url(session.to_string().as_bytes());
    let cookie = format!("lang=vi; sb-127-auth-token=base64-{session}");
    (header::COOKIE, cookie)
}

pub(in crate::routes) async fn send(routes: &Router, request: Request) -> (u16, HeaderMap, String) {
    let answer = routes.clone().oneshot(request).await.unwrap();
    let (head, body) = answer.into_parts();
    let body = to_bytes(body, 1 << 20).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    (head.status.as_u16(), head.headers, body)
}

async fn ask(cx: &Cx, method: Method, way: Option<&str>) -> (u16, HeaderMap, String) {
    let mut request = Request::builder().method(method).uri(PATH);
    if let Some(way) = way {
        let (name, value) = signed_in(way, &json!({ "sub": P, "session_id": SESSION }));
        request = request.header(name, value);
    }
    let request = request.body(Body::empty()).unwrap();
    send(&routes().with_state(cx.clone()), request).await
}

/// The owner's connection to the throwaway database: it is emptied.
pub(crate) struct Bench(pub(crate) PgConnection);

impl Bench {
    /// `AREA_ACCOUNT_1_DB` is `W/bin/fleetdb area-account-1`.
    pub(in crate::routes) async fn open() -> (Self, String) {
        let url = std::env::var("AREA_ACCOUNT_1_DB").unwrap();
        let ours = url.contains("@127.0.0.1:5571/eno_gate_u_");
        assert!(ours, "not the throwaway database");
        (Self(PgConnection::connect(&url).await.unwrap()), url)
    }

    pub(crate) async fn run(&mut self, sql: impl Into<String>) {
        let sql = sqlx::raw_sql(AssertSqlSafe(sql.into()));
        sql.execute(&mut self.0).await.unwrap();
    }

    /// A column the row does not name takes its default.
    pub(in crate::routes) async fn put(&mut self, table: &str, row: &Value) {
        let names = row.as_object().unwrap().keys();
        let names: Vec<String> = names.map(|name| format!(r#""{name}""#)).collect();
        let names = names.join(", ");
        let sql = format!(
            r#"INSERT INTO "{table}" ({names}) SELECT {names} FROM jsonb_populate_record(NULL::"{table}", $1)"#
        );
        let sql = sqlx::query(AssertSqlSafe(sql)).bind(row);
        sql.execute(&mut self.0).await.unwrap();
    }

    pub(in crate::routes) async fn value(&mut self, sql: impl SqlSafeStr) -> Value {
        sqlx::query_scalar(sql)
            .fetch_one(&mut self.0)
            .await
            .unwrap()
    }

    /// The table is not there, and then it is again.
    pub(in crate::routes) async fn hide(&mut self, table: &Value) {
        if let Some(table) = table.as_str() {
            self.run(format!(r#"ALTER TABLE "{table}" RENAME TO x_broken"#))
                .await;
        }
    }

    /// `role.mjs --apply` for a login of the tests: exactly the rights of `grants.toml` with those of `more`, and a policy for each. The
    /// database's address for this login. [`Bench::forget`] takes it away.
    pub(crate) async fn login(&mut self, url: &str, name: &str, more: &str) -> String {
        self.forget(name).await;
        let mut all = format!(
            "CREATE ROLE {name} LOGIN NOINHERIT PASSWORD 'throwaway'; GRANT USAGE ON SCHEMA public TO {name};"
        );
        for (table, rights) in merged(more) {
            let names = |what: &str| rights.get(what).map(names).unwrap_or_default();
            if table.is_empty() {
                for function in names("functions") {
                    all += &format!("GRANT EXECUTE ON FUNCTION public.{function} TO {name};");
                }
                for sequence in names("sequences") {
                    all += &format!(r#"GRANT USAGE ON SEQUENCE public."{sequence}" TO {name};"#);
                }
            }
            for command in ["select", "insert", "update", "delete"] {
                let Some(right) = rights.get(command) else {
                    continue;
                };
                let columns: Vec<String> =
                    names(command).iter().map(|c| format!(r#""{c}""#)).collect();
                let columns = match right {
                    Value::Array(_) => format!("({})", columns.join(", ")),
                    _ => String::new(),
                };
                let rows = |which: &str| {
                    let rows = rights
                        .get(which)
                        .map_or("true", |rows| rows.as_str().unwrap());
                    rows.to_owned()
                };
                let which = match command {
                    "insert" => format!("WITH CHECK ({})", rows("insert_if")),
                    "update" => format!(
                        "USING ({}) WITH CHECK ({})",
                        rows("update_if"),
                        rows("update_to")
                    ),
                    _ => format!("USING ({})", rows(&format!("{command}_if"))),
                };
                all += &format!(
                    r#"GRANT {command} {columns} ON public."{table}" TO {name};
                       CREATE POLICY {name}_{command} ON public."{table}" FOR {command} TO {name} {which};"#
                );
            }
        }
        self.run(all).await;
        let theirs = url.replacen("postgres@", &format!("{name}:throwaway@"), 1);
        assert_ne!(url, theirs);
        theirs
    }

    pub(crate) async fn forget(&mut self, name: &str) {
        self.run(format!(
            "DO $$ BEGIN IF to_regrole('{name}') IS NOT NULL THEN DROP OWNED BY {name}; DROP ROLE {name}; END IF; END $$"
        ))
        .await;
    }

    pub(in crate::routes) async fn show(&mut self, table: &Value) {
        if let Some(table) = table.as_str() {
            self.run(format!(r#"ALTER TABLE x_broken RENAME TO "{table}""#))
                .await;
        }
    }
}

fn names(list: &Value) -> Vec<String> {
    serde_json::from_value(list.clone()).unwrap_or_default()
}

type Rights = BTreeMap<String, Map<String, Value>>;

/// The tables of a file of rights, and under "" what stands before them. Its values are written as JSON writes them, but for remarks and the
/// comma after the last one of a list.
fn rights(text: &str) -> Rights {
    let mut out = Rights::new();
    let mut table = String::new();
    let mut lines = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'));
    while let Some(line) = lines.next() {
        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|line| line.strip_suffix(']'))
        {
            table = name.trim_start_matches("tables.").replace('"', "");
            continue;
        }
        let (key, value) = line.split_once(" = ").unwrap();
        let mut value = value.to_owned();
        while value.starts_with('[') && !value.ends_with(']') {
            value += lines.next().unwrap();
        }
        let value = serde_json::from_str(&value.replace(",]", "]")).unwrap();
        out.entry(table.clone())
            .or_default()
            .insert(key.to_owned(), value);
    }
    out
}

/// `grants.toml` with `more`: the columns of both. A command that is widened loses its condition, or gets the one of `more`.
fn merged(more: &str) -> Rights {
    let mut all = rights(include_str!("../../../../../scripts/db-gate/grants.toml"));
    for (table, rights) in rights(more) {
        let mine = all.entry(table).or_default();
        for command in ["insert", "update", "delete", "select"] {
            if rights.contains_key(command) {
                mine.remove(&format!("{command}_if"));
                mine.remove(&format!("{command}_to"));
            }
        }
        for (key, value) in rights {
            let value = match mine.get(&key) {
                Some(before) if value.is_array() => {
                    let both = names(before).into_iter().chain(names(&value));
                    json!(both.collect::<BTreeSet<_>>())
                }
                _ => value,
            };
            mine.insert(key, value);
        }
    }
    all
}

#[test]
fn the_rights_of_both_files_are_one_list() {
    let more = r#"
functions = [
  "own_sign_ins(uuid, uuid)",
]
[tables.Report]
select = ["status"]
update = ["listingId"]
"#;
    let all = merged(more);
    let functions = names(&all[""]["functions"]);
    for name in ["own_sign_ins(uuid, uuid)", "own_account(uuid, uuid)"] {
        assert!(functions.iter().any(|function| function == name), "{name}");
    }
    let report = &all["Report"];
    assert_eq!(names(&report["select"]), ["id", "status"]);
    assert_eq!(names(&report["update"]), ["listingId", "preScreen"]);
    assert!(!report.contains_key("update_if") && !report.contains_key("update_to"));
    assert!(report.contains_key("insert_if"));
}

/// The recording kept here, or the whole one: `AREA_ACCOUNT_1_FULL` is a folder with the unpacked files of `oracle/full`.
pub(in crate::routes) fn recorded(name: &str, kept: &str) -> Vec<Value> {
    let whole = std::env::var("AREA_ACCOUNT_1_FULL").ok();
    let whole = whole.map(|dir| std::fs::read_to_string(format!("{dir}/{name}.jsonl")).unwrap());
    let lines = whole.as_deref().unwrap_or(kept).lines();
    lines
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[tokio::test]
async fn nobody_is_an_answer_like_any_other() {
    let auth = server(|_| (403, json!({ "error_code": "bad_jwt" })));
    for (auth, way) in [
        (&*auth, None),
        (&*auth, Some("bearer")),
        (CLOSED, Some("cookie")),
    ] {
        let (status, head, body) = ask(&cx(NOWHERE, Some(auth)), Method::GET, way).await;
        assert_eq!((status, &*body), (200, r#"{"account":null}"#));
        assert_eq!(head[header::CONTENT_TYPE], eno_guard::JSON_CONTENT_TYPE);
        assert!(!head.contains_key(header::CACHE_CONTROL));
    }
}

#[tokio::test]
async fn without_sign_in_or_database_a_bare_500() {
    let auth = server(|_| (200, json!({ "id": P })));
    for auth in [None, Some(&*auth)] {
        let (status, _, body) = ask(&cx(NOWHERE, auth), Method::GET, Some("bearer")).await;
        assert_eq!((status, &*body), (500, ""));
    }
}

#[tokio::test]
async fn only_get_is_exported() {
    let cx = cx(NOWHERE, Some(CLOSED));
    for (method, expected) in [
        (Method::HEAD, 200),
        (Method::OPTIONS, 204),
        (Method::POST, 405),
        (Method::DELETE, 405),
    ] {
        let (status, head, body) = ask(&cx, method.clone(), None).await;
        assert_eq!((status, &*body), (expected, ""), "{method}");
        if method == Method::OPTIONS {
            assert_eq!(head[header::ALLOW], "GET, HEAD, OPTIONS");
        }
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_answers_of_the_typescript() {
    answers(false).await;
}

/// This route asks for no right that `grants.toml` does not give.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_answers_with_the_rights_of_today() {
    answers(true).await;
}

async fn answers(narrow: bool) {
    const LOGIN: &str = "eno_account_read";
    let _alone = ONE_AT_A_TIME.lock().await;
    let (mut bench, mut url) = Bench::open().await;
    if narrow {
        url = bench.login(&url, LOGIN, "").await;
    }
    let mut cases = recorded(
        "account",
        include_str!("../../tests/fixtures/area-account-1-account.jsonl"),
    );
    let categories = cases.remove(0);
    assert!(cases.len() >= 30);
    bench
        .run(format!(
            "INSERT INTO auth.users (id) VALUES ('{P}') ON CONFLICT DO NOTHING;
             INSERT INTO auth.sessions (id, user_id) VALUES ('{SESSION}', '{P}') ON CONFLICT DO NOTHING"
        ))
        .await;
    let says = Arc::new(Mutex::new(0));
    let heard = Arc::clone(&says);
    let auth = server(move |_| (*heard.lock().unwrap(), json!({ "id": P })));
    for case in &cases {
        bench
            .run(r#"DELETE FROM "Listing"; DELETE FROM "Seller"; DELETE FROM "Category"; DELETE FROM "Profile""#)
            .await;
        for row in categories["category"].as_array().unwrap() {
            bench.put("Category", row).await;
        }
        bench.put("Profile", &case["profile"]).await;
        let other = "00000000-0000-4000-8000-00000000abce";
        let person = json!({ "id": other, "unsubscribeToken": "t2", "updatedAt": "2020-01-01" });
        bench.put("Profile", &person).await;
        let shop = json!({ "id": "o1", "name": "Other", "ownerId": other });
        bench.put("Seller", &shop).await;
        if case["seller"].is_object() {
            bench.put("Seller", &case["seller"]).await;
        }
        for row in case["listings"].as_array().unwrap() {
            bench.put("Listing", row).await;
        }
        bench.hide(&case["broken"]).await;
        *says.lock().unwrap() = case["auth"].as_u64().unwrap();
        let cx = cx(&url, Some(&auth));
        let (status, _, body) = ask(&cx, Method::GET, case["way"].as_str()).await;
        assert!(cx.db.shutdown(Duration::from_secs(10)).await);
        bench.show(&case["broken"]).await;
        assert_eq!(
            json!([status, body]),
            json!([case["status"], case["text"]]),
            "{}",
            case["name"]
        );
    }
    bench.forget(LOGIN).await;
    println!("{} cases", cases.len());
}
