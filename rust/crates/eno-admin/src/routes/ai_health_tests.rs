//! `oracle/route.ts`: what the TypeScript route answers, and what it asks of Claude and Gemini. Claude is a server of this machine,
//! Gemini a scripted double. The auth server of the admin check is a server of this machine too.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, Mutex};

use axum::body::{Body, to_bytes};
use eno_ai::claude_first::{
    CallOpts, GeminiApi, GeminiError, GenRequest, GenResponse, claude_first,
};
use eno_base::gemini_model::CLAUDE_MODEL;
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use futures_util::{future::BoxFuture, stream::BoxStream};
use serde::Deserialize;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use tower::ServiceExt;

use super::*;

const CASES: &str = include_str!("../../tests/fixtures/area-admin-ai-health-1.jsonl");

#[derive(Clone, Deserialize)]
struct ClaudeReply {
    status: u16,
    body: Value,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GeminiReply {
    text: Option<String>,
    model_version: Option<String>,
    finish_reason: Option<String>,
    status: Option<u16>,
    message: Option<String>,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    env: std::collections::HashMap<String, String>,
    query: String,
    #[serde(default)]
    claude: Vec<ClaudeReply>,
    #[serde(default)]
    gemini: Vec<GeminiReply>,
    status: u16,
    body: String,
    asked: Vec<Value>,
}

type Asked = Arc<Mutex<Vec<Value>>>;

/// The double of `@google/genai`: it writes down what it is asked and gives the replies in turn.
struct Gemini {
    replies: Mutex<std::vec::IntoIter<GeminiReply>>,
    asked: Asked,
}

impl GeminiApi for Gemini {
    fn generate_content<'a>(
        &'a self,
        req: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<GenResponse, GeminiError>> {
        // TypeScript passes the request on as it got it, the time limit of the CV reader included.
        let params = json!({ "model": req.model, "contents": req.contents, "config": req.config });
        self.asked
            .lock()
            .unwrap()
            .push(json!({ "to": "gemini", "params": params }));
        let reply = self
            .replies
            .lock()
            .unwrap()
            .next()
            .expect("one call too many");
        let answer = match reply.message {
            Some(message) => Err(GeminiError {
                name: "Error".to_owned(),
                status: reply.status,
                message,
            }),
            None => Ok(serde_json::from_value(json!({
                "text": reply.text.unwrap_or_default(),
                "candidates": [{ "finishReason": reply.finish_reason.unwrap_or_else(|| "STOP".to_owned()) }],
                "modelVersion": reply.model_version,
            }))
            .unwrap()),
        };
        Box::pin(async move { answer })
    }

    fn generate_content_stream<'a>(
        &'a self,
        _: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<BoxStream<'static, Result<GenResponse, GeminiError>>, GeminiError>>
    {
        unreachable!("the route streams nothing")
    }

    fn count_tokens<'a>(
        &'a self,
        _: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<Option<i64>, GeminiError>> {
        unreachable!("the route counts nothing")
    }
}

/// Anthropic's address on this machine.
async fn claude_server(replies: Vec<ClaudeReply>, asked: Asked) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        let mut replies = replies.into_iter();
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut got = Vec::new();
            while !got.ends_with(b"\r\n\r\n") {
                got.push(stream.read_u8().await.unwrap());
            }
            let head = String::from_utf8_lossy(&got).into_owned();
            let size = head
                .lines()
                .find_map(|line| {
                    line.to_ascii_lowercase()
                        .strip_prefix("content-length: ")?
                        .parse()
                        .ok()
                })
                .unwrap_or(0);
            let mut body = vec![0; size];
            stream.read_exact(&mut body).await.unwrap();
            let path = head.split(' ').nth(1).unwrap().to_owned();
            let body: Value = serde_json::from_slice(&body).unwrap();
            asked
                .lock()
                .unwrap()
                .push(json!({ "to": "claude", "path": path, "body": body }));
            let reply = replies.next().expect("one call too many");
            let body = reply.body.to_string();
            let answer = format!(
                "HTTP/1.1 {} X\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                reply.status,
                body.len()
            );
            stream.write_all(answer.as_bytes()).await.unwrap();
        }
    });
    base
}

