//! The steps of a sign-in that make no session, on real tables, with the service's own login and exactly the rights of
//! `scripts/db-gate/grants.toml`: a hand-off through the whole server, a carried form, and what the login may not do. The rows that Next writes
//! are written here as Next writes them.

mod common;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::Request,
};
use eno_db::{Db, DbConfig, RoleCheck};
use futures_util::future::join_all;
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Executor};
use tower::ServiceExt;

const SECRET: &str = "ssssssssssssssssssssssssssssssssssssssssssS";

fn server() -> Router {
    let env = |name: &str| match name {
        "EDGE_SECRET" => Some("edge".to_owned()),
        "NEXT_PUBLIC_APP_REVIEW_GATES" => Some(String::new()),
        "NEXT_PUBLIC_APP_URL" => Some("https://eno.vn".to_owned()),
        "NEXT_PUBLIC_SUPABASE_URL" => Some("https://sb.eno.vn".to_owned()),
        "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY" => Some("key".to_owned()),
        "ENO_RS_FAKE_SERVICES" => Some("http://127.0.0.1:1".to_owned()),
        "ENO_RS_SIGN_IN_HELPERS" => Some("on".to_owned()),
        "ENO_RS_HANDOFF_PAIR_KEY" => Some("7a".repeat(32)),
        name => std::env::var(name).ok(),
    };
    let guard = eno_guard::Guard::new(eno_server::settings(env).expect("settings"));
    let db = Db::open(&DbConfig::new(&common::url("eno_rust")).expect("url")).expect("db");
    let pilot = eno_server::pilot(env).expect("pilot");
    eno_server::app(guard.expect("guard"), pilot, Some(db)).expect("app")
}

/// Status, the names of the cookies set, and the body.
async fn post(server: &Router, path: &str, cookie: &str, body: Value) -> (u16, String, Value) {
    let request = Request::post(path)
        .header("host", "eno.vn")
        .header("x-eno-edge", "edge")
        .header("cf-connecting-ip", "203.0.113.41")
        .header("origin", "https://eno.vn")
        .header("content-type", "application/json")
        .header("cookie", cookie);
    let request = request.body(Body::from(body.to_string())).expect("request");
    let answer = server.clone().oneshot(request).await.expect("answer");
    let (parts, body) = answer.into_parts();
    let cookies = parts.headers.get_all("set-cookie").iter();
    let cookies: Vec<_> = cookies
        .filter_map(|cookie| cookie.to_str().ok()?.split(';').next())
        .collect();
    let body = to_bytes(body, 65536).await.expect("body");
    let body = serde_json::from_slice(&body).unwrap_or(Value::Null);
    (parts.status.as_u16(), cookies.join(";"), body)
}

async fn run(sql: &str) {
    let done = common::owner()
        .await
        .execute(AssertSqlSafe(sql.to_owned()))
        .await;
    done.unwrap_or_else(|error| panic!("{error}: {sql}"));
}

async fn text(sql: &str) -> Option<String> {
    let mut owner = common::owner().await;
    let found = sqlx::query_scalar(AssertSqlSafe(sql.to_owned()));
    let found: Option<Option<String>> = found.fetch_optional(&mut owner).await.expect(sql);
    found.flatten()
}

fn hash(text: &str) -> String {
    format!("encode(sha256('{text}'), 'hex')")
}

