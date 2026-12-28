//! Against `oracle/pure.ts` and `oracle/db.ts`: the answers, the written columns and the rows of the TypeScript handlers.

use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::{Arc, Mutex},
};

use axum::{
    body::{Body, to_bytes},
    http::Method,
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use time::OffsetDateTime;
use tower::ServiceExt;

use super::*;

const PATCHES: &str = include_str!("../../tests/fixtures/area-admin-brands-1-patch.jsonl");
const MERGES: &str = include_str!("../../tests/fixtures/area-admin-brands-1-merge.jsonl");
const IDS: &str = include_str!("../../tests/fixtures/area-admin-brands-1-ids.jsonl");
const DATABASE: &str = include_str!("../../tests/fixtures/area-admin-brands-1-db.jsonl");

fn lines(text: &str) -> impl Iterator<Item = Value> {
    // TypeScript cuts through a pair of surrogates; `parse` writes U+FFFD for the half, as the handler does.
    text.lines()
        .map(|line| js_compat::json::parse(line).unwrap())
}

fn request(method: Method, body: impl Into<Body>) -> Request {
    let request = Request::builder().method(method).uri("/api/admin/brands");
    request.body(body.into()).unwrap()
}

async fn answered(answer: Response) -> (u16, String) {
    let status = answer.status().as_u16();
    let body = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

async fn outcome(result: Result<Response, ApiError>) -> (u16, String) {
    answered(result.into_response()).await
}

/// What `edit` decides before it writes: the status of a refusal, or the columns.
async fn decided(body: &str) -> Result<Change, (u16, String)> {
    let run = async {
        let body = body_of(request(Method::PATCH, body.to_owned())).await?;
        let id = property(&body, "id")?;
        if !truthy(id) {
            return Err(ApiError::new(code!("missing_id"), StatusCode::BAD_REQUEST));
        }
        let change = change_of(&body)?;
        match id {
            Some(Value::String(_)) => Ok(change),
            _ => Err(ApiError::internal()),
        }
    };
    match run.await {
        Ok(change) => Ok(change),
        Err(refusal) => Err(answered(refusal.into_response()).await),
    }
}

fn data_of(change: Change) -> Value {
    let mut data = serde_json::Map::new();
    let mut put = |key: &str, value: Option<Value>| {
        if let Some(value) = value {
            data.insert(key.to_owned(), value);
        }
    };
    put("name", change.name.map(Value::from));
    put("iconSlug", change.icon_slug.map(|slug| json!(slug)));
    put("logoPath", change.logo_path.map(|logo| json!(logo)));
    put("status", change.status.map(Value::from));
    put("aliases", change.aliases.map(Value::from));
    Value::Object(data)
}

async fn replay_patches(with_aliases: bool) -> usize {
    let mut compared = 0;
    for case in lines(PATCHES) {
        let body = case["body"].as_str().unwrap();
        let parsed = js_compat::json::parse(body.trim_start_matches('\u{feff}'));
        // `normalizeBrand` is run for an array of aliases.
        if parsed.is_ok_and(|body| body["aliases"].is_array()) != with_aliases {
            continue;
        }
        compared += 1;
        match decided(body).await {
            Ok(change) => {
                assert_eq!(case["status"], 200, "{body}");
                assert_eq!(data_of(change), case["data"], "{body}");
            }
            Err((status, text)) => {
                assert_eq!(json!(status), case["status"], "{body}");
                assert_eq!(json!(text), case["answer"], "{body}");
            }
        }
    }
    compared
}

#[tokio::test]
async fn a_patch_writes_what_typescript_writes() {
    let compared = replay_patches(false).await;
    assert!(compared > 350, "{compared}");
}

#[tokio::test]
async fn a_patch_with_aliases_writes_what_typescript_writes() {
    let compared = replay_patches(true).await;
    assert!(compared > 10, "{compared}");
}

#[test]
fn merged_aliases_are_those_of_typescript() {
    let mut compared = 0;
    for case in lines(MERGES) {
        let text = |key: &str| case[key].as_str().unwrap();
        let ours = merged_aliases(text("t"), text("s"), text("n"));
        match ours {
            Ok(merged) => assert_eq!(json!(merged), case["merged"], "{case}"),
            Err(refusal) => assert_eq!(json!(refusal.status.as_u16()), case["status"], "{case}"),
        }
        compared += 1;
    }
    assert!(compared > 100, "{compared}");
}

#[tokio::test]
async fn a_merge_refuses_what_typescript_refuses() {
    for case in lines(IDS) {
        let body = case["body"].as_str().unwrap();
        let run = async {
            merge_ids(&body_of(request(Method::POST, body.to_owned())).await?)?;
            Ok::<_, ApiError>(Json(Done { ok: true }).into_response())
        };
        let (status, text) = outcome(run.await).await;
        assert_eq!(json!(status), case["status"], "{body}");
        assert_eq!(json!(text), case["answer"], "{body}");
    }
}

#[test]
fn a_hostile_logo_takes_no_time() {
    let hostile = [
        "<script".repeat(200_000),
        " on=".repeat(300_000),
        format!("<svg {}", " xmlns".repeat(200_000)),
        format!("<svg{}", "<svg ".repeat(200_000)),
        format!("<svg {}", " ".repeat(1_000_000)),
    ];
    let start = std::time::Instant::now();
    for raw in hostile {
        let _ = clean_logo(&raw);
    }
    assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
}

/// A stand-in that answers every request with what `answer` makes of its head, and keeps the requests.
fn server(answer: impl Fn(&str) -> String + Send + 'static) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let keep = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut got = Vec::new();
            let mut byte = [0];
            while !got.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap() == 1 {
                got.push(byte[0]);
            }
            let head = String::from_utf8_lossy(&got).into_owned();
            let length = head.lines().find_map(|line| {
                let line = line.to_ascii_lowercase();
                line.strip_prefix("content-length:")?.trim().parse().ok()
            });
            let mut body = vec![0; length.unwrap_or(0)];
            stream.read_exact(&mut body).unwrap();
            let said = answer(&head);
            keep.lock()
                .unwrap()
                .push(head + &String::from_utf8_lossy(&body));
            stream.write_all(said.as_bytes()).unwrap();
        }
    });
    (base, seen)
}

