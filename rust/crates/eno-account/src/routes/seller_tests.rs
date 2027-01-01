//! The eight handlers under `/api/seller` against what TypeScript answered and left in the tables (`oracle/route.ts`). There the caller, the
//! storage client and sharp were mocked; here a token carries the same `sub`, and servers on this machine stand in for the auth server and
//! the storage.
#![allow(clippy::unwrap_used)]

use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    sync::Mutex,
    thread,
    time::Duration,
};

use axum::{
    body::{Body, to_bytes},
    handler::Handler,
    http::HeaderMap,
    routing::any_service,
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::{Fetch, storage::Storage};
use eno_photos::PhotoError;
use eno_trust::visa_image_normalization::{Jpeg, Pixels, Probe, Target};
use js_compat::base64;
use regress::Regex;
use serde::Deserialize;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;
use crate::routes::{
    seller_identity_challenge, seller_identity_documents, seller_identity_status,
    seller_identity_submit, seller_verification, seller_verification_documents,
};

const NOWHERE: &str = "postgresql://nobody@127.0.0.1:1/none";
const CLOSED: &str = "http://127.0.0.1:1";
const P: &str = "00000000-0000-4000-8000-00000000abcd";
/// The names of the recording, with the method and the rest of the address.
const ALL: [(&str, Method, &str); 8] = [
    ("challenge", Method::POST, "/identity/challenge"),
    ("photo", Method::POST, "/identity/documents"),
    ("status", Method::GET, "/identity/status"),
    ("submit", Method::POST, "/identity/submit"),
    ("shop", Method::PATCH, ""),
    ("paper", Method::POST, "/verification/documents"),
    ("case", Method::GET, "/verification"),
    ("hand_in", Method::POST, "/verification"),
];

/// Where a request goes that Next answers.
fn handed_on() -> Response {
    StatusCode::MISDIRECTED_REQUEST.into_response()
}

/// The tests with a database share it.
static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The photo process: the bytes of the upload say what it finds.
struct Words;

impl Pixels for Words {
    async fn probe(&self, upload: &[u8]) -> Result<Probe, PhotoError> {
        let (width, height) = match upload {
            b"decode" => return Err(PhotoError::Refused("no picture".to_owned())),
            b"edges" => (None, Some(1200)),
            b"small" => (Some(600), Some(800)),
            _ => (Some(900), Some(1200)),
        };
        Ok(Probe {
            width,
            height,
            ..Probe::default()
        })
    }

    async fn first_jpeg(&self, upload: &[u8], _: Target, _: u8) -> Result<Jpeg, PhotoError> {
        let bytes = match upload {
            b"pixels" => return Err(PhotoError::Refused("library text".to_owned())),
            b"large" => vec![0; 3_000_000],
            _ => b"made".to_vec(),
        };
        Ok(Jpeg {
            bytes,
            width: 900,
            height: 1200,
        })
    }

    async fn again(&self, jpeg: &[u8], within: Option<u32>, _: u8) -> Result<Jpeg, PhotoError> {
        let height = within.unwrap_or(1200);
        Ok(Jpeg {
            bytes: jpeg.to_vec(),
            width: height * 3 / 4,
            height,
        })
    }
}

/// A server on this machine. `answer` gets the size of the body and gives the whole answer.
fn server(answer: impl Fn(usize) -> String + Send + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = BufReader::new(stream.unwrap());
            let (mut line, mut size) = (String::new(), 0);
            while stream.read_line(&mut line).unwrap() > 2 {
                let head = line.to_lowercase();
                if let Some(length) = head.strip_prefix("content-length:") {
                    size = length.trim().parse().unwrap();
                }
                line.clear();
            }
            let mut body = vec![0; size];
            stream.read_exact(&mut body).unwrap();
            let _ = stream.get_mut().write_all(answer(size).as_bytes());
        }
    });
    base
}

fn reply(status: u16, body: &Value) -> String {
    let body = body.to_string();
    let size = body.len();
    format!(
        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {size}\r\n\r\n{body}"
    )
}

