//! The recordings of `oracle/pure.ts` and `oracle/db.ts`. Those with a database also cover `share.rs`, `writer_verified.rs`,
//! `video_store.rs` and `teachers_search_index.rs` of eno-listings: one pass over the same rows.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use eno_base::edition::EditionConfig;
use eno_core::edition_scope::EditionScope;
use eno_db::sqlx::{AssertSqlSafe, Connection, Executor, PgConnection};
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::storage::Storage;
use eno_listings::teachers_search_index::{
    searchable_teacher_listing_ids, storefront_teacher_noindex,
};
use serde_json::json;
use sha2::{Digest, Sha256};

use super::*;
use crate::share::{TeacherThread, teacher_thread};
use crate::test_people::{all_signed_in, own};
use crate::video_store::{
    copy_public_video_to_private, owns_public_video, remove_unreferenced_private_videos,
    sign_teacher_video, to_private, to_public,
};
use crate::writer_verified::writer_verified;

#[test]
fn names_and_hours_as_the_typescript() {
    let cases: Value = serde_json::from_str(include_str!(
        "../tests/fixtures/shared-lib_teachers-10-schools.json"
    ))
    .unwrap();
    let (bell, a_day) = PUSH_LIMIT;
    assert_eq!(
        cases["constants"],
        json!([
            SCHOOLS_ASK_PER_RUN,
            SCHOOLS_ASK_EMAILS_PER_DAY,
            EMAIL_WINDOW.start,
            EMAIL_WINDOW.end,
            bell,
            a_day
        ])
    );
    for case in cases["names"].as_array().unwrap() {
        let name = |lang| first_name_of(case[0].as_str(), lang);
        assert_eq!(json!(name(EmailLang::En)), case[1], "{case}");
        assert_eq!(json!(name(EmailLang::Vi)), case[2], "{case}");
    }
    for case in cases["langs"].as_array().unwrap() {
        let vi = lang_of(case[0].as_str()) == EmailLang::Vi;
        assert_eq!(vi, case[1] == "vi", "{case}");
    }
    for case in cases["times"].as_array().unwrap() {
        let at = DbTime::from_millis(case[0].as_i64().unwrap()).unwrap();
        assert_eq!(in_email_window(at), case[1], "{case}");
    }
}

// ── The servers of the oracle, in Rust ──

#[derive(Default)]
struct Heard {
    files: Vec<Value>,
    mails: Vec<Value>,
    mail_says: (u16, Value),
}

struct Asked {
    method: String,
    path: String,
    head: String,
    body: Vec<u8>,
}

impl Asked {
    fn header(&self, name: &str) -> String {
        let mut lines = self.head.lines().filter_map(|line| line.split_once(": "));
        let found = lines.find(|(known, _)| known.eq_ignore_ascii_case(name));
        found.map_or_else(String::new, |(_, value)| value.to_owned())
    }

    fn read(stream: &mut TcpStream) -> Option<Self> {
        let mut bytes = Vec::new();
        let mut part = [0; 4096];
        let head = loop {
            if let Some(end) = bytes.windows(4).position(|four| four == b"\r\n\r\n") {
                break end;
            }
            match stream.read(&mut part).ok()? {
                0 => return None,
                n => bytes.extend_from_slice(&part[..n]),
            }
        };
        let text = String::from_utf8(bytes[..head].to_vec()).unwrap();
        let mut line = text.lines().next().unwrap().split(' ');
        let mut asked = Self {
            method: line.next().unwrap().to_owned(),
            path: line.next().unwrap().to_owned(),
            head: text.clone(),
            body: bytes[head + 4..].to_vec(),
        };
        let length: usize = asked.header("content-length").parse().unwrap_or(0);
        while asked.body.len() < length {
            match stream.read(&mut part).ok()? {
                0 => return None,
                n => asked.body.extend_from_slice(&part[..n]),
            }
        }
        Some(asked)
    }
}

/// A mail as `oracle/db.ts` keeps it: the hash of all its parts, and the key without its day.
fn mail_line(asked: &Asked) -> Value {
    let mail: Value = serde_json::from_slice(&asked.body).unwrap();
    let headers = &mail["headers"];
    let to = mail["to"].as_str().or_else(|| mail["to"][0].as_str());
    let parts = [
        mail["from"].as_str().unwrap(),
        to.unwrap(),
        mail["subject"].as_str().unwrap(),
        mail["html"].as_str().unwrap(),
        mail["text"].as_str().unwrap(),
        headers["List-Unsubscribe"].as_str().unwrap(),
        headers["List-Unsubscribe-Post"].as_str().unwrap(),
    ];
    let hash: String = Sha256::digest(parts.join("\n"))
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let key = asked.header("idempotency-key");
    let (key, day) = key.rsplit_once(':').unwrap();
    assert_eq!(day, ict_day_label(ict_day(DbTime::now().millis())));
    json!([hash, format!("{key}:DAY")])
}

