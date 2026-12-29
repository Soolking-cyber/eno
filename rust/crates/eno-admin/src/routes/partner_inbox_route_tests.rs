//! The whole route against `oracle/route.ts`: the real TypeScript route, its admin check, counting and block list on the same rows, with a
//! stand-in auth server there and here.

use std::{collections::HashMap, sync::Arc};

use axum::{
    body::{Body, to_bytes},
    http::{Method, Request},
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use tower::ServiceExt;

use super::*;

/// Lets anybody in.
const ANY_ADMIN: &str = "CREATE OR REPLACE FUNCTION public.want_admin(who uuid, session uuid) RETURNS void LANGUAGE sql AS 'SELECT'";
const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";

struct Recording {
    head: Value,
    worlds: Vec<Value>,
    cases: Vec<Value>,
}

/// With `AREA_ADMIN_PARTNER_INBOX_1_FULL=<file>` the full recording, unpacked.
fn recording() -> Recording {
    let text = std::env::var("AREA_ADMIN_PARTNER_INBOX_1_FULL").map_or_else(
        |_| include_str!("../../tests/fixtures/area-admin-partner-inbox-1-route.jsonl").to_owned(),
        |file| std::fs::read_to_string(file).unwrap(),
    );
    let mut lines = text
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap());
    let head = lines.next().unwrap();
    let (cases, worlds) = lines.partition(|line| line.get("name").is_some());
    Recording {
        head,
        worlds,
        cases,
    }
}

/// The auth server of `oracle/route.ts`.
async fn auth_server(users: HashMap<String, Option<String>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut got = Vec::new();
            while !got.ends_with(b"\r\n\r\n") {
                got.push(stream.read_u8().await.unwrap());
            }
            let head = String::from_utf8_lossy(&got);
            let token = head
                .lines()
                .find_map(|line| line.strip_prefix("authorization: Bearer "))
                .unwrap();
            let (status, body) = match users.get(token) {
                _ if token == "t-down" => ("500 Internal Server Error", "down".to_owned()),
                Some(email) => {
                    let mut user = json!({ "id": "00000000-0000-4000-8000-000000000900" });
                    if let Some(email) = email {
                        user["email"] = json!(email);
                    }
                    ("200 OK", user.to_string())
                }
                None => ("403 Forbidden", r#"{"error_code":"bad_jwt"}"#.to_owned()),
            };
            let size = body.len();
            let answer = format!(
                "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {size}\r\n\r\n{body}"
            );
            stream.write_all(answer.as_bytes()).await.unwrap();
        }
    });
    base
}

