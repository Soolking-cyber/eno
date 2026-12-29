//! The cases come from `oracle/{pure,calls,db}.ts`, which run the TypeScript. What the other files of this unit need too is at the top.
#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::{
    collections::HashMap,
    fmt::Write as _,
    io::{Read, Write},
    net::TcpListener,
    sync::{Arc, Mutex},
};

use axum::http::HeaderValue;
use eno_db::{DbConfig, RoleCheck, sqlx::Connection, sqlx::PgConnection};
use eno_fetch::HangUp;

use super::*;

pub(crate) const PURE: &str = include_str!("../tests/fixtures/auth-2-pure.jsonl");
/// The calls run against one server and one log at a time.
pub(crate) const CALLS: &str = include_str!("../tests/fixtures/auth-2-calls.jsonl");

/// The names of settings in `auth-2-pure.jsonl`.
pub(crate) fn named(settings: &str) -> Config {
    let secret = format!(" {}", "a".repeat(32));
    config(match settings {
        "" => &[],
        "blank" => &[("FACEBOOK_APP_ID", "x"), ("FACEBOOK_APP_SECRET", "\u{a0} ")],
        "facebook" => {
            return config(&[
                ("FACEBOOK_APP_ID", " 1079252418272870\n"),
                ("FACEBOOK_APP_SECRET", &secret),
            ]);
        }
        "google" => &[
            ("NEXT_PUBLIC_GOOGLE_CLIENT_ID", "12-é.apps.example"),
            ("GOOGLE_CLIENT_SECRET", "g s"),
        ],
        other => panic!("{other}"),
    })
}

pub(crate) fn config(values: &[(&str, &str)]) -> Config {
    Config::new(values.iter().map(|&(k, v)| (k.to_owned(), v.to_owned())))
}

/// Settings as an object of a fixture.
pub(crate) fn config_of(values: &Value) -> Config {
    let values = values.as_object().unwrap().iter();
    Config::new(values.map(|(k, v)| (k.clone(), v.as_str().unwrap().to_owned())))
}

/// Every case of these functions: name, settings, arguments, answer. `ENO_AUTH_2_PURE`: another recording in its place.
pub(crate) fn cases(names: &[&str]) -> Vec<(String, String, Vec<Value>, Value)> {
    let text = std::env::var("ENO_AUTH_2_PURE").map_or_else(
        |_| PURE.to_owned(),
        |file| std::fs::read_to_string(file).unwrap(),
    );
    let cases = text
        .lines()
        .map(|line| serde_json::from_str::<(String, String, Vec<Value>, Value)>(line).unwrap());
    let cases: Vec<_> = cases
        .filter(|(name, ..)| names.contains(&name.as_str()))
        .collect();
    assert!(cases.len() > 10);
    cases
}

/// The lines of this crate, without a subscriber crate: the message, then ` name=value` of each field.
#[derive(Clone, Default)]
pub(crate) struct Log(Arc<Mutex<Vec<String>>>);

impl Log {
    pub(crate) fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.0.lock().unwrap())
    }
}

impl tracing::Subscriber for Log {
    fn enabled(&self, m: &tracing::Metadata<'_>) -> bool {
        m.target().starts_with("eno_auth")
    }
    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }
    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn event(&self, event: &tracing::Event<'_>) {
        #[derive(Default)]
        struct Line(String, String);
        impl tracing::field::Visit for Line {
            fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
                self.record_debug(field, &format_args!("{value}"));
            }
            fn record_debug(&mut self, f: &tracing::field::Field, v: &dyn fmt::Debug) {
                if f.name() == "message" {
                    self.0 = format!("{v:?}");
                } else {
                    write!(self.1, " {}={v:?}", f.name()).unwrap();
                }
            }
        }
        let mut line = Line::default();
        event.record(&mut line);
        assert_eq!(*event.metadata().level(), tracing::Level::WARN);
        self.0.lock().unwrap().push(line.0 + &line.1);
    }
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

/// A line of the TypeScript's log as [`Log`] writes it. Rust leaves out a field that is null.
pub(crate) fn logged(lines: &Value) -> Vec<String> {
    let line = |line: &Value| {
        let mut text = line[0].as_str().unwrap().to_owned();
        for (name, value) in line[1].as_object().unwrap() {
            match value {
                Value::Null => {}
                Value::String(value) => write!(text, " {name}={value}").unwrap(),
                value => write!(text, " {name}={value}").unwrap(),
            }
        }
        text
    };
    lines.as_array().unwrap().iter().map(line).collect()
}