fn answer(asked: &Asked, heard: &Mutex<Heard>) -> (u16, String, Vec<u8>) {
    let mut heard = heard.lock().unwrap();
    let json_of = |status: u16, body: &Value| {
        (
            status,
            "application/json".to_owned(),
            body.to_string().into_bytes(),
        )
    };
    if asked.path == "/emails" {
        heard.mails.push(mail_line(asked));
        let (status, body) = &heard.mail_says;
        return json_of(*status, body);
    }
    let text = String::from_utf8(asked.body.clone()).unwrap();
    let kind = asked.header("content-type");
    let upsert = asked.header("x-upsert");
    let body = if !upsert.is_empty() {
        let cache = asked.header("cache-control").replace("max-age=", "");
        json!({ "cache": cache, "type": kind, "upsert": upsert, "text": text })
    } else if kind.contains("json") {
        serde_json::from_str(&text).unwrap()
    } else {
        Value::Null
    };
    heard.files.push(json!([asked.method, asked.path, body]));
    let path = &asked.path;
    let no = |status, code: &str, message: &str| {
        json_of(status, &json!({ "statusCode": code, "message": message }))
    };
    if path.contains("missing") {
        no(400, "404", "Object not found")
    } else if path.contains("broken") || body.to_string().contains("broken") {
        no(500, "500", "x")
    } else if path.contains("taken") {
        no(409, "409", "The resource already exists")
    } else if asked.method == "GET" {
        let kind = if path.ends_with("mov") {
            "video/quicktime"
        } else if path.contains("plain") {
            "application/octet-stream"
        } else {
            "video/mp4"
        };
        let name = path.rsplit('/').next().unwrap();
        (
            200,
            kind.to_owned(),
            format!("bytes of {name}").into_bytes(),
        )
    } else if path.starts_with("/storage/v1/object/sign/") {
        let signed = path.replace("/storage/v1", "") + "?token=t";
        json_of(200, &json!({ "signedURL": signed }))
    } else if asked.method == "DELETE" {
        json_of(200, &json!([]))
    } else {
        json_of(200, &json!({ "Key": "k", "Id": "i" }))
    }
}

fn servers() -> (String, Arc<Mutex<Heard>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let host = format!("http://{}", listener.local_addr().unwrap());
    let heard = Arc::<Mutex<Heard>>::default();
    let seen = Arc::clone(&heard);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let Some(asked) = Asked::read(&mut stream) else {
                continue;
            };
            let (status, kind, body) = answer(&asked, &seen);
            let head = format!(
                "HTTP/1.1 {status} X\r\ncontent-type: {kind}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(&[head.as_bytes(), &body].concat());
        }
    });
    (host, heard)
}

fn cx(database: &str, host: &str) -> Cx {
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    let set = [
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("NEXT_PUBLIC_SUPABASE_URL", host),
        ("SUPABASE_SECRET_KEY", "x"),
        ("RESEND_API_KEY", "re_test"),
        ("RESEND_BASE_URL", host),
    ];
    let set = set.map(|(name, value)| (name.to_owned(), value.to_owned()));
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: eno_fetch::Fetch::inside(eno_fetch::HangUp::Fails, &[host]).unwrap(),
        bridge: eno_bridge::Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: Some(Storage::new(host, Some(host), "a-login-for-files").unwrap()),
        config: Arc::new(eno_core::cx::Config::new(set)),
    }
}

// ── The steps ──

fn candidate(value: &Value) -> Candidate {
    let text = |name: &str| value[name].as_str().map(str::to_owned);
    Candidate {
        profile_id: Uuid::parse_str(value["profileId"].as_str().unwrap()).unwrap(),
        email: text("email"),
        display_name: text("displayName"),
        locale: text("locale"),
        email_ok: value["emailOk"].as_bool().unwrap(),
    }
}

fn candidates(found: Vec<Candidate>) -> Value {
    let one = |t: Candidate| json!({ "profileId": t.profile_id, "email": t.email, "displayName": t.display_name, "locale": t.locale, "emailOk": t.email_ok });
    found.into_iter().map(one).collect()
}

fn stats_of(value: &Value) -> SchoolStats {
    SchoolStats {
        schools: value["schools"].as_i64().unwrap(),
        reviewed: value["reviewed"].as_bool().unwrap(),
    }
}

