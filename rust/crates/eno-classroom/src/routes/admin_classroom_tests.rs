//! Against what the two route files of TypeScript answered on the same rows (`oracle/x.ts`): the status, the body and the rows left.
//!
//! `AREA_ADMIN_CLASSROOM_DB="$(fleetdb area-admin-classroom-1)"`: it is emptied. `AREA_ADMIN_CLASSROOM_ROLE`: the routes log in as this
//! role, which `oracle/run.sh` gives the rights in `oracle/grants.toml` and those of the units it calls. One test at a time:
//! `--test-threads=1`.

use std::{sync::Mutex, time::Duration};

use axum::{
    body::Body,
    http::{Method, Request, header},
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::{Fetch, HangUp};
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use tower::ServiceExt;

use super::*;
use crate::routes::admin_classroom_voice_sample;

const CASES: &str = concat!(
    include_str!("../../tests/fixtures/area-admin-classroom-1-1.jsonl"),
    include_str!("../../tests/fixtures/area-admin-classroom-1-2.jsonl")
);
const ADMIN: &str = "admin@example.test";

fn lines() -> Vec<Value> {
    CASES
        .lines()
        .map(|line| js_compat::json::parse(line).unwrap())
        .collect()
}

fn cases() -> Vec<Value> {
    let all = lines().into_iter().skip(1);
    all.filter(|case| case.get("mail").is_none()).collect()
}

fn body_text(case: &Value) -> String {
    if let Some(pieces) = case["long"].as_array() {
        let piece = |p: &Value| {
            let times = usize::try_from(p[1].as_u64().unwrap()).unwrap();
            p[0].as_str().unwrap().repeat(times)
        };
        return pieces.iter().map(piece).collect();
    }
    case["body"].as_str().unwrap_or_default().to_owned()
}

/// The schemas alone: a body TypeScript refused is refused, one it accepted is read.
#[test]
fn bodies_are_read_as_zod_reads_them() {
    let mut read = 0;
    for case in cases() {
        let method = case["method"].as_str().unwrap();
        let status = case["status"].as_u64().unwrap();
        if method == "GET" || status == 403 || status == 413 {
            continue;
        }
        let body = body_text(&case);
        let body = js_compat::json::parse_bytes(body.as_bytes()).ok();
        let good = body.is_some_and(|body| match method {
            "PUT" => Put::read(&body).is_some(),
            _ => Action::read(&body).is_some(),
        });
        assert_eq!(good, status != 400, "{case}");
        read += 1;
    }
    assert!(read > 120, "{read}");
}

#[test]
fn the_mail_is_the_one_typescript_sends() {
    let names = [
        ("ann@example.test", "Ann Teacher"),
        ("Bob@Example.Test", r#"Bo "B" <Lee> & O'Hara"#),
    ];
    let mut seen = 0;
    for line in lines().iter().filter(|line| line.get("mail").is_some()) {
        let mail = &line["mail"];
        let to = mail["to"].as_str().unwrap();
        let name = names.iter().find(|n| n.0 == to).unwrap().1;
        let ours = ready_mail(to.to_owned(), name);
        assert_eq!(mail["subject"], ours.subject);
        assert_eq!(mail["html"], ours.html);
        assert_eq!(mail.as_object().unwrap().len(), 3);
        assert!(ours.text.is_none() && ours.from_name.is_none() && ours.headers.is_empty());
        seen += 1;
    }
    assert_eq!(seen, 2);
}

/// An auth server that knows one person: the admin.
async fn auth_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut got = vec![0; 65536];
            let _ = stream.read(&mut got).await.unwrap();
            let body = json!({ "id": "00000000-0000-4000-8000-000000000099", "email": "Admin@Example.Test", "app_metadata": {}, "user_metadata": {} }).to_string();
            let answer = format!(
                "HTTP/1.1 200 x\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(answer.as_bytes()).await.unwrap();
        }
    });
    base
}

fn cookie() -> String {
    let session = json!({ "access_token": "t", "refresh_token": "r", "expires_at": 4_102_444_800_u64, "token_type": "bearer", "user": {} });
    let session = js_compat::base64::encode(session.to_string().as_bytes());
    format!("sb-127-auth-token=base64-{}", session.trim_end_matches('='))
}