/// A service on this machine that answers by the last part of the path, or by the size of a picture, and keeps what it was asked as
/// `calls.ts` keeps it. `{"fail":true}`: it hangs up.
pub(crate) struct Service {
    pub(crate) url: String,
    pub(crate) fetch: Fetch,
    answers: Arc<Mutex<Value>>,
    asked: Arc<Mutex<Vec<Value>>>,
}

impl Service {
    pub(crate) fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let (answers, asked) = <(Arc<Mutex<Value>>, Arc<Mutex<Vec<Value>>>)>::default();
        let (gives, keeps) = (Arc::clone(&answers), Arc::clone(&asked));
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let (gives, keeps) = (Arc::clone(&gives), Arc::clone(&keeps));
                std::thread::spawn(move || {
                    let mut stream = stream.unwrap();
                    let (mut got, mut piece) = (Vec::new(), [0; 8192]);
                    let (head, body) = loop {
                        let size = stream.read(&mut piece).unwrap();
                        got.extend_from_slice(&piece[..size]);
                        let whole = String::from_utf8_lossy(&got).into_owned();
                        if let Some((head, body)) = whole.split_once("\r\n\r\n")
                            && body.len()
                                >= header(head, "content-length").map_or(0, |n| n.parse().unwrap())
                        {
                            break (head.to_owned(), body.to_owned());
                        }
                        assert!(size > 0, "a question that broke off");
                    };
                    let mut first = head.split(' ');
                    let (method, path) = (first.next().unwrap(), first.next().unwrap());
                    let bearer = header(&head, "authorization").or_else(|| header(&head, "apikey"));
                    let body = Some(body).filter(|body| !body.is_empty());
                    let kind = header(&head, "content-type");
                    keeps
                        .lock()
                        .unwrap()
                        .push(json!([method, path, bearer, kind, body]));
                    let size = path.strip_prefix("/me/picture?width=");
                    let key = size.map_or_else(
                        || path.split('?').next().unwrap().rsplit('/').next(),
                        |size| size.split('&').next(),
                    );
                    let answer = gives.lock().unwrap()[key.unwrap()].clone();
                    if answer["fail"] == true {
                        return;
                    }
                    let body = answer["body"].as_str().unwrap_or_default();
                    let status = answer["status"].as_u64().unwrap_or(200);
                    let answer = format!(
                        "HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    stream.write_all(answer.as_bytes()).unwrap();
                });
            }
        });
        let fetch = Fetch::inside(HangUp::Fails, &[&url]).unwrap();
        Self {
            url,
            fetch,
            answers,
            asked,
        }
    }

    pub(crate) fn answers(&self, answers: &Value) {
        *self.answers.lock().unwrap() = answers.clone();
    }

    /// What was asked since the last time, in the order of its text.
    pub(crate) fn asked(&self) -> Vec<Value> {
        let mut asked = std::mem::take(&mut *self.asked.lock().unwrap());
        asked.sort_by_key(Value::to_string);
        asked
    }
}

fn header(head: &str, name: &str) -> Option<String> {
    head.lines().skip(1).find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.eq_ignore_ascii_case(name)
            .then(|| value.trim().to_owned())
    })
}

/// The calls of a case, each checked to go to `host`, without it.
pub(crate) fn calls(case: &Value, host: &str) -> Vec<Value> {
    let call = |call: &Value| {
        assert_eq!(call[1], *host);
        json!([call[0], call[2], call[3], call[4], call[5]])
    };
    let mut calls: Vec<Value> = case["calls"].as_array().unwrap().iter().map(call).collect();
    calls.sort_by_key(Value::to_string);
    calls
}

/// The cases of one function in [`CALLS`].
pub(crate) fn call_cases(what: &str) -> Vec<Value> {
    let cases = CALLS
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap());
    let cases: Vec<Value> = cases.filter(|case| case["what"] == what).collect();
    assert!(cases.len() > 15);
    cases
}

