//! Expected values from `oracle/post.ts` and `oracle/get.ts`: the TypeScript route with the real Prisma client on the same rows.
//! `UNSUBSCRIBE_DB` is `W/bin/fleetdb area-unsubscribe-1`, `UNSUBSCRIBE_LOGIN` what `oracle/grants.sh` prints.
//! `UNSUBSCRIBE_FULL=<file>` takes the full recording of `POST`, `UNSUBSCRIBE_GET_FULL=<file>` that of `GET`.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::time::Duration;

use axum::{
    body::{Body, Bytes, to_bytes},
    handler::Handler,
    http::{HeaderMap, Method},
    routing::any_service,
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck, sqlx::Connection};
use eno_fetch::Fetch;
use sqlx::{AssertSqlSafe, PgConnection};

use super::*;

const POST: &str = include_str!("../../tests/fixtures/area-unsubscribe-1-post.jsonl");
const GET: &str = include_str!("../../tests/fixtures/area-unsubscribe-1-get.jsonl");
const NOWHERE: &str = "postgresql://nobody@127.0.0.1:1/none";
const P: &str = "00000000-0000-4000-8000-00000000abcd";
const SECRET: (&str, &str) = ("CRON_SECRET", "cron-secret");

/// The tests with a database share it.
static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn cx(database: &str, settings: &[(&str, &str)]) -> Cx {
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    let settings = settings
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()));
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"b".repeat(40)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

async fn ask(cx: &Cx, method: Method, query: &str, body: Body) -> (u16, HeaderMap, String) {
    ask_with(cx, method, query, body, None).await
}

async fn ask_with(
    cx: &Cx,
    method: Method,
    query: &str,
    body: Body,
    length: Option<&str>,
) -> (u16, HeaderMap, String) {
    let mut request = Request::builder()
        .method(method)
        .uri(format!("{PATH}{query}"));
    if let Some(length) = length {
        request = request.header(header::CONTENT_LENGTH, length);
    }
    let service = any_service(routes().with_state(cx.clone()));
    let answer = Handler::call(service, request.body(body).unwrap(), ()).await;
    let (mut head, body) = answer.into_parts();
    // The router's, not the handler's.
    head.headers.remove(header::CONTENT_LENGTH);
    let body = to_bytes(body, 10_000).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    (head.status.as_u16(), head.headers, body)
}

fn token(id: &str) -> String {
    let key = UnsubscribeKey::from_env(|name| (name == SECRET.0).then_some(SECRET.1)).unwrap();
    key.mint(id).unwrap()
}

/// `{x}` stands for the signed token of `x`: no file holds one.
fn signed(query: &str) -> String {
    let mut parts = query.split(['{', '}']);
    let mut whole = parts.next().unwrap().to_owned();
    while let (Some(id), Some(after)) = (parts.next(), parts.next()) {
        let id = js_compat::url::decode_component(id).unwrap();
        whole = whole + &encode_component(&token(&id)) + after;
    }
    whole
}