fn cx_of(database: &DbConfig, auth: &str) -> Cx {
    let config = [
        ("NEXT_PUBLIC_SUPABASE_URL", auth),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
        ("ADMIN_EMAILS", ADMIN),
    ];
    let config = config.map(|(k, v)| (k.to_owned(), v.to_owned()));
    Cx {
        db: Db::open(database).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"b".repeat(40)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(config)),
    }
}

/// `url` as the service logs in: as the role with the rights of `oracle/grants.toml`, if there is one.
fn login(url: &str) -> DbConfig {
    match std::env::var("AREA_ADMIN_CLASSROOM_ROLE") {
        Ok(role) => {
            let (_, server) = url.split_once('@').unwrap();
            DbConfig::new(&format!("postgresql://{role}@{server}")).unwrap()
        }
        Err(_) => DbConfig::new(url).unwrap().role_check(RoleCheck::Off),
    }
}

fn app(cx: &Cx) -> Router {
    routes(SessionVoice::new(cx.clone()))
        .merge(admin_classroom_voice_sample::routes())
        .with_state(cx.clone())
}

struct Answer {
    status: u16,
    headers: axum::http::HeaderMap,
    body: Vec<u8>,
}

async fn send(app: &Router, method: &str, uri: &str, signed: bool, body: String) -> Answer {
    let mut request = Request::builder()
        .method(Method::from_bytes(method.as_bytes()).unwrap())
        .uri(uri);
    if signed {
        request = request.header(header::COOKIE, cookie());
    }
    let request = request.body(Body::from(body)).unwrap();
    let answer = app.clone().oneshot(request).await.unwrap();
    let status = answer.status().as_u16();
    let headers = answer.headers().clone();
    let body = axum::body::to_bytes(answer.into_body(), usize::MAX)
        .await
        .unwrap()
        .to_vec();
    Answer {
        status,
        headers,
        body,
    }
}

/// What depends on the hour of the run, written as the recording writes it.
fn steady(body: &str) -> String {
    let now = DbTime::now().millis();
    let near = [now, now - 3_600_000]
        .map(|ms| DbTime::from_millis(ms).unwrap().to_string()[..13].to_owned());
    let mut out = body.to_owned();
    for key in ["\"updatedAt\":\"", "\"sweptAt\":\""] {
        if let Some(at) = out.find(key) {
            let from = at + key.len();
            if out
                .get(from..from + 24)
                .is_some_and(|t| near.iter().any(|n| t.starts_with(n.as_str())))
            {
                out.replace_range(from..from + 24, "NOW");
            }
        }
    }
    let key = "\"oldestMinutes\":";
    if let Some(at) = out.find(key) {
        let from = at + key.len();
        let digits = out[from..].bytes().take_while(u8::is_ascii_digit).count();
        out.replace_range(from..from + digits, "0");
    }
    out
}

/// The first whole value with the keys this case changed.
fn merged(base: &Value, change: &Value) -> Value {
    let mut out = base.clone();
    for (key, value) in change.as_object().unwrap() {
        out[key.as_str()] = value.clone();
    }
    out
}

struct Bench {
    cx: Cx,
    url: String,
    admin: PgConnection,
    seed: Vec<String>,
    state: String,
}