/// `parkCode()` of src/lib/auth/handoff.ts, which /auth/callback of Next calls.
async fn park(nonce: &str, code: &str) {
    run(&format!(
        "UPDATE auth_handoff SET code = '{code}', state = 'awaiting_consent', expires_at = now() + interval '15 minutes', browser_hash = {}
         WHERE nonce_hash = {} AND state = 'pending' AND expires_at > now()",
        hash(&format!("br:{SECRET}")),
        hash(nonce)
    ))
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_hand_off_that_next_parks_ends_here() {
    let server = server();
    let nonce = format!("db-test-{}", "n".repeat(35));
    let row = format!("nonce_hash = {}", hash(&nonce));
    run(&format!("DELETE FROM auth_handoff WHERE {row}")).await;
    let short = text(&format!("SELECT left({}, 12)", hash(&nonce)))
        .await
        .expect("hash");
    let app = format!("eno_handoff={nonce}");
    let browser = format!("eno_handoff_br_{short}={SECRET}");
    let url = format!(
        "https://sb.eno.vn/auth/v1/authorize?provider=google&redirect_to=https%3A%2F%2Feno.vn%2Fauth%2Fcallback%3Fhandoff%3D{nonce}&code_challenge={}&code_challenge_method=s256",
        "C".repeat(43)
    );
    let claim = async || {
        post(&server, "/api/auth/handoff/claim", &app, json!({}))
            .await
            .2["state"]
            .clone()
    };
    let consent = async |cookie: &str| {
        let body = json!({ "nonce": nonce, "agreed": true });
        post(&server, "/api/auth/handoff/consent", cookie, body).await
    };
    let redeem = async |pair: &str| {
        let body = json!({ "pair": pair });
        post(&server, "/api/auth/handoff/redeem", &app, body)
            .await
            .2
    };

    let body = json!({ "nonce": nonce, "authUrl": url });
    let (status, cookies, body) = post(&server, "/api/auth/handoff/open", "", body).await;
    assert_eq!((status, body), (200, json!({ "ok": true })));
    assert_eq!(cookies, app);
    assert_eq!(claim().await, "pending");
    // Nobody has signed in: there is nothing to say yes to, and nothing to redeem.
    assert_eq!(consent(&browser).await.2["reason"], "gone");
    assert_eq!(redeem("ACDEFH").await["reason"], "gone");

    park(&nonce, "google-code").await;
    assert_eq!(claim().await, "awaiting_consent");
    // Another browser knows the nonce, but not the secret of the one that signed in.
    let stranger = format!("eno_handoff_br_{short}={}", "x".repeat(43));
    assert_eq!(consent(&stranger).await.2["reason"], "gone");
    let first = consent(&browser).await.2["pair"].clone();
    let first = first.as_str().expect("a pair").to_owned();
    assert_eq!(claim().await, "awaiting_pair");
    // While a pair is good no second one is made.
    assert_eq!(consent(&browser).await.2["reason"], "gone");

    // Many guesses at once: four are wrong, the fifth and all others find the pair used up, and the right one is of no use then.
    let guesses = join_all((0..9).map(|_| redeem("AAAAAA"))).await;
    let mut said: Vec<&str> = guesses
        .iter()
        .filter_map(|got| got["reason"].as_str())
        .collect();
    said.sort_unstable();
    assert_eq!(said, [["exhausted"; 5].as_slice(), &["wrong"; 4]].concat());
    assert_eq!(redeem(&first).await["reason"], "exhausted");

    // The code is still there for a new pair, and a lost answer can be asked for again.
    let pair = consent(&browser).await.2["pair"].clone();
    let pair = pair.as_str().expect("a pair").to_owned();
    for _ in 0..2 {
        assert_eq!(
            redeem(&pair).await,
            json!({ "ok": true, "code": "google-code" })
        );
    }
    run(&format!(
        "UPDATE auth_handoff SET pair_expires = now() - interval '1 second' WHERE {row}"
    ))
    .await;
    assert_eq!(redeem(&pair).await["reason"], "expired");
    let no = json!({ "nonce": nonce, "agreed": false });
    let said = post(&server, "/api/auth/handoff/consent", &browser, no).await;
    assert_eq!(said.2, json!({ "ok": true, "voided": true }));
    assert_eq!(claim().await, "void");
    assert_eq!(redeem(&pair).await["reason"], "gone");
    let kept = text(&format!("SELECT code FROM auth_handoff WHERE {row}")).await;
    assert_eq!(kept, None);
    run(&format!("DELETE FROM auth_handoff WHERE {row}")).await;
}

#[tokio::test]
async fn a_carried_form_is_blanked_and_nothing_else_is() {
    let db = service().await;
    let token = "c".repeat(64);
    run(&format!(
        "INSERT INTO kv_store (key, value, expires_at) VALUES ('carry:{token}', '\"answers\"', now() + interval '1 hour'),
           ('db-test:{token}', '\"stays\"', now() + interval '1 hour') ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value"
    ))
    .await;
    for named in [&*token, &format!("db-test:{token}"), "nobody"] {
        let drop = sqlx::query("SELECT carry_drop($1)").bind(named);
        drop.execute(db.one_write()).await.expect("drop");
    }
    let left = format!(
        "SELECT string_agg(value::text, ',' ORDER BY key) FROM kv_store WHERE key IN ('carry:{token}', 'db-test:{token}', 'carry:nobody')"
    );
    assert_eq!(text(&left).await.as_deref(), Some("false,\"stays\""));
    run(&format!(
        "DELETE FROM kv_store WHERE key IN ('carry:{token}', 'db-test:{token}')"
    ))
    .await;
}

async fn service() -> Db {
    common::connect_as("eno_rust", RoleCheck::LeastPrivilege)
        .await
        .expect("the service's login")
}

/// `/auth/escape` sends the browser where the row says, so a row can name the site's own auth server alone, whoever calls.
#[tokio::test]
async fn a_hand_off_leads_to_the_auth_server_only() {
    let db = service().await;
    let nonce = "db-test-elsewhere";
    let open = async |url: Option<&str>| {
        let open = sqlx::query("SELECT handoff_open($1, $2)").bind(nonce);
        open.bind(url).execute(db.one_write()).await
    };
    for url in [
        None,
        Some(""),
        Some("https://sb.eno.vn"),
        Some("https://sb.eno.vn/auth/v1/authorize"),
        Some("https://sb.eno.vn/auth/v1/authorize-x?provider=google"),
        Some("https://sb.eno.vn.example.test/auth/v1/authorize?provider=google"),
        Some("http://sb.eno.vn/auth/v1/authorize?provider=google"),
        Some(" https://sb.eno.vn/auth/v1/authorize?provider=google"),
        Some("javascript:alert(1)//https://sb.eno.vn/auth/v1/authorize?"),
    ] {
        let refused = open(url).await.expect_err("refused").to_string();
        assert!(refused.contains("not an address"), "{url:?}: {refused}");
    }
    let row = format!("FROM auth_handoff WHERE nonce_hash = '{nonce}'");
    let count = format!("SELECT count(*)::text {row}");
    assert_eq!(text(&count).await.as_deref(), Some("0"));
    let ours = "https://sb.eno.vn/auth/v1/authorize?provider=google";
    open(Some(ours)).await.expect("our own");
    assert_eq!(text(&count).await.as_deref(), Some("1"));
    run(&format!("DELETE {row}")).await;
}

/// The tables themselves stay closed.
#[tokio::test]
async fn the_login_reads_and_writes_neither_table() {
    let db = service().await;
    for sql in [
        "SELECT code FROM auth_handoff",
        "UPDATE auth_handoff SET code = 'x'",
        "SELECT value FROM kv_store",
    ] {
        let refused = sqlx::query(sql).execute(db.one_write()).await;
        let refused = refused.expect_err(sql);
        let state = refused.as_database_error().and_then(|error| error.code());
        assert_eq!(state.as_deref(), Some("42501"), "{sql}: {refused}");
    }
}