fn config(auth: Option<&str>, more: &BTreeMap<String, String>) -> Arc<Config> {
    let sign_in = auth.map(|auth| {
        [
            ("NEXT_PUBLIC_SUPABASE_URL", auth),
            ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
        ]
    });
    let sign_in = sign_in.into_iter().flatten();
    let sign_in = sign_in.map(|(name, value)| (name.to_owned(), value.to_owned()));
    Arc::new(Config::new(sign_in.chain(more.clone())))
}

fn cx(database: &str, auth: Option<&str>) -> Cx {
    let database = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    Cx {
        db: Db::open(&database).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new(CLOSED, &"s".repeat(32)).unwrap(),
        storage: None,
        config: config(auth, &BTreeMap::new()),
    }
}

fn files(at: &str) -> Storage {
    Storage::new("https://files.example", Some(at), "a-login").unwrap()
}

/// Made here, so that no file holds text in the shape of a token.
fn token(sub: &str) -> String {
    let part = |value: Value| base64::encode_url(value.to_string().as_bytes());
    let claims = json!({ "exp": 4_102_444_800_u64, "sub": sub, "session_id": sub });
    format!(
        "{}.{}.{}",
        part(json!({ "alg": "HS256" })),
        part(claims),
        part(json!("s"))
    )
}

fn request(route: &str, sub: Option<&str>, body: impl Into<Body>) -> Request {
    let (_, method, path) = ALL.iter().find(|(name, ..)| *name == route).unwrap();
    let request = Request::builder()
        .method(method)
        .uri(format!("/api/seller{path}"));
    let request = match sub {
        Some(sub) => request.header(header::AUTHORIZATION, format!("Bearer {}", token(sub))),
        None => request,
    };
    let mut request = request.body(body.into()).unwrap();
    let visitor = ClientIp("anon".into());
    request.extensions_mut().insert(visitor);
    request
}

async fn ask(cx: &Cx, request: Request) -> (u16, HeaderMap, String) {
    let all = routes(handed_on)
        .merge(seller_identity_challenge::routes())
        .merge(seller_identity_documents::routes(Words))
        .merge(seller_identity_status::routes())
        .merge(seller_identity_submit::routes())
        .merge(seller_verification::routes())
        .merge(seller_verification_documents::routes());
    let answer = Handler::call(any_service(all.with_state(cx.clone())), request, ()).await;
    let (head, body) = answer.into_parts();
    let body = to_bytes(body, 10_000).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    (head.status.as_u16(), head.headers, body)
}

#[tokio::test]
async fn only_the_exported_methods() {
    let cx = cx(NOWHERE, Some(CLOSED));
    for (route, _, path) in ALL {
        let allowed = match path {
            "" => "OPTIONS, PATCH",
            "/verification" => "GET, HEAD, OPTIONS, POST",
            "/identity/status" => "GET, HEAD, OPTIONS",
            _ => "OPTIONS, POST",
        };
        for method in [
            Method::GET,
            Method::POST,
            Method::PATCH,
            Method::PUT,
            Method::DELETE,
            Method::OPTIONS,
        ] {
            let mut asked = request(route, None, Body::empty());
            *asked.method_mut() = method.clone();
            let (status, head, body) = ask(&cx, asked).await;
            if method == Method::OPTIONS {
                assert_eq!((status, body.as_str()), (204, ""), "{path}");
                assert_eq!(head[header::ALLOW], allowed, "{path}");
            } else if allowed.split(", ").any(|name| name == method.as_str()) {
                assert_eq!(status, 401, "{method} {path}");
            } else {
                assert_eq!((status, body.as_str()), (405, ""), "{method} {path}");
            }
        }
    }
}