fn cases() -> impl Iterator<Item = Case> {
    CASES
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
}

/// The CV probe with a client reads the CV, which is another unit's.
fn reads_a_cv(case: &Case) -> bool {
    case.name.starts_with("cv ")
}

async fn run(case: Case) {
    let asked = Asked::default();
    let base = claude_server(case.claude.clone(), asked.clone()).await;
    let mut settings: Vec<(String, String)> = case.env.clone().into_iter().collect();
    if case.env.contains_key("ANTHROPIC_API_KEY") {
        settings.push(("ANTHROPIC_BASE_URL".to_owned(), base));
    }
    let env = AiEnv::new(Arc::new(Config::new(settings)));
    let has = |name: &str| env.get(name).is_some_and(|v| !text::trim(v).is_empty());
    let double = || {
        Arc::new(Gemini {
            replies: Mutex::new(case.gemini.clone().into_iter()),
            asked: asked.clone(),
        }) as Arc<dyn GeminiApi>
    };
    let vertex_set = has("GEMINI_CREDENTIALS") && env.get("GEMINI_PROJECT").is_some();
    let primary_set = has("GEMINI_API_KEY") || vertex_set;
    let primary = claude_first(&env, primary_set.then(double), CLAUDE_MODEL);
    let vertex = claude_first(&env, vertex_set.then(double), CLAUDE_MODEL);
    let query = case.query.strip_prefix('?').unwrap_or_default();
    let answer = reply(
        gemini_diag(&env),
        || primary.as_ref(),
        || vertex.as_ref(),
        query,
    )
    .await;

    let name = &case.name;
    let mut body = js_compat::json::stringify(&answer).unwrap();
    if let Some(at) = body.find("\"ms\":") {
        let from = at + "\"ms\":".len();
        let digits = body[from..]
            .chars()
            .take_while(char::is_ascii_digit)
            .count();
        body.replace_range(from..from + digits, "0");
    }
    // A cut through a surrogate pair is U+FFFD here and a lone half in JavaScript.
    let expected = case.body.replace("\\ud83d", "\u{fffd}");
    assert_eq!((200, body), (case.status, expected), "{name}");
    let mut got = asked.lock().unwrap().clone();
    if case.query.contains("client=vertex") {
        for one in &mut got {
            *one = json!({ "to": one["to"], "model": one.pointer("/params/model") });
            if one["model"].is_null() {
                one.as_object_mut().unwrap().remove("model");
            }
        }
    }
    // Here the backup of a call without a limit of its own gets 45 s (DECISIONS 50, `shared:lib/ai#1`).
    for one in &mut got {
        let ours = one
            .pointer_mut("/params/config")
            .and_then(Value::as_object_mut);
        if let Some(config) = ours
            && config.get("httpOptions") == Some(&json!({ "timeout": 45_000 }))
        {
            config.shift_remove("httpOptions");
        }
    }
    assert_eq!(got, case.asked, "{name}");
}

#[tokio::test]
async fn the_answers_of_typescript() {
    let mut ran = 0;
    for case in cases().filter(|case| !reads_a_cv(case)) {
        run(case).await;
        ran += 1;
    }
    assert!(ran > 60, "{ran}");
}

#[tokio::test]
async fn the_cv_answers_of_typescript() {
    let mut ran = 0;
    for case in cases().filter(reads_a_cv) {
        run(case).await;
        ran += 1;
    }
    assert!(ran > 15, "{ran}");
}

