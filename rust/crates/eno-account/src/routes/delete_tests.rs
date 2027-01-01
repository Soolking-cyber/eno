//! Answers, the order of what was asked, and rows, recorded from TypeScript by `oracle/delete.ts`: the real route, `lib/admin`,
//! `lib/ratelimit` and `lib/sign-in-record`. A stand-in auth server and a stand-in of the erasure give both the same answers.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::{sync::Mutex, time::Duration};

use axum::{
    body::Body,
    http::{HeaderValue, Method},
};
use eno_core::cx::Config;
use eno_fetch::{Fetch, HangUp, storage::Storage};
use eno_guard::ClientIp;
use js_compat::base64;
use serde_json::Value;

use super::{
    super::account::tests::{Bench, NOWHERE, ONE_AT_A_TIME, cx, recorded, send, server, signed_in},
    *,
};
const P: &str = "00000000-0000-4000-8000-00000000abcd";
/// How a sign-in and a sign-out are written down.
pub(crate) const RECORD: &str = include_str!("../../../../../scripts/rust-login-sign-in.sql");
pub(crate) const RIGHTS: &str = include_str!("../../../../../scripts/db-gate/account-delete.toml");
/// One of the functions of Sign in with Apple reads `auth.flow_state`, which no throwaway database has.
pub(crate) const APPLE: &str = concat!(
    "CREATE TABLE IF NOT EXISTS auth.flow_state (auth_code text, provider_type text, user_id uuid);",
    include_str!("../../../eno-auth/tests/sql/apple_siwa_functions.sql")
);

/// What was asked, in its order.
type Events = Arc<Mutex<Vec<Value>>>;

struct StandIn {
    case: Value,
    events: Events,
}

fn status(name: &Value) -> Option<AppleEraseStatus> {
    Some(match name.as_str()? {
        "none" => AppleEraseStatus::None,
        "revoked" => AppleEraseStatus::Revoked,
        "queued" => AppleEraseStatus::Queued,
        "manual" => AppleEraseStatus::Manual,
        _ => return None,
    })
}

impl Erasure for StandIn {
    fn erase(
        &self,
        _: Cx,
        person: Uuid,
        apple_linked: bool,
    ) -> BoxFuture<'static, Result<Done, Error>> {
        let asked = json!(["erase", person, { "kind": "self" }, { "appleLinked": apple_linked }]);
        let (events, outcome) = (Arc::clone(&self.events), self.case["outcome"].clone());
        Box::pin(async move {
            events.lock().unwrap().push(asked);
            Ok(match (status(&outcome), outcome.as_str()) {
                (Some(apple), _) => Done::Deleted(apple),
                (None, Some("under_review")) => Done::UnderReview,
                (None, Some("not_found")) => Done::NotFound,
                _ => return Err(Error::Other("rolled back".to_owned())),
            })
        })
    }

    fn after<'a>(
        &'a self,
        _: &'a Cx,
        user: Uuid,
        claims: &'a AppleClaims,
    ) -> BoxFuture<'a, Option<AppleEraseStatus>> {
        let asked = json!(["after", user, claims.apple_linked, claims.email]);
        self.events.lock().unwrap().push(asked);
        Box::pin(async { status(&self.case["after"]) })
    }
}

fn post(case: &Value) -> Request {
    let mut request = Request::builder().method(Method::POST).uri(PATH);
    for (name, value) in [
        (header::ORIGIN, &case["origin"]),
        (header::HOST, &case["host"]),
    ] {
        if let Some(value) = value.as_str() {
            // One byte for each character, as `Headers` sends them.
            let bytes: Vec<u8> = value.chars().map(|c| u8::try_from(c).unwrap()).collect();
            request = request.header(name, HeaderValue::from_bytes(&bytes).unwrap());
        }
    }
    if case["claims"].is_object() {
        let (name, value) = signed_in(case["way"].as_str().unwrap(), &case["claims"]);
        request = request.header(name, value);
    }
    let body = Body::from(case["body"].as_str().unwrap().to_owned());
    let mut request = request.body(body).unwrap();
    // Without an address the guard writes "anon".
    let ip = case["ip"].as_str().unwrap_or("anon");
    request.extensions_mut().insert(ClientIp(ip.into()));
    request
}

/// The auth server: `first`, and from the second question on `then`, if there is one.
fn auth(case: &Value, events: &Events) -> String {
    let (case, events, asked) = (case.clone(), Arc::clone(events), Mutex::new(0));
    server(move |head| {
        assert!(head.starts_with("GET /auth/v1/user "), "{head}");
        let mut asked = asked.lock().unwrap();
        *asked += 1;
        let mut events = events.lock().unwrap();
        if events.last() != Some(&json!("user")) {
            events.push(json!("user"));
        }
        let later = *asked > 1 && case["then"].is_object();
        let answer = &case[if later { "then" } else { "first" }];
        (answer["status"].as_u64().unwrap(), answer["body"].clone())
    })
}