async fn ask(cx: &Cx, args: &Value) -> Value {
    let operator = Uuid::parse_str(args[1].as_str().unwrap()).unwrap();
    let stats = stats_of(&args[2]);
    let sent =
        send_schools_ask_message(cx, &candidate(&args[0]), operator, stats, "https://eno.vn").await;
    match sent {
        Ok(AskOutcome::Sent) => json!(["sent", 1]),
        Ok(AskOutcome::Held) => json!(["held", 0]),
        Err(_) => json!("THROWS"),
    }
}

/// Asked by the school: the thread is nobody else's to read but the teacher's.
async fn thread_for_its_school(cx: &Cx, id: &str) -> Option<TeacherThread> {
    let school = r#"SELECT "buyerProfileId" FROM "Conversation" WHERE id = $1"#;
    let school: Option<Uuid> = sqlx::query_scalar(school)
        .bind(id)
        .fetch_optional(&cx.db)
        .await
        .unwrap();
    let school = own(school.unwrap_or_default());
    teacher_thread(&cx.db, school, id).await.unwrap()
}

async fn step(cx: &Cx, heard: &Mutex<Heard>, call: &str, args: &Value) -> Value {
    let text = |i: usize| args[i].as_str().unwrap();
    let texts = |i: usize| serde_json::from_value::<Vec<String>>(args[i].clone()).unwrap();
    let time = |i: usize| DbTime::from_millis(args[i].as_i64().unwrap()).unwrap();
    match call {
        "thread" => match thread_for_its_school(cx, text(0)).await {
            None => Value::Null,
            Some(t) => json!([
                t.convo.id,
                t.convo.buyer_profile_id,
                t.convo.seller_profile_id,
                t.convo.listing_id,
                t.convo.seller_id,
                t.teacher_profile_id,
                t.teacher_user_id,
                t.teacher_name,
                t.recruiter_user_id,
                t.shared,
                t.share_on,
                t.phone_shared,
                t.profile_live,
                t.private_video_path,
                t.has_phone,
                t.video.available,
                t.video.share_on,
                t.video.shared,
                t.video.requested,
                t.video.requested_at.is_some(),
                t.video.ask_again
            ]),
        },
        "writer" => json!(writer_verified(&cx.db, text(0)).await.unwrap()),
        "ids" => json!(searchable_teacher_listing_ids(&cx.db).await.unwrap()),
        "storefront" => {
            let config = EditionConfig::from_env(|name| match name {
                "NEXT_PUBLIC_ENO_EDITION" => Some("marketplace".to_owned()),
                "HIDDEN_DESK_OWNER_EMAILS" => Some("desk@x.test".to_owned()),
                _ => None,
            })
            .unwrap();
            let scope = EditionScope::new(cx.db.clone(), &config);
            let products = args[1].as_i64().unwrap();
            json!(
                storefront_teacher_noindex(&cx.db, &scope, text(0), products)
                    .await
                    .unwrap()
            )
        }
        "ready" => json!(schools_ask_ready(cx).await.unwrap()),
        "today" => json!(schools_ask_emails_today(cx, time(0)).await.unwrap()),
        "candidates" => candidates(
            schools_ask_candidates(cx, time(0), &texts(1))
                .await
                .unwrap(),
        ),
        "owed" => candidates(schools_ask_emails_owed(cx, &texts(0)).await.unwrap()),
        "stats" => {
            let stats = school_stats(cx).await.unwrap();
            json!([stats.schools, stats.reviewed])
        }
        "email" => {
            {
                let mut heard = heard.lock().unwrap();
                heard.mails.clear();
                let status = u16::try_from(args[2][0].as_u64().unwrap()).unwrap();
                heard.mail_says = (status, args[2][1].clone());
            }
            let stats = stats_of(&args[1]);
            let teacher = candidate(&args[0]);
            let sent = email_schools_ask(cx, &teacher, stats, "https://eno.vn");
            let word = match sent.await.unwrap() {
                EmailOutcome::Sent => "sent",
                EmailOutcome::Skipped => "skipped",
                EmailOutcome::Refused => "refused",
                EmailOutcome::Unknown => "unknown",
                EmailOutcome::Stop => "stop",
            };
            json!([word, heard.lock().unwrap().mails])
        }
        "remove" => {
            let gone = remove_unreferenced_private_videos(cx, &texts(0)).await;
            json!(gone.unwrap())
        }
        "sign" => json!(sign_teacher_video(cx, text(0)).await),
        "toPrivate" => json!(to_private(cx, text(0), text(1)).await),
        "toPublic" => json!(to_public(cx, text(0), text(1)).await),
        "copyIn" => {
            let url = text(0).replace("{HOST}", cx.config.get("NEXT_PUBLIC_SUPABASE_URL").unwrap());
            json!(copy_public_video_to_private(cx, &url, text(1)).await)
        }
        "ownsOther" => {
            let url = text(0).replace("{HOST}", cx.config.get("NEXT_PUBLIC_SUPABASE_URL").unwrap());
            json!(owns_public_video(cx, &url, "p1").await)
        }
        "send" => ask(cx, args).await,
        other => panic!("{other}"),
    }
}