impl Bench {
    async fn new() -> Self {
        let url = std::env::var("AREA_ADMIN_CLASSROOM_DB").unwrap();
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_area_admin_classroom_1"),
            "not a throwaway database"
        );
        let head = &lines()[0];
        let seed = head["seed"].as_array().unwrap();
        Self {
            cx: cx_of(&login(&url), &auth_server().await),
            url: url.clone(),
            admin: PgConnection::connect(&url).await.unwrap(),
            seed: seed
                .iter()
                .map(|s| s.as_str().unwrap().to_owned())
                .collect(),
            state: head["state"].as_str().unwrap().to_owned(),
        }
    }

    async fn run(&mut self, sql: &str) {
        sqlx::raw_sql(AssertSqlSafe(sql.to_owned()))
            .execute(&mut self.admin)
            .await
            .unwrap();
    }

    async fn seed(&mut self) {
        for sql in self.seed.clone() {
            self.run(&sql).await;
        }
    }

    async fn state(&mut self) -> Value {
        let text: String = sqlx::query_scalar(AssertSqlSafe(self.state.clone()))
            .fetch_one(&mut self.admin)
            .await
            .unwrap();
        js_compat::json::parse(&text).unwrap()
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_rows_are_those_of_typescript() {
    let mut bench = Bench::new().await;
    let app = app(&bench.cx);
    let (mut page_base, mut left_base) = (Value::Null, Value::Null);
    let mut checked = 0;
    for case in cases() {
        let method = case["method"].as_str().unwrap().to_owned();
        bench.seed().await;
        for sql in case["pre"].as_array().into_iter().flatten() {
            bench.run(sql.as_str().unwrap()).await;
        }
        reset_classroom_config_cache();
        let uri = match case["query"].as_str() {
            // The recording's `new Request` would percent-encode the same way.
            Some(query) => format!("{PATH}/voice-sample?{query}"),
            None => PATH.to_owned(),
        };
        let signed = case["anon"] != true;
        let answer = send(&app, &method, &uri, signed, body_text(&case)).await;
        for sql in case["post"].as_array().into_iter().flatten() {
            bench.run(sql.as_str().unwrap()).await;
        }
        assert_eq!(u64::from(answer.status), case["status"], "{case}");
        if let Some(rule) = case["cache"].as_str() {
            let hex: String = answer.body.iter().map(|b| format!("{b:02x}")).collect();
            assert_eq!(case["out"], hex, "{case}");
            assert_eq!(answer.headers[header::CACHE_CONTROL], rule);
            assert_eq!(answer.headers[header::CONTENT_TYPE], "audio/mpeg");
        } else {
            let ours = steady(&String::from_utf8(answer.body).unwrap());
            let theirs = match case["out"].as_str() {
                Some(text) => text.to_owned(),
                None => {
                    if let Some(base) = case["pageBase"].as_str() {
                        page_base = js_compat::json::parse(base).unwrap();
                    }
                    js_compat::json::stringify(&merged(&page_base, &case["page"])).unwrap()
                }
            };
            assert_eq!(ours, theirs, "{case}");
        }
        if case["state"] == true {
            let theirs = match case["after"].as_str() {
                Some(text) => js_compat::json::parse(text).unwrap(),
                None => {
                    if let Some(base) = case["leftBase"].as_str() {
                        left_base = js_compat::json::parse(base).unwrap();
                    }
                    merged(&left_base, &case["left"])
                }
            };
            assert_eq!(bench.state().await, theirs, "{case}");
        }
        checked += 1;
    }
    assert!(checked > 160, "{checked}");
}

/// The recording has a page with more rows than each list takes: the likenesses to make and to delete, the failed reports, the flagged
/// exchanges and the removed rooms are cut, the live rooms are not.
#[test]
fn a_recorded_page_is_longer_than_every_limit() {
    let sizes = |case: &Value| {
        let page = case.get("page")?;
        let size = |key: &str| page.get(key)?.as_array().map(Vec::len);
        Some([
            size("likeness")?,
            size("deletions")?,
            size("failedReports")?,
            size("flagged")?,
            size("rooms")?,
        ])
    };
    let full = [50, 100, 30, 30, 57 + 20];
    assert!(cases().iter().filter_map(sizes).any(|sizes| sizes == full));
}

/// The mail of `likeness-ready` goes to a teacher who has an address, and to nobody else.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn only_a_teacher_with_an_address_is_written_to() {
    let mut bench = Bench::new().await;
    bench.seed().await;
    let db = bench.cx.db.clone();
    for (avatar, spatius, to) in [
        ("av1", "new-one", Some("ann@example.test")),
        ("av3", "new-three", None),
        ("av4", "new-four", None),
    ] {
        let message = ready(&db, avatar, spatius).await.unwrap();
        assert_eq!(message.map(|m| m.to).as_deref(), to, "{avatar}");
    }
}