/// Both database tests of this unit empty tables.
pub(crate) static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// `ENO_AUTH_2_DB="$(fleetdb shared-lib_auth-2)"`: a throwaway database, which is emptied.
pub(crate) async fn database() -> (PgConnection, Db) {
    let url = std::env::var("ENO_AUTH_2_DB").unwrap();
    let ours = url.contains("@127.0.0.1:") && url.contains("/eno_gate_u_");
    assert!(ours, "not a throwaway database");
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let helpers = include_str!("../../../../scripts/rust-login-sign-in-helpers.sql");
    // The recorded hand-offs have any text for an address; handoff_routes_tests.rs has the real ones.
    let any = helpers.replace("https://sb.eno.vn/auth/v1/authorize?", "");
    run_sql(&mut admin, &any).await;
    (admin, Db::connect(&config).await.unwrap())
}

pub(crate) async fn run_sql(admin: &mut PgConnection, sql: &str) {
    let sql = sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_owned()));
    sql.execute(admin).await.unwrap();
}

/// The one text a query gives, as JSON.
pub(crate) async fn read_rows(admin: &mut PgConnection, sql: &str) -> Value {
    let sql = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(sql.to_owned()));
    serde_json::from_str(&sql.fetch_one(admin).await.unwrap()).unwrap()
}

/// As `db.ts` writes what TypeScript throws.
pub(crate) fn threw(error: &Error) -> Value {
    let text = match error {
        Error::Db(error) => error.sqlstate().unwrap(),
        error => error.to_string(),
    };
    json!({ "threw": text })
}

/// Settings, step, arguments, answer and rows of a line that `db.ts` wrote.
#[derive(Deserialize)]
pub(crate) struct Step(
    pub(crate) String,
    pub(crate) Value,
    pub(crate) String,
    pub(crate) Vec<Value>,
    pub(crate) Value,
    pub(crate) Value,
);

fn connect(settings: &Config, fetch: Fetch) -> FacebookConnect {
    FacebookConnect::new(settings, fetch)
}

#[tokio::test]
async fn seals_cookies_and_addresses_are_those_of_typescript() {
    let fetch = Fetch::public().unwrap();
    let names = [
        "fbConfigured",
        "sealCode",
        "sealOk",
        "codeMatches",
        "okValid",
        "connectUrl",
        "readCookie",
        "isConnectState",
        "isNative",
        "fbTxCookie",
        "isPkceVerifier",
        "pkceChallenge",
        "identityData",
    ];
    for (name, settings, args, answer) in cases(&names) {
        let it = connect(&named(&settings), fetch.clone());
        let text = |at: usize| args[at].as_str().unwrap();
        let now = || args.last().unwrap().as_i64().unwrap();
        let got = match name.as_str() {
            "fbConfigured" => json!(it.configured()),
            "sealCode" => json!(it.seal_code(text(0), text(1), text(2), now())),
            "sealOk" => json!(it.seal_confirmation(text(0), text(1), now())),
            "codeMatches" => {
                json!(it.code_matches(args[0].as_str(), text(1), text(2), text(3), now()))
            }
            "okValid" => json!(it.confirmation_valid(args[0].as_str(), text(1), text(2), now())),
            "connectUrl" => json!(it.connect_url(text(0), text(1), text(2))),
            "readCookie" => {
                let mut headers = HeaderMap::new();
                if let Some(cookie) = args[0].as_str() {
                    headers.insert(COOKIE, HeaderValue::from_str(cookie).unwrap());
                }
                json!(read_cookie(&headers, text(1)))
            }
            "isConnectState" => json!(is_connect_state(text(0))),
            "isNative" => json!(is_native_connect_state(text(0))),
            "fbTxCookie" => json!(fb_tx_cookie_name(text(0))),
            "isPkceVerifier" => json!(is_pkce_verifier(text(0))),
            "pkceChallenge" => json!(pkce_challenge(text(0))),
            _ => {
                let given = |name: &str| args[0][name].as_str().map(str::to_owned);
                let profile = FacebookProfile {
                    id: given("id").unwrap(),
                    email: given("email"),
                    name: given("name").unwrap(),
                    picture: given("picture"),
                    picture_is_default: false,
                    display_name: String::new(),
                    pictures: None,
                };
                json!(stringify(&identity_data(&profile)).unwrap())
            }
        };
        assert_eq!(got, answer, "{name} {settings} {args:?}");
    }
}