fn lines(fixture: &str) -> (Value, Vec<Value>) {
    let mut lines = fixture
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap());
    (lines.next().unwrap(), lines.collect())
}

async fn replay(url: Option<&str>, fixture: &str) {
    let (first, steps) = lines(fixture);
    let (host, heard) = servers();
    let cx = cx(
        url.unwrap_or("postgresql://nobody@127.0.0.1:9/nothing"),
        &host,
    );
    let mut admin = match url {
        Some(url) => {
            let mut admin = PgConnection::connect(url).await.unwrap();
            all_signed_in(&mut admin).await;
            Some(admin)
        }
        None => None,
    };
    for (n, case) in steps.iter().enumerate() {
        let (call, args) = (case["call"].as_str().unwrap(), &case["args"]);
        for statement in case["sql"].as_array().unwrap() {
            let statement =
                &first["statements"][usize::try_from(statement.as_u64().unwrap()).unwrap()];
            let statement = statement.as_str().unwrap().to_owned();
            let admin = admin.as_mut().unwrap();
            admin.execute(AssertSqlSafe(statement)).await.unwrap();
        }
        heard.lock().unwrap().files.clear();
        let got = if call == "lockedSend" {
            let teacher = args[0]["profileId"].as_str().unwrap();
            let mut other = PgConnection::connect(url.unwrap()).await.unwrap();
            other.execute("BEGIN").await.unwrap();
            sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
                .bind(format!("teacher-job-dm:{teacher}"))
                .execute(&mut other)
                .await
                .unwrap();
            let got = ask(&cx, args).await;
            other.execute("ROLLBACK").await.unwrap();
            got
        } else {
            step(&cx, &heard, call, args).await
        };
        let got: Value = serde_json::from_str(&got.to_string().replace(&host, "{HOST}")).unwrap();
        let mut wanted = case["answer"].clone();
        // TypeScript reads the name of the file for everybody. Here it leaves the database only for a school that may watch it now.
        if call == "thread" && wanted[17] == false {
            wanted[13] = Value::Null;
        }
        assert_eq!(got, wanted, "step {n}: {call} {args}");
        let asked = std::mem::take(&mut heard.lock().unwrap().files);
        let calls = case.get("calls").cloned().unwrap_or_else(|| json!([]));
        assert_eq!(Value::from(asked), calls, "step {n}: {call} {args}");
        if let Some(state) = case.get("state") {
            let sql = first["state"].as_str().unwrap().to_owned();
            let left: String = sqlx::query_scalar(AssertSqlSafe(sql))
                .fetch_one(admin.as_mut().unwrap())
                .await
                .unwrap();
            let left: Value = serde_json::from_str(&left).unwrap();
            assert_eq!(&left, state, "step {n}: rows after {call} {args}");
        }
    }
}

/// `TEACHERS_10_DB="$(fleetdb shared-lib_teachers-10)"`: a throwaway database with the site's tables. One test at a time.
fn database() -> String {
    let url = std::env::var("TEACHERS_10_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:") && url.contains("/eno_gate_u_"),
        "not a throwaway database"
    );
    url
}

#[tokio::test]
async fn files_move_as_in_the_typescript() {
    let fixture = include_str!("../tests/fixtures/shared-lib_teachers-10-files.jsonl");
    replay(None, fixture).await;
}

#[tokio::test]
async fn only_our_own_addresses_are_read() {
    let fixture = include_str!("../tests/fixtures/shared-lib_teachers-10-addresses.jsonl");
    replay(None, fixture).await;
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn rows_as_the_typescript() {
    for fixture in [
        include_str!("../tests/fixtures/shared-lib_teachers-10-db.jsonl"),
        include_str!("../tests/fixtures/shared-lib_teachers-10-asks.jsonl"),
    ] {
        replay(Some(&database()), fixture).await;
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn messages_as_the_typescript() {
    let fixture = include_str!("../tests/fixtures/shared-lib_teachers-10-send.jsonl");
    replay(Some(&database()), fixture).await;
}