fn reply(body: &str) -> String {
    let size = body.len();
    format!("HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {size}\r\n\r\n{body}")
}

fn cx(database: &str, next: &str, auth: &str) -> Cx {
    let settings = [
        ("NEXT_PUBLIC_SUPABASE_URL", auth),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
        ("ADMIN_EMAILS", "boss@eno.vn"),
    ];
    let settings = settings.map(|(name, value)| (name.to_owned(), value.to_owned()));
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new(next, &"s".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings)),
    }
}

const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";

async fn send(routes: &Router, method: Method, cookie: Option<&str>, body: &str) -> (u16, String) {
    let mut request = request(method, body.to_owned());
    if let Some(cookie) = cookie {
        let cookie = cookie.parse().unwrap();
        request.headers_mut().insert(header::COOKIE, cookie);
    }
    answered(routes.clone().oneshot(request).await.unwrap()).await
}

#[tokio::test]
async fn nobody_gets_past_the_gate() {
    let (auth, _) = server(|_| reply("{}"));
    let routes = routes().with_state(cx(NOWHERE, &auth, &auth));
    let refused = (403, r#"{"error":"Forbidden"}"#.to_owned());
    for method in [Method::GET, Method::PATCH, Method::POST] {
        // Before the body is looked at.
        assert_eq!(send(&routes, method, None, "nope").await, refused);
    }
    assert_eq!(send(&routes, Method::DELETE, None, "").await.0, 405);
}

#[tokio::test]
async fn an_admin_gets_past_the_gate() {
    let (auth, _) =
        server(|_| reply(r#"{"id":"00000000-0000-4000-8000-000000000001","email":"Boss@eno.vn"}"#));
    let routes = routes().with_state(cx(NOWHERE, &auth, &auth));
    let at = OffsetDateTime::now_utc().unix_timestamp() + 3600;
    let cookie = format!(
        r#"sb-127-auth-token={{"access_token":"a","refresh_token":"r","expires_at":{at}}}"#
    );
    let (status, text) = send(&routes, Method::PATCH, Some(&cookie), "nope").await;
    assert_eq!((status, &*text), (400, r#"{"error":"bad_request"}"#));
}

/// `recent` of the recorder: a time of this run is `now`.
fn stamped(at: Option<OffsetDateTime>) -> Value {
    at.map_or(Value::Null, |at| {
        if (OffsetDateTime::now_utc() - at).whole_seconds() < 600 {
            json!("now")
        } else {
            json!(DbTime::from(at).to_string())
        }
    })
}

async fn rows(db: &mut PgConnection) -> Value {
    type Stored = (
        String,
        String,
        String,
        Option<String>,
        Option<String>,
        i32,
        String,
        Option<DbTime>,
    );
    let brands: Vec<Stored> = sqlx::query_as(
        r#"SELECT id, name, aliases, "iconSlug", "logoPath", "listingCount", status, "curatedAt" FROM "Brand" ORDER BY id"#,
    )
    .fetch_all(&mut *db)
    .await
    .unwrap();
    let listings: Vec<(String, Option<String>, DbTime)> =
        sqlx::query_as(r#"SELECT id, "brandSlug", "updatedAt" FROM "Listing" ORDER BY id"#)
            .fetch_all(&mut *db)
            .await
            .unwrap();
    let brands: Vec<Value> = brands
        .into_iter()
        .map(|b| {
            let at = stamped(b.7.map(DbTime::as_utc));
            json!([b.0, b.1, b.2, b.3, b.4, b.5, b.6, at])
        })
        .collect();
    let listings: Vec<Value> = listings
        .into_iter()
        .map(|(id, slug, at)| json!([id, slug, stamped(Some(at.as_utc()))]))
        .collect();
    json!({ "brands": brands, "listings": listings })
}

/// The list with the times of this run as `now`.
fn listed(text: &str) -> Value {
    let mut list: Value = serde_json::from_str(text).unwrap();
    for brand in list["brands"].as_array_mut().unwrap() {
        if let Some(at) = brand["curatedAt"].as_str() {
            let at = OffsetDateTime::parse(at, &time::format_description::well_known::Rfc3339);
            if let Ok(at) = at
                && (OffsetDateTime::now_utc() - at).whole_seconds() < 600
            {
                brand["curatedAt"] = json!("now");
            }
        }
    }
    list
}

#[tokio::test]
#[ignore = "needs a throwaway database; waits for the drawings of eno_base::brand_icons::icon_path_for_slug"]
async fn the_rows_are_those_of_typescript() {
    let url = std::env::var("AREA_ADMIN_BRANDS_1_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let mut recorded = lines(DATABASE);
    for sql in recorded.next().unwrap()["seed"].as_array().unwrap() {
        let sql = AssertSqlSafe(sql.as_str().unwrap().to_owned());
        sqlx::raw_sql(sql).execute(&mut admin).await.unwrap();
    }
    let (next, purges) = server(|_| reply("{}"));
    let cx = cx(&url, &next, &next);
    let mut compared = 0;
    for step in recorded {
        let body = step["body"].as_str().unwrap();
        let body = body.replace("@150000x@", &"x".repeat(150_000));
        let method = step["method"].as_str().unwrap();
        purges.lock().unwrap().clear();
        let result = match method {
            "GET" => list(&cx.db).await,
            "PATCH" => edit(&cx, request(Method::PATCH, body.clone())).await,
            _ => merge(&cx, request(Method::POST, body.clone())).await,
        };
        let (status, text) = outcome(result).await;
        let what = format!("{method} {}", step["body"]);
        assert_eq!(json!(status), step["status"], "{what}");
        let theirs = step["answer"].as_str().unwrap();
        if method == "GET" {
            assert_eq!(listed(&text), listed(theirs), "{what}");
        } else {
            assert_eq!(text, theirs, "{what}");
        }
        let purged = purges.lock().unwrap().clone();
        let wanted = step["purged"].as_array().unwrap().len();
        assert_eq!(purged.len(), wanted, "{what}");
        assert!(
            purged.iter().all(|call| call.contains(r#""/brands""#)),
            "{what}"
        );
        assert_eq!(rows(&mut admin).await, step["rows"], "{what}");
        compared += 1;
    }
    assert!(compared > 15, "{compared}");
}