/// A browser with HTTP/2 may send its cookies in several lines, and another site's cookie may be no UTF-8.
#[test]
fn a_cookie_is_found_in_any_line() {
    let mut headers = HeaderMap::new();
    headers.append(COOKIE, HeaderValue::from_bytes(b"x=\xff; a=1").unwrap());
    headers.append(COOKIE, HeaderValue::from_static("eno_fbc_ok=v"));
    assert_eq!(read_cookie(&headers, FB_OK_COOKIE).as_deref(), Some("v"));
    assert_eq!(read_cookie(&headers, "a").as_deref(), Some("1"));
}

#[test]
fn what_is_made_here_is_accepted_here_and_differs_each_time() {
    let mut seen = std::collections::HashSet::new();
    for native in [false, true] {
        let state = new_connect_state(native).unwrap();
        assert!(is_connect_state(&state));
        assert_eq!(is_native_connect_state(&state), native);
        seen.insert(state);
    }
    for _ in 0..2 {
        let verifier = new_pkce_verifier().unwrap();
        assert!(is_pkce_verifier(&verifier) && verifier.len() == 64);
        seen.insert(verifier);
    }
    assert_eq!(seen.len(), 4);
    let mut firsts = HashMap::<char, u32>::new();
    for _ in 0..20_000 {
        let code = new_connect_code().unwrap();
        assert!(code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit()));
        *firsts.entry(code.chars().next().unwrap()).or_default() += 1;
    }
    // 2000 of each on average.
    assert!(firsts.len() == 10 && firsts.values().all(|n| (1700..2300).contains(n)));
}

#[tokio::test]
async fn a_profile_is_read_as_typescript_reads_it() {
    let service = Service::start();
    let log = Log::default();
    let _guard = tracing::subscriber::set_default(log.clone());
    let usual =
        json!({ "FACEBOOK_APP_ID": "1079252418272870", "FACEBOOK_APP_SECRET": "a".repeat(32) });
    for case in call_cases("profile") {
        service.answers(&case["answers"]);
        let settings = config_of(case.get("env").unwrap_or(&usual));
        let mut it = connect(&settings, service.fetch.clone());
        assert_eq!(it.graph, "https://graph.facebook.com");
        it.graph.clone_from(&service.url);
        let args = &case["args"];
        let text = |at: usize| args[at].as_str().unwrap();
        let got = it
            .read_profile(text(0), text(1), text(2), args[3] == true)
            .await;
        let got = match got {
            Ok(p) => {
                assert_eq!(format!("{p:?}"), "FacebookProfile { .. }");
                let mut profile = json!({
                    "id": p.id, "email": p.email, "name": p.name, "picture": p.picture,
                    "pictureIsDefault": p.picture_is_default, "displayName": p.display_name,
                });
                if let Some(pictures) = p.pictures {
                    profile["pictures"] = json!(pictures);
                }
                json!({ "ok": true, "profile": profile })
            }
            Err(reason) => json!({ "ok": false, "reason": reason }),
        };
        assert_eq!(got, case["got"], "{case}");
        assert_eq!(service.asked(), calls(&case, GRAPH), "{case}");
        assert_eq!(log.take(), logged(&case["log"]), "{case}");
    }
    assert_eq!(BOUNDS.time, Duration::from_secs(8));
}

/// The service's own login on the database of [`database`]: row security applies to it, and schema `auth` is closed.
async fn service_login(admin: &mut PgConnection) -> Db {
    for sql in [
        include_str!("../tests/fixtures/auth-2-facebook.sql"),
        include_str!("../tests/sql/facebook_connect_test_login.sql"),
        include_str!("../tests/sql/facebook_connect_functions.sql"),
        include_str!("../tests/sql/facebook_connect_test_grant.sql"),
    ] {
        run_sql(admin, sql).await;
    }
    let url = std::env::var("ENO_AUTH_2_DB").unwrap();
    let url = url.replace("postgres@", "eno_rust_facebook_test@");
    let config = DbConfig::new(&url).unwrap();
    Db::connect(&config.role_check(RoleCheck::LeastPrivilege))
        .await
        .unwrap()
}