/// Without settings `createSupabaseServer()` throws, which `getCurrentProfileId()` catches. A limit that cannot count refuses.
#[tokio::test]
async fn without_sign_in_or_database() {
    let auth = server(|_| reply(200, &json!({ "id": P })));
    let unset = cx(NOWHERE, None);
    let no_database = cx(NOWHERE, Some(&auth));
    let down = cx(NOWHERE, Some(CLOSED));
    let failed = r#"{"error":"internal_error"}"#;
    let refused = r#"{"error":"auth_required"}"#;
    for (route, ..) in ALL {
        let window = match route {
            "submit" => 86_400,
            "challenge" | "photo" | "paper" | "hand_in" => 3600,
            _ => 0,
        };
        let limited = format!(r#"{{"error":"rate_limited","retryAfterSeconds":{window}}}"#);
        for (cx, expected) in [
            (
                &unset,
                if route == "shop" {
                    (500, failed)
                } else {
                    (401, refused)
                },
            ),
            (&down, (401, refused)),
            (
                &no_database,
                if window > 0 {
                    (429, limited.as_str())
                } else {
                    (500, failed)
                },
            ),
        ] {
            let (status, head, body) = ask(cx, request(route, Some(P), "not json")).await;
            assert_eq!((status, body.as_str()), expected, "{route}");
            assert_eq!(head[header::CONTENT_TYPE], eno_guard::JSON_CONTENT_TYPE);
            assert!(!head.contains_key(header::CACHE_CONTROL), "{route}");
        }
    }
}

/// Every pair `updateSellerCore` can give, by its type.
#[tokio::test]
async fn a_refusal_of_the_core_is_handed_on() {
    for (done, expected) in [
        (json!({ "ok": true }), (200, r#"{"ok":true}"#)),
        (
            json!({ "ok": false, "code": 400, "error": "bad_tax_code" }),
            (400, r#"{"error":"bad_tax_code"}"#),
        ),
        (
            json!({ "ok": false, "code": 409.0, "error": "phone_taken" }),
            (409, r#"{"error":"phone_taken"}"#),
        ),
    ] {
        let answer = saved(&done).unwrap();
        let status = answer.status().as_u16();
        let body = to_bytes(answer.into_body(), 999).await.unwrap();
        assert_eq!((status, &body[..]), (expected.0, expected.1.as_bytes()));
    }
    for odd in [
        json!(null),
        json!({ "ok": false }),
        json!({ "ok": false, "code": 7, "error": "x" }),
        json!({ "ok": false, "code": 1e300, "error": "x" }),
    ] {
        assert!(saved(&odd).is_err(), "{odd}");
    }
}

/// Header values and bodies hold one byte in each character.
#[derive(Deserialize)]
struct Case {
    r#do: String,
    /// Null: a guest. Not named: `P`.
    #[serde(default = "usual")]
    sub: Option<String>,
    #[serde(default)]
    query: String,
    kind: Option<String>,
    #[serde(default)]
    body: String,
    /// So many bytes more, see `whole` of the oracle.
    #[serde(default)]
    long: usize,
    ip: Option<String>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    #[serde(default)]
    storage: String,
    /// A text, or the place of one in [`Head`].
    #[serde(default)]
    sql: Vec<Value>,
    /// It needs a function of shared:lib/core#6.
    #[serde(default)]
    core6: bool,
    status: u16,
    text: String,
    #[serde(default)]
    extra: Vec<String>,
    #[serde(default)]
    left: Vec<String>,
}

fn usual() -> Option<String> {
    Some(P.to_owned())
}

#[derive(Deserialize)]
struct Head {
    empty: String,
    state: String,
    sql: Vec<String>,
}

fn latin1(text: &str) -> Vec<u8> {
    text.chars().map(|c| u8::try_from(c).unwrap()).collect()
}

impl Case {
    /// What this service answers otherwise, on purpose.
    fn expected(&mut self) {
        let instead = match self.r#do.as_str() {
            // Bodies refused here on purpose (DECISIONS-2 27).
            "shop" if self.body.trim() == "null" => r#"{"error":"Invalid body"}"#,
            "hand_in" if self.body == "null" => r#"{"error":"consent_required"}"#,
            // Names that every object of JavaScript has are "known" versions there.
            "challenge" if self.status == 409 && !self.body.contains("identity-v1") => {
                r#"{"error":"invalid_body"}"#
            }
            _ => "",
        };
        if !instead.is_empty() {
            self.status = 400;
            instead.clone_into(&mut self.text);
            self.extra.clear();
        }
        // Half of an emoji (DECISIONS-2 24).
        self.text = self.text.replace("\\ud83d", "\u{fffd}");
    }

    fn whole(&self) -> Vec<u8> {
        let mut body = latin1(&self.body);
        if self.long > 0 {
            if self.r#do == "paper" {
                let end = self.body.chars().count() - "\r\n--x--\r\n".len();
                body.splice(end..end, std::iter::repeat_n(b'a', self.long));
            } else {
                body.resize(body.len() + self.long, b' ');
            }
        }
        body
    }

    fn request(&self) -> Request {
        let mut request = request(&self.r#do, self.sub.as_deref(), self.whole());
        let uri = format!("{}?{}", request.uri(), self.query);
        *request.uri_mut() = uri.parse().unwrap();
        if let Some(kind) = &self.kind {
            let kind = HeaderValue::from_bytes(&latin1(kind)).unwrap();
            request.headers_mut().insert(header::CONTENT_TYPE, kind);
        }
        if let Some(ip) = &self.ip {
            let visitor = ClientIp(ip.trim().into());
            request.extensions_mut().insert(visitor);
        }
        request
    }
}

/// What is new each time, as `tidy` of the oracle.
fn tidy(text: &str) -> String {
    let find = |pattern: &str| Regex::new(pattern).unwrap();
    let mut text = text.to_owned();
    let code = find(r#""code":"[34679ACDEFHKMNPRTWXY]{6}","expiresAt":"([^"]+)""#);
    if let Some(found) = code.find(&text) {
        let ends = &text[found.group(1).unwrap()];
        let ends = js_compat::date::parse(ends).unwrap();
        #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
        let left = ((ends - DbTime::now().millis() as f64) / 10_000.0).round() as i64 * 10;
        text.replace_range(
            found.range(),
            &format!(r##""code":"#","expiresAt":"{left}""##),
        );
    }
    let file = find("[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}\\.jpg");
    let case = find(r#""verificationId":"c[a-z0-9]{24}""#);
    let wait = find(r#"(?<="rate_limited","retryAfterSeconds":)\d+"#);
    for (pattern, instead) in [
        (file, "#.jpg"),
        (case, r##""verificationId":"#""##),
        (wait, "0"),
    ] {
        text = pattern.replace(&text, instead);
    }
    text
}

/// The owner's connection to the throwaway database: its tables are emptied.
async fn bench() -> (String, PgConnection) {
    let url = std::env::var("AREA_SELLER_1_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:") && url.contains("/eno_gate_u_"),
        "not the throwaway database"
    );
    let connection = PgConnection::connect(&url).await.unwrap();
    (url, connection)
}

/// `AREA_SELLER_1_LOGIN` may name the same database with a login that has the rights of `oracle/grants-more.toml` and no others.
fn login(owner: &str) -> String {
    let login = std::env::var("AREA_SELLER_1_LOGIN").unwrap_or_else(|_| owner.to_owned());
    let place = |url: &str| url.split_once('@').unwrap().1.to_owned();
    assert_eq!(place(&login), place(owner));
    login
}

async fn run(connection: &mut PgConnection, sql: &str) {
    let sql = sqlx::raw_sql(AssertSqlSafe(sql.to_owned()));
    sql.execute(connection).await.unwrap();
}

fn recorded(file: &str) -> (Head, Vec<Case>) {
    let (pieces, rest) = file.split_once('\n').unwrap();
    let pieces: BTreeMap<String, String> = serde_json::from_str(pieces).unwrap();
    let whole = pieces.iter().fold(rest.to_owned(), |text, (sign, piece)| {
        text.replace(sign, piece)
    });
    let mut lines = whole.lines();
    let head = serde_json::from_str(lines.next().unwrap()).unwrap();
    let cases = lines.map(|line| serde_json::from_str(line).unwrap());
    (head, cases.collect())
}

/// Those that need shared:lib/core#6, or the others.
async fn compare(core6: bool) -> usize {
    let _alone = ONE_AT_A_TIME.lock().await;
    let (url, mut admin) = bench().await;
    let asked: Arc<Mutex<String>> = Arc::default();
    let who = asked.clone();
    let auth = server(move |_| reply(200, &json!({ "id": *who.lock().unwrap() })));
    let takes = files(&server(|_| reply(200, &json!({ "Key": "k" }))));
    let fails = files(&server(|_| reply(500, &json!({ "error": "no" }))));
    let mut cx = cx(&login(&url), Some(&auth));
    let (mut count, mut handed, mut wrong) = (0, 0, Vec::new());
    for file in [
        include_str!("../../tests/fixtures/area-seller-1-attempt.jsonl"),
        include_str!("../../tests/fixtures/area-seller-1-status.jsonl"),
        include_str!("../../tests/fixtures/area-seller-1-submit.jsonl"),
        include_str!("../../tests/fixtures/area-seller-1-shop.jsonl"),
    ] {
        let (head, cases) = recorded(file);
        for mut case in cases.into_iter().filter(|case| case.core6 == core6) {
            run(&mut admin, &head.empty).await;
            for sql in &case.sql {
                let place = sql.as_u64().map(|at| usize::try_from(at).unwrap());
                let sql = place.map_or_else(|| sql.as_str().unwrap(), |at| &head.sql[at]);
                run(&mut admin, sql).await;
            }
            asked
                .lock()
                .unwrap()
                .clone_from(case.sub.as_ref().unwrap_or(&String::new()));
            cx.config = config(Some(&auth), &case.env);
            cx.storage = match case.storage.as_str() {
                "none" => None,
                "fail" => Some(fails.clone()),
                _ => Some(takes.clone()),
            };
            let signs_in = r#"INSERT INTO auth.users (id) SELECT id FROM "Profile" ON CONFLICT DO NOTHING;
                   INSERT INTO auth.sessions (id, user_id) SELECT id, id FROM "Profile" ON CONFLICT DO NOTHING"#;
            run(&mut admin, signs_in).await;
            case.expected();
            let mut before: Vec<String> = sqlx::query_scalar(AssertSqlSafe(head.state.clone()))
                .fetch_all(&mut admin)
                .await
                .unwrap();
            let (status, headers, text) = ask(&cx, case.request()).await;
            let name = format!(
                "{} {} {:.200} +{} {:?}",
                case.r#do, case.query, case.body, case.long, case.sql
            );
            if status == 421 {
                // A number or the legal identity, or the approval or the trust of the shop: Next's, with nothing done here.
                before.sort();
                let mut now: Vec<String> = sqlx::query_scalar(AssertSqlSafe(head.state.clone()))
                    .fetch_all(&mut admin)
                    .await
                    .unwrap();
                now.sort();
                assert_eq!(
                    (case.r#do.as_str(), &text),
                    ("shop", &String::new()),
                    "{name}"
                );
                assert_eq!(now, before, "{name}");
                handed += 1;
                count += 1;
                continue;
            }
            let mut extra = Vec::new();
            if let Some(kept) = headers.get(header::CACHE_CONTROL) {
                extra.push(format!("cache-control: {}", kept.to_str().unwrap()));
            }
            if let Some(wait) = headers.get(header::RETRY_AFTER) {
                let body: Value = serde_json::from_str(&text).unwrap();
                assert_eq!(
                    body["retryAfterSeconds"].to_string(),
                    wait.to_str().unwrap()
                );
                extra.push("retry-after".to_owned());
            }
            assert_eq!(headers[header::CONTENT_TYPE], eno_guard::JSON_CONTENT_TYPE);
            assert!(!headers.contains_key(header::SET_COOKIE), "{name}");
            let got = (status, tidy(&text), extra);
            let expected = (case.status, case.text, case.extra);
            if got != expected {
                wrong.push(format!("{name}\n  {got:?}\n  {expected:?}"));
            }
            let mut rows: Vec<String> = sqlx::query_scalar(AssertSqlSafe(head.state.clone()))
                .fetch_all(&mut admin)
                .await
                .unwrap();
            rows.sort();
            case.left.sort();
            if rows != case.left {
                wrong.push(format!("{name}\n  {rows:?}\n  {:?}", case.left));
            }
            count += 1;
        }
        run(&mut admin, &head.empty).await;
    }
    let first: Vec<_> = wrong.iter().take(12).collect();
    assert!(wrong.is_empty(), "{} wrong: {first:#?}", wrong.len());
    assert!(cx.db.shutdown(Duration::from_secs(10)).await);
    println!("{count} cases, {handed} of them handed on");
    count
}

/// `AREA_SELLER_1_DB` is `W/bin/fleetdb area-seller-1`.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_rows_as_typescript() {
    assert!(compare(false).await > 250);
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_rows_with_the_core_as_typescript() {
    assert!(compare(true).await > 20);
}

/// The visitor leaves while the paper is on its way to the storage; it is in the case all the same.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_visitor_who_leaves_has_still_sent_the_paper() {
    let _alone = ONE_AT_A_TIME.lock().await;
    let (url, mut admin) = bench().await;
    let (head, cases) = recorded(include_str!(
        "../../tests/fixtures/area-seller-1-shop.jsonl"
    ));
    run(&mut admin, &head.empty).await;
    let auth = server(|_| reply(200, &json!({ "id": P })));
    let mut cx = cx(&login(&url), Some(&auth));
    cx.storage = Some(files(&server(|_| {
        thread::sleep(Duration::from_millis(1500));
        reply(200, &json!({ "Key": "k" }))
    })));
    let sent = |case: &&Case| case.r#do == "paper" && case.status == 201;
    let request = cases.iter().find(sent).unwrap().request();
    let left = tokio::time::timeout(Duration::from_millis(800), ask(&cx, request)).await;
    assert!(left.is_err());
    assert!(cx.db.shutdown(Duration::from_secs(10)).await);
    let papers: Vec<i32> =
        sqlx::query_scalar(r#"SELECT jsonb_array_length(documents) FROM "SellerVerification""#)
            .fetch_all(&mut admin)
            .await
            .unwrap();
    assert_eq!(papers, [1]);
    run(&mut admin, &head.empty).await;
}

/// One upload of a person is in memory at a time, and its room is free again only when it is let go.
#[tokio::test]
async fn an_upload_waits_for_the_one_before() {
    let soon = Duration::from_millis(50);
    let me = Uuid::from_u128(7);
    let read = |body: &'static str| large_body(me, Request::new(Body::from(body)), 3);
    let (body, room) = read("abc").await.ok().unwrap();
    assert_eq!(body, Ok(Bytes::from("abc")));
    assert!(tokio::time::timeout(soon, read("abc")).await.is_err());
    drop(room);
    let (body, _room) = read("abcd").await.ok().unwrap();
    assert_eq!(body, Err(BodyFault::TooLarge));
}

#[test]
fn a_blank_number_is_left_out_and_null_clears() {
    for (mut sent, kept) in [
        (
            json!({ "idNumber": "", "bio": "b", "name": "n" }),
            json!({ "bio": "b", "name": "n" }),
        ),
        (json!({ "idNumber": null }), json!({ "idNumber": null })),
        (json!({ "idNumber": " " }), json!({ "idNumber": " " })),
        (json!([""]), json!([""])),
        (json!("idNumber"), json!("idNumber")),
    ] {
        leave_out_a_blank_number(&mut sent);
        assert_eq!(sent.to_string(), kept.to_string());
    }
}
