//! Each request of the fixture was sent to the TypeScript route with a frozen clock (`oracle/route.ts`): the rows it left, the limits it
//! counted, what it wrote to the log. There the caller was mocked; here the token carries the same `sub` and a stand-in auth server takes it.
#![allow(clippy::unwrap_used)]

use std::{
    collections::BTreeMap,
    io::{Read, Write},
    net::TcpListener,
    sync::Mutex,
    time::Instant,
};

use axum::{
    body::{Body, to_bytes},
    handler::Handler,
    http::Method,
    routing::any_service,
};
use eno_bridge::Bridge;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use eno_trust::compliance_audit::compute_row_hash;
use js_compat::base64;
use serde::Deserialize;
use sqlx::{Connection, PgConnection};

use super::*;

const CASES: &str = include_str!("../../tests/fixtures/area-consent-1-route.jsonl");
/// The tests with a database take turns: one of them renames its tables.
static DATABASE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
const NOWHERE: &str = "postgresql://nobody@127.0.0.1:9/none";
const NOBODY: &str = "http://127.0.0.1:9";
const CID: &str = "c0ffee00-1234-4abc-8def-001122334455";
const P: &str = "00000000-0000-4000-8000-00000000abcd";
const IP: &str = "203.0.113.7";
const NOW: i64 = 1_790_000_002_345;

/// Header values and bodies hold one byte in each character.
#[derive(Deserialize)]
struct Case {
    name: String,
    #[serde(default, deserialize_with = "named")]
    host: Option<Option<String>>,
    #[serde(default, deserialize_with = "named")]
    cookie: Option<Option<String>>,
    #[serde(default, deserialize_with = "named")]
    ua: Option<Option<String>>,
    ip: Option<String>,
    length: Option<String>,
    body: Option<String>,
    /// A long body: before, a piece, how often, after.
    long: Option<(String, String, usize, String)>,
    now: Option<i64>,
    #[serde(default)]
    sub: Value,
    #[serde(default)]
    fails: bool,
    #[serde(default)]
    before: Vec<(String, String, i32)>,
    away: Option<String>,
    #[serde(default)]
    locked: bool,

    /// How often the TypeScript route asked who it is.
    #[serde(default = "once")]
    lookups: usize,
    limits: Option<Vec<(String, String, i64)>>,
    #[serde(default)]
    log: Vec<Vec<Value>>,
    row: Option<Row>,
}

#[derive(Deserialize)]
struct Row {
    actor: Option<String>,
    /// In the full recording only.
    detail: Option<Value>,
    hash: String,
}

fn once() -> usize {
    1
}

/// `null` is not the same as left out.
fn named<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Option<Option<String>>, D::Error> {
    Option::deserialize(from).map(Some)
}

fn raw(text: &str) -> Vec<u8> {
    text.chars().map(|c| u8::try_from(c).unwrap()).collect()
}

/// The fixture.
fn cases() -> Vec<Case> {
    let mut lines = CASES.lines();
    let head: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    let usual = head["usual"].as_str().unwrap();
    let mut cases: Vec<Case> = lines.map(|l| serde_json::from_str(l).unwrap()).collect();
    for case in &mut cases {
        if let Some((before, piece, times, after)) = &case.long {
            case.body = Some(format!("{before}{}{after}", piece.repeat(*times)));
        }
        case.body.get_or_insert_with(|| usual.to_owned());
    }
    assert_eq!(cases.len(), 286);
    cases
}

/// The recording with 2500 random requests more, if `AREA_CONSENT_1_FULL` names it (`oracle/full/route.jsonl.gz`, unpacked).
fn full() -> Option<Vec<Case>> {
    let path = std::env::var("AREA_CONSENT_1_FULL").ok()?;
    let text = std::fs::read_to_string(path).unwrap();
    let cases = text.lines().map(|line| serde_json::from_str(line).unwrap());
    Some(cases.collect())
}

fn cookie(bits: &str, ts: i64) -> String {
    format!("eno-consent-v2=v2.{bits}.{ts}.{CID}")
}

impl Case {
    fn now(&self) -> DbTime {
        DbTime::from_millis(self.now.unwrap_or(NOW)).unwrap()
    }

    fn ip(&self) -> &str {
        self.ip.as_deref().unwrap_or(IP)
    }