/// `ENO_AUTH_2_DB="$(fleetdb shared-lib_auth-2)"`: it is emptied. The functions are those the live database has.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_connections_as_typescript() {
    let _alone = ONE_AT_A_TIME.lock().await;
    let (mut admin, _) = database().await;
    let db = service_login(&mut admin).await;
    let mut lines = include_str!("../tests/fixtures/auth-2-facebook.jsonl").lines();
    let (_, start, rows): (String, String, String) =
        serde_json::from_str(lines.next().unwrap()).unwrap();
    let (mut scenario, mut before, mut count) = (String::new(), Value::Null, 0);
    for line in lines {
        let Step(name, _, what, args, answer, after) = serde_json::from_str(line).unwrap();
        if name != scenario {
            run_sql(&mut admin, &start).await;
            scenario = name;
        }
        let text = |at: usize| args[at].as_str().unwrap();
        let got = match what.as_str() {
            "sql" => {
                run_sql(&mut admin, text(0)).await;
                Ok(Value::Null)
            }
            "connect" => {
                let profile = FacebookProfile {
                    id: text(1).to_owned(),
                    email: args[2].as_str().map(str::to_owned),
                    name: "An \"Tran\"".to_owned(),
                    picture: args[3].as_str().map(str::to_owned),
                    picture_is_default: false,
                    display_name: String::new(),
                    pictures: None,
                };
                connect_identity(&db, text(0), &profile)
                    .await
                    .map(|word| json!(word))
            }
            "disconnect" => {
                let word = disconnect_identity(&db, text(0), text(1)).await;
                word.map(|word| json!(word))
            }
            "id" => {
                let id = connected_facebook_id(&db, text(0)).await;
                id.map(|id| json!(id)).map_err(Error::from)
            }
            "row" => {
                let row = connection_state(&db, text(0)).await;
                row.map(|row| json!(row)).map_err(Error::from)
            }
            other => panic!("{other}"),
        };
        let got = got.unwrap_or_else(|error| threw(&error));
        assert_eq!(got, answer, "{line}");
        let expected = if after == "=" { before } else { after };
        before = read_rows(&mut admin, &rows).await;
        assert_eq!(before, expected, "{line}");
        count += 1;
    }
    assert_eq!(count, 49);
}

const GRANTS: &str = "SELECT coalesce(json_agg(json_build_array(p.proname, CASE a.grantee WHEN 0 THEN 'PUBLIC' ELSE a.grantee::regrole::text END) ORDER BY p.proname, a.grantee), '[]')::text
    FROM pg_proc p, aclexplode(coalesce(p.proacl, acldefault('f', p.proowner))) a
    WHERE p.pronamespace = 'public'::regnamespace AND starts_with(p.proname, 'facebook_connect_') AND a.grantee <> p.proowner";

/// Only the service may call the functions, and what they cannot read is never `not connected`.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_connection_that_cannot_be_read_is_an_error() {
    let _alone = ONE_AT_A_TIME.lock().await;
    let (mut admin, _) = database().await;
    let db = service_login(&mut admin).await;
    let ours = ["add", "id", "remove", "state"]
        .map(|name| json!([format!("facebook_connect_{name}"), "eno_rust_facebook_test"]));
    assert_eq!(read_rows(&mut admin, GRANTS).await, json!(ours));

    let user = "00000000-0000-4000-8000-000000000001";
    let mut recorded = include_str!("../tests/fixtures/auth-2-facebook.jsonl").lines();
    let (_, start, _): (String, String, String) =
        serde_json::from_str(recorded.next().unwrap()).unwrap();
    run_sql(&mut admin, &start).await;
    let sql = format!(
        "SELECT auth.eno_connect_facebook('{user}', '12345678', '{{\"sub\":\"12345678\"}}')"
    );
    run_sql(&mut admin, &sql).await;
    let state = connection_state(&db, user).await.unwrap();
    assert!(state.connected && state.can_disconnect && state.email.is_some());
    let id = connected_facebook_id(&db, user).await.unwrap();
    assert_eq!(id.as_deref(), Some("12345678"));

    let functions = "public.facebook_connect_state(uuid) public.facebook_connect_id(uuid)";
    let blind = |owner: &str| {
        let line = |f| format!("ALTER FUNCTION {f} OWNER TO {owner};");
        functions.split(' ').map(line).collect::<String>()
    };
    let revoke = "REVOKE EXECUTE ON ALL FUNCTIONS IN SCHEMA public FROM eno_rust_facebook_test";
    for lost in [&blind("eno_facebook_blind_test"), revoke] {
        run_sql(&mut admin, lost).await;
        let state = connection_state(&db, user).await.unwrap_err();
        let id = connected_facebook_id(&db, user).await.unwrap_err();
        for error in [state, id] {
            assert_eq!(error.sqlstate().as_deref(), Some("42501"), "{lost}");
        }
    }
    run_sql(&mut admin, &blind("postgres")).await;
}
