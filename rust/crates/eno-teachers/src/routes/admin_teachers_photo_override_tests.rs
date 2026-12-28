//! Against `oracle/db.ts`: the answers and written rows of the TypeScript handler.

use std::{
    io::{Read, Write},
    net::TcpListener,
};

use axum::{
    body::{Body, to_bytes},
    http::Method,
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, DbTime, RoleCheck, sqlx::Connection};
use eno_fetch::Fetch;
use eno_trust::compliance_audit::compute_row_hash;
use sqlx::{AssertSqlSafe, PgConnection};

use super::*;

const CASES: &str = include_str!("../../tests/fixtures/area-admin-teachers-1-db.jsonl");
const PROFILE: &str = "11111111-2222-4333-8444-555555555555";
const PHOTO: &str = "1791898094623-rh7bov.webp";
const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";

fn lines() -> impl Iterator<Item = Value> {
    CASES
        .lines()
        .map(|line| js_compat::json::parse(line).unwrap())
}

/// The one difference: TypeScript writes the override, we answer 400 (decision 21).
fn only_javascript_reads(body: &str) -> bool {
    js_compat::json::parse(body).is_err_and(|error| js_compat::json::only_javascript_reads(&error))
}

fn request(body: impl Into<Body>) -> Request {
    let request = Request::builder().method(Method::POST).uri(PATH);
    request.body(body.into()).unwrap()
}

async fn answered(answer: Response) -> (u16, String) {
    let status = answer.status().as_u16();
    let body = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

fn good() -> String {
    json!({ "profileId": PROFILE, "key": PHOTO }).to_string()
}

#[test]
fn the_shapes_are_those_of_typescript() {
    let (mut compared, mut refused) = (0, 0);
    for case in lines().skip(1) {
        if case["admin"].is_null() {
            continue;
        }
        let body = case["body"].as_str().unwrap();
        let ours = parse_input(body.as_bytes());
        if only_javascript_reads(body) {
            assert!(ours.is_none() && case["status"] == 200, "{body}");
            refused += 1;
            continue;
        }
        assert_eq!(ours.is_none(), case["status"] == 400, "{body}");
        let row = &case["rows"][0];
        if let (Some((profile_id, key)), false) = (ours, row.is_null()) {
            assert_eq!(json!(profile_id), row["subjectId"], "{body}");
            assert_eq!(json!({ "key": key }), row["detail"], "{body}");
        }
        compared += 1;
    }
    assert!(compared > 100, "{compared}");
    assert_eq!(refused, 3);
}

#[test]
fn bytes_are_read_as_request_json_reads_them() {
    let mut body = b"\xef\xbb\xbf".to_vec();
    body.extend_from_slice(good().as_bytes());
    assert!(parse_input(&body).is_some());
    // A broken byte in an ignored field does no harm; in the key it fails the shape.
    let mut ignored = good().into_bytes();
    ignored.pop();
    ignored.extend_from_slice(b",\"x\":\"\xff\"}");
    assert!(parse_input(&ignored).is_some());
    let broken = [
        br#"{"profileId":""#.as_slice(),
        PROFILE.as_bytes(),
        b"\",\"key\":\"a\xff\"}",
    ]
    .concat();
    assert!(parse_input(&broken).is_none());
}

/// A stand-in for the auth server that knows one user.
fn auth_server(email: &str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let user = json!({ "id": "00000000-0000-4000-8000-000000000001", "email": email }).to_string();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut got = Vec::new();
            let mut byte = [0];
            while !got.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap() == 1 {
                got.push(byte[0]);
            }
            let size = user.len();
            let said = format!(
                "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {size}\r\n\r\n{user}"
            );
            stream.write_all(said.as_bytes()).unwrap();
        }
    });
    base
}

