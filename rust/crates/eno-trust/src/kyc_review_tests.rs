#![allow(clippy::unwrap_used, clippy::panic)]

use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    time::Duration,
};

use eno_db::{
    BoxFuture, DbConfig, RoleCheck,
    sqlx::{AssertSqlSafe, Connection, PgConnection},
};

use eno_core::cx::Config;

use super::*;
use crate::compliance_identity_effects::CardSync;

const NOW: &str = "2026-08-20T03:00:00.000Z";
const PEOPLE: [&str; 2] = [
    "00000000-0000-4000-8000-000000000001",
    "00000000-0000-4000-8000-000000000002",
];

fn moment(text: &str) -> DbTime {
    #[allow(clippy::cast_possible_truncation)]
    DbTime::from_millis(js_compat::date::parse(text).unwrap() as i64).unwrap()
}

#[test]
fn a_day_in_vietnam() {
    let day = |text| ict_date(moment(text)).unwrap();
    assert_eq!(day("2030-12-30T17:00:00.000Z"), "2030-12-31");
    assert_eq!(day("2030-12-30T16:59:59.999Z"), "2030-12-30");
}

#[test]
fn nothing_personal_in_a_debug_text() {
    let input = CorrectionInput {
        verification_id: "iv1".to_owned(),
        admin: "staff@example.com".to_owned(),
        nationality: Some("SWE".to_owned()),
        residence_country: None,
        note: "private".to_owned(),
        now: moment(NOW),
    };
    assert_eq!(format!("{input:?}"), "CorrectionInput { .. }");
    let links = Captures {
        document_url: Some("https://files.test/x".to_owned()),
        selfie_url: None,
    };
    assert_eq!(format!("{links:?}"), "Captures { .. }");
}

/// Nobody here is a teacher.
struct NoTeachers;

impl IdentitySideEffects for NoTeachers {
    fn sync_card(&self, _: Uuid, _: DbTime) -> BoxFuture<'_, Result<Option<CardSync>, Error>> {
        Box::pin(async { Ok(None) })
    }
    fn clear_orphans(&self) -> BoxFuture<'_, Result<Vec<String>, Error>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn count_orphans(&self) -> BoxFuture<'_, Result<u64, Error>> {
        Box::pin(async { Ok(0) })
    }
}

/// A storage of this machine. The first letter of a picture's name says what it does with it: b gone, c no answer, d there but no link.
fn storage() -> Storage {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let (mut head, mut length) = (String::new(), 0);
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    if line.trim().is_empty() {
                        break;
                    }
                    if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                        length = n.trim().parse().unwrap();
                    }
                    if head.is_empty() {
                        head = line;
                    }
                }
                let mut sent = vec![0; length];
                std::io::Read::read_exact(&mut reader, &mut sent).unwrap();
                let (status, body) = reply(&head, &sent);
                let length = body.len();
                write!(stream, "HTTP/1.1 {status} X\r\ncontent-length: {length}\r\ncontent-type: application/json\r\nconnection: close\r\n\r\n{body}").unwrap();
            });
        }
    });
    Storage::new("https://files.test", Some(&origin), "a-login").unwrap()
}

fn reply(head: &str, sent: &[u8]) -> (u16, String) {
    let path = head.split(' ').nth(1).unwrap();
    let missing = r#"{"statusCode":"404","error":"not_found","message":"Object not found"}"#;
    let picture = |path: &str| {
        let name = path.rsplit('/').next().unwrap();
        name.split_once('-').unwrap().1.chars().next().unwrap()
    };
    let bucket = "business-verification";
    if let Some(path) = path.strip_prefix(&format!("/storage/v1/object/info/{bucket}/")) {
        return match picture(path) {
            'b' => (400, missing.to_owned()),
            'c' => (500, "no".to_owned()),
            _ => (200, "{}".to_owned()),
        };
    }
    let path = path.strip_prefix("/storage/v1").unwrap();
    assert!(
        path.starts_with(&format!("/object/sign/{bucket}/")),
        "{path}"
    );
    if matches!(picture(path), 'b'..='d') {
        return (400, missing.to_owned());
    }
    let sent: Value = serde_json::from_slice(sent).unwrap();
    let link = format!("{path}?token=t{}", sent["expiresIn"]);
    (200, json!({ "signedURL": link }).to_string())
}

fn url() -> String {
    throwaway(std::env::var("ADMIN_IDENTITY_2_DB").unwrap())
}

fn throwaway(url: String) -> String {
    assert!(url.contains("@127.0.0.1:5571/eno_gate_u_"));
    url
}

/// `ADMIN_IDENTITY_2_LOGIN`: the same database with the login of `oracle/role.sh`, for the code alone; without it the owner's.
fn login() -> String {
    std::env::var("ADMIN_IDENTITY_2_LOGIN").map_or_else(|_| url(), throwaway)
}

