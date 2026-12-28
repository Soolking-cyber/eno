//! `session_refused` against what TypeScript answered; the rest with a stand-in for the auth server and for Next.
#![allow(clippy::unwrap_used, clippy::panic)]

use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, KeyPair};
use eno_bridge::Bridge;
use eno_db::sqlx::{self, Connection};
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::*;

const ME: &str = "00000000-0000-4000-8000-000000000001";

/// Both the auth server and Next. It knows the token `t1` and one key, and refreshes every session it is shown.
struct Server {
    asked: Arc<Mutex<Vec<String>>>,
    /// The answer to a question about a user.
    user: Arc<Mutex<(u16, Value)>>,
    /// The answer of Next: status, person, cookies.
    next: Arc<Mutex<(u16, Value, Vec<String>)>>,
    /// The database in which Next makes the profile when it is asked.
    makes: Arc<Mutex<Option<String>>>,
    key: EcdsaKeyPair,
    cx: Cx,
    http: SupabaseHttp,
}

fn part(value: &Value) -> String {
    base64::encode_url(value.to_string().as_bytes())
}

impl Server {
    async fn start(more: &[(&str, &str)]) -> Self {
        let rng = SystemRandom::new();
        let key = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let key = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, key.as_ref()).unwrap();
        let point = key.public_key().as_ref();
        let (x, y) = (
            base64::encode_url(&point[1..33]),
            base64::encode_url(&point[33..]),
        );
        let jwks = json!({ "keys": [
            { "kid": "k1", "kty": "EC", "crv": "P-256", "alg": "ES256", "x": x, "y": y },
            { "kid": "odd", "kty": "EC", "crv": "P-384", "alg": "ES384", "x": x, "y": y },
        ] });
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let user =
            json!({ "id": ME, "email": "A@example.test", "app_metadata": {}, "user_metadata": {} });
        let user = Arc::new(Mutex::new((200, user)));
        let next = Arc::new(Mutex::new((200, json!(null), Vec::new())));
        let makes: Arc<Mutex<Option<String>>> = Arc::default();
        let (kept, person, nexts) = (asked.clone(), user.clone(), next.clone());
        let made = makes.clone();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut got = vec![0; 65536];
                let size = stream.read(&mut got).await.unwrap();
                let got = String::from_utf8_lossy(&got[..size]).into_owned();
                let path = got.split(' ').nth(1).unwrap().to_owned();
                let line = |name: &str| {
                    let mut lines = got.lines().filter_map(|l| l.split_once(": "));
                    lines
                        .find(|(k, _)| k.eq_ignore_ascii_case(name))
                        .map(|(_, v)| v.to_owned())
                };
                let (status, body, cookies) = if path.ends_with("/jwks.json") {
                    kept.lock().unwrap().push("jwks".to_owned());
                    (200, jwks.clone(), Vec::new())
                } else if path.ends_with("/user") {
                    let token = line("authorization").unwrap_or_default();
                    kept.lock()
                        .unwrap()
                        .push(format!("user {}", token.len().min(9)));
                    let (status, body) = person.lock().unwrap().clone();
                    (status, body, Vec::new())
                } else {
                    let by = match line("authorization") {
                        Some(token) => token.len().min(9).to_string(),
                        None => line("cookie").is_some().to_string(),
                    };
                    kept.lock().unwrap().push(format!("next {by}"));
                    let url = made.lock().unwrap().clone();
                    if let Some(url) = url {
                        make_profile(&url).await;
                    }
                    nexts.lock().unwrap().clone()
                };
                let body = body.to_string();
                let cookies: String = cookies
                    .iter()
                    .map(|c| format!("Set-Cookie: {c}\r\n"))
                    .collect();
                let answer = format!(
                    "HTTP/1.1 {status} x\r\nContent-Type: application/json\r\nConnection: close\r\n{cookies}Content-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(answer.as_bytes()).await.unwrap();
            }
        });
        let mut config = vec![
            ("NEXT_PUBLIC_SUPABASE_URL", base.as_str()),
            ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
            ("ADMIN_EMAILS", "a@example.test"),
        ];
        config.extend_from_slice(more);
        let config = config
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v.to_owned()));
        let config = Arc::new(Config::new(config));
        let database = std::env::var("ENO_SHARED_LIB_3_DB").ok();
        let database = database.unwrap_or("postgresql://nobody@127.0.0.1:9/none".to_owned());
        let database = DbConfig::new(&database).unwrap().role_check(RoleCheck::Off);
        let cx = Cx {
            db: Db::open(&database).unwrap(),
            fetch: Fetch::public().unwrap(),
            bridge: Bridge::new(&base, &"b".repeat(64)).unwrap(),
            storage: None,
            config: config.clone(),
        };
        Self {
            asked,
            user,
            next,
            makes,
            key,
            cx,
            http: SupabaseHttp::new(&config).unwrap().unwrap(),
        }
    }

    fn token(&self, header: &Value, payload: &Value) -> String {
        let signed = format!("{}.{}", part(header), part(payload));
        let signature = self
            .key
            .sign(&SystemRandom::new(), signed.as_bytes())
            .unwrap();
        format!("{signed}.{}", base64::encode_url(signature.as_ref()))
    }

    /// A good token of this person, for an hour.
    fn good(&self) -> String {
        self.token(&json!({ "alg": "ES256", "kid": "k1" }), &payload(3600))
    }

    fn caller(&self, headers: &HeaderMap) -> Caller {
        Caller::new(&self.cx, &self.http, headers, None)
    }

    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut *self.asked.lock().unwrap())
    }

    fn answers(&self, status: u16, body: Value) {
        *self.user.lock().unwrap() = (status, body);
    }

    fn cookie(&self, token: &str, left: i64) -> String {
        let at = DbTime::now().millis() / 1000 + left;
        let session = json!({ "access_token": token, "refresh_token": "r", "expires_at": at });
        format!("{}={session}", self.http.cookie_name())
    }
}

