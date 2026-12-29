//! `oracle/route.ts`: the answers of TypeScript and what it left in the database. The admin check is another unit's and was mocked there;
//! here a stand-in auth server knows each person by the token.

use std::{
    fmt::Write as _,
    sync::atomic::{AtomicUsize, Ordering},
};

use axum::{
    body::{Body, to_bytes},
    http::HeaderMap,
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{
    DbConfig, RoleCheck,
    sqlx::{Connection, Executor, PgConnection},
};
use eno_fetch::Fetch;
use js_compat::{json, text::utf16_len};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use tower::ServiceExt;

use super::*;

const CASES: [&str; 2] = [
    include_str!("../../tests/fixtures/area-admin-calls-1-a.jsonl"),
    include_str!("../../tests/fixtures/area-admin-calls-1-b.jsonl"),
];
const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";

#[derive(Deserialize)]
struct Head {
    seed: Vec<String>,
    dump: String,
    /// What the cases name by number.
    sql: Vec<String>,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    method: String,
    admin: Option<bool>,
    /// The relay of Cloudflare has its keys.
    #[serde(default)]
    relay: bool,
    pre: Vec<usize>,
    #[serde(default)]
    post: Vec<usize>,
    /// One character for each byte; see [`filled`].
    #[serde(default)]
    body: String,
    /// The code Rust answers with 400 where TypeScript fails (decision 27).
    differs: Option<String>,
    status: u16,
    text: String,
    left: String,
    /// The ended calls TypeScript cleared up after, in their order.
    told: String,
}

fn cases(text: &str) -> (Head, Vec<Case>) {
    let mut lines = text.lines();
    let head = serde_json::from_str(lines.next().unwrap()).unwrap();
    let cases = lines.map(|line| serde_json::from_str(line).unwrap());
    (head, cases.collect())
}

/// `{{a*N}}` is N times that letter, `{{emails N}}` stands for N addresses of 254 characters, `{{same N}}` for N times one.
fn filled(body: &str) -> Vec<u8> {
    let mut parts = body.split("{{");
    let mut full = parts.next().unwrap().to_owned();
    for part in parts {
        let (what, rest) = part.split_once("}}").unwrap();
        if let Some(n) = what.strip_prefix("a*") {
            full.push_str(&"a".repeat(n.parse().unwrap()));
        } else if let Some(n) = what.strip_prefix("same ") {
            full.push_str(&vec![r#""a@x.com""#; n.parse().unwrap()].join(","));
        } else {
            let n: usize = what.strip_prefix("emails ").unwrap().parse().unwrap();
            let emails: Vec<_> = (0..n)
                .map(|i| format!("\"{i:03}{}@x.co.vn\"", "a".repeat(243)))
                .collect();
            full.push_str(&emails.join(","));
        }
        full.push_str(rest);
    }
    full.chars().map(|c| u8::try_from(c).unwrap()).collect()
}

fn short(text: String) -> String {
    if utf16_len(&text) <= 700 {
        return text;
    }
    let mut hash = "sha256 ".to_owned();
    for byte in Sha256::digest(&text) {
        write!(hash, "{byte:02x}").unwrap();
    }
    hash
}

/// The time of this moment is `NOW` in the recording.
fn without_now(text: &str) -> String {
    let mut out = text.to_owned();
    for name in ["updatedAt", "sweptAt"] {
        let start = format!("\"{name}\":\"");
        let Some(at) = out.find(&start).map(|at| at + start.len()) else {
            continue;
        };
        let end = at + out[at..].find('"').unwrap();
        let format = &time::format_description::well_known::Rfc3339;
        let time = OffsetDateTime::parse(&out[at..end], format).unwrap();
        if (OffsetDateTime::now_utc() - time).whole_seconds() < 400 {
            out.replace_range(at..end, "NOW");
        }
    }
    out
}

/// An auth server for which the token is the person: the address before `@ENO.vn`.
async fn auth_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut got = Vec::new();
            while !got.ends_with(b"\r\n\r\n") {
                got.push(stream.read_u8().await.unwrap());
            }
            let got = String::from_utf8_lossy(&got);
            let mut lines = got.lines();
            let who = lines.find_map(|line| line.strip_prefix("authorization: Bearer "));
            let body = format!(
                r#"{{"id":"00000000-0000-4000-8000-000000000001","email":"{}@ENO.vn"}}"#,
                who.unwrap()
            );
            let answer = format!(
                "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(answer.as_bytes()).await.unwrap();
        }
    });
    base
}

