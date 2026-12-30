//! The four routes of the unit against `oracle/route.ts`: answers and rows of TypeScript. There the caller was mocked; here the token
//! carries the same `sub` and `email`, and a stand-in auth server accepts it.

use std::{
    io::{Read, Write},
    net::TcpListener,
    thread,
    time::Duration,
};

use axum::{
    body::{Body, to_bytes},
    extract::Request,
    handler::Handler,
    http::{HeaderMap, Method, header},
    routing::any_service,
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use eno_guard::JSON_CONTENT_TYPE;
use js_compat::base64;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::{
    super::{conversations_id_sale_question, conversations_id_typing, conversations_unread},
    *,
};

const RECORDED: &str = include_str!("../../tests/fixtures/area-conversations-2.json");
const CASES: &str = concat!(
    include_str!("../../tests/fixtures/area-conversations-2-1.jsonl"),
    include_str!("../../tests/fixtures/area-conversations-2-2.jsonl"),
    include_str!("../../tests/fixtures/area-conversations-2-3.jsonl"),
    include_str!("../../tests/fixtures/area-conversations-2-4.jsonl"),
);
const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";
const A: &str = "00000000-0000-4000-8000-00000000abc1";
const SIGNED_OUT: &str = r#"{"error":"auth_required"}"#;
const FAILED: &str = r#"{"error":"internal_error"}"#;

const RECALL: &str = "/api/conversations/k1/messages/m3";
const QUESTION: &str = "/api/conversations/k1/sale-question";
const TYPING: &str = "/api/conversations/k1/typing";
const UNREAD: &str = "/api/conversations/unread";

/// A server on this machine that gives every request the same answer.
fn server(status: &str, body: &str) -> String {
    let body = body.to_owned();
    server_that(status, move |_| body.clone())
}

fn server_that(status: &str, says: impl Fn(&str) -> String + Send + 'static) -> String {
    let status = status.to_owned();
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
            let body = says(&String::from_utf8_lossy(&got));
            let size = body.len();
            let answer = format!(
                "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {size}\r\n\r\n{body}"
            );
            stream.write_all(answer.as_bytes()).unwrap();
        }
    });
    base
}

/// It knows everybody, each as the person their token names; whose name is no id, as A.
fn auth_server() -> String {
    server_that("200 OK", |request| {
        let sub = request.split_whitespace().find_map(|word| {
            let claims = base64::decode_lenient(word.split('.').nth(1)?);
            let claims: Value = serde_json::from_slice(&claims).ok()?;
            claims["sub"].as_str()?.parse::<Uuid>().ok()
        });
        let id = sub.map_or_else(|| A.to_owned(), |sub| sub.to_string());
        json!({ "id": id }).to_string()
    })
}