async fn make_profile(url: &str) {
    let mut admin = sqlx::PgConnection::connect(url).await.unwrap();
    sqlx::query(r#"INSERT INTO "Profile" (id, "unsubscribeToken", "displayName", "updatedAt") VALUES ($1::uuid, 'u', 'new', now())"#)
        .bind(ME)
        .execute(&mut admin)
        .await
        .unwrap();
}

/// The throwaway database, without people.
async fn emptied() -> (String, sqlx::PgConnection) {
    let url = std::env::var("ENO_SHARED_LIB_3_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let mut admin = sqlx::PgConnection::connect(&url).await.unwrap();
    no_people(&mut admin).await;
    (url, admin)
}

async fn no_people(admin: &mut sqlx::PgConnection) {
    for table in ["Listing", "Seller", "Profile"] {
        sqlx::query(sqlx::AssertSqlSafe(format!(r#"DELETE FROM "{table}""#)))
            .execute(&mut *admin)
            .await
            .unwrap();
    }
}

fn payload(left: i64) -> Value {
    let at = DbTime::now().millis() / 1000 + left;
    json!({ "sub": ME, "email": "a@example.test", "exp": at, "app_metadata": { "providers": ["apple"] } })
}

fn bearer(token: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(AUTHORIZATION, format!("Bearer {token}").parse().unwrap());
    headers
}

fn cookies(line: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(COOKIE, HeaderValue::from_bytes(line.as_bytes()).unwrap());
    headers
}

#[test]
fn refused_as_typescript() {
    let mut count = 0;
    for line in include_str!("../tests/fixtures/shared-lib-3-refused.jsonl").lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let error = match case["f"].as_str().unwrap() {
            "api" => Some(AuthError::Api {
                status: u16::try_from(case["a"][0].as_u64().unwrap()).unwrap(),
                code: case["a"][1].as_str().map(str::to_owned),
            }),
            "missing" => Some(AuthError::SessionMissing),
            "null" => None,
            _ => Some(AuthError::Retryable { status: 502 }),
        };
        assert_eq!(
            json!(session_refused(error.as_ref())),
            case["out"],
            "{case}"
        );
        count += 1;
    }
    assert!(count > 70);
}

#[tokio::test]
async fn a_good_token_is_checked_here_and_once() {
    let server = Server::start(&[]).await;
    let caller = server.caller(&bearer(&server.good()));
    assert_eq!(caller.profile_id().await, Some(ME));
    assert!(caller.admin_by_claims().await);
    assert!(caller.apple_linked().await);
    assert!(!caller.facebook_linked().await);
    let apple = caller.apple_claims().await.unwrap();
    assert_eq!((apple.id.as_str(), apple.apple_linked), (ME, true));
    assert_eq!(server.asked(), ["jwks"]);
    assert!(caller.take_set_cookies().is_empty());
}

#[tokio::test]
async fn a_forged_ended_or_broken_token_is_nobody() {
    let server = Server::start(&[]).await;
    let other = Server::start(&[]).await;
    let header = json!({ "alg": "ES256", "kid": "k1" });
    let good = server.good();
    let (signed, signature) = good.rsplit_once('.').unwrap();
    let changed = format!(
        "{}.{}.{signature}",
        part(&header),
        part(&json!({ "sub": "x", "exp": 9e12 }))
    );
    let mut no_end = payload(0);
    no_end.as_object_mut().unwrap().remove("exp");
    for (token, why) in [
        (other.good(), "another key"),
        (server.token(&header, &payload(-1)), "ended"),
        (server.token(&header, &no_end), "names no end"),
        (changed, "another payload"),
        (format!("{signed}."), "no signature"),
        (signed.to_owned(), "two parts"),
        (format!("{good}.x"), "four parts"),
        (format!("{good}="), "padded"),
        ("a b.c.d".to_owned(), "no token"),
    ] {
        let caller = server.caller(&bearer(&token));
        assert!(caller.claims().await.is_none(), "{why}");
        // Nobody knows of a link, so none is offered.
        assert!(
            caller.apple_linked().await && !caller.admin_by_claims().await,
            "{why}"
        );
    }
    assert!(!server.asked().iter().any(|asked| asked.starts_with("user")));
}

#[tokio::test]
async fn other_kinds_of_token_are_the_auth_servers_to_judge() {
    let server = Server::start(&[]).await;
    for header in [
        json!({ "alg": "HS256" }),
        json!({ "alg": "HS256", "kid": "k1" }),
        json!({ "alg": "none" }),
        json!({ "alg": "ES256" }),
        json!({ "alg": "ES256", "kid": "unknown" }),
        json!({ "alg": "ES256", "kid": "odd" }),
    ] {
        let headers = bearer(&server.token(&header, &payload(60)));
        server.answers(200, json!({ "id": ME }));
        assert!(server.caller(&headers).claims().await.is_some(), "{header}");
        assert!(
            server.asked().iter().any(|asked| asked.starts_with("user")),
            "{header}"
        );
        server.answers(403, json!({ "code": "bad_jwt" }));
        assert!(server.caller(&headers).claims().await.is_none(), "{header}");
    }
}

#[tokio::test]
async fn an_admin_is_asked_about_and_never_by_a_header() {
    let server = Server::start(&[]).await;
    let good = server.good();
    let by_cookie = cookies(&server.cookie(&good, 3600));
    assert_eq!(
        server.caller(&by_cookie).admin().await.as_deref(),
        Some("a@example.test")
    );
    let by_header = bearer(&good);
    assert_eq!(server.caller(&by_header).admin().await, None);
    assert_eq!(
        server.caller(&by_header).admin_for_count().await.as_deref(),
        Some("a@example.test")
    );
    server.answers(200, json!({ "id": ME, "email": "b@example.test" }));
    assert_eq!(server.caller(&by_cookie).admin().await, None);
    server.answers(500, json!({}));
    assert_eq!(server.caller(&by_cookie).admin().await, None);
}

#[tokio::test]
async fn who_is_missing_and_why() {
    let server = Server::start(&[]).await;
    let nobody = server.caller(&HeaderMap::new());
    assert_eq!(nobody.missing_profile_reason().await, MissingProfile::None);
    assert!(nobody.profile().await.unwrap().is_none());
    // A sign-in has begun: its verifier stays.
    let name = server.http.cookie_name();
    let begun = server.caller(&cookies(&format!("{name}-code-verifier=v; x=1")));
    assert!(begun.admin().await.is_none());
    assert_eq!(begun.missing_profile_reason().await, MissingProfile::None);
    assert!(begun.take_set_cookies().is_empty());
    let headers = bearer(&server.good());
    for (status, body, why) in [
        (403, json!({ "code": "bad_jwt" }), MissingProfile::None),
        (401, json!({}), MissingProfile::None),
        (500, json!({}), MissingProfile::Unavailable),
        (
            429,
            json!({ "code": "over_request_rate_limit" }),
            MissingProfile::Unavailable,
        ),
    ] {
        server.answers(status, body);
        let caller = server.caller(&headers);
        assert!(caller.profile().await.unwrap().is_none(), "{status}");
        assert_eq!(caller.missing_profile_reason().await, why, "{status}");
    }
}

#[tokio::test]
async fn an_ended_session_is_refreshed_by_next_and_its_cookies_go_on_the_answer() {
    let server = Server::start(&[]).await;
    let headers = cookies(&format!(
        "theme=dark; {}",
        server.cookie(&server.good(), -5)
    ));
    let fresh = server.cookie(&server.good(), 3600);
    let set = format!("{fresh}; Path=/; Secure");
    *server.next.lock().unwrap() = (200, json!({ "userId": ME }), vec![set.clone()]);
    let caller = server.caller(&headers);
    assert_eq!(caller.profile_id().await, Some(ME));
    assert_eq!(caller.admin().await.as_deref(), Some("a@example.test"));
    let next = server
        .asked()
        .iter()
        .filter(|asked| asked.starts_with("next"))
        .count();
    assert_eq!(next, 1, "asked once for the request");
    assert_eq!(caller.take_set_cookies(), [set.as_str()]);

    // Next cannot say: the answer is that of somebody signed out, and the session stays.
    *server.next.lock().unwrap() = (503, json!({}), Vec::new());
    let caller = server.caller(&headers);
    assert_eq!(caller.profile_id().await, None);
    assert_eq!(
        caller.missing_profile_reason().await,
        MissingProfile::Unavailable
    );
    assert!(caller.take_set_cookies().is_empty());
}

/// A second question in one request goes out with the cookies Next has just given, and those are what an ended session takes away.
#[tokio::test]
async fn a_session_refused_in_its_last_seconds_is_refreshed_once() {
    let server = Server::start(&[]).await;
    let name = server.http.cookie_name().to_owned();
    let old = cookies(&server.cookie(&server.good(), 30));
    let fresh = server.cookie(&server.good(), 3600);
    let (_, value) = fresh.split_once('=').unwrap();
    let set = [
        format!("{name}.0={value}; Path=/"),
        format!("{name}=; Path=/; Max-Age=0"),
    ];
    *server.next.lock().unwrap() = (200, json!({ "userId": ME }), set.to_vec());
    server.answers(403, json!({ "error_code": "session_not_found" }));
    let caller = server.caller(&old);
    for _ in 0..2 {
        assert_eq!(
            caller.user(None).await.unwrap_err(),
            AuthError::SessionMissing
        );
    }
    assert_eq!(
        server.asked(),
        ["user 9", "next true", "user 9", "user 9"],
        "one refresh"
    );
    let gone = format!("{name}.0=; Path=/; Max-Age=0; Secure; SameSite=lax");
    let expected = [set[0].as_str(), &set[1], &gone];
    assert_eq!(caller.take_set_cookies(), expected);
}

#[tokio::test]
async fn a_session_the_auth_server_has_ended_is_forgotten() {
    let server = Server::start(&[]).await;
    let name = server.http.cookie_name().to_owned();
    let line = format!(
        "n=Trần; né=1; {}; {name}.0=a; {name}.01=a; {name}-code-verifier=v; x=1",
        server.cookie(&server.good(), 3600)
    );
    server.answers(403, json!({ "error_code": "session_not_found" }));
    let caller = server.caller(&cookies(&line));
    assert_eq!(
        caller.user(None).await.unwrap_err(),
        AuthError::SessionMissing
    );
    assert!(caller.admin().await.is_none());
    let gone = |name: String| format!("{name}=; Path=/; Max-Age=0; Secure; SameSite=lax");
    let expected = [
        gone(name.clone()),
        gone(format!("{name}.0")),
        gone(format!("{name}-code-verifier")),
    ];
    let mut headers = HeaderMap::new();
    put_set_cookies(&caller, &mut headers);
    let got: Vec<&str> = headers
        .get_all(SET_COOKIE)
        .iter()
        .map(|c| c.to_str().unwrap())
        .collect();
    assert_eq!(got, expected);
}

fn unused_id() -> Uuid {
    static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    Uuid::from_u64_pair(LAST.fetch_add(1, Ordering::Relaxed), 0xc0)
}

/// Of a sign-in this process has not seen, and which no other test uses.
fn new_session(server: &Server) -> String {
    let mut claims = payload(3600);
    claims["session_id"] = json!(unused_id());
    server.token(&json!({ "alg": "ES256", "kid": "k1" }), &claims)
}

/// How Next was asked, once what runs after the answer has ended.
async fn next_asked(server: &Server) -> Vec<String> {
    tokio::time::sleep(Duration::from_millis(400)).await;
    let mut asked = server.asked();
    asked.retain(|asked| asked.starts_with("next"));
    asked
}

/// The record the law asks for: `currentClaims()` notes every session, by cookies and by the app's token, once.
#[tokio::test]
async fn next_is_told_once_of_each_session() {
    let server = Server::start(&[]).await;
    *server.next.lock().unwrap() = (200, json!({ "userId": ME }), Vec::new());
    let visitor = Some("203.0.113.9".parse().unwrap());
    let ask = async |headers: &HeaderMap, visitor| {
        let caller = Caller::new(&server.cx, &server.http, headers, visitor);
        assert_eq!(caller.profile_id().await, Some(ME));
        assert!(caller.claims().await.is_some());
        assert!(caller.take_set_cookies().is_empty());
    };
    let by_cookie = |token: String| cookies(&server.cookie(&token, 3600));
    for (headers, by) in [
        (bearer(&new_session(&server)), "next 9"),
        (by_cookie(new_session(&server)), "next true"),
    ] {
        // Nobody to write down: not told, and not forgotten either.
        ask(&headers, None).await;
        assert!(next_asked(&server).await.is_empty(), "{by}");
        tokio::join!(ask(&headers, visitor), ask(&headers, visitor));
        ask(&headers, visitor).await;
        assert_eq!(next_asked(&server).await, [by]);
        ask(&headers, visitor).await;
        assert!(next_asked(&server).await.is_empty(), "{by}");
    }
    // A token that names no session has no record.
    ask(&bearer(&server.good()), visitor).await;
    assert!(next_asked(&server).await.is_empty());
}

/// Next would refresh such a session, so it is asked before the answer and its cookies go along.
#[tokio::test]
async fn a_session_that_ends_soon_is_told_within_the_request() {
    let server = Server::start(&[]).await;
    let fresh = format!("{}; Path=/", server.cookie(&server.good(), 3600));
    *server.next.lock().unwrap() = (200, json!({ "userId": ME }), vec![fresh.clone()]);
    let visitor = Some("203.0.113.9".parse().unwrap());
    for left in [-5, 30, 120] {
        // One that has ended was shown to Next to be refreshed: that was the telling.
        let token = new_session(&server);
        if left < 0 {
            let set = format!("{}; Path=/", server.cookie(&token, 3600));
            server.next.lock().unwrap().2 = vec![set];
        } else {
            server.next.lock().unwrap().2 = vec![fresh.clone()];
        }
        let headers = cookies(&server.cookie(&token, left));
        let caller = Caller::new(&server.cx, &server.http, &headers, visitor);
        assert_eq!(caller.profile_id().await, Some(ME), "{left}");
        assert_eq!(caller.take_set_cookies().len(), 1, "{left}");
        assert_eq!(next_asked(&server).await, ["next true"], "{left}");
    }
}

/// As in TypeScript, whose refresh fails then: the token would still hold for a moment.
#[tokio::test]
async fn a_session_next_finds_ended_is_over_at_once() {
    let server = Server::start(&[]).await;
    let visitor = Some("203.0.113.9".parse().unwrap());
    for (status, who) in [(200, None), (503, Some(ME))] {
        *server.next.lock().unwrap() = (status, json!({ "userId": null }), Vec::new());
        let headers = cookies(&server.cookie(&new_session(&server), 60));
        let caller = Caller::new(&server.cx, &server.http, &headers, visitor);
        assert_eq!(caller.profile_id().await, who, "{status}");
    }
}

/// Whether Next was asked within the request or after the answer; and a token of a later refresh is asked about anew.
#[tokio::test]
async fn a_second_request_does_not_pass_on_the_token_of_an_ended_session() {
    let server = Server::start(&[]).await;
    let visitor = Some("203.0.113.9".parse().unwrap());
    let id = unused_id;
    let token = |id: Uuid, left: i64| {
        let mut claims = payload(left);
        claims["session_id"] = json!(id);
        server.token(&json!({ "alg": "ES256", "kid": "k1" }), &claims)
    };
    let by_cookie = |id, left| cookies(&server.cookie(&token(id, left), left));
    let (soon, later, app) = (id(), id(), id());
    for (headers, renewed, first) in [
        (by_cookie(soon, 60), by_cookie(soon, 3600), None),
        (by_cookie(later, 3000), by_cookie(later, 3600), Some(ME)),
        (
            bearer(&token(app, 3000)),
            bearer(&token(app, 3600)),
            Some(ME),
        ),
    ] {
        *server.next.lock().unwrap() = (200, json!({ "userId": null }), Vec::new());
        let caller = Caller::new(&server.cx, &server.http, &headers, visitor);
        assert_eq!(caller.profile_id().await, first);
        assert_eq!(next_asked(&server).await.len(), 1);
        for visitor in [visitor, None] {
            let caller = Caller::new(&server.cx, &server.http, &headers, visitor);
            assert_eq!(caller.profile_id().await, None, "the second request");
        }
        assert!(next_asked(&server).await.is_empty());
        *server.next.lock().unwrap() = (200, json!({ "userId": ME }), Vec::new());
        let caller = Caller::new(&server.cx, &server.http, &renewed, visitor);
        assert_eq!(caller.profile_id().await, Some(ME), "a renewed token");
        assert_eq!(next_asked(&server).await.len(), 1, "a renewed token");
    }
}

/// It fails no request, and is told again after a minute, not at once.
#[tokio::test]
async fn a_next_that_cannot_say_is_told_again_later() {
    let server = Server::start(&[]).await;
    *server.next.lock().unwrap() = (503, json!({}), Vec::new());
    let id = unused_id().to_string();
    let mut claims = payload(3600);
    claims["session_id"] = json!(id);
    let headers = bearer(&server.token(&json!({ "alg": "ES256", "kid": "k1" }), &claims));
    let visitor = Some("203.0.113.9".parse().unwrap());
    for (rewound, times) in [(false, 1), (false, 0), (true, 1)] {
        if rewound {
            told().insert(id.clone(), DbTime::now().millis());
        }
        let caller = Caller::new(&server.cx, &server.http, &headers, visitor);
        assert_eq!(caller.profile_id().await, Some(ME));
        assert_eq!(next_asked(&server).await.len(), times);
    }
}

/// As if this process had never asked about the session of this token.
fn unasked(token: &str) {
    let session = session_id(&Token::read(token).unwrap().payload).unwrap();
    said().remove(&session);
}

fn asked_about_users(server: &Server) -> usize {
    let asked = server.asked();
    asked
        .iter()
        .filter(|asked| asked.starts_with("user"))
        .count()
}

/// One question for all requests of a session, at once and one after the other; and 30 seconds later the next one.
#[tokio::test]
async fn a_yes_of_the_auth_server_stands_for_half_a_minute() {
    let server = Server::start(&[]).await;
    let me = Uuid::parse_str(ME).unwrap();
    let ask = |headers: &HeaderMap| {
        Caller::new(&server.cx, &server.http, headers, None).asking_each_time()
    };
    for by_cookie in [true, false] {
        let token = new_session(&server);
        let session = session_id(&Token::read(&token).unwrap().payload).unwrap();
        let headers = if by_cookie {
            cookies(&server.cookie(&token, 3600))
        } else {
            bearer(&token)
        };
        server.answers(200, json!({ "id": ME }));
        asked_about_users(&server);
        let start = Instant::now();
        let mut at_once = tokio::task::JoinSet::new();
        for _ in 0..20 {
            let caller = ask(&headers);
            at_once.spawn(async move { caller.profile_id().await.is_some() });
        }
        while let Some(on) = at_once.join_next().await {
            assert!(on.unwrap());
        }
        for _ in 0..20 {
            assert_eq!(ask(&headers).profile_id().await, Some(ME));
        }
        assert_eq!(asked_about_users(&server), 1);

        // Counted from the question, and for this person alone.
        let asked = said().get(&session).unwrap().asked;
        assert!((start..=Instant::now()).contains(&asked));
        assert!(still_on(session, me, asked + Duration::from_millis(29_999)));
        assert!(!still_on(session, me, asked + ON_FOR));
        assert!(!still_on(session, Uuid::from_u128(9), asked));

        // It ends somewhere else: still a yes, until the half minute is over.
        server.answers(403, json!({ "error_code": "session_not_found" }));
        assert_eq!(ask(&headers).profile_id().await, Some(ME));
        said().get_mut(&session).unwrap().asked = Instant::now().checked_sub(ON_FOR).unwrap();
        assert_eq!(ask(&headers).profile_id().await, None);
    }
}

/// The end of a session that this process hears of, from the auth server or from Next, counts for the very next request.
#[tokio::test]
async fn a_yes_does_not_outlive_an_end_this_process_has_heard_of() {
    let server = Server::start(&[]).await;
    let me = Uuid::parse_str(ME).unwrap();
    let caller = |headers: &HeaderMap| Caller::new(&server.cx, &server.http, headers, None);
    for by_next in [true, false] {
        let token = new_session(&server);
        let claims = Token::read(&token).unwrap().payload;
        let session = session_id(&claims).unwrap();
        let headers = bearer(&token);
        server.answers(200, json!({ "id": ME }));
        let on = caller(&headers).asking_each_time();
        assert_eq!(on.profile_id().await, Some(ME));
        assert!(still_on(session, me, Instant::now()));
        server.answers(403, json!({ "error_code": "session_not_found" }));
        if by_next {
            note_over(&claims);
        } else {
            // Another route, which asks every time.
            assert!(caller(&headers).user(Some(&token)).await.is_err());
        }
        assert!(!still_on(session, me, Instant::now()));
        let next = caller(&headers).asking_each_time();
        assert_eq!(next.profile_id().await, None);
        // A yes that was asked for before the end and comes after it.
        let ended = said().get(&session).unwrap().asked;
        let on = Some(me);
        for asked in [ended.checked_sub(Duration::from_millis(1)).unwrap(), ended] {
            note_said(session, Said { asked, on });
            assert!(!still_on(session, me, asked));
        }
    }
}

/// nginx gives a read 15 seconds: a refresh is not begun when it could not end in time, and is no longer waited for than that.
#[tokio::test]
async fn a_refresh_is_begun_only_with_time_to_end() {
    let server = Server::start(&[]).await;
    *server.next.lock().unwrap() = (200, json!({ "userId": ME }), Vec::new());
    let ended = cookies(&server.cookie("old", -10));
    for (passed, asked) in [(0, 1), (8, 1), (10, 0), (20, 0)] {
        let caller = Caller::new(&server.cx, &server.http, &ended, None);
        let began = Instant::now().checked_sub(Duration::from_secs(passed));
        caller.began.set(began.unwrap()).unwrap();
        assert_eq!(caller.profile_id().await, None);
        let got = server.asked();
        let got = got.iter().filter(|asked| asked.starts_with("next")).count();
        assert_eq!(got, asked, "after {passed} s");
    }
    // Hung sockets: nobody answers, and the wait ends where it must.
    let silent = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", silent.local_addr().unwrap());
    let mut cx = server.cx.clone();
    cx.bridge = Bridge::new(&base, &"b".repeat(64)).unwrap();
    let caller = Caller::new(&cx, &server.http, &ended, None);
    let began = Instant::now().checked_sub(Duration::from_secs(8)).unwrap();
    caller.began.set(began).unwrap();
    assert_eq!(caller.profile_id().await, None);
    let passed = began.elapsed();
    assert!(
        passed >= SESSION_WAIT && passed < Duration::from_secs(13),
        "{passed:?}"
    );
}

/// Next was told of the session and said yes; then it ended. A route with private rows refuses it, whatever the token says.
#[tokio::test]
async fn a_session_that_was_ended_is_refused_where_it_is_asked_about() {
    let server = Server::start(&[]).await;
    *server.next.lock().unwrap() = (200, json!({ "userId": ME }), Vec::new());
    let visitor = Some("203.0.113.9".parse().unwrap());
    let ask = |headers: &HeaderMap| {
        Caller::new(&server.cx, &server.http, headers, visitor).asking_each_time()
    };
    let me = json!({ "id": ME, "email": "a@example.test" });
    for by_cookie in [true, false] {
        let token = new_session(&server);
        let headers = if by_cookie {
            cookies(&server.cookie(&token, 3600))
        } else {
            bearer(&token)
        };
        server.answers(200, me.clone());
        assert_eq!(ask(&headers).profile_id().await, Some(ME));
        assert_eq!(next_asked(&server).await.len(), 1);
        // It cannot be asked, or asks for patience: the token counts, as in TypeScript.
        for status in [500, 503, 429] {
            unasked(&token);
            server.answers(status, json!({}));
            assert_eq!(ask(&headers).profile_id().await, Some(ME), "{status}");
        }
        for (status, answer) in [
            (403, json!({ "error_code": "session_not_found" })),
            (403, json!({ "error_code": "user_not_found" })),
            (401, json!({})),
            // Somebody else.
            (200, json!({ "id": Uuid::from_u128(9) })),
        ] {
            unasked(&token);
            server.answers(status, answer.clone());
            let caller = ask(&headers);
            assert_eq!(caller.profile_id().await, None, "{answer}");
            assert!(!caller.admin_by_claims().await, "{answer}");
            let ended = answer["error_code"] == "session_not_found";
            let forgotten = caller.take_set_cookies();
            assert_eq!(forgotten.len(), usize::from(ended && by_cookie), "{answer}");
        }
        // Where only a number depends on it the token is enough.
        let caller = Caller::new(&server.cx, &server.http, &headers, visitor);
        assert_eq!(caller.profile_id().await, Some(ME));
        server.answers(200, me.clone());
        assert_eq!(ask(&headers).profile_id().await, Some(ME), "nothing sticks");
    }
}

/// `@supabase/ssr` cuts a long session into numbered cookies, and HTTP/2 may send each on a line of its own.
#[tokio::test]
async fn a_session_in_pieces_is_whole_or_nobodys() {
    let server = Server::start(&[]).await;
    let name = server.http.cookie_name();
    let session = |id: Uuid| {
        let mut claims = payload(3600);
        claims["sub"] = json!(id);
        let token = server.token(&json!({ "alg": "ES256", "kid": "k1" }), &claims);
        let at = DbTime::now().millis() / 1000 + 3600;
        let session = json!({ "access_token": token, "refresh_token": "r", "expires_at": at });
        let whole = format!("base64-{}", part(&session));
        let third = whole.len() / 3;
        [
            &whole[..third],
            &whole[third..2 * third],
            &whole[2 * third..],
        ]
        .map(str::to_owned)
    };
    let (mine, other) = (session(ME.parse().unwrap()), session(Uuid::from_u128(9)));
    let lines = |pieces: &[(usize, &str)]| {
        let mut headers = HeaderMap::new();
        for (n, piece) in pieces {
            headers.append(COOKIE, format!("{name}.{n}={piece}").parse().unwrap());
        }
        headers
    };
    let [a, b, c] = mine.each_ref().map(String::as_str);
    for (pieces, who, why) in [
        (vec![(0, a), (1, b), (2, c)], Some(ME), "in order"),
        (vec![(2, c), (0, a), (1, b)], Some(ME), "in another order"),
        (vec![(0, a), (1, b)], None, "without the last"),
        (vec![(0, a), (2, c)], None, "without the middle"),
        (vec![(1, b), (2, c)], None, "without the first"),
        (
            vec![(0, a), (1, &other[1]), (2, c)],
            None,
            "one is somebody else's",
        ),
        (
            vec![(0, a), (1, b), (2, &other[2])],
            None,
            "with the end of another token",
        ),
    ] {
        let caller = server.caller(&lines(&pieces));
        assert_eq!(caller.profile_id().await, who, "{why}");
    }
    let joined = format!("lang=vi; {name}.0={a}; {name}.1={b}; {name}.2={c}");
    let caller = server.caller(&cookies(&joined));
    assert_eq!(caller.profile_id().await, Some(ME));
}

#[test]
fn the_cookies_after_next_has_answered() {
    let set = ["b=2; Path=/", "c=; Max-Age=0", "d=4=4; Secure"].map(HeaderValue::from_static);
    let headers = after(&HeaderValue::from_static("a=1; b=1;; c=3"), &set);
    assert_eq!(headers[COOKIE], "a=1; b=2; d=4=4");
    assert_eq!(bearer_token(&bearer("x y")).as_deref(), Some("x y"));
    for other in ["bearer x", "Bearer ", "Basic x"] {
        let mut headers = HeaderMap::new();
        headers.insert(AUTHORIZATION, other.parse().unwrap());
        assert_eq!(bearer_token(&headers), None, "{other}");
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn next_makes_the_profile_of_a_new_account_by_cookie_and_by_token() {
    let (url, mut admin) = emptied().await;
    let server = Server::start(&[]).await;
    let good = server.good();
    let by_token = bearer(&good);
    let by_cookie = cookies(&server.cookie(&good, 3600));
    for (headers, by) in [(&by_token, "next 9"), (&by_cookie, "next true")] {
        no_people(&mut admin).await;
        *server.next.lock().unwrap() = (200, json!({ "userId": ME }), Vec::new());
        *server.makes.lock().unwrap() = Some(url.clone());
        let profile = server.caller(headers).profile().await.unwrap().unwrap();
        assert_eq!(profile.display_name.as_deref(), Some("new"));
        assert!(server.asked().iter().any(|asked| asked == by), "{by}");

        // Next cannot, or an older Next refuses the token: an error, never "signed out".
        no_people(&mut admin).await;
        *server.makes.lock().unwrap() = None;
        for (status, body) in [
            (400, json!({})),
            (503, json!({})),
            (200, json!({ "userId": null })),
            (200, json!({ "userId": Uuid::from_u128(9) })),
        ] {
            *server.next.lock().unwrap() = (status, body, Vec::new());
            assert!(server.caller(headers).profile().await.is_err(), "{status}");
        }
    }
}

/// `ENO_SHARED_LIB_3_DB="$(fleetdb shared-lib-3)"`: a throwaway database with the site's tables, which are emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_profile_is_read_and_its_visit_noted_every_five_minutes() {
    let (_, mut admin) = emptied().await;
    let server = Server::start(&[]).await;
    for (seen, noted) in [(None, true), (Some(200), false), (Some(301), true)] {
        no_people(&mut admin).await;
        let start = DbTime::now();
        let before = seen.map(|ago: i64| DbTime::from_millis(start.millis() - ago * 1000).unwrap());
        sqlx::query(
            r#"INSERT INTO "Profile" (id, "unsubscribeToken", email, "displayName", "lastSeenAt", "updatedAt") VALUES ($1::uuid, 'u', 'a@example.test', 'Ä', $2, '2026-01-01')"#,
        )
        .bind(ME)
        .bind(before)
        .execute(&mut admin)
        .await
        .unwrap();
        let caller = server.caller(&bearer(&server.good()));
        let profile = caller.profile().await.unwrap().unwrap();
        assert_eq!(
            (
                profile.id.to_string().as_str(),
                profile.display_name.as_deref(),
                profile.last_seen_at
            ),
            (ME, Some("Ä"), before)
        );
        // It is noted after the answer.
        tokio::time::sleep(Duration::from_millis(1500)).await;
        let (now_seen, moved): (Option<DbTime>, bool) =
            sqlx::query_as(r#"SELECT "lastSeenAt", "updatedAt" >= $1 FROM "Profile""#)
                .bind(start)
                .fetch_one(&mut admin)
                .await
                .unwrap();
        assert_eq!(
            (now_seen.is_some_and(|at| at >= start), moved),
            (noted, noted),
            "{seen:?}"
        );
    }
}

/// The same for a route that only reads: Next is shown the session, and this login writes nothing. `scripts/rust-login-own-rows.sql` must be
/// in the database.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_visit_of_an_account_is_noted_by_next() {
    let (_, mut admin) = emptied().await;
    let session = Uuid::from_u128(0x5e55);
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "INSERT INTO auth.users (id) VALUES ('{ME}') ON CONFLICT DO NOTHING;
         INSERT INTO auth.sessions (id, user_id) VALUES ('{session}', '{ME}') ON CONFLICT DO NOTHING"
    )))
    .execute(&mut admin)
    .await
    .unwrap();
    let signed_in = |server: &Server| {
        let mut claims = payload(3600);
        claims["session_id"] = json!(session);
        server.token(&json!({ "alg": "ES256", "kid": "k1" }), &claims)
    };
    let server = Server::start(&[]).await;
    *server.next.lock().unwrap() = (200, json!({ "userId": ME }), Vec::new());
    let visitor = Some("203.0.113.9".parse().unwrap());
    let confirmed =
        json!({ "id": ME, "phone": "84901234567", "phone_confirmed_at": "2026-01-01T00:00:00Z" });
    let known = json!({ "id": ME });
    for (seen, score, user, left, times, why) in [
        (None, 100, &known, 3600, 1, "never here"),
        (Some(301), 100, &known, 3600, 1, "five minutes ago"),
        (Some(200), 100, &known, 3600, 0, "just here"),
        (Some(200), 60, &known, 3600, 0, "a number nobody confirmed"),
        (
            Some(299),
            60,
            &confirmed,
            3600,
            1,
            "a number confirmed later",
        ),
        (Some(200), 70, &confirmed, 3600, 0, "credited already"),
        (Some(301), 100, &known, 100, 0, "Next would refresh it"),
    ] {
        no_people(&mut admin).await;
        VISITS.lock().unwrap().clear();
        server.answers(200, user.clone());
        let before =
            seen.map(|ago: i64| DbTime::from_millis(DbTime::now().millis() - ago * 1000).unwrap());
        sqlx::query(
            r#"INSERT INTO "Profile" (id, email, "displayName", "trustScore", "lastSeenAt", "updatedAt", "unsubscribeToken") VALUES ($1::uuid, 'a@example.test', 'Ä', $2, $3, '2026-01-01', 'u')"#,
        )
        .bind(ME)
        .bind(score)
        .bind(before)
        .execute(&mut admin)
        .await
        .unwrap();
        for headers in [
            cookies(&server.cookie(&signed_in(&server), left)),
            bearer(&signed_in(&server)),
        ] {
            VISITS.lock().unwrap().clear();
            let times = if headers.contains_key(AUTHORIZATION) && left < 150 {
                1
            } else {
                times
            };
            for expected in [times, 0] {
                let caller = Caller::new(&server.cx, &server.http, &headers, visitor);
                let account = caller.account().await.unwrap().unwrap();
                assert_eq!(
                    (
                        account.id.to_string().as_str(),
                        account.display_name.as_deref()
                    ),
                    (ME, Some("Ä"))
                );
                assert_eq!(next_asked(&server).await.len(), expected, "{why}");
            }
        }
        let same: bool = sqlx::query_scalar(r#"SELECT "updatedAt" = '2026-01-01' AND "lastSeenAt" IS NOT DISTINCT FROM $1 FROM "Profile""#)
            .bind(before)
            .fetch_one(&mut admin)
            .await
            .unwrap();
        assert!(same, "{why}");
    }
    // An account Next has just made.
    no_people(&mut admin).await;
    *server.makes.lock().unwrap() = Some(std::env::var("ENO_SHARED_LIB_3_DB").unwrap());
    let account = server.caller(&bearer(&signed_in(&server))).account().await;
    assert_eq!(
        account.unwrap().unwrap().display_name.as_deref(),
        Some("new")
    );
    *server.makes.lock().unwrap() = None;
    server.answers(403, json!({ "error_code": "session_not_found" }));
    let account = server.caller(&bearer(&signed_in(&server))).account().await;
    assert!(account.unwrap().is_none());
}