    fn request(&self) -> Request {
        let usual = [
            (header::HOST, &self.host, "eno.vn".to_owned()),
            (header::COOKIE, &self.cookie, cookie("101", NOW / 1000 - 2)),
            (
                header::USER_AGENT,
                &self.ua,
                "Mozilla/5.0 (Macintosh)".to_owned(),
            ),
        ];
        let mut request = Request::builder().method(Method::POST).uri("/api/consent");
        for (name, value, usual) in usual {
            if let Some(value) = value.clone().unwrap_or(Some(usual)) {
                request = request.header(name, raw(&value));
            }
        }
        if let Some(length) = &self.length {
            request = request.header(header::CONTENT_LENGTH, length);
        }
        if self.fails {
            request = request.header(header::AUTHORIZATION, "Bearer nonsense");
        } else if !self.sub.is_null() {
            request = request.header(
                header::AUTHORIZATION,
                format!("Bearer {}", token(&self.sub)),
            );
        }
        let body = raw(self.body.as_deref().unwrap());
        request.body(Body::from(body)).unwrap()
    }
}

/// A token only the auth server can judge (no key id), made here so that no key-shaped text is kept in a file.
fn token(sub: &Value) -> String {
    let part = |value: Value| base64::encode_url(value.to_string().as_bytes());
    let claims = json!({ "exp": 4_102_444_800_u64, "sub": sub });
    format!("{}.{}.c2ln", part(json!({ "alg": "HS256" })), part(claims))
}

/// A server on this machine that gives every request the same answer, and what it was asked.
fn server(more: &str, body: &str) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let size = body.len();
    let answer = format!(
        "HTTP/1.1 200 OK\r\n{more}Connection: close\r\nContent-Length: {size}\r\n\r\n{body}"
    );
    let asked = Arc::new(Mutex::new(Vec::new()));
    let kept = asked.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut got = Vec::new();
            let mut byte = [0];
            while !got.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap() == 1 {
                got.push(byte[0]);
            }
            kept.lock()
                .unwrap()
                .push(String::from_utf8_lossy(&got).into_owned());
            stream.write_all(answer.as_bytes()).unwrap();
        }
    });
    (base, asked)
}

fn auth_server() -> (String, Arc<Mutex<Vec<String>>>) {
    server(
        "",
        &json!({ "id": P, "email": "a@example.test" }).to_string(),
    )
}

fn cx(database: &str, node_env: Option<&str>, auth: &str, next: &str) -> Cx {
    let mut settings = vec![
        ("NEXT_PUBLIC_SUPABASE_URL".to_owned(), auth.to_owned()),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY".into(), "k".into()),
    ];
    settings.extend(node_env.map(|v| ("NODE_ENV".to_owned(), v.to_owned())));
    Cx {
        db: Db::open(&DbConfig::new(database).unwrap().role_check(RoleCheck::Off)).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new(next, &"s".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

/// Every line a live server writes: level, target and fields.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<BTreeMap<String, String>>>>);

struct Fields<'a>(&'a mut BTreeMap<String, String>);

impl tracing::field::Visit for Fields<'_> {
    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        self.0.insert(field.name().to_owned(), value.to_owned());
    }
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        self.0.insert(field.name().to_owned(), format!("{value:?}"));
    }
}

impl tracing::Subscriber for Log {
    fn enabled(&self, m: &tracing::Metadata<'_>) -> bool {
        *m.level() <= tracing::Level::INFO
    }
    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }
    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn event(&self, event: &tracing::Event<'_>) {
        let level = event.metadata().level().as_str().to_lowercase();
        let mut line = BTreeMap::from([("level".to_owned(), level)]);
        event.record(&mut Fields(&mut line));
        self.0.lock().unwrap().push(line);
    }
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