/// The queue writes the condition out that the counts share.
#[test]
fn the_queue_is_what_is_counted() {
    let condition = format!(
        " WHERE {} ORDER BY ",
        crate::kyc_queue_where::KYC_QUEUE_WHERE
    );
    assert!(QUEUE.contains(&condition));
    assert!(!QUEUE.contains('*'));
}

async fn context(files: Option<Storage>, set: &[(&str, &str)]) -> Cx {
    let config = DbConfig::new(&login()).unwrap().role_check(RoleCheck::Off);
    let set = set
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()));
    Cx {
        db: Db::connect(&config).await.unwrap(),
        fetch: eno_fetch::Fetch::inside(eno_fetch::HangUp::Fails, &["http://127.0.0.1:1"]).unwrap(),
        bridge: eno_bridge::Bridge::new("http://127.0.0.1:1", &"x".repeat(32)).unwrap(),
        storage: files,
        config: Arc::new(eno_core::cx::Config::new(set)),
    }
}

fn settings(env: &Value) -> Config {
    let mut set = vec![(
        "NEXT_PUBLIC_ENO_EDITION".to_owned(),
        "marketplace".to_owned(),
    )];
    if env["pepper"] != json!(false) {
        set.push(("IDENTITY_HASH_PEPPER".to_owned(), "pepper-".repeat(6)));
    }
    if let Some(sources) = env["sources"].as_str() {
        set.push(("PAYMENTS_ADDRESS_SOURCES".to_owned(), sources.to_owned()));
    }
    Config::new(set)
}

/// `#{number|issuer}` stands for the hash of it.
fn with_hashes(config: &Config, line: &str) -> String {
    let mut parts = line.split("#{");
    let mut out = parts.next().unwrap().to_owned();
    for part in parts {
        let (token, rest) = part.split_once('}').unwrap();
        let (number, issuer) = token.split_once('|').unwrap();
        out += &hmac_subject(config, number, Some(issuer)).unwrap();
        out += rest;
    }
    out
}