fn body(given: &Value) -> Body {
    if let Some(size) = given["pad"].as_u64() {
        let pad = "a".repeat(usize::try_from(size).unwrap() - 23);
        return Body::from(format!(r#"{{"optIn":true,"pad":"{pad}"}}"#));
    }
    given
        .as_str()
        .map_or_else(Body::empty, |text| Body::from(text.to_owned()))
}

/// The first line, and the cases: `[seed, query, body, content-length, status, answer, state]`.
fn recording() -> (Value, Vec<Value>) {
    let text = std::env::var("UNSUBSCRIBE_FULL").map_or_else(
        |_| POST.to_owned(),
        |file| std::fs::read_to_string(file).unwrap(),
    );
    let mut lines = text.lines().map(|line| serde_json::from_str(line).unwrap());
    (lines.next().unwrap(), lines.collect())
}

async fn compare(cx: &Cx, case: &Value) {
    let query = signed(&format!("?{}", case[1].as_str().unwrap()));
    let (status, headers, text) =
        ask_with(cx, Method::POST, &query, body(&case[2]), case[3].as_str()).await;
    assert_eq!(json!([status, text]), json!([case[4], case[5]]), "{case}");
    let kind = headers
        .get(header::CONTENT_TYPE)
        .map(|v| v.to_str().unwrap());
    let json = (!text.is_empty()).then_some("application/json;charset=utf-8");
    assert_eq!(kind, json, "{case}");
}

/// The database is asked for nothing in these: it is not there.
#[tokio::test]
async fn what_is_refused_is_refused_before_the_database() {
    let cx = cx(NOWHERE, &[SECRET]);
    let mut compared = 0;
    for case in recording().1 {
        let query = Query::parse(&format!("?{}", case[1].as_str().unwrap()));
        let status = case[4].as_u64().unwrap();
        if matches!(status, 400 | 413) || (status == 404 && List::of(&query) != List::Digest) {
            compare(&cx, &case).await;
            compared += 1;
        }
    }
    assert!(compared >= 60, "{compared}");
}

#[tokio::test]
async fn a_get_leads_to_the_page_and_changes_nothing() {
    let text = std::env::var("UNSUBSCRIBE_GET_FULL").map_or_else(
        |_| GET.to_owned(),
        |file| std::fs::read_to_string(file).unwrap(),
    );
    let mut compared = 0;
    for line in text.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let cx = cx(
            NOWHERE,
            &[("NEXT_PUBLIC_APP_URL", case[0].as_str().unwrap())],
        );
        let query = case[1].as_str().map(|query| format!("?{query}"));
        let query = query.unwrap_or_default();
        for method in [Method::GET, Method::HEAD] {
            let (status, headers, body) = ask(&cx, method, &query, Body::empty()).await;
            assert_eq!(body, "", "{line}");
            if case[2] == "throws" {
                assert_eq!((status, headers.len()), (500, 0), "{line}");
                continue;
            }
            assert_eq!(json!(status), case[2], "{line}");
            let headers: Vec<_> = headers
                .iter()
                .map(|(k, v)| [k.as_str(), v.to_str().unwrap()])
                .collect();
            assert_eq!(json!(headers), case[3], "{line}");
        }
        compared += 1;
    }
    assert!(compared >= 300, "{compared}");
}

#[tokio::test]
async fn the_methods_are_those_of_next() {
    let cx = cx(NOWHERE, &[]);
    for (method, status) in [
        (Method::OPTIONS, 204),
        (Method::PUT, 405),
        (Method::PATCH, 405),
        (Method::DELETE, 405),
        (Method::POST, 400),
    ] {
        let (got, headers, _) = ask(&cx, method.clone(), "", Body::empty()).await;
        assert_eq!(got, status, "{method}");
        if method == Method::OPTIONS {
            assert_eq!(headers[header::ALLOW], "GET, HEAD, OPTIONS, POST");
        }
    }
}

/// ⚠️ Not as in TypeScript, on purpose: a body that only JavaScript reads, or that was cut off, is no wish to unsubscribe.
#[tokio::test]
async fn a_body_that_was_not_read_to_its_end_switches_nothing() {
    let cx = cx(NOWHERE, &[SECRET]);
    let query = format!("?token={}", token(P));
    let refused = (400, r#"{"error":"bad_request"}"#.to_owned());
    let cut = futures_util::stream::iter([
        Ok(Bytes::from_static(br#"{"optIn":tr"#)),
        Err(std::io::Error::other("gone")),
    ]);
    for body in [
        Body::from(r#"{"optIn":true,"x":1e400}"#),
        Body::from(format!("{}{}", "[".repeat(200), "]".repeat(200))),
        Body::from_stream(cut),
    ] {
        let (status, _, text) = ask(&cx, Method::POST, &query, body).await;
        assert_eq!((status, text), refused);
    }
}

#[tokio::test]
async fn without_a_secret_no_signature_counts_and_a_lost_database_is_a_bare_500() {
    let query = format!("?token={}&list=messages", token(P));
    let none = cx(NOWHERE, &[]);
    let (status, _, text) = ask(&none, Method::POST, &query, Body::empty()).await;
    assert_eq!(
        (status, text.as_str()),
        (404, r#"{"error":"invalid_token"}"#)
    );
    let lost = cx(NOWHERE, &[SECRET]);
    let (status, headers, text) = ask(&lost, Method::POST, &query, Body::empty()).await;
    assert_eq!((status, headers.len(), text.as_str()), (500, 0, ""));
}

fn database() -> String {
    let url = std::env::var("UNSUBSCRIBE_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    url
}

/// Who the routes log in as: the role with only the grants of these routes, if `oracle/grants.sh` made one.
fn login(url: &str) -> String {
    std::env::var("UNSUBSCRIBE_LOGIN").unwrap_or_else(|_| url.to_owned())
}

/// What the recording needs besides the tables. Its trigger counts with rights of its own: the role has none on the counter.
async fn set_up(admin: &mut PgConnection, head: &Value) {
    run(admin, &head["setup"]).await;
    let own = json!(["ALTER FUNCTION unsub_miss() SECURITY DEFINER"]);
    run(admin, &own).await;
}

async fn run(admin: &mut PgConnection, sql: &Value) {
    for sql in sql.as_array().unwrap() {
        let sql = AssertSqlSafe(sql.as_str().unwrap().to_owned());
        sqlx::raw_sql(sql).execute(&mut *admin).await.unwrap();
    }
}

/// The cases on equal rows: the answer, and all three tables and the number of tried updates afterwards.
async fn on_equal_rows(withdrawals: bool) -> usize {
    let url = database();
    let _one = ONE_AT_A_TIME.lock().await;
    let cx = cx(&login(&url), &[SECRET]);
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let (head, cases) = recording();
    set_up(&mut admin, &head).await;
    let state = head["state"].as_str().unwrap();
    let mut compared = 0;
    for case in cases {
        let expected = &head["states"][usize::try_from(case[6].as_u64().unwrap()).unwrap()];
        // The updates of a TeacherProfile that were tried.
        if (expected[3] != 0) != withdrawals {
            continue;
        }
        run(&mut admin, &head["empty"]).await;
        run(&mut admin, &head["seeds"][case[0].as_str().unwrap()]).await;
        compare(&cx, &case).await;
        let left: Value = sqlx::query_scalar(AssertSqlSafe(state.to_owned()))
            .fetch_one(&mut admin)
            .await
            .unwrap();
        assert_eq!(left, *expected, "{case}");
        compared += 1;
    }
    compared
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_switches_as_typescript() {
    let compared = on_equal_rows(false).await;
    assert!(compared >= 200, "{compared}");
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn one_time_for_the_whole_row_of_the_message_switch() {
    let url = database();
    let _one = ONE_AT_A_TIME.lock().await;
    let cx = cx(&login(&url), &[SECRET]);
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let head = recording().0;
    set_up(&mut admin, &head).await;
    let query = format!("?token={}&list=messages", token(P));
    for seed in ["none", "emailed"] {
        run(&mut admin, &head["empty"]).await;
        run(&mut admin, &head["seeds"][seed]).await;
        let before = DbTime::now();
        let (status, ..) = ask(&cx, Method::POST, &query, Body::empty()).await;
        assert_eq!(status, 200);
        let (off, updated): (Option<DbTime>, DbTime) = sqlx::query_as(
            r#"SELECT "optedOutAt", "updatedAt" FROM "TeacherMessageEmailState" WHERE "profileId" = $1::text::uuid"#,
        )
        .bind(P)
        .fetch_one(&mut admin)
        .await
        .unwrap();
        assert_eq!(off, Some(updated));
        assert!(updated >= before && updated <= DbTime::now());
    }
}

#[tokio::test]
#[ignore = "needs shared:lib/teachers#9 and a throwaway database"]
async fn a_withdrawal_as_typescript() {
    let compared = on_equal_rows(true).await;
    assert!(compared >= 15, "{compared}");
}

/// A save of the profile holds the row with a new grant when the link is clicked: the withdrawal waits, and keeps the new grant.
#[tokio::test]
#[ignore = "needs shared:lib/teachers#9 and a throwaway database"]
async fn a_withdrawal_never_writes_old_evidence_over_a_save() {
    let url = database();
    let _one = ONE_AT_A_TIME.lock().await;
    let cx = cx(&login(&url), &[SECRET]);
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let head = recording().0;
    set_up(&mut admin, &head).await;
    run(&mut admin, &head["empty"]).await;
    run(&mut admin, &head["seeds"]["on"]).await;
    let mut other = PgConnection::connect(&url).await.unwrap();
    let mut save = other.begin().await.unwrap();
    sqlx::query(r#"UPDATE "TeacherProfile" SET "matchEmailNoticeVersion" = 'v-new', "matchEmailOptInAt" = '2024-01-01' WHERE id = 'tp'"#)
        .execute(&mut *save)
        .await
        .unwrap();
    let query = format!("?token={}&list=teacher-matches", token(P));
    let click = ask(&cx, Method::POST, &query, Body::empty());
    let commit = async {
        tokio::time::sleep(Duration::from_millis(700)).await;
        save.commit().await.unwrap();
    };
    let ((status, _, text), ()) = tokio::join!(click, commit);
    assert_eq!(
        (status, text.as_str()),
        (200, r#"{"ok":true,"optIn":false}"#)
    );
    let state = AssertSqlSafe(head["state"].as_str().unwrap().to_owned());
    let left: Value = sqlx::query_scalar(state)
        .fetch_one(&mut admin)
        .await
        .unwrap();
    assert_eq!(
        left[1][0],
        json!([
            "tp",
            false,
            "2024-01-01 00:00:00.000",
            "v-new",
            "now",
            "now"
        ])
    );
}