#[test]
fn the_digits_of_a_code() {
    for (message, code) in [
        (r#"{"code": 404}"#, Some("404")),
        (r#""code":"a" "code": 34"#, Some("34")),
        ("\"code\":\u{85}5", None),
        ("\"code\":\u{feff}\n 12x", Some("12")),
        ("\"code\":", None),
    ] {
        assert_eq!(http_code(message).as_deref(), code, "{message}");
    }
}

fn mounted(settings: &[(&str, &str)]) -> Router {
    let settings = settings
        .iter()
        .map(|(n, v)| ((*n).to_owned(), (*v).to_owned()));
    let database = "postgresql://postgres@127.0.0.1:1/none";
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    routes().with_state(Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"s".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    })
}

async fn send(routes: &Router, method: &str, uri: &str, headers: &[(&str, &str)]) -> (u16, String) {
    let mut request = Request::builder().method(method).uri(uri);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let answer = routes.clone().oneshot(request.body(Body::empty()).unwrap());
    let answer = answer.await.unwrap();
    let status = answer.status().as_u16();
    let body = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

const SIGN_IN: [(&str, &str); 2] = [
    ("NEXT_PUBLIC_SUPABASE_URL", "http://127.0.0.1:1"),
    ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
];

#[tokio::test]
async fn nobody_without_a_session_is_an_admin() {
    let routes = mounted(&SIGN_IN);
    let refused = (403, r#"{"error":"Forbidden"}"#.to_owned());
    let uri = "/api/admin/ai-health?probe=1";
    assert_eq!(send(&routes, "GET", uri, &[]).await, refused);
    let token = [("authorization", "Bearer boss")];
    assert_eq!(send(&routes, "GET", uri, &token).await, refused);
    assert_eq!(send(&routes, "POST", uri, &[]).await, (405, String::new()));
}

#[tokio::test]
async fn no_sign_in_settings_is_an_internal_error() {
    let answer = send(&mounted(&[]), "GET", "/api/admin/ai-health", &[]).await;
    assert_eq!(answer, (500, r#"{"error":"internal_error"}"#.to_owned()));
}

/// The auth server: a token is the person, `down` is a server that fails.
async fn auth_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut got = Vec::new();
            while !got.ends_with(b"\r\n\r\n") {
                got.push(stream.read_u8().await.unwrap());
            }
            let head = String::from_utf8_lossy(&got).into_owned();
            let who = head
                .lines()
                .find_map(|line| line.strip_prefix("authorization: Bearer "))
                .unwrap();
            let body = format!(
                r#"{{"id":"00000000-0000-4000-8000-000000000001","email":"{who}@eno.vn"}}"#
            );
            let status = if who == "down" { "503 X" } else { "200 OK" };
            let answer = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(answer.as_bytes()).await.unwrap();
        }
    });
    base
}

#[tokio::test]
async fn only_the_cookies_of_an_admin_open_the_route() {
    let auth = auth_server().await;
    let routes = mounted(&[
        ("NEXT_PUBLIC_SUPABASE_URL", &auth),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
        ("ADMIN_EMAILS", "boss@eno.vn,down@eno.vn"),
    ]);
    let at = time::OffsetDateTime::now_utc().unix_timestamp() + 3600;
    let cookie = |who: &str| {
        format!(
            r#"sb-127-auth-token={{"access_token":"{who}","refresh_token":"r","expires_at":{at}}}"#
        )
    };
    let uri = "/api/admin/ai-health";
    let diag = CASES
        .lines()
        .next()
        .map(|l| serde_json::from_str::<Case>(l).unwrap().body)
        .unwrap();
    let boss = cookie("boss");
    assert_eq!(
        send(&routes, "GET", uri, &[("cookie", &boss)]).await,
        (200, diag)
    );
    assert_eq!(
        send(&routes, "HEAD", uri, &[("cookie", &boss)]).await,
        (200, String::new())
    );
    for who in ["someone", "down"] {
        let got = send(&routes, "GET", uri, &[("cookie", &cookie(who))]).await;
        assert_eq!(got, (403, r#"{"error":"Forbidden"}"#.to_owned()), "{who}");
    }
}