fn cx(database: &str, auth: &str, relay: bool) -> Cx {
    let settings = [
        ("NEXT_PUBLIC_SUPABASE_URL", auth),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
        ("ADMIN_EMAILS", "Boss@eno.vn"),
        ("CF_TURN_KEY_ID", "k"),
        ("CF_TURN_KEY_API_TOKEN", if relay { "t" } else { "" }),
    ];
    let settings = settings.map(|(name, value)| (name.to_owned(), value.to_owned()));
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

fn cookie(token: &str) -> String {
    let at = OffsetDateTime::now_utc().unix_timestamp() + 3600;
    format!(
        r#"sb-127-auth-token={{"access_token":"{token}","refresh_token":"r","expires_at":{at}}}"#
    )
}

async fn send(
    routes: &Router,
    method: &str,
    (name, value): (&str, String),
    body: Vec<u8>,
) -> (u16, HeaderMap, String) {
    let request = Request::builder()
        .method(method)
        .uri(PATH)
        .header(name, value)
        .body(Body::from(body))
        .unwrap();
    let answer = routes.clone().oneshot(request).await.unwrap();
    let (status, headers) = (answer.status().as_u16(), answer.headers().clone());
    let body = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
    (status, headers, String::from_utf8(body.to_vec()).unwrap())
}

async fn ask(routes: &Router, case: &Case) -> (u16, String) {
    let who = if case.admin == Some(false) {
        "member"
    } else {
        "boss"
    };
    let who = ("cookie", cookie(who));
    let (status, headers, text) = send(routes, &case.method, who, filled(&case.body)).await;
    let kind = "application/json;charset=utf-8";
    assert_eq!(headers["content-type"], kind, "{}", case.name);
    assert!(!headers.contains_key("cache-control"), "{}", case.name);
    (status, short(without_now(&text)))
}

const FAILED: &str = r#"{"error":"internal_error"}"#;

/// Everything that is decided before the database, and a 500 or 503 where it is needed.
#[tokio::test]
async fn refusals_as_typescript_without_a_database() {
    let routes = routes().with_state(cx(NOWHERE, &auth_server().await, false));
    let (mut refused, mut failed) = (0, 0);
    for case in CASES.into_iter().flat_map(|text| cases(text).1) {
        let (status, text) = ask(&routes, &case).await;
        if matches!(case.status, 400 | 403 | 413) {
            assert_eq!((status, &text), (case.status, &case.text), "{}", case.name);
            refused += 1;
        } else {
            // "off" with another field stops at the switch that cannot be read.
            let expected = [(500, FAILED), (503, r#"{"error":"not_configured"}"#)];
            assert!(expected.contains(&(status, &text)), "{} {text}", case.name);
            failed += 1;
        }
    }
    assert!(refused > 60 && failed > 100, "{refused} {failed}");
}

#[tokio::test]
async fn the_methods_and_the_people() {
    let routes = routes().with_state(cx(NOWHERE, &auth_server().await, false));
    let boss = || ("cookie", cookie("boss"));
    let (status, headers, text) = send(&routes, "OPTIONS", boss(), vec![]).await;
    assert_eq!((status, &*text), (204, ""));
    assert_eq!(headers["allow"], "GET, HEAD, OPTIONS, PUT");
    for method in ["POST", "PATCH", "DELETE"] {
        let (status, _, text) = send(&routes, method, boss(), vec![]).await;
        assert_eq!((status, &*text), (405, ""), "{method}");
    }
    // A token in a header opens nothing here, and nobody is asked for a body first.
    let token = || ("authorization", "Bearer boss".to_owned());
    for method in ["GET", "PUT"] {
        let (status, _, text) = send(&routes, method, token(), b"{".to_vec()).await;
        assert_eq!((status, &*text), (403, r#"{"error":"Forbidden"}"#));
    }
    let (status, ..) = send(&routes, "HEAD", boss(), vec![]).await;
    assert_eq!(status, 500);
}

fn read(body: &str) -> Option<Asked> {
    Asked::read(&json::parse(body).unwrap())
}

#[test]
fn only_off_alone_is_the_kill_switch() {
    assert!(read(r#"{"mode":"off"}"#).unwrap().only_off());
    for more in [
        r#""cohortEmails":[]"#,
        r#""video":true"#,
        r#""relay":"eno""#,
    ] {
        let asked = read(&format!(r#"{{"mode":"off",{more}}}"#)).unwrap();
        assert!(!asked.only_off(), "{more}");
    }
    assert!(!read(r#"{"mode":"staff"}"#).unwrap().only_off());
}

#[tokio::test]
async fn clears_up_after_all_and_a_few_at_a_time() {
    let db = cx(NOWHERE, "http://127.0.0.1:9", false).db;
    let counts: Arc<[AtomicUsize; 3]> = Arc::default();
    let seen = counts.clone();
    clear_up(&db, (0..30).collect(), move |_: i32| {
        let seen = seen.clone();
        async move {
            let now = seen[0].fetch_add(1, Ordering::SeqCst) + 1;
            seen[1].fetch_max(now, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(2)).await;
            seen[0].fetch_sub(1, Ordering::SeqCst);
            seen[2].fetch_add(1, Ordering::SeqCst);
        }
    });
    assert!(db.shutdown(Duration::from_secs(10)).await);
    assert_eq!(counts[1].load(Ordering::SeqCst), LANES);
    assert_eq!(counts[2].load(Ordering::SeqCst), 30);
}

async fn run(admin: &mut PgConnection, statements: impl IntoIterator<Item = &String>) {
    for sql in statements {
        admin
            .execute(sqlx::AssertSqlSafe(sql.clone()))
            .await
            .unwrap();
    }
}

fn database() -> String {
    let url = std::env::var("ENO_CALLS_ADMIN_TEST_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    url
}

/// `ENO_CALLS_ADMIN_CASES`: another recording, as the long one of `oracle/full`.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_rows_as_typescript() {
    let url = database();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let auth = auth_server().await;
    let all = match std::env::var("ENO_CALLS_ADMIN_CASES") {
        Ok(path) => vec![std::fs::read_to_string(path).unwrap()],
        Err(_) => CASES.map(str::to_owned).to_vec(),
    };
    let with_and_without = [false, true].map(|relay| cx(&url, &auth, relay));
    leaving_stops_nothing(&mut admin, &cx(&url, &auth, false)).await;
    for text in &all {
        as_recorded(&mut admin, &with_and_without, text).await;
    }
}

async fn as_recorded(admin: &mut PgConnection, with_and_without: &[Cx; 2], text: &str) {
    let (head, cases) = cases(text);
    let named = |numbers: &[usize]| numbers.iter().map(|at| &head.sql[*at]).collect::<Vec<_>>();
    for case in &cases {
        let (pre, post) = (named(&case.pre), named(&case.post));
        let cx = &with_and_without[usize::from(case.relay)];
        let routes = routes().with_state(cx.clone());
        run(admin, &head.seed).await;
        run(admin, pre.clone()).await;
        let (status, text) = ask(&routes, case).await;
        run(admin, post.clone()).await;
        let name = &case.name;
        match &case.differs {
            Some(code) => {
                assert_eq!(
                    (status, text),
                    (400, format!(r#"{{"error":"{code}"}}"#)),
                    "{name}"
                );
            }
            None => {
                // Half an emoji is U+FFFD from the start here (decision 21).
                let expected = case.text.replace(r"\ud800", "\u{fffd}");
                assert_eq!((status, text), (case.status, expected), "{name}");
            }
        }
        let left: String = sqlx::query_scalar(sqlx::AssertSqlSafe(head.dump.clone()))
            .fetch_one(&mut *admin)
            .await
            .unwrap();
        assert_eq!(left, case.left, "{name}");
        // The list of those to clear up after, which the route hands on.
        if !case.told.is_empty() {
            run(admin, &head.seed).await;
            run(admin, pre.clone()).await;
            let (ended, swept) = end_every_call(cx).await;
            run(admin, post.clone()).await;
            swept.unwrap();
            let told = ended.iter().map(|Ended { call, reason }| {
                let row = &call.row;
                let login = row.caller_relay_user.as_deref().unwrap_or("null");
                format!(
                    "{} {} {login} {}",
                    row.id,
                    row.state.as_str(),
                    reason.as_str()
                )
            });
            let told: Vec<_> = told.collect();
            assert_eq!(short(told.join("\n")), case.told, "{name}");
        }
    }
}

/// An admin who switches the calls off and is gone at once: every call still ends, and each gets its line in the thread.
async fn leaving_stops_nothing(admin: &mut PgConnection, cx: &Cx) {
    let clean = r#"TRUNCATE public.call_config, public.call_session, public.call_lock, realtime.messages;
        DELETE FROM public."Message" WHERE "conversationId" = 'admin-calls';
        DELETE FROM public."Conversation" WHERE id = 'admin-calls'; DELETE FROM public."Listing" WHERE id = 'admin-calls';
        DELETE FROM public."Category" WHERE id = 'admin-calls'; DELETE FROM public."Seller" WHERE id = 'admin-calls';"#;
    let world = r#"INSERT INTO public."Profile" (id, "unsubscribeToken", "updatedAt")
          SELECT ('00000000-0000-4000-8000-00000000009' || n)::uuid, 'admin-calls-9' || n, now() FROM generate_series(1, 2) n ON CONFLICT DO NOTHING;
        INSERT INTO public."Seller" (id, name, "ownerId") VALUES ('admin-calls', 'Shop', '00000000-0000-4000-8000-000000000092');
        INSERT INTO public."Category" (id, name, "nameVi", slug, icon, color) VALUES ('admin-calls', 'C', 'C', 'admin-calls', 'i', 'c');
        INSERT INTO public."Listing" (id, title, description, price, location, city, images, "categoryId", "listingType", "sellerId", "updatedAt")
          VALUES ('admin-calls', 'T', 'D', 1, 'L', 'C', '[]', 'admin-calls', 'sell', 'admin-calls', now());
        INSERT INTO public."Conversation" (id, "listingId", "buyerProfileId", "sellerId", "sellerProfileId", "lastMessageAt")
          VALUES ('admin-calls', 'admin-calls', '00000000-0000-4000-8000-000000000091', 'admin-calls', '00000000-0000-4000-8000-000000000092', now());
        INSERT INTO public.call_session (id, conversation_id, caller_id, callee_id, caller_hash, callee_hash, media, state, protocol_version, edition,
            relay_provider, caller_tab, caller_commit, accepted_at, connected_at)
          SELECT gen_random_uuid(), 'admin-calls', '00000000-0000-4000-8000-000000000091', '00000000-0000-4000-8000-000000000092', repeat('0', 64),
            repeat('0', 64), 'audio', 'connected', 2, 'marketplace', 'cloudflare', 'tab', repeat('0', 64), now(), now() FROM generate_series(1, 40)"#;
    run(admin, [clean.to_owned(), world.to_owned()].iter()).await;
    let routes = routes().with_state(cx.clone());
    let asked = tokio::spawn(async move {
        let boss = ("cookie", cookie("boss"));
        send(&routes, "PUT", boss, br#"{"mode":"off"}"#.to_vec()).await
    });
    let switched = "SELECT count(*) FROM public.call_config WHERE mode = 'off'";
    while sqlx::query_scalar::<_, i64>(switched)
        .fetch_one(&mut *admin)
        .await
        .unwrap()
        == 0
    {
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    asked.abort();
    assert!(asked.await.unwrap_err().is_cancelled(), "answered too soon");
    assert!(cx.db.shutdown(Duration::from_secs(120)).await);
    let left: (i64, i64) = sqlx::query_as(
        r#"SELECT (SELECT count(*) FROM public.call_session WHERE end_reason = 'kill_switch'),
                (SELECT count(*) FROM public."Message" WHERE "conversationId" = 'admin-calls')"#,
    )
    .fetch_one(&mut *admin)
    .await
    .unwrap();
    assert_eq!(left, (40, 40));
    run(admin, [&clean.to_owned()]).await;
}