/// Each line says how it differs from the first.
fn cases() -> Vec<Value> {
    let kept = include_str!("../../tests/fixtures/area-account-1-delete.jsonl");
    let mut cases = recorded("delete", kept);
    let plain = cases.remove(0);
    for case in &mut cases {
        let mut whole = plain.clone();
        whole
            .as_object_mut()
            .unwrap()
            .extend(case.as_object().unwrap().clone());
        *case = whole;
    }
    assert!(cases.len() > 130);
    cases
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_answers_and_rows_of_the_typescript() {
    let _alone = ONE_AT_A_TIME.lock().await;
    let (mut bench, url) = Bench::open().await;
    bench
        .run("CREATE TABLE IF NOT EXISTS auth.sessions (id uuid PRIMARY KEY, created_at timestamptz);
              ALTER TABLE auth.sessions ADD COLUMN IF NOT EXISTS created_at timestamptz;
              DELETE FROM auth.sessions")
        .await;
    bench.run(RECORD).await;
    for case in cases() {
        bench
            .run(r#"DELETE FROM "Listing"; DELETE FROM "Seller"; DELETE FROM "Profile"; DELETE FROM rl_window; DELETE FROM public.sign_in_record"#)
            .await;
        if case["there"] == true {
            let row = json!({
                "id": P, "unsubscribeToken": "t1", "updatedAt": "2020-01-01", "lastSeenAt": "2099-01-01", "trustScore": 100
            });
            bench.put("Profile", &row).await;
        }
        let key = case["claims"]["sub"].as_str().unwrap_or(P);
        for _ in 0..case["spent"].as_u64().unwrap() {
            bench
                .run(format!(
                    "SELECT rl_check('account-delete', '{key}', 3, 3600)"
                ))
                .await;
        }
        bench.hide(&case["broken"]).await;
        let events = Events::default();
        let cx = cx(&url, Some(&auth(&case, &events)));
        let stand_in = StandIn {
            case: case.clone(),
            events: Arc::clone(&events),
        };
        let routes = routes_with(stand_in).with_state(cx.clone());
        let (status, head, body) = send(&routes, post(&case)).await;
        // The record is written after the answer.
        assert!(cx.db.shutdown(Duration::from_secs(10)).await);
        bench.show(&case["broken"]).await;
        let left = bench
            .value(
                "SELECT coalesce(jsonb_agg(jsonb_build_array(session_id, profile_id, (extract(epoch FROM signed_in_at) * 1000)::int8,
                   host(first_seen_ip), signed_out_at IS NOT NULL, host(sign_out_ip))), '[]') FROM public.sign_in_record",
            )
            .await;
        let counted = bench
            .value(
                "SELECT coalesce(jsonb_agg(jsonb_build_array(name, key, n) ORDER BY name, key), '[]')
                 FROM (SELECT name, key, sum(count)::int n FROM rl_window GROUP BY 1, 2) w",
            )
            .await;
        let events = events.lock().unwrap().clone();
        assert_eq!(
            json!([status, body, events, left, counted]),
            json!([
                case["status"],
                case["text"],
                case["events"],
                case["left"],
                case["counted"]
            ]),
            "{}",
            case["name"]
        );
        assert!(status == 500 || head[header::CONTENT_TYPE] == eno_guard::JSON_CONTENT_TYPE);
    }
}