fn cx(database: &str, auth: &str, admins: &str, gate: &str) -> Cx {
    let settings = [
        ("NEXT_PUBLIC_SUPABASE_URL", auth),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "pk_test"),
        ("ADMIN_EMAILS", admins),
        ("NEXT_PUBLIC_APP_REVIEW_GATES", gate),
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

async fn send(cx: &Cx, method: Method, headers: &[(&str, String)]) -> Response {
    let mut request = Request::builder()
        .method(method)
        .uri("/api/admin/partner-inbox?ignored=1");
    for (name, value) in headers {
        // A server takes the space around a value away, as `Headers` does.
        request = request.header(*name, value.trim_matches([' ', '\t']));
    }
    let request = request.body(Body::empty()).unwrap();
    routes()
        .with_state(cx.clone())
        .oneshot(request)
        .await
        .unwrap()
}

/// The stand-in knows its cookie by a name of its own host, `sb-127-auth-token`.
fn headers_of(head: &Value, case: &Value) -> Vec<(&'static str, String)> {
    let mut headers = Vec::new();
    if let Some(value) = case["authorization"].as_str() {
        headers.push(("authorization", value.to_owned()));
    }
    if let Some(token) = case["cookie"].as_str() {
        // Recorded backwards, so that the file holds nothing that looks like a token.
        let cookie = head["cookiesBackwards"][token].as_str().unwrap();
        headers.push(("cookie", cookie.chars().rev().collect()));
    }
    headers
}

async fn check(cx: &Cx, head: &Value, case: &Value) {
    let name = &case["name"];
    let got = send(cx, Method::GET, &headers_of(head, case)).await;
    assert_eq!(
        u64::from(got.status().as_u16()),
        case["status"].as_u64().unwrap(),
        "{name}"
    );
    for header in ["cache-control", "content-type"] {
        let expected = case["headers"].as_array().unwrap();
        let expected = expected.iter().find(|pair| pair[0] == header);
        let got = got.headers().get(header);
        let got = got.map(|value| value.to_str().unwrap());
        assert_eq!(
            got,
            expected.map(|pair| pair[1].as_str().unwrap()),
            "{name}"
        );
    }
    let body = to_bytes(got.into_body(), 1 << 16).await.unwrap();
    assert_eq!(
        std::str::from_utf8(&body).unwrap(),
        case["text"].as_str().unwrap(),
        "{name}"
    );
}

fn users(head: &Value) -> HashMap<String, Option<String>> {
    serde_json::from_value(head["users"].clone()).unwrap()
}

#[tokio::test]
async fn methods_as_next_answers_them_and_strangers_stay_out() {
    let recording = recording();
    let auth = auth_server(users(&recording.head)).await;
    let cx = cx(NOWHERE, &auth, "staff@eno.test", "");
    let options = send(&cx, Method::OPTIONS, &[]).await;
    assert_eq!(options.status(), StatusCode::NO_CONTENT);
    assert_eq!(options.headers()[header::ALLOW], "GET, HEAD, OPTIONS");
    for method in [Method::POST, Method::PUT, Method::PATCH, Method::DELETE] {
        let refused = send(
            &cx,
            method,
            &[("authorization", "Bearer t-admin".to_owned())],
        )
        .await;
        assert_eq!(refused.status(), StatusCode::METHOD_NOT_ALLOWED);
    }
    let head = send(&cx, Method::HEAD, &[]).await;
    assert_eq!(head.status(), StatusCode::FORBIDDEN);
    assert_eq!(head.headers()[header::CACHE_CONTROL], "private, no-store");
    // Through the gate, and there is no database.
    let head = send(
        &cx,
        Method::HEAD,
        &[("authorization", "Bearer t-admin".to_owned())],
    )
    .await;
    assert_eq!(head.status(), StatusCode::INTERNAL_SERVER_ERROR);
    // Every refusal of TypeScript is decided before the database.
    let mut refused = 0;
    let cx = self::cx(
        NOWHERE,
        &auth,
        recording.head["admins"].as_str().unwrap(),
        "",
    );
    for case in recording.cases.iter().filter(|case| case["status"] == 403) {
        if case.get("before").is_none() {
            check(&cx, &recording.head, case).await;
            refused += 1;
        }
    }
    assert!(refused > 40, "{refused}");
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_as_typescript_on_the_same_rows() {
    let url = std::env::var("AREA_ADMIN_PARTNER_INBOX_1_DB").unwrap();
    assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
    let recording = recording();
    let head = &recording.head;
    let auth = auth_server(users(head)).await;
    let admins = head["admins"].as_str().unwrap();
    let on = cx(&url, &auth, admins, "ugc-safety");
    let off = cx(&url, &auth, admins, "");
    let mut sql = PgConnection::connect(&url).await.unwrap();
    // Recorded without sessions.
    run(&mut sql, &json!(ANY_ADMIN)).await;
    let mut loaded = None;
    let (mut counted, mut chats) = (0, 0);
    for case in &recording.cases {
        let world = usize::try_from(case["world"].as_u64().unwrap()).unwrap();
        if loaded != Some(world) {
            for statement in head["setup"].as_array().unwrap() {
                run(&mut sql, statement).await;
            }
            for fill in head["fill"].as_array().unwrap() {
                let statement = AssertSqlSafe(fill[1].as_str().unwrap().to_owned());
                let rows = recording.worlds[world][fill[0].as_str().unwrap()].to_string();
                sqlx::query(statement)
                    .bind(rows)
                    .execute(&mut sql)
                    .await
                    .unwrap();
            }
            run(&mut sql, &json!("SET session_replication_role = origin")).await;
            loaded = Some(world);
        }
        for statement in case["before"].as_array().into_iter().flatten() {
            run(&mut sql, statement).await;
        }
        let gate = case["gate"].as_str().unwrap_or_default();
        check(if gate.is_empty() { &off } else { &on }, head, case).await;
        for statement in case["after"].as_array().into_iter().flatten() {
            run(&mut sql, statement).await;
        }
        if case["status"] == 200 {
            counted += 1;
            let text: Value = serde_json::from_str(case["text"].as_str().unwrap()).unwrap();
            chats += text["unreadChats"].as_u64().unwrap();
        }
    }
    assert!(counted > 30 && chats > 90, "{counted} {chats}");
}

async fn run(sql: &mut PgConnection, statement: &Value) {
    let statement = AssertSqlSafe(statement.as_str().unwrap().to_owned());
    sqlx::query(statement).execute(sql).await.unwrap();
}