/// A stand-in for Resend: it takes every mail and keeps it.
async fn resend() -> (String, Arc<Mutex<Vec<Value>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let kept: Arc<Mutex<Vec<Value>>> = Arc::default();
    let keep = kept.clone();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut heard = Vec::new();
            let mail = loop {
                assert_ne!(stream.read_buf(&mut heard).await.unwrap(), 0);
                let text = String::from_utf8_lossy(&heard).into_owned();
                // The mail is whole when it can be read.
                let body = text.split_once("\r\n\r\n").map(|(_, body)| body);
                if let Some(mail) = body.and_then(|body| js_compat::json::parse(body).ok()) {
                    break mail;
                }
            };
            keep.lock().unwrap().push(mail);
            let answer = "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 10\r\nconnection: close\r\n\r\n{\"id\":\"1\"}";
            stream.write_all(answer.as_bytes()).await.unwrap();
        }
    });
    (url, kept)
}

/// The service with the auth server of `cx` and with `resend` for its mails.
fn with_mail(cx: &mut Cx, resend: &str) {
    let auth = cx.config.get("NEXT_PUBLIC_SUPABASE_URL").unwrap();
    let settings = [
        ("NEXT_PUBLIC_SUPABASE_URL", auth.to_owned()),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k".to_owned()),
        ("ADMIN_EMAILS", ADMIN.to_owned()),
        ("RESEND_API_KEY", "k".repeat(20)),
        ("RESEND_BASE_URL", resend.to_owned()),
    ];
    cx.config = Arc::new(Config::new(settings.map(|(k, v)| (k.to_owned(), v))));
    cx.fetch = Fetch::inside(HangUp::Fails, &[resend]).unwrap();
}

/// Through the route: the mails that leave are those of the recording, and a refusal sends none.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_mail_leaves_through_the_route() {
    let mut bench = Bench::new().await;
    let (url, kept) = resend().await;
    with_mail(&mut bench.cx, &url);
    let app = app(&bench.cx);
    let all = lines();
    let recorded: Vec<&Value> = all.iter().filter_map(|line| line.get("mail")).collect();
    let (mut sent, mut silent) = (0, 0);
    for case in cases() {
        let body = body_text(&case);
        // The cases in which a table is missing are those of the comparison.
        if !body.contains("likeness-ready") || case.get("pre").is_some() {
            continue;
        }
        bench.seed().await;
        let answer = send(&app, "POST", PATH, true, body).await;
        assert_eq!(u64::from(answer.status), case["status"], "{case}");
        let got = std::mem::take(&mut *kept.lock().unwrap());
        let to: Vec<&str> = got
            .iter()
            .map(|mail| mail["to"].as_str().unwrap())
            .collect();
        let theirs = case["mails"].as_array().into_iter().flatten();
        let theirs: Vec<&str> = theirs.filter_map(Value::as_str).collect();
        assert_eq!(to, theirs, "{case}");
        for mail in &got {
            let wanted = recorded.iter().find(|m| m["to"] == mail["to"]).unwrap();
            assert_eq!(mail["subject"], wanted["subject"]);
            assert_eq!(mail["html"], wanted["html"]);
            sent += 1;
        }
        silent += usize::from(got.is_empty());
    }
    assert!(sent >= 2 && silent > 10, "{sent} {silent}");
}