fn nobody(origin: &Value, host: &Value) -> Value {
    json!({ "origin": origin, "host": host, "claims": null, "body": r#"{"confirm":"DELETE"}"# })
}

/// Which pages may ask at all. Nobody is signed in, so what passes is a 401.
#[tokio::test]
async fn a_page_of_another_site_is_refused_first() {
    let kept = include_str!("../../tests/fixtures/area-account-1-origin.jsonl");
    let cases = recorded("origin", kept);
    assert!(cases.len() > 200);
    let routes = routes().with_state(cx(NOWHERE, Some("http://127.0.0.1:1")));
    for case in &cases {
        let (status, _, body) = send(&routes, post(&nobody(&case[0], &case[1]))).await;
        assert_eq!(json!([status, body]), json!([case[2], case[3]]), "{case}");
    }
    // Two lines are one text, and that is no address.
    let mut twice = post(&nobody(&json!("https://eno.vn"), &json!("eno.vn")));
    let origin = HeaderValue::from_static("https://eno.vn");
    twice.headers_mut().append(header::ORIGIN, origin);
    assert_eq!(send(&routes, twice).await.0, 403);
}

/// TypeScript throws for a body that is `null` (500). Decision 27: the answer of any other body that confirms nothing.
#[tokio::test]
async fn a_body_that_is_null_confirms_nothing() {
    let body = |text: &str| Request::new(Body::from(text.to_owned()));
    for text in ["null", r#"{"confirm":"DELETE","x":1e999}"#] {
        assert!(!confirmed(body(text)).await, "{text}");
    }
    assert!(confirmed(body(r#"{"confirm":"DELETE"}"#)).await);
    let long = format!(r#"{{"confirm":"DELETE","x":"{}"}}"#, "y".repeat(MAX_JSON));
    assert!(!confirmed(body(&long)).await);
    let routes = routes().with_state(cx(NOWHERE, Some("http://127.0.0.1:1")));
    let mut request = post(&nobody(&Value::Null, &Value::Null));
    *request.body_mut() = Body::from("null");
    let (status, _, body) = send(&routes, request).await;
    assert_eq!((status, &*body), (401, r#"{"error":"Unauthorized"}"#));
}

#[tokio::test]
async fn without_sign_in_or_database_a_bare_500() {
    let auth = server(|_| (200, json!({ "id": P })));
    for auth in [None, Some(&*auth)] {
        let routes = routes().with_state(cx(NOWHERE, auth));
        let mut request = post(&nobody(&Value::Null, &Value::Null));
        let token = HeaderValue::from_static("Bearer t-1");
        request.headers_mut().insert(header::AUTHORIZATION, token);
        let (status, _, body) = send(&routes, request).await;
        assert_eq!((status, &*body), (500, ""));
    }
}

#[tokio::test]
async fn only_post_is_exported() {
    let routes = routes().with_state(cx(NOWHERE, None));
    for (method, expected) in [
        (Method::OPTIONS, 204),
        (Method::GET, 405),
        (Method::HEAD, 405),
        (Method::PUT, 405),
        (Method::PATCH, 405),
        (Method::DELETE, 405),
    ] {
        let request = Request::builder().method(method.clone()).uri(PATH);
        let request = request.body(Body::empty()).unwrap();
        let (status, head, body) = send(&routes, request).await;
        assert_eq!((status, &*body), (expected, ""), "{method}");
        if method == Method::OPTIONS {
            assert_eq!(head[header::ALLOW], "OPTIONS, POST");
        }
    }
}

/// A person who closes the page while the account is erased still has their sign-out noted.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn it_runs_to_its_end_without_the_visitor() {
    struct Slow(Arc<tokio::sync::Notify>);
    impl Erasure for Slow {
        fn erase(&self, _: Cx, _: Uuid, _: bool) -> BoxFuture<'static, Result<Done, Error>> {
            let begun = Arc::clone(&self.0);
            Box::pin(async move {
                begun.notify_one();
                tokio::time::sleep(Duration::from_millis(300)).await;
                Ok(Done::Deleted(AppleEraseStatus::None))
            })
        }
        fn after<'a>(
            &'a self,
            _: &'a Cx,
            _: Uuid,
            _: &'a AppleClaims,
        ) -> BoxFuture<'a, Option<AppleEraseStatus>> {
            Box::pin(async { None })
        }
    }
    let _alone = ONE_AT_A_TIME.lock().await;
    let (mut bench, url) = Bench::open().await;
    bench
        .run(r#"CREATE TABLE IF NOT EXISTS auth.sessions (id uuid PRIMARY KEY, created_at timestamptz);
                ALTER TABLE auth.sessions ADD COLUMN IF NOT EXISTS created_at timestamptz;
                DELETE FROM "Listing"; DELETE FROM "Seller"; DELETE FROM "Profile"; DELETE FROM rl_window; DELETE FROM public.sign_in_record"#)
        .await;
    bench.run(RECORD).await;
    let row =
        json!({ "id": P, "unsubscribeToken": "t1", "updatedAt": "2020-01-01", "trustScore": 100 });
    bench.put("Profile", &row).await;
    let auth = server(|_| (200, json!({ "id": P })));
    let cx = cx(&url, Some(&auth));
    let begun = Arc::new(tokio::sync::Notify::new());
    let routes = routes_with(Slow(Arc::clone(&begun))).with_state(cx.clone());
    let session = "00000000-0000-4000-8000-0000000000aa";
    let request = post(&json!({
        "origin": null, "host": null, "way": "bearer", "claims": { "sub": P, "session_id": session, "iat": 1 },
        "body": r#"{"confirm":"DELETE"}"#
    }));
    let visitor = tokio::spawn(async move { send(&routes, request).await });
    begun.notified().await;
    visitor.abort();
    assert!(visitor.await.is_err());
    assert!(cx.db.shutdown(Duration::from_secs(10)).await);
    let out = bench
        .value(
            "SELECT to_jsonb(count(*)) FROM public.sign_in_record WHERE signed_out_at IS NOT NULL",
        )
        .await;
    assert_eq!(out, 1);
}

/// From end to end, as `oracle/whole.ts` recorded it: the real erasure, and the live kind of token, which is judged here and so still counts
/// when the login is gone. Refused while the account is held, deleted, asked again without the word, asked again, once too often.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_deletion_from_end_to_end() {
    whole(false).await;
}

/// The same with the rights that are asked for and no others: the record of the sign-out, which the law asks for, is there too.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_deletion_with_the_listed_rights() {
    whole(true).await;
}

async fn whole(narrow: bool) {
    const LOGIN: &str = "eno_account_delete";
    let _alone = ONE_AT_A_TIME.lock().await;
    let whole = include_str!("../../tests/fixtures/area-account-1-whole.json");
    let whole: Value = serde_json::from_str(whole).unwrap();
    let list = |name: &str| whole[name].as_array().unwrap();
    let (mut bench, mut url) = Bench::open().await;
    for sql in list("world") {
        bench.run(sql.as_str().unwrap()).await;
    }
    bench.run(RECORD).await;
    // Without a row there the auth server itself is asked whether somebody is gone, as in the recording.
    bench.run("DELETE FROM auth.users").await;
    if narrow {
        bench.run(APPLE).await;
        url = bench.login(&url, LOGIN, RIGHTS).await;
    }
    for table in list("rows") {
        for row in table[1].as_array().unwrap() {
            bench.put(table[0].as_str().unwrap(), row).await;
        }
    }

    let asked = Arc::new(Mutex::new(Vec::new()));
    let host = {
        let (x, y) = (whole["x"].clone(), whole["y"].clone());
        let (asked, gone) = (Arc::clone(&asked), Mutex::new(false));
        server(move |head| {
            let mut words = head.split(' ');
            let (method, path) = (words.next().unwrap(), words.next().unwrap());
            let mut gone = gone.lock().unwrap();
            let key =
                json!({ "kid": "k1", "kty": "EC", "crv": "P-256", "alg": "ES256", "x": x, "y": y });
            match method {
                "GET" if path.ends_with("/jwks.json") => return (200, json!({ "keys": [key] })),
                "GET" if *gone => {
                    // Only a 404 from the admin's address proves it.
                    let status = if path.ends_with("/v1/user") { 403 } else { 404 };
                    return (status, json!({ "error_code": "user_not_found" }));
                }
                "GET" => return (200, json!({ "id": P, "identities": [] })),
                "DELETE" => *gone = true,
                _ => {}
            }
            asked.lock().unwrap().push(format!("{method} {path}"));
            (200, json!([]))
        })
    };
    let settings = [
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("NEXT_PUBLIC_SUPABASE_URL", &host),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
        ("SUPABASE_SECRET_KEY", "login"),
    ];
    let settings = settings.map(|(name, value)| (name.to_owned(), value.to_owned()));
    let cx = Cx {
        fetch: Fetch::inside(HangUp::Fails, &[&host]).unwrap(),
        storage: Some(Storage::new(&host, Some(&host), "login").unwrap()),
        config: Arc::new(Config::new(settings)),
        ..cx(&url, Some(&host))
    };
    let routes = routes().with_state(cx.clone());

    let part = |value: &Value| base64::encode_url(value.to_string().as_bytes());
    let head = part(&json!({ "alg": "ES256", "kid": "k1" }));
    let signature = whole["signature"].as_str().unwrap();
    let bearer = format!("Bearer {head}.{}.{signature}", part(&whole["claims"]));
    let bearer = HeaderValue::from_str(&bearer).unwrap();
    let left = whole["left"].as_str().unwrap();
    for (step, answer) in list("steps").iter().zip(list("answers")) {
        if let Some(sql) = step["sql"].as_str() {
            bench.run(sql).await;
        }
        let mut request = post(&json!({
            "origin": "https://eno.vn", "host": "eno.vn", "claims": null, "body": step["body"]
        }));
        request
            .headers_mut()
            .insert(header::AUTHORIZATION, bearer.clone());
        let (status, _, body) = send(&routes, request).await;
        // The record of the sign-out is written after the answer.
        let mut now = Value::Null;
        for _ in 0..100 {
            now = bench.value(sqlx::AssertSqlSafe(left)).await;
            if now == answer[3] {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let asked = std::mem::take(&mut *asked.lock().unwrap());
        assert_eq!(json!([status, body, asked, now]), *answer, "{step}");
    }
    assert!(cx.db.shutdown(Duration::from_secs(10)).await);
    bench.forget(LOGIN).await;
}