impl Log {
    /// The lines since the last call, each as one text; none may name the person, the consent id or the address.
    fn take(&self) -> Vec<String> {
        let lines = std::mem::take(&mut *self.0.lock().unwrap());
        let line = |line: BTreeMap<String, String>| {
            let all = format!("{line:?}");
            for secret in [CID, P, IP, "eno-consent-v2"] {
                assert!(!all.contains(secret), "{all}");
            }
            let of = |name: &str| line.get(name).cloned().unwrap_or_default();
            let level = of("level");
            match (of("op"), of("name")) {
                (op, _) if !op.is_empty() => format!("{level} {op}"),
                (_, name) if !name.is_empty() => format!("{level} limit {name}"),
                _ => {
                    let fields = ["message", "action", "p", "a", "d", "copy"].map(of);
                    format!("{level} {}", fields.join(" "))
                }
            }
        };
        // sqlx says so itself of a statement that waits a second for the lock.
        let ours = |line: &String| !line.starts_with("warn slow statement");
        lines.into_iter().map(line).filter(ours).collect()
    }
}

/// The lines of TypeScript in the same words.
fn expected_log(case: &Case) -> Vec<String> {
    let line = |line: &Vec<Value>| {
        let level = line[0].as_str().unwrap();
        let text = line[1].as_str().unwrap();
        match line.get(2) {
            Some(Value::String(limit)) => format!("{level} limit {limit}"),
            Some(fields) => {
                let of = |name| js_compat::value::to_text(fields.get(name));
                let fields = ["action", "p", "a", "d", "copy"].map(of);
                format!("{level} {text} {}", fields.join(" "))
            }
            None => format!("{level} {text}"),
        }
    };
    case.log.iter().map(line).collect()
}

/// The answer is always the same; its `Set-Cookie` lines are returned.
async fn nothing_to_see(answer: Response) -> Vec<String> {
    assert_eq!(answer.status(), 204);
    let mut headers = answer.headers().clone();
    let cookies = headers.get_all(header::SET_COOKIE).iter();
    let cookies = cookies.map(|c| c.to_str().unwrap().to_owned()).collect();
    headers.remove(header::SET_COOKIE);
    let headers: Vec<_> = headers
        .iter()
        .map(|(n, v)| (n.as_str(), v.as_bytes()))
        .collect();
    assert_eq!(headers, [("cache-control", &b"no-store"[..])]);
    assert!(to_bytes(answer.into_body(), 10).await.unwrap().is_empty());
    cookies
}

/// Without a database: what is recorded, down to the hash TypeScript wrote, and what is dropped before the limits.
#[tokio::test]
async fn the_rows_and_hashes_of_typescript() {
    the_rows_and_hashes(cases()).await;
    if let Some(cases) = full() {
        the_rows_and_hashes(cases).await;
    }
}

async fn the_rows_and_hashes(cases: Vec<Case>) {
    let mut previous: Option<String> = None;
    let mut rows = 0;
    for case in cases {
        let request = case.request();
        let headers = request.headers().clone();
        let now_s = case.now().millis() / 1000;
        let choice = if is_production_eno_host(host(&headers)) {
            read_choice(request).await
        } else {
            None
        };
        let choice = choice.filter(|choice| !choice.contradicts());
        let backed = choice.and_then(|c| stored_choice(&c, &headers, now_s).map(|s| (c, s)));
        // Dropped before the limits: none of them was touched.
        let touched = case.row.is_some() || case.limits.as_ref().is_some_and(|l| !l.is_empty());
        let asked =
            touched || case.away.as_deref() == Some("rl_window") && !case.log[0][0].eq("warn");
        assert_eq!(backed.is_some(), asked, "{}", case.name);
        let Some(row) = &case.row else { continue };
        let (choice, stored) = backed.unwrap();
        let agent = headers.get(header::USER_AGENT).map(latin1);
        let native = agent.is_some_and(|agent| is_native_ua(&agent));
        let detail = detail(&choice, &stored, native, now_s);
        if let Some(expected) = &row.detail {
            assert_eq!(&detail, expected, "{}", case.name);
        }
        let entry = entry(row.actor.as_deref(), &stored.cid, &detail).row();
        let hash = compute_row_hash(previous.as_deref(), &entry, case.now());
        assert_eq!(hash, row.hash, "{}: {detail}", case.name);
        previous = Some(hash);
        rows += 1;
    }
    assert!(rows >= 100, "{rows}");
}

