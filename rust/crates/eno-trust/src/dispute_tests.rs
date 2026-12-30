//! `w/shared-lib-10/oracle/dispute.ts` ran the TypeScript over the same rows, with the same stand-in for the storage server.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Instant,
};

use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::{Fetch, storage::Storage};
use serde_json::json;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

const PURE: &str = include_str!("../tests/fixtures/shared-lib-10-dispute-pure.jsonl");
const TABLES: [&str; 2] = [
    include_str!("../tests/fixtures/shared-lib-10-dispute-tables.jsonl"),
    include_str!("../tests/fixtures/shared-lib-10-dispute-sweep.jsonl"),
];
const CASES: &str = include_str!("../tests/fixtures/shared-lib-10-dispute.jsonl");
/// 2026-12-20, when the recording took place.
const NOW: i64 = 1_797_724_800_000;

static PUSHES: Mutex<Vec<Value>> = Mutex::new(Vec::new());
static ASKED: Mutex<Vec<Value>> = Mutex::new(Vec::new());

fn held(list: &Mutex<Vec<Value>>) -> MutexGuard<'_, Vec<Value>> {
    list.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The push would leave the computer.
pub(super) mod stand_in {
    use super::*;

    pub async fn send_push_to_profile(
        _: &Cx,
        to: Uuid,
        push: PushInput,
        delivery: &PushDelivery,
    ) -> Result<u32, DbError> {
        let plain = |text: Option<PushText>| match text {
            Some(PushText::Plain(text)) => text,
            other => panic!("{other:?}"),
        };
        assert_eq!((push.badge, push.silent, push.ring), (None, None, None));
        assert_eq!(*delivery, PushDelivery::default());
        let (title, body) = (plain(Some(push.title)), plain(push.body));
        let sent = json!([to, { "title": title, "body": body, "url": push.url, "tag": push.tag }]);
        held(&PUSHES).push(sent);
        Ok(1)
    }
}

fn at(ms: i64) -> DbTime {
    DbTime::from_millis(ms).unwrap()
}

/// `~1` stands for the account 1.
fn lines(recording: &str) -> impl Iterator<Item = Value> {
    let recording = recording.replace('~', "00000000-0000-4000-8000-00000000000");
    let lines: Vec<Value> = recording
        .lines()
        // Half an emoji, which JavaScript writes, becomes U+FFFD.
        .map(|line| json::parse(line).unwrap())
        .collect();
    lines.into_iter()
}

fn pure(recording: &str) -> usize {
    let mut checked = 0;
    for case in lines(recording) {
        let (args, want) = (&case[1], &case[2]);
        let got = match case[0].as_str().unwrap() {
            "path" => {
                let text = |i: usize| args[i].as_str().unwrap();
                json!(is_evidence_path(text(0), text(1)))
            }
            "stage" => {
                let (status, until) = (args[0].as_str().unwrap(), args[1].as_i64());
                let until = until.map(|ms| at(NOW + ms));
                json!([
                    stage(status, until, at(NOW)),
                    party_can_post(status, until, at(NOW))
                ])
            }
            "detail" => json!(detail_for_reported_side(args.as_str().unwrap())),
            other => panic!("{other}"),
        };
        assert_eq!(got, *want, "{case}");
        checked += 1;
    }
    checked
}

#[test]
fn paths_stages_and_details_as_in_typescript() {
    assert!(pure(PURE) > 300);
}

#[test]
fn every_notice_has_its_words() {
    let raw: Value =
        serde_json::from_str(include_str!("../../../contract/dispute-copy.json")).unwrap();
    assert_eq!(COPY.len(), 10);
    assert_eq!(raw.as_object().unwrap().len(), 10);
    for words in COPY.values() {
        for text in [
            &words.title.en,
            &words.title.vi,
            &words.body.en,
            &words.body.vi,
        ] {
            assert!(!text.is_empty());
        }
    }
}