/// The admin's page is closed while the first statement waits for the database: axum drops the request, and what follows that statement is
/// done all the same.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_change_is_finished_when_the_page_is_closed() {
    let mut bench = Bench::new().await;
    let mut watch = PgConnection::connect(&bench.url).await.unwrap();
    let (url, kept) = resend().await;
    with_mail(&mut bench.cx, &url);
    for (method, body, hold) in [
        (
            "PUT",
            r#"{"mode":"off","dayMinutes":9,"monthMinutes":10}"#,
            "SELECT 1 FROM classroom_config FOR UPDATE",
        ),
        (
            "POST",
            r#"{"action":"likeness-ready","avatarId":"av1","spatiusAvatarId":"new-id_1"}"#,
            r#"SELECT 1 FROM "ClassroomAvatar" WHERE id = 'av1' FOR UPDATE"#,
        ),
    ] {
        bench.seed().await;
        bench.run(&format!("BEGIN; {hold}")).await;
        let mut cx = bench.cx.clone();
        cx.db = Db::open(&login(&bench.url)).unwrap();
        let app = app(&cx);
        let asked =
            tokio::spawn(async move { send(&app, method, PATH, true, body.to_owned()).await });
        let mut waits = false;
        for _ in 0..200 {
            waits = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM pg_stat_activity WHERE datname = current_database() AND wait_event_type = 'Lock')",
            )
            .fetch_one(&mut watch)
            .await
            .unwrap();
            if waits {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(waits && !asked.is_finished(), "{method}");
        asked.abort();
        assert!(asked.await.is_err_and(|gone| gone.is_cancelled()));
        bench.run("COMMIT").await;
        assert!(cx.db.shutdown(Duration::from_secs(20)).await);
        let left = bench.state().await;
        if method == "PUT" {
            let config = &left["config"][0];
            assert_eq!(
                [&config["by"], &config["d"], &config["m"]],
                [&json!(ADMIN), &json!(9), &json!(10)]
            );
        } else {
            assert_eq!(
                left["avatars"][0],
                json!(["av1", "ready", "new-id_1", true])
            );
            assert_eq!(kept.lock().unwrap().len(), 1);
        }
    }
}

/// What Next itself answers, and what only Rust does differently: a NUL is an unknown id.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn methods_and_nul_characters() {
    let mut bench = Bench::new().await;
    bench.seed().await;
    let app = app(&bench.cx);
    for (uri, allow) in [
        (PATH.to_owned(), "GET, HEAD, OPTIONS, POST, PUT"),
        (format!("{PATH}/voice-sample"), "GET, HEAD, OPTIONS"),
    ] {
        let options = send(&app, "OPTIONS", &uri, false, String::new()).await;
        assert_eq!(options.status, 204);
        assert_eq!(options.headers[header::ALLOW], allow);
        let delete = send(&app, "DELETE", &uri, false, String::new()).await;
        assert_eq!((delete.status, delete.body.len()), (405, 0));
        assert_eq!(
            send(&app, "HEAD", &uri, false, String::new()).await.status,
            403
        );
    }
    let nul = "a\\u0000bcd";
    for (body, status) in [
        (
            format!(r#"{{"action":"likeness-deleted","spatiusAvatarId":"{nul}"}}"#),
            200,
        ),
        (
            format!(r#"{{"action":"retry-report","sessionId":"{nul}"}}"#),
            200,
        ),
        (
            format!(r#"{{"action":"background-remove","backgroundId":"{nul}"}}"#),
            200,
        ),
        (
            format!(r#"{{"action":"voice-remove","teacherProfileId":"{nul}"}}"#),
            404,
        ),
        (
            format!(r#"{{"action":"likeness-ready","avatarId":"{nul}","spatiusAvatarId":"abcd"}}"#),
            404,
        ),
    ] {
        let answer = send(&app, "POST", PATH, true, body.clone()).await;
        assert_eq!(answer.status, status, "{body}");
    }
    let body = format!(r#"{{"cohortEmails":["{nul}@b.co","ann@example.test"]}}"#);
    let answer = send(&app, "PUT", PATH, true, body).await;
    assert_eq!(answer.status, 200);
    let page = js_compat::json::parse_bytes(&answer.body).unwrap();
    assert_eq!(page["cohort"].as_array().unwrap().len(), 1);
    let sample = format!("{PATH}/voice-sample?teacher=a%00b");
    assert_eq!(
        send(&app, "GET", &sample, true, String::new()).await.status,
        404
    );
}

#[tokio::test]
async fn without_a_sign_in_service_it_is_an_internal_error() {
    let none = DbConfig::new("postgresql://nobody@127.0.0.1:9/none").unwrap();
    let mut cx = cx_of(&none.role_check(RoleCheck::Off), "http://127.0.0.1:9");
    cx.config = Arc::new(Config::new(Vec::<(String, String)>::new()));
    let answer = send(&app(&cx), "GET", PATH, true, String::new()).await;
    assert_eq!(answer.status, 500);
    assert_eq!(answer.body, br#"{"error":"internal_error"}"#);
}