#[test]
fn the_limits_are_those_of_the_typescript_code() {
    let file = include_str!("../../../../contract/rate-limits.json");
    let file: Value = serde_json::from_str(file).unwrap();
    let sites = file["sites"].as_array().unwrap().iter();
    let sites: Vec<_> = sites
        .filter(|site| site["file"] == "src/app/api/consent/route.ts")
        .cloned()
        .collect();
    let site = |limit: Limit, key: &str| {
        assert_eq!(limit.window_sec, 3600);
        json!({
            "file": "src/app/api/consent/route.ts", "kind": "window", "bucket": limit.bucket, "key": key,
            "limit": limit.max, "window": "1 h", "strict": limit.strict,
        })
    };
    let ours = [
        site(PER_BROWSER, "`${ip}|${b.cid}`"),
        site(WHOLE_SITE, "'all'"),
        site(PER_ADDRESS, "ip"),
    ];
    assert_eq!(sites, ours);
}

/// Nobody listens at the database's address, so a request that got as far as the limits leaves a line in the log.
#[tokio::test]
async fn only_the_live_site_asks_the_database() {
    let log = Log::default();
    // With one listener in the process, a line that another test's thread reaches first stays silent for all of them.
    let _second = tracing::Dispatch::new(log.clone());
    let _guard = tracing::subscriber::set_default(log.clone());
    let (auth, asked) = auth_server();
    for (node_env, reaches) in [
        (Some("production"), true),
        (Some("development"), false),
        (Some("test"), false),
        (Some("Production"), false),
        (None, false),
    ] {
        let cx = cx(NOWHERE, node_env, &auth, NOBODY);
        let mut cases = cases();
        let case = &mut cases[0];
        case.sub = json!(P);
        let (own, ip) = (Arc::default(), ClientIp(IP.into()));
        let now = case.now();
        nothing_to_see(post(cx, own, ip, case.request(), move || now).await).await;
        let expected: &[&str] = if reaches {
            &["error limit consent-record"]
        } else {
            &[]
        };
        assert_eq!(log.take(), expected, "{node_env:?}");
    }
    assert!(asked.lock().unwrap().is_empty());
}

#[tokio::test]
async fn every_method_answers_as_next_does() {
    let cx = cx(NOWHERE, None, NOBODY, NOBODY);
    for (method, status) in [
        (Method::POST, 204),
        (Method::OPTIONS, 204),
        (Method::GET, 405),
        (Method::HEAD, 405),
        (Method::PUT, 405),
        (Method::PATCH, 405),
        (Method::DELETE, 405),
    ] {
        let request = Request::builder().method(&method).uri("/api/consent");
        let request = request
            .extension(ClientIp(IP.into()))
            .body(Body::empty())
            .unwrap();
        let answer = Handler::call(any_service(routes().with_state(cx.clone())), request, ()).await;
        assert_eq!(answer.status(), status, "{method}");
        let headers = answer.headers();
        let allow = headers.get(header::ALLOW).map(|v| v.to_str().unwrap());
        let cache = headers
            .get(header::CACHE_CONTROL)
            .map(|v| v.to_str().unwrap());
        assert_eq!(
            allow,
            (method == Method::OPTIONS).then_some("OPTIONS, POST")
        );
        assert_eq!(cache, (method == Method::POST).then_some("no-store"));
        assert!(to_bytes(answer.into_body(), 10).await.unwrap().is_empty());
    }
}