#[test]
fn names_are_masked_as_in_typescript() {
    let masks: Vec<(String, Option<String>)> =
        serde_json::from_value(lines(TABLES[0]).next().unwrap()).unwrap();
    assert_eq!(masks.len(), 7);
    for (email, mask) in masks {
        assert_eq!(mask_email_handle(Some(&email)), mask, "{email}");
    }
}

/// Signs as the recording's server did: `missing` has no link, `gone` is not in the answer, `boom` is a failure. The last comes first.
fn storage_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut read = Vec::new();
            let (head, body) = loop {
                let mut piece = [0; 4096];
                let size = stream.read(&mut piece).unwrap();
                assert!(size > 0, "a request without an end");
                read.extend_from_slice(&piece[..size]);
                let text = String::from_utf8_lossy(&read);
                if let Some((head, body)) = text.split_once("\r\n\r\n")
                    && serde_json::from_str::<Value>(body).is_ok()
                {
                    break (head.to_owned(), body.to_owned());
                }
            };
            let first: Vec<&str> = head.split(' ').collect();
            held(&ASKED).push(json!([first[0], first[1], body]));
            let head = head.to_lowercase();
            assert!(head.contains("apikey: a-login-for-files"), "{head}");
            assert!(head.contains("authorization: bearer a-login-for-files"));
            let asked: Value = serde_json::from_str(&body).unwrap();
            let paths = asked["paths"].as_array().unwrap().iter().rev();
            let paths: Vec<&str> = paths.map(|path| path.as_str().unwrap()).collect();
            let link = |path: &&str| {
                let to = format!(
                    "/object/sign/evidence/{path}?token={}%2F+x",
                    asked["expiresIn"]
                );
                match path.contains("missing") {
                    true => json!({ "error": "no", "path": path, "signedURL": null }),
                    false => json!({ "error": null, "path": path, "signedURL": to }),
                }
            };
            let there = paths.iter().filter(|path| !path.contains("gone"));
            let (status, answer) = if paths.iter().any(|path| path.contains("boom")) {
                (
                    500,
                    json!({ "statusCode": "500", "error": "x", "message": "boom" }),
                )
            } else {
                (200, there.map(link).collect())
            };
            let answer = answer.to_string();
            let size = answer.len();
            write!(stream, "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {size}\r\n\r\n{answer}").unwrap();
        }
    });
    base
}

struct Run {
    cx: Cx,
    admin: PgConnection,
}

impl Run {
    async fn new() -> Self {
        let url = std::env::var("SHARED_LIB_10_DB").unwrap();
        let app = std::env::var("SHARED_LIB_10_APP").unwrap_or_else(|_| url.clone());
        for url in [&url, &app] {
            assert!(
                url.contains("@127.0.0.1:") && url.contains("/eno_gate_u_"),
                "not the throwaway database"
            );
        }
        let base = storage_server();
        let storage = Storage::new("https://sb.example.test", Some(&base), "a-login-for-files");
        let config = DbConfig::new(&app).unwrap().role_check(RoleCheck::Off);
        let cx = Cx {
            db: Db::open(&config).unwrap(),
            fetch: Fetch::public().unwrap(),
            bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
            storage: Some(storage.unwrap()),
            config: Arc::new(Config::default()),
        };
        let admin = PgConnection::connect(&url).await.unwrap();
        Self { cx, admin }
    }

    async fn sql(&mut self, sql: &str) {
        let sql = sqlx::raw_sql(AssertSqlSafe(sql.to_owned()));
        sql.execute(&mut self.admin).await.unwrap();
    }