fn owned(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

fn refused(code: &str) -> Value {
    json!({ "ok": false, "code": code })
}

async fn answer_of(ctx: &Cx, case: &Value) -> Result<Value, Error> {
    let input = &case["input"];
    let text = |name: &str| owned(&input[name]);
    let id = text("verificationId").unwrap_or_default();
    let admin = text("admin").unwrap_or_default();
    let now = moment(case["now"].as_str().unwrap_or(NOW));
    Ok(match case["op"].as_str().unwrap() {
        "review" => {
            let input = ReviewInput {
                verification_id: id,
                admin,
                decision: match input["decision"].as_str() {
                    Some("reject") => Decision::Reject,
                    _ => Decision::Approve,
                },
                note: text("note"),
                nationality: text("nationality"),
                passport_number: text("passportNumber"),
                document_expiry: text("documentExpiry"),
                now,
            };
            match review_kyc_case(ctx.clone(), Arc::new(NoTeachers), input).await? {
                Ok(done) => json!({ "ok": true, "status": done.as_str() }),
                Err(code) => refused(code.as_str()),
            }
        }
        "correct" => {
            let input = CorrectionInput {
                verification_id: id,
                admin,
                nationality: text("nationality"),
                residence_country: text("residenceCountry"),
                note: text("note").unwrap_or_default(),
                now,
            };
            match correct_verified_identity(ctx.clone(), input).await? {
                Ok(changed) => json!({ "ok": true, "changed": changed }),
                Err(code) => refused(code.as_str()),
            }
        }
        "resign" => json!(resign_kyc_captures(ctx, &id).await?),
        _ => json!(list_kyc_queue(ctx, input["limit"].as_i64().unwrap_or(50)).await?),
    })
}

/// The recordings are written with short names for the texts that come again and again; the first line lists them.
fn cases(text: &str) -> (Value, Vec<String>) {
    let mut lines = text.lines();
    let mut head: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    let names: Vec<(String, String)> =
        serde_json::from_value(head["names"].take()).unwrap_or_default();
    let long = |line: &str| {
        let long = |line: String, (short, long): &(String, String)| line.replace(short, long);
        names.iter().rev().fold(line.to_owned(), long)
    };
    (head, lines.map(long).collect())
}

/// `oracle/db.ts` ran the TypeScript on these rows: the answer, the rows left, the profile, the bell and the audit log must be equal.
/// Each wallet asked for is one line of the log: `oracle/run.sh` counts them.
/// `KYC_REVIEW_CASES` names the full recording, to be run as well.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_leaves_what_the_typescript_does() {
    let mut texts = vec![
        include_str!("../tests/fixtures/area-admin-identity-2-review.jsonl").to_owned(),
        include_str!("../tests/fixtures/area-admin-identity-2-correct.jsonl").to_owned(),
    ];
    if let Ok(path) = std::env::var("KYC_REVIEW_CASES") {
        texts.push(std::fs::read_to_string(path).unwrap());
    }
    let files = storage();
    let hashing = settings(&Value::Null);
    let mut ctx = context(None, &[]).await;
    let mut raw = PgConnection::connect(&url()).await.unwrap();
    let (mut compared, mut wrong, mut differ, mut wallets) = (0, Vec::new(), 0, 0);
    for text in texts {
        let (head, lines) = cases(&text);
        let sql =
            |name: &str| -> Vec<String> { serde_json::from_value(head[name].clone()).unwrap() };
        let (clear, fill, left) = (sql("clear"), sql("fill"), sql("left"));
        for statement in sql("sql") {
            sqlx::raw_sql(AssertSqlSafe(statement))
                .execute(&mut raw)
                .await
                .unwrap();
        }
        for (n, line) in lines.iter().enumerate() {
            let case: Value = serde_json::from_str(&with_hashes(&hashing, line)).unwrap();
            for statement in &clear {
                sqlx::raw_sql(AssertSqlSafe(statement.clone()))
                    .execute(&mut raw)
                    .await
                    .unwrap();
            }
            for (statement, rows) in fill.iter().zip(["people", "rows"]) {
                let filled =
                    sqlx::query(AssertSqlSafe(statement.clone())).bind(case[rows].to_string());
                filled.execute(&mut raw).await.unwrap();
            }
            ctx.config = Arc::new(settings(&case["env"]));
            ctx.storage = (case["env"]["storage"] != json!(false)).then(|| files.clone());
            let got = answer_of(&ctx, &case)
                .await
                .unwrap_or_else(|_| json!({ "throws": true }));
            let mut rows = Vec::new();
            for statement in &left {
                let text: String = sqlx::query_scalar(AssertSqlSafe(statement.clone()))
                    .fetch_one(&mut raw)
                    .await
                    .unwrap();
                rows.push(serde_json::from_str::<Value>(&text).unwrap());
            }
            // A stored hash that is none makes `timingSafeEqual` throw; here the number does not match.
            let stored = case["rows"][0]["hash"].as_str().unwrap_or_default();
            let mut answer = case["answer"].clone();
            if case["rows"][0]["method"] == "passport_manual"
                && !stored.starts_with(|c: char| c.is_ascii_hexdigit())
            {
                assert_eq!(answer, json!({ "throws": true }));
                answer = refused("number_mismatch");
                differ += 1;
            }
            // As text for the answers, which holds the order of the fields too.
            let (said, wanted) = (got.to_string(), answer.to_string());
            if said != wanted || Value::from(rows.clone()) != case["left"] {
                wrong.push(format!(
                    "{n}: {line}\n  got {got}\n  left {}",
                    Value::from(rows)
                ));
            }
            compared += 1;
            wallets += case["wallets"].as_u64().unwrap();
        }
    }
    println!(
        "{compared} cases, {differ} differ on purpose, {wallets} wallets asked for, {} wrong",
        wrong.len()
    );
    assert!(
        wrong.is_empty(),
        "{}",
        wrong[..wrong.len().min(3)].join("\n")
    );
    assert!(compared >= 269);
}