/// The settings of the recording, and an auth server where there is one.
fn cx(database: &str, auth: Option<&str>, gates: &str) -> Cx {
    let mut settings = vec![
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("NEXT_PUBLIC_APP_REVIEW_GATES", gates),
        ("HIDDEN_DESK_OWNER_EMAILS", "desk@example.test"),
        ("ADMIN_EMAILS", "admin@example.test"),
    ];
    if let Some(auth) = auth {
        settings.push(("NEXT_PUBLIC_SUPABASE_URL", auth));
        settings.push(("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"));
    }
    let settings = settings.into_iter();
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
fn token(sub: &str, email: Option<&str>) -> String {
    let part = |value: Value| base64::encode_url(value.to_string().as_bytes());
    let mut claims = json!({ "exp": 4_102_444_800_u64, "sub": sub, "session_id": sub });
    if let Some(email) = email {
        claims["email"] = email.into();
    }
    let head = part(json!({ "alg": "HS256" }));
    format!("{head}.{}.c2ln", part(claims))
}

fn bearer(sub: &str) -> Option<(&'static str, String)> {
    Some(("authorization", format!("Bearer {}", token(sub, None))))
}

async fn send(
    cx: &Cx,
    method: Method,
    path: &str,
    header: Option<(&str, String)>,
) -> (u16, HeaderMap, String) {
    let mut request = Request::builder().method(method).uri(path);
    if let Some((name, value)) = header {
        request = request.header(name, value.as_bytes());
    }
    let request = request.body(Body::empty()).unwrap();
    let all = routes()
        .merge(conversations_id_sale_question::routes(|| {
            ApiError::internal().into_response() // What Next says where the database fails it too.
        }))
        .merge(conversations_id_typing::routes())
        .merge(conversations_unread::routes());
    let service = any_service(all.with_state(cx.clone()));
    let answer = Handler::call(service, request, ()).await;
    let (head, body) = answer.into_parts();
    let body = to_bytes(body, 1 << 20).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    // Next names the kind of JSON its own way, and an empty answer has none.
    let kind = head.headers.get(header::CONTENT_TYPE);
    let kind = kind.map(|kind| kind.to_str().unwrap());
    assert_eq!(kind, (!body.is_empty()).then_some(JSON_CONTENT_TYPE));
    (head.status.as_u16(), head.headers, body)
}

const ROUTES: [(Method, &str, &str); 4] = [
    (Method::DELETE, RECALL, "DELETE, OPTIONS"),
    (Method::GET, QUESTION, "GET, HEAD, OPTIONS"),
    (Method::POST, TYPING, "OPTIONS, POST"),
    (Method::GET, UNREAD, "GET, HEAD, OPTIONS"),
];

#[tokio::test]
async fn the_methods_next_answers_itself() {
    let cx = cx(NOWHERE, None, "");
    for (own, path, allow) in ROUTES {
        let (status, headers, body) = send(&cx, Method::OPTIONS, path, None).await;
        assert_eq!((status, &*body), (204, ""), "{path}");
        assert_eq!(headers[header::ALLOW], allow, "{path}");
        for method in [
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
        ] {
            if method != own {
                let (status, _, body) = send(&cx, method, path, None).await;
                assert_eq!((status, &*body), (405, ""), "{path}");
            }
        }
    }
}

/// A guest, and an account while the database is down, on each of [`ROUTES`].
#[tokio::test]
async fn without_a_session_or_a_database() {
    let auth = auth_server();
    let guest = [
        (401, SIGNED_OUT),
        (401, SIGNED_OUT),
        (401, ""),
        (200, r#"{"unread":0}"#),
    ];
    let down = [(500, FAILED), (500, FAILED), (204, ""), (500, "")];
    for (auth, header, expected) in [
        (Some(&*auth), None, guest),
        (Some(&*auth), bearer(""), guest),
        // Settings without a sign-in service: nobody is signed in.
        (None, bearer(A), guest),
        (Some(&*auth), bearer(A), down),
    ] {
        let cx = cx(NOWHERE, auth, "");
        for ((method, path, _), expected) in ROUTES.into_iter().zip(expected) {
            let (status, headers, body) = send(&cx, method, path, header.clone()).await;
            assert_eq!((status, &*body), expected, "{path}");
            assert!(!headers.contains_key(header::SET_COOKIE), "{path}");
        }
    }
}

/// Also on the answers without a body, and on the number a guest gets.
#[tokio::test]
async fn an_ended_session_is_forgotten_by_the_browser() {
    let gone = server("403 Forbidden", r#"{"error_code":"session_not_found"}"#);
    let cx = cx(NOWHERE, Some(&gone), "");
    let token = token(A, None);
    let session =
        format!(r#"{{"access_token":"{token}","refresh_token":"r","expires_at":4102444800}}"#);
    // Another cookie may hold bytes that are no ASCII.
    for before in ["", "n=Trần; "] {
        let cookie = ("cookie", format!("{before}sb-127-auth-token={session}"));
        for ((method, path, _), expected) in ROUTES.into_iter().zip([401, 401, 401, 200]) {
            let (status, headers, _) = send(&cx, method, path, Some(cookie.clone())).await;
            assert_eq!(status, expected, "{path}");
            let forget = "sb-127-auth-token=; Path=/; Max-Age=0; Secure; SameSite=lax";
            assert_eq!(headers.get(header::SET_COOKIE).unwrap(), forget, "{path}");
        }
    }
}

#[derive(Deserialize)]
struct Recorded {
    base: String,
    same: String,
    state: String,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    #[serde(default)]
    gates: String,
    sql: String,
    /// What takes something away before each step, and what brings it back.
    away: Option<[String; 2]>,
    steps: Vec<Step>,
    answers: Vec<Answers>,
}

#[derive(Debug, Deserialize)]
struct Step {
    r: char,
    /// Not there: A. `null`: nobody.
    #[serde(default = "a")]
    who: Option<String>,
    email: Option<String>,
    #[serde(default)]
    id: String,
    #[serde(default)]
    mid: String,
    sql: Option<String>,
    /// Another session holds this until the request has waited for it.
    hold: Option<String>,
    #[serde(default)]
    times: usize,
    #[serde(default)]
    twice: bool,
    /// What is answered here on purpose: DECISIONS-2 27, and what `oracle/route.ts` says beside it.
    own: Option<(u16, String)>,
}

#[derive(Deserialize)]
struct Answers {
    got: Vec<(u16, String)>,
    state: String,
}

#[allow(clippy::unnecessary_wraps)]
fn a() -> Option<String> {
    Some(A.to_owned())
}

/// `@{n}`: the milliseconds of the start plus n. `#{n}`: the same as a timestamp.
fn fill(text: &str, start: i64) -> String {
    let mut parts = text.split('{');
    let mut out = parts.next().unwrap().to_owned();
    for part in parts {
        let moment = part.split_once('}').and_then(|(n, rest)| {
            let at = start + n.parse::<i64>().ok()?;
            match out.chars().last()? {
                '@' => Some((at.to_string(), rest)),
                '#' => {
                    let at = DbTime::from_millis(at)?.to_string();
                    Some((at.trim_end_matches('Z').to_owned(), rest))
                }
                _ => None,
            }
        });
        if let Some((moment, rest)) = moment {
            out.pop();
            out.push_str(&moment);
            out.push_str(rest);
        } else {
            out.push('{');
            out.push_str(part);
        }
    }
    out
}

fn escaped(id: &str) -> String {
    id.bytes().map(|byte| format!("%{byte:02X}")).collect()
}

async fn ask(cx: &Cx, step: &Step) -> (u16, String) {
    let (id, mid) = (escaped(&step.id), escaped(&step.mid));
    let (method, path) = match step.r {
        'M' => (
            Method::DELETE,
            format!("/api/conversations/{id}/messages/{mid}"),
        ),
        'Q' => (
            Method::GET,
            format!("/api/conversations/{id}/sale-question"),
        ),
        'T' => (Method::POST, format!("/api/conversations/{id}/typing")),
        _ => (Method::GET, UNREAD.to_owned()),
    };
    let token = step.who.as_deref().map(|who| {
        let token = token(who, step.email.as_deref());
        ("authorization", format!("Bearer {token}"))
    });
    let (status, _, body) = send(cx, method, &path, token).await;
    (status, body)
}

async fn run(on: &mut PgConnection, sql: String) {
    let sql = sqlx::raw_sql(AssertSqlSafe(sql));
    sql.execute(on).await.unwrap();
}

/// `AREA_CONVERSATIONS_2_DB` is `W/bin/fleetdb area-conversations-2`; its tables are emptied.
fn database() -> String {
    let url = std::env::var("AREA_CONVERSATIONS_2_DB").unwrap();
    checked(url)
}

fn checked(url: String) -> String {
    let throwaway = url.contains("@127.0.0.1:5571/eno_gate_u_");
    assert!(throwaway, "not the throwaway database");
    url
}

/// `AREA_CONVERSATIONS_2_LOGIN`: the same database with the login of `oracle/grants.toml`, for the routes alone.
/// `AREA_CONVERSATIONS_2_CASES`: another recording, such as the whole of `oracle/full/route.jsonl.gz`.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_rows_as_typescript() {
    let url = database();
    let login = std::env::var("AREA_CONVERSATIONS_2_LOGIN").map_or_else(|_| url.clone(), checked);
    let recorded: Recorded = serde_json::from_str(RECORDED).unwrap();
    let full = std::env::var("AREA_CONVERSATIONS_2_CASES");
    let full = full.map(|path| std::fs::read_to_string(path).unwrap());
    let mut owner = PgConnection::connect(&url).await.unwrap();
    let mut other = PgConnection::connect(&url).await.unwrap();
    let start = DbTime::now().millis();
    let auth = auth_server();
    let on = |gates: &str| cx(&login, Some(&auth), gates);
    let (off, safety, both) = (on(""), on("ugc-safety"), on("ios-hide-wallet, ugc-safety "));
    let (mut steps, mut wrong) = (0, Vec::new());
    for line in full.as_deref().unwrap_or(CASES).lines() {
        let case: Case = serde_json::from_str(line).unwrap();
        let cx = match &*case.gates {
            "" => &off,
            "ugc-safety" => &safety,
            _ => &both,
        };
        let live = r#"DELETE FROM auth.sessions; INSERT INTO auth.sessions (id, user_id) SELECT id, id FROM "Profile";"#;
        let seed = format!("{}{}{}{live}", recorded.base, case.sql, recorded.same);
        run(&mut owner, fill(&seed, start)).await;
        assert_eq!(case.steps.len(), case.answers.len());
        for (step, answers) in case.steps.iter().zip(&case.answers) {
            if let Some(sql) = &step.sql {
                run(&mut owner, fill(sql, start)).await;
            }
            if let Some([away, _]) = &case.away {
                run(&mut owner, away.clone()).await;
            }
            let got = if step.times > 0 {
                // All of them in one window of the limiter.
                while DbTime::now().millis() % 60_000 > 45_000 {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
                for _ in 1..step.times {
                    ask(cx, step).await;
                }
                vec![ask(cx, step).await]
            } else if step.twice {
                let (one, two) = tokio::join!(ask(cx, step), ask(cx, step));
                vec![one, two]
            } else if let Some(hold) = &step.hold {
                run(&mut other, fill(&format!("BEGIN; {hold}"), start)).await;
                let mut asked = std::pin::pin!(ask(cx, step));
                let early = tokio::time::timeout(Duration::from_millis(700), &mut asked).await;
                assert!(early.is_err(), "{}: it did not wait", case.name);
                run(&mut other, "COMMIT".to_owned()).await;
                vec![asked.await]
            } else {
                vec![ask(cx, step).await]
            };
            if let Some([_, back]) = &case.away {
                run(&mut owner, back.clone()).await;
            }
            let state: String = sqlx::query_scalar(AssertSqlSafe(&*recorded.state))
                .fetch_one(&mut owner)
                .await
                .unwrap();
            // Asked each time, the auth server knows nobody by such an id: as a guest, where TypeScript fails.
            let nobody = |who: &String| step.r == 'U' && Uuid::try_parse(who).is_err();
            let expected: Vec<_> = match &step.own {
                _ if step.who.as_ref().is_some_and(nobody) => {
                    vec![(200, r#"{"unread":0}"#.to_owned())]
                }
                Some((status, body)) => vec![(*status, fill(body, start))],
                None => answers
                    .got
                    .iter()
                    .map(|(status, body)| (*status, fill(body, start)))
                    .collect(),
            };
            if (&got, &state) != (&expected, &answers.state) {
                let (name, was) = (&case.name, &answers.state);
                wrong.push(format!(
                    "{name}: {step:?}\n{got:?}\n{state}\nnot\n{expected:?}\n{was}"
                ));
            }
            steps += 1;
        }
    }
    println!("{steps} answers, {} wrong", wrong.len());
    wrong.truncate(20);
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
    assert!(steps > 250, "{steps}");
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn it_is_taken_back_also_when_the_visitor_leaves() {
    let url = database();
    let recorded: Recorded = serde_json::from_str(RECORDED).unwrap();
    let mut owner = PgConnection::connect(&url).await.unwrap();
    let rows = format!(
        r#"{}INSERT INTO "Conversation"(id, "buyerProfileId", "sellerId", "lastMessageText") VALUES ('k1', '{A}', 's1', 'shown');
        INSERT INTO "Message"(id, "conversationId", "senderProfileId", body) VALUES ('m3', 'k1', '{A}', 'shown')"#,
        recorded.base
    );
    run(&mut owner, rows).await;
    let hold = r#"BEGIN; SELECT 1 FROM "Message" WHERE id = 'm3' FOR UPDATE"#;
    run(&mut owner, hold.to_owned()).await;
    let cx = cx(&url, Some(&auth_server()), "");
    let sending = send(&cx, Method::DELETE, RECALL, bearer(A));
    let left = tokio::time::timeout(Duration::from_millis(700), sending).await;
    assert!(left.is_err());
    run(&mut owner, "COMMIT".to_owned()).await;
    assert!(cx.db.shutdown(Duration::from_secs(10)).await);
    let done: (bool, bool) = sqlx::query_as(
        r#"SELECT m."deletedAt" IS NOT NULL, c."lastMessageText" IS NULL FROM "Message" m, "Conversation" c"#,
    )
    .fetch_one(&mut owner)
    .await
    .unwrap();
    assert_eq!(done, (true, true));
}