    async fn fill(&mut self) {
        for kind in ["conversation", "listing", "profile", "seller"] {
            self.sql(&format!(
                r#"DROP INDEX IF EXISTS "Report_open_{kind}_unique""#
            ))
            .await;
        }
        self.sql(r#"TRUNCATE "Report", "DisputeMessage", "Notification", "Listing", "Seller", "Profile" CASCADE"#).await;
        for table in lines(TABLES[0]).skip(1).chain(lines(TABLES[1])) {
            let (name, keys, rows): (String, Vec<String>, Vec<Vec<Value>>) =
                serde_json::from_value(table).unwrap();
            let columns: Vec<String> = keys.iter().map(|key| format!(r#""{key}""#)).collect();
            let columns = columns.join(", ");
            let rows = rows
                .into_iter()
                .map(|row| keys.iter().cloned().zip(row).collect::<Value>());
            let sql = format!(
                r#"INSERT INTO "{name}" ({columns}) SELECT {columns} FROM jsonb_populate_recordset(NULL::"{name}", $1::jsonb)"#
            );
            sqlx::query(AssertSqlSafe(sql))
                .bind(rows.collect::<Value>().to_string())
                .execute(&mut self.admin)
                .await
                .unwrap();
        }
    }

    async fn json(&mut self, sql: &str, known: &[String]) -> Vec<Value> {
        let rows: Vec<String> = sqlx::query_scalar(AssertSqlSafe(sql.to_owned()))
            .bind(known)
            .fetch_all(&mut self.admin)
            .await
            .unwrap();
        rows.iter()
            .map(|row| serde_json::from_str(row).unwrap())
            .collect()
    }

    async fn ids(&mut self, table: &str) -> Vec<String> {
        sqlx::query_scalar(AssertSqlSafe(format!(r#"SELECT id FROM "{table}""#)))
            .fetch_all(&mut self.admin)
            .await
            .unwrap()
    }
}

fn person(value: &Value) -> Option<Uuid> {
    value.as_str().map(|id| id.parse().unwrap())
}

fn party(value: &Value) -> Role {
    match value.as_str().unwrap() {
        "reporter" => Role::Reporter,
        "respondent" => Role::Respondent,
        other => panic!("{other}"),
    }
}

fn case_of(value: &Value) -> ReportRef<'_> {
    ReportRef {
        id: value["id"].as_str().unwrap(),
        reporter: person(&value["reporterProfileId"]),
        target: person(&value["targetProfileId"]),
        target_seller: value["targetSellerId"].as_str(),
    }
}

/// `PARTY_SELECT`, for the owner of the database.
const PARTY_REPORT: &str = r#"SELECT id, reason, detail, severity, status, "reporterProfileId", "targetProfileId", "targetSellerId", "listingId",
    "conversationId", "evidenceUntil", "lastMessageAt", "decisionNote", "sellerResponse", "sellerRespondedAt",
    "appealNote", "appealImages", "appealedAt", "resolvedBy", "resolvedAt", "createdAt"
    FROM "Report" WHERE id = $1"#;

/// A session with the id of its person.
fn own(me: Uuid) -> Own {
    Own {
        id: me,
        session: Some(me),
    }
}

/// What the call answers, as the recording has it. A message that was written is `written` and its row.
async fn answer(cx: &Cx, call: &str, args: &Value) -> Result<(Value, Option<Written>), DbError> {
    let text = |i: usize| args[i].as_str().unwrap();
    let images = |i: usize| -> Vec<String> { serde_json::from_value(args[i].clone()).unwrap() };
    let written = |row: Option<Written>| (json!(row.as_ref().map(|_| "written")), row);
    let value = match call {
        "sweep" => json!(sweep_windows(cx, at(args[0].as_i64().unwrap())).await?),
        "notify" => {
            let notice: Notice = serde_json::from_value(args[2].clone()).unwrap();
            notify(cx, person(&args[0]).unwrap(), text(1), notice).await;
            Value::Null
        }
        "timeline" => {
            let report = sqlx::query_as(PARTY_REPORT).bind(text(0));
            let report: PartyReport = report.fetch_one(&cx.db).await?;
            let audience = match text(1) {
                "admin" => Audience::Admin,
                _ => Audience::Party(party(&args[1])),
            };
            let ttl = u32::try_from(args[2].as_u64().unwrap()).unwrap();
            let messages = messages(cx, &report.id).await?;
            json!(timeline(cx, &report, messages, ttl, audience).await)
        }
        "sign" => json!(sign_evidence_urls(cx, images(0), 600).await),
        "submitted" => {
            json!(party_has_submitted(cx, text(0), person(&args[1]).unwrap()).await?)
        }
        "respondent" => json!(respondent(cx, &case_of(&args[0])).await?),
        "add" => {
            let role = match text(2) {
                "admin" => SenderRole::Admin,
                "system" => SenderRole::System,
                _ => party(&args[2]).into(),
            };
            let images = images(4);
            let message = NewMessage {
                sender: person(&args[1]),
                role,
                body: text(3),
                images: &images,
            };
            let row = add_message(cx, &case_of(&args[0]), &message, args[5] == true).await?;
            return Ok(written(Some(row)));
        }
        other => panic!("{other}"),
    };
    Ok((value, None))
}

/// A row that was written during the run has another id and time in every run: `new` and `now`, as in the recording.
fn unnamed(mut value: Value) -> Value {
    let is_now = |time: &Value| time.as_str().is_some_and(|time| time > "2026-12-26T");
    if let Value::Array(list) = &mut value {
        for item in list {
            *item = unnamed(item.take());
        }
    } else if let Value::Object(fields) = &mut value {
        if fields.get("at").is_some_and(is_now) {
            fields.insert("id".to_owned(), json!("new"));
            fields.insert("at".to_owned(), json!("now"));
        }
        if fields.get("lastMessageAt").is_some_and(is_now) {
            fields.insert("lastMessageAt".to_owned(), json!("now"));
        }
    }
    value
}

fn sorted(mut list: Vec<Value>) -> Value {
    list.sort_by_key(Value::to_string);
    list.into()
}

/// `SHARED_LIB_10_DB="$(fleetdb shared-lib-10)"`; the tables it uses are emptied. `SHARED_LIB_10_APP`: the login of the service that
/// `oracle/role.sh` makes, for everything the code itself reads and writes. `SHARED_LIB_10_FULL` names the folder with the unpacked
/// `oracle/full/*.gz`, to run instead.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_cases_as_typescript() {
    let mut run = Run::new().await;
    let recording = std::env::var("SHARED_LIB_10_FULL").map_or_else(
        |_| CASES.to_owned(),
        |folder| {
            let read = |name: &str| std::fs::read_to_string(format!("{folder}/{name}.jsonl"));
            assert!(pure(&read("dispute-pure").unwrap()) > 4000);
            read("dispute").unwrap()
        },
    );
    run.fill().await;
    let mut said = run.ids("DisputeMessage").await;
    let mut rung = run.ids("Notification").await;
    let (mut checked, mut written) = (0, 0);
    for case in lines(&recording) {
        let (call, args) = (case["call"].as_str().unwrap(), &case["args"]);
        // What a party reads and writes is the work of the database's functions: eno-chat, routes/disputes_tests.rs.
        if matches!(call, "load" | "name") {
            continue;
        }
        // A statement only leaves its row here, for the timelines after it.
        if call == "once" {
            for row in case["messages"].as_array().unwrap() {
                sqlx::query(
                    r#"INSERT INTO "DisputeMessage" (id, "reportId", "senderProfileId", "senderRole", body, images)
                       VALUES ($1, $2, $3, $4, $5, $6)"#,
                )
                .bind(cuid())
                .bind(row[0].as_str())
                .bind(person(&row[1]))
                .bind(row[2].as_str())
                .bind(row[3].as_str())
                .bind(row[4].as_str())
                .execute(&mut run.admin)
                .await
                .unwrap();
            }
            said = run.ids("DisputeMessage").await;
            continue;
        }
        if call == "sql" {
            run.sql(args[0].as_str().unwrap()).await;
            continue;
        }
        held(&PUSHES).clear();
        held(&ASKED).clear();
        let (out, row) = match answer(&run.cx, call, args).await {
            Ok(answer) => answer,
            Err(_) => (json!({ "throws": true }), None),
        };
        // The order of the keys too.
        assert_eq!(unnamed(out).to_string(), case["out"].to_string(), "{case}");

        let messages = r#"SELECT json_build_array(m.id, to_char(m."createdAt", 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'), json_build_array(m."reportId", m."senderProfileId", m."senderRole",
              m.body, m.images, r."lastMessageAt" IS NOT DISTINCT FROM m."createdAt"))::text
            FROM "DisputeMessage" m JOIN "Report" r ON r.id = m."reportId" WHERE m.id <> ALL($1)"#;
        let mut new = run.json(messages, &said).await;
        if let Some(row) = row {
            assert_eq!(new[0][0], row.id);
            assert_eq!(new[0][1], row.created_at.to_string());
            written += 1;
        }
        said.extend(new.iter().map(|m| m[0].as_str().unwrap().to_owned()));
        let new: Vec<Value> = new.iter_mut().map(|m| m[2].take()).collect();
        assert_eq!(Value::from(new), case["messages"], "{case}");

        let there: bool = sqlx::query_scalar(r#"SELECT to_regclass('"Notification"') IS NOT NULL"#)
            .fetch_one(&mut run.admin)
            .await
            .unwrap();
        let mut bells = Vec::new();
        if there {
            let sql = r#"SELECT json_build_array(id, json_build_array("recipientId", type, title, body, "actorName", "conversationId",
                  "listingId", url, read))::text FROM "Notification" WHERE id <> ALL($1)"#;
            bells = run.json(sql, &rung).await;
        }
        rung.extend(bells.iter().map(|n| n[0].as_str().unwrap().to_owned()));
        let bells = bells.iter_mut().map(|n| n[1].take()).collect();
        assert_eq!(sorted(bells), case["notices"], "{case}");

        let started = Instant::now();
        let expected = case["pushes"].as_array().unwrap().len();
        while held(&PUSHES).len() < expected && started.elapsed().as_secs() < 5 {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        assert_eq!(sorted(held(&PUSHES).clone()), case["pushes"], "{case}");
        assert_eq!(Value::from(held(&ASKED).clone()), case["asked"], "{case}");
        checked += 1;
    }
    assert!(checked > 80 && written > 5, "{checked} {written}");
    eprintln!("{checked} calls compared, {written} messages written");

    one_statement_of_many(&mut run).await;
    without_storage(&run.cx).await;
}

/// Eight posts at the same moment, and the lock is the one the TypeScript takes.
async fn one_statement_of_many(run: &mut Run) {
    let sender = Uuid::from_u128(0x4000_8000_0000_0000_0001);
    run.sql(&format!(
        r#"DELETE FROM "DisputeMessage" WHERE "reportId" = 'r1';
           UPDATE "Report" SET "reporterProfileId" = '{sender}', status = 'open', "evidenceUntil" = now() + interval '1 day' WHERE id = 'r1';
           INSERT INTO auth.users (id) VALUES ('{sender}') ON CONFLICT DO NOTHING;
           INSERT INTO auth.sessions (id, user_id) VALUES ('{sender}', '{sender}') ON CONFLICT DO NOTHING"#
    ))
    .await;
    let post = |cx: Cx| async move {
        let stated = add_own_statement(&cx, own(sender), "r1", "x", &[]).await;
        usize::from(matches!(stated.unwrap(), Stated::Made(_)))
    };
    let hold = format!("SELECT pg_advisory_lock(hashtext('dispute-stmt:r1:{sender}'))");
    run.sql(&hold).await;
    let posts: Vec<_> = (0..8).map(|_| tokio::spawn(post(run.cx.clone()))).collect();
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(posts.iter().all(|post| !post.is_finished()));
    run.sql("SELECT pg_advisory_unlock_all()").await;
    let mut kept = 0;
    for post in posts {
        kept += post.await.unwrap();
    }
    assert_eq!(kept, 1);
}

/// Without a login for files, or without an answer, a private path is not shown.
async fn without_storage(cx: &Cx) {
    let images = vec![
        "disputes/r1/a.webp".to_owned(),
        "https://x.test/q".to_owned(),
    ];
    let nobody = Storage::new("https://sb.example.test", Some("http://127.0.0.1:9"), "k").unwrap();
    for storage in [None, Some(nobody)] {
        let cx = Cx {
            storage,
            ..cx.clone()
        };
        let shown = sign_evidence_urls(&cx, images.clone(), SIGNED_FOR_S).await;
        assert_eq!(shown, ["https://x.test/q"]);
    }
}