fn cx(database: &str, auth: &str) -> Cx {
    let settings = [
        ("NEXT_PUBLIC_SUPABASE_URL", auth),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
        ("ADMIN_EMAILS", "mod@example.test"),
    ];
    let settings = settings.map(|(name, value)| (name.to_owned(), value.to_owned()));
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new(auth, &"s".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

async fn send(cx: &Cx, signed_in: bool, body: &str) -> (u16, String) {
    let mut request = request(body.to_owned());
    if signed_in {
        let at = DbTime::now().millis() / 1000 + 3600;
        let cookie = format!(
            r#"sb-127-auth-token={{"access_token":"a","refresh_token":"r","expires_at":{at}}}"#
        );
        let cookie = cookie.parse().unwrap();
        request.headers_mut().insert(header::COOKIE, cookie);
    }
    answered(post(cx, &Auth::default(), request).await).await
}

#[tokio::test]
async fn nobody_gets_past_the_gate() {
    let _ = routes();
    let auth = auth_server("someone@example.test");
    let cx = cx(NOWHERE, &auth);
    let refused = (403, r#"{"error":"Forbidden"}"#.to_owned());
    // Before the body is looked at, and also with a session that is no admin's.
    assert_eq!(send(&cx, false, "garbage").await, refused);
    assert_eq!(send(&cx, false, &good()).await, refused);
    assert_eq!(send(&cx, true, &good()).await, refused);
}

#[tokio::test]
async fn a_bad_body_is_refused_without_the_database() {
    let db = cx(NOWHERE, "http://127.0.0.1:1").db;
    let admin = || "mod@example.test".to_owned();
    for body in [String::new(), "x".repeat(MAX_BODY + 1)] {
        let answer = override_photo(&db, admin(), request(body)).await;
        let bad = (400, r#"{"error":"bad_request"}"#.to_owned());
        assert_eq!(answered(answer.into_response()).await, bad);
    }
    // No database: what nobody catches is a 500.
    let answer = override_photo(&db, admin(), request(good())).await;
    let failed = (500, r#"{"error":"internal_error"}"#.to_owned());
    assert_eq!(answered(answer.into_response()).await, failed);
}

#[tokio::test]
async fn an_admin_gets_past_the_gate() {
    let auth = auth_server("Mod@Example.test");
    let answer = send(&cx(NOWHERE, &auth), true, "nope").await;
    assert_eq!(answer, (400, r#"{"error":"bad_request"}"#.to_owned()));
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Stored {
    id: i64,
    occurred_at: DbTime,
    actor_type: String,
    actor_id: Option<String>,
    actor_ip: Option<String>,
    action: String,
    subject_type: String,
    subject_id: String,
    detail: String,
    legal_basis: Option<String>,
    prev_hash: Option<String>,
    row_hash: String,
}

async fn rows_after(db: &mut PgConnection, last: i64) -> Vec<Stored> {
    sqlx::query_as(
        r#"SELECT id, "occurredAt", "actorType", "actorId", "actorIp", action, "subjectType", "subjectId", detail::text AS detail,
                  "legalBasis", "prevHash"::text AS "prevHash", "rowHash"::text AS "rowHash"
           FROM compliance_audit WHERE id > $1 ORDER BY id"#,
    )
    .bind(last)
    .fetch_all(db)
    .await
    .unwrap()
}

/// The hash an override row by this admin must have.
fn hash_of(prev: Option<&str>, subject_id: &str, detail: &Value, at: DbTime) -> String {
    let row = AuditInput {
        actor_type: ActorType::Admin,
        actor_id: Some("mod@example.test"),
        actor_ip: None,
        action: "teacher.photo.override",
        subject_type: SubjectType::Profile,
        subject_id,
        detail,
        legal_basis: None,
    };
    compute_row_hash(prev, &row, at)
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_rows_are_those_of_typescript() {
    let url = std::env::var("AREA_ADMIN_TEACHERS_1_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let db = cx(&url, "http://127.0.0.1:1").db;
    let mut recorded = lines();
    for sql in recorded.next().unwrap()["seed"].as_array().unwrap() {
        sqlx::query(AssertSqlSafe(sql.as_str().unwrap().to_owned()))
            .execute(&mut admin)
            .await
            .unwrap();
    }
    let mut last = rows_after(&mut admin, 0).await.pop().unwrap();
    let (mut compared, mut written) = (0, 0);
    for case in recorded {
        let body = case["body"].as_str().unwrap();
        if case["admin"].is_null() {
            continue;
        }
        let constraint = if case["fail"] == true {
            "ADD CONSTRAINT boom CHECK (action <> 'teacher.photo.override') NOT VALID"
        } else {
            "DROP CONSTRAINT IF EXISTS boom"
        };
        sqlx::query(AssertSqlSafe(format!(
            "ALTER TABLE compliance_audit {constraint}"
        )))
        .execute(&mut admin)
        .await
        .unwrap();
        let answer = override_photo(&db, "mod@example.test".to_owned(), request(body.to_owned()));
        let (status, text) = answered(answer.await.into_response()).await;
        if only_javascript_reads(body) {
            assert_eq!((status, &*text), (400, r#"{"error":"bad_request"}"#));
            assert!(rows_after(&mut admin, last.id).await.is_empty(), "{body}");
            continue;
        }
        assert_eq!(json!(status), case["status"], "{body}");
        assert_eq!(json!(text), case["answer"], "{body}");

        let new = rows_after(&mut admin, last.id).await;
        let theirs = case["rows"].as_array().unwrap();
        assert_eq!(new.len(), theirs.len(), "{body}");
        for (row, theirs) in new.into_iter().zip(theirs) {
            let detail: Value = serde_json::from_str(&row.detail).unwrap();
            let ours = json!({
                "actorType": row.actor_type, "actorId": row.actor_id, "actorIp": row.actor_ip, "action": row.action,
                "subjectType": row.subject_type, "subjectId": row.subject_id, "detail": detail, "legalBasis": row.legal_basis,
            });
            for (name, value) in ours.as_object().unwrap() {
                assert_eq!(value, &theirs[name], "{body} {name}");
            }
            // The same hash for the same row, in the chain TypeScript wrote and in ours.
            let at = time::OffsetDateTime::parse(
                theirs["at"].as_str().unwrap(),
                &time::format_description::well_known::Rfc3339,
            );
            let recomputed = hash_of(
                theirs["prevHash"].as_str(),
                &row.subject_id,
                &detail,
                DbTime::from(at.unwrap()),
            );
            assert_eq!(json!(recomputed), theirs["rowHash"], "{body}");
            assert_eq!(row.prev_hash.as_deref(), Some(&*last.row_hash), "{body}");
            let own = hash_of(
                row.prev_hash.as_deref(),
                &row.subject_id,
                &detail,
                row.occurred_at,
            );
            assert_eq!(row.row_hash, own, "{body}");
            last = row;
            written += 1;
        }
        compared += 1;
    }
    assert!(compared > 100 && written > 15, "{compared} {written}");
}