/// The pool is full: the record gives up after a second, well before the two of the default, and leaves the place to others.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn without_a_free_connection_a_record_gives_up() {
    let _one = DATABASE.lock().await;
    let url = std::env::var("AREA_CONSENT_1_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let db = Db::open(&config.max_connections(1).unwrap()).unwrap();
    let subject = "11111111-1111-4111-8111-111111111111";
    let count = async || -> i64 {
        sqlx::query_scalar(r#"SELECT count(*) FROM compliance_audit WHERE "subjectId" = $1"#)
            .bind(subject)
            .fetch_one(&db)
            .await
            .unwrap()
    };
    let before = count().await;
    let other = db.clone();
    let (took, error) = db
        .transaction_with(TxOptions::default(), move |tx| {
            Box::pin(async move {
                sqlx::query("SELECT 1").execute(&mut **tx).await?;
                let begun = Instant::now();
                let done = append(&other, None, subject.to_owned(), json!({})).await;
                Ok::<_, DbError>((begun.elapsed(), done.unwrap_err()))
            })
        })
        .await
        .unwrap();
    assert_eq!(error.kind(), eno_db::DbErrorKind::PoolTimeout);
    assert!(
        took >= Duration::from_millis(990) && took < Duration::from_millis(1700),
        "{took:?}"
    );
    assert_eq!(count().await, before);
}

async fn run(connection: &mut PgConnection, sql: &str) {
    let sql = sqlx::AssertSqlSafe(sql.to_owned());
    sqlx::raw_sql(sql).execute(connection).await.unwrap();
}

type Stored = (
    i64,
    String,
    Option<String>,
    Option<String>,
    String,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    String,
    DbTime,
);

async fn rows(connection: &mut PgConnection) -> Vec<Stored> {
    sqlx::query_as(
        r#"SELECT id, "actorType", "actorId", "actorIp", action, "subjectType", "subjectId", detail::text, "legalBasis", "prevHash"::text,
               "rowHash"::text, "occurredAt" FROM compliance_audit ORDER BY id"#,
    )
    .fetch_all(connection)
    .await
    .unwrap()
}

/// `AREA_CONSENT_1_DB` is `W/bin/fleetdb area-consent-1`. The rows stay there for `oracle/verify.ts`.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_rows_limits_and_log_as_typescript() {
    let _one = DATABASE.lock().await;
    let url = std::env::var("AREA_CONSENT_1_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let log = Log::default();
    // With one listener in the process, a line that another test's thread reaches first stays silent for all of them.
    let _second = tracing::Dispatch::new(log.clone());
    let _guard = tracing::subscriber::set_default(log.clone());
    let mut admin = PgConnection::connect(&url).await.unwrap();
    run(&mut admin, "TRUNCATE compliance_audit RESTART IDENTITY").await;
    let (auth, asked) = auth_server();
    let site = cx(&url, Some("production"), &auth, NOBODY);
    let own = Arc::new(Own::default());
    let lock = "SELECT pg_advisory_lock(hashtext('compliance_audit'))";
    let unlock = "SELECT pg_advisory_unlock(hashtext('compliance_audit'))";

    let mut count = 0;
    for case in full().unwrap_or_else(cases) {
        let name = &case.name;
        run(&mut admin, "TRUNCATE rl_window").await;
        for (limit, key, n) in &case.before {
            run(&mut admin, &format!(
                "INSERT INTO rl_window (name, key, window_start, count, expires_at) VALUES ('{limit}', '{key}',
                 to_timestamp(floor(extract(epoch FROM now()) / 3600) * 3600), {n}, now() + interval '3 hours')"
            )).await;
        }
        if let Some(table) = &case.away {
            run(&mut admin, &format!("ALTER TABLE {table} RENAME TO away_x")).await;
        }
        if case.locked {
            run(&mut admin, lock).await;
        }
        let (now, ip) = (case.now(), ClientIp(case.ip().into()));
        let begun = Instant::now();
        let answer = post(site.clone(), own.clone(), ip, case.request(), move || now).await;
        assert!(nothing_to_see(answer).await.is_empty(), "{name}");
        if case.locked {
            let took = begun.elapsed();
            assert!(
                took > Duration::from_millis(900) && took < Duration::from_secs(4),
                "{took:?}"
            );
            run(&mut admin, unlock).await;
        }
        if let Some(table) = &case.away {
            run(&mut admin, &format!("ALTER TABLE away_x RENAME TO {table}")).await;
        }
        assert_eq!(log.take(), expected_log(&case), "{name}");
        let lookups = asked.lock().unwrap().drain(..).count();
        let known = !case.sub.is_null() && !case.fails;
        assert_eq!(lookups, if known { case.lookups } else { 0 }, "{name}");

        let left = rows(&mut admin).await.split_off(count);
        assert_eq!(left.len(), usize::from(case.row.is_some()), "{name}");
        let limits: Vec<(String, String, i64)> = sqlx::query_as(
            "SELECT name, key, sum(count) FROM rl_window GROUP BY 1, 2 ORDER BY 1, 2",
        )
        .fetch_all(&mut admin)
        .await
        .unwrap();
        let usual = || {
            let one = |name: &str, key: &str| (name.to_owned(), key.to_owned(), 1);
            let pair = format!("{}|{}", case.ip(), left[0].6);
            vec![
                one("consent-record", &pair),
                one("consent-record-global", "all"),
                one("consent-record-ip", case.ip()),
            ]
        };
        assert_eq!(limits, case.limits.clone().unwrap_or_else(usual), "{name}");
        let Some(row) = &case.row else { continue };
        count += 1;
        let (_, actor, id, address, action, subject, _, detail, basis, ..) = &left[0];
        assert_eq!(
            (actor.as_str(), action.as_str(), subject.as_str()),
            ("user", "consent.recorded", "consent")
        );
        assert_eq!((address, basis, id), (&None, &None, &row.actor), "{name}");
        let detail: Value = serde_json::from_str(detail).unwrap();
        if let Some(expected) = &row.detail {
            assert_eq!(&detail, expected, "{name}");
        }
    }

    // The visitor leaves while the log is locked: the row is written when the lock is free.
    let mut usual = cases();
    usual.truncate(1);
    let usual = &usual[0];
    let now = usual.now();
    let send = |site: Cx, request: Request| {
        let own = own.clone();
        async move { post(site, own, ClientIp(IP.into()), request, move || now).await }
    };
    run(&mut admin, "TRUNCATE rl_window").await;
    run(&mut admin, lock).await;
    let left = tokio::time::timeout(
        Duration::from_millis(400),
        send(site.clone(), usual.request()),
    );
    assert!(left.await.is_err());
    run(&mut admin, unlock).await;
    for _ in 0..40 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        if rows(&mut admin).await.len() > count {
            break;
        }
    }
    count += 1;
    assert_eq!(rows(&mut admin).await.len(), count);

    // Twenty at once make one chain.
    let all = (0..20).map(|_| tokio::spawn(send(site.clone(), usual.request())));
    for one in all.collect::<Vec<_>>() {
        nothing_to_see(one.await.unwrap()).await;
    }
    count += 20;
    assert_eq!(rows(&mut admin).await.len(), count);

    // A session that has ended goes to Next, and its new cookies go on the answer. The new session names the account.
    let session = |expires: i64| {
        let session = json!({
            "access_token": token(&json!(P)), "refresh_token": "r", "expires_at": expires, "token_type": "bearer", "user": { "id": P }
        });
        format!(
            "sb-127-auth-token=base64-{}",
            base64::encode_url(session.to_string().as_bytes())
        )
    };
    let fresh = format!("{}; Path=/", session(4_102_444_800));
    let cleared = "sb-127-auth-token=; Path=/; Max-Age=0".to_owned();
    for (set, who, host_name, actor) in [
        (&fresh, json!(P), "eno.vn", Some(P)),
        (&cleared, Value::Null, "eno.vn", None),
        (&fresh, json!(P), "gmbr.eno.vn", None),
    ] {
        let (next, asked) = server(
            &format!("Set-Cookie: {set}\r\n"),
            &json!({ "userId": who }).to_string(),
        );
        let site = cx(&url, Some("production"), &auth, &next);
        let mut request = usual.request();
        let cookies = format!("{}; {}", session(1000), cookie("101", NOW / 1000 - 2));
        request
            .headers_mut()
            .insert(header::COOKIE, cookies.parse().unwrap());
        request
            .headers_mut()
            .insert(header::HOST, host_name.parse().unwrap());
        // A new server: its settings are read anew.
        let answer = post(
            site,
            Arc::default(),
            ClientIp(IP.into()),
            request,
            move || now,
        )
        .await;
        let apex = host_name == "eno.vn";
        let expected: Vec<String> = apex.then(|| set.clone()).into_iter().collect();
        assert_eq!(nothing_to_see(answer).await, expected);
        assert_eq!(asked.lock().unwrap().len(), usize::from(apex));
        count += 1;
        let rows = rows(&mut admin).await;
        assert_eq!(rows.len(), count);
        assert_eq!(rows[count - 1].2.as_deref(), actor);
    }
    assert_eq!(log.take(), Vec::<String>::new());

    // The chain as it stands: each row names the one before, and its hash is that of what it says.
    let mut previous = None;
    for (id, _, actor, _, _, _, subject, detail, _, before, hash, at) in rows(&mut admin).await {
        assert_eq!(before, previous, "{id}");
        let detail = serde_json::from_str(&detail).unwrap();
        let entry = entry(actor.as_deref(), &subject, &detail).row();
        assert_eq!(
            compute_row_hash(before.as_deref(), &entry, at),
            hash,
            "{id}"
        );
        previous = Some(hash);
    }
}