async fn one_case(raw: &mut PgConnection, status: &str) {
    for statement in [
        "DROP TRIGGER IF EXISTS t_iv ON identity_verifications",
        r#"DROP TRIGGER IF EXISTS t_p ON "Profile""#,
        "DELETE FROM identity_verifications",
        r#"DELETE FROM "Profile""#,
        "TRUNCATE compliance_audit",
    ] {
        sqlx::raw_sql(statement).execute(&mut *raw).await.unwrap();
    }
    let person = Uuid::parse_str(PEOPLE[0]).unwrap();
    sqlx::query(r#"INSERT INTO "Profile" (id, email, "displayName", "unsubscribeToken", "updatedAt") VALUES ($1, 'p1@example.com', 'Anna', 'u', now())"#)
        .bind(person)
        .execute(&mut *raw)
        .await
        .unwrap();
    let path =
        |kind: &str| format!("{person}/identity/{kind}-a1111111-2222-4333-8444-555555555555.jpg");
    let evidence = json!({ "documentPath": path("document"), "selfiePath": path("selfie") });
    sqlx::query(r#"INSERT INTO identity_verifications (id, "profileId", tier, method, status, "subjectHash", "decidedAt", evidence) VALUES ('iv1', $1, 'A', 'cccd', $2, $3, $4, $5::text::jsonb)"#)
        .bind(person)
        .bind(status)
        .bind("0".repeat(64))
        .bind((status == "verified").then(|| moment("2026-08-01T00:00:00.000Z")))
        .bind(evidence.to_string())
        .execute(raw)
        .await
        .unwrap();
}

fn correction(country: &str) -> CorrectionInput {
    CorrectionInput {
        verification_id: "iv1".to_owned(),
        admin: "staff@example.com".to_owned(),
        nationality: Some(country.to_owned()),
        residence_country: None,
        note: "n".to_owned(),
        now: moment(NOW),
    }
}

/// Waits until a second connection waits for a lock.
async fn somebody_waits(raw: &mut PgConnection) {
    for _ in 0..200 {
        let waiting: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() AND wait_event_type = 'Lock'",
        )
        .fetch_one(&mut *raw)
        .await
        .unwrap();
        if waiting > 0 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("nobody waits");
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn two_at_one_moment() {
    let ctx = context(Some(storage()), &[]).await;
    let mut raw = PgConnection::connect(&url()).await.unwrap();

    // Two reviewers: one decides, and the case keeps what that one wrote.
    for _ in 0..10 {
        one_case(&mut raw, "pending").await;
        let review = |decision| {
            let input = ReviewInput {
                verification_id: "iv1".to_owned(),
                admin: format!("{decision:?}"),
                decision,
                note: None,
                nationality: None,
                passport_number: None,
                document_expiry: None,
                now: moment(NOW),
            };
            review_kyc_case(ctx.clone(), Arc::new(NoTeachers), input)
        };
        let (yes, no) = tokio::join!(review(Decision::Approve), review(Decision::Reject));
        let (yes, no) = (yes.unwrap(), no.unwrap());
        let winner = match (yes, no) {
            (Ok(Reviewed::Verified), Err(ReviewRefusal::NotPending)) => "Approve",
            (Err(ReviewRefusal::NotPending), Ok(Reviewed::Rejected)) => "Reject",
            other => panic!("{other:?}"),
        };
        let by: String = sqlx::query_scalar(r#"SELECT "decidedBy" FROM identity_verifications"#)
            .fetch_one(&mut raw)
            .await
            .unwrap();
        assert_eq!(by, winner);
    }

    // An erasure in the middle of a correction stands.
    one_case(&mut raw, "verified").await;
    let mut other = PgConnection::connect(&url()).await.unwrap();
    let mut erasure = other.begin().await.unwrap();
    sqlx::raw_sql("UPDATE identity_verifications SET evidence = '{}'")
        .execute(&mut *erasure)
        .await
        .unwrap();
    let work = tokio::spawn(correct_verified_identity(ctx.clone(), correction("SWE")));
    somebody_waits(&mut raw).await;
    erasure.commit().await.unwrap();
    assert_eq!(
        work.await.unwrap().unwrap(),
        Err(CorrectionRefusal::Conflict)
    );
    let left: (Option<String>, String) =
        sqlx::query_as("SELECT nationality, evidence::text FROM identity_verifications")
            .fetch_one(&mut raw)
            .await
            .unwrap();
    assert_eq!(left, (None, "{}".to_owned()));
}

/// ⚠️ A fault of the TypeScript that is kept (its repair comes there first): a correction that waits for the audit lock reads the log as it
/// was before the wait, so two entries name the same one before them. When this fails because the fault is repaired, turn it round.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_correction_that_waits_forks_the_audit_log() {
    let ctx = context(None, &[]).await;
    let mut raw = PgConnection::connect(&url()).await.unwrap();
    one_case(&mut raw, "verified").await;
    let mut other = PgConnection::connect(&url()).await.unwrap();
    let mut append = other.begin().await.unwrap();
    sqlx::raw_sql("SELECT pg_advisory_xact_lock(hashtext('compliance_audit'))")
        .execute(&mut *append)
        .await
        .unwrap();
    let work = tokio::spawn(correct_verified_identity(ctx.clone(), correction("SWE")));
    somebody_waits(&mut raw).await;
    sqlx::query(r#"INSERT INTO compliance_audit ("actorType", action, "subjectType", "subjectId", detail, "rowHash") VALUES ('system', 'x', 'profile', 'x', '{}', $1)"#)
        .bind("1".repeat(64))
        .execute(&mut *append)
        .await
        .unwrap();
    append.commit().await.unwrap();
    assert_eq!(work.await.unwrap().unwrap(), Ok(true));
    let before: Vec<Option<String>> =
        sqlx::query_scalar(r#"SELECT "prevHash" FROM compliance_audit ORDER BY id"#)
            .fetch_all(&mut raw)
            .await
            .unwrap();
    assert_eq!(before, [None, None]);
}
