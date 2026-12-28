//! What the TypeScript answered and left in the database (`oracle/db.ts`) against `kyc_service.rs`.
#![allow(clippy::unwrap_used, clippy::panic)]

use eno_core::cx::Config;
use eno_db::{
    BoxFuture, Db, DbConfig, RoleCheck,
    sqlx::{AssertSqlSafe, Connection, PgConnection},
};
use serde_json::json;

use super::*;
use crate::compliance_identity_effects::CardSync;

/// The year of the recording: it decides the century of the dates in the lines.
const YEAR: i32 = 2026;

/// The recordings are written with short names for the texts that come again and again, and without what most cases share; the first line
/// has both. `KYC_SUBMIT_CASES` names the full recording, to be run as well.
fn recordings() -> Vec<(Value, Vec<Value>)> {
    let mut texts = vec![
        include_str!("../tests/fixtures/area-seller-2-1.jsonl").to_owned(),
        include_str!("../tests/fixtures/area-seller-2-2.jsonl").to_owned(),
    ];
    if let Ok(path) = std::env::var("KYC_SUBMIT_CASES") {
        texts.push(std::fs::read_to_string(path).unwrap());
    }
    texts.iter().map(|text| cases(text)).collect()
}

fn cases(text: &str) -> (Value, Vec<Value>) {
    let mut lines = text.lines();
    let mut head: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    let names: Vec<(String, String)> =
        serde_json::from_value(head["names"].take()).unwrap_or_default();
    let whole = |line: &str| {
        let long = |line: String, (short, long): &(String, String)| line.replace(short, long);
        let line = names.iter().rev().fold(line.to_owned(), long);
        let mut case = head["usual"].clone();
        let own: Value = serde_json::from_str(&line).unwrap();
        for (name, value) in own.as_object().unwrap() {
            case[name] = value.clone();
        }
        case
    };
    let cases = lines.map(whole).collect();
    (head, cases)
}

/// Days that no column takes. Here they are no dates.
fn before_year_one(case: &Value) -> bool {
    let day = case["body"]["documentExpiry"].as_str().unwrap_or_default();
    case["body"]["tier"] == "B"
        && (day.starts_with("0000") || day == "0001-01-01")
        && matches!(case["answer"].as_str(), Some("throws" | "rejected"))
}

/// A NUL in what is filed: the body is refused.
fn nul_in_what_is_filed(case: &Value) -> bool {
    ["surname", "givenNames", "nationality", "consentVersion"]
        .iter()
        .any(|name| {
            let text = case["body"][*name].as_str();
            text.is_some_and(|text| text.contains('\0'))
        })
}

fn person(case: &Value) -> Uuid {
    let who = &case["who"];
    format!("00000000-0000-4000-8000-00000000000{who}")
        .parse()
        .unwrap()
}

#[test]
fn the_body_and_what_is_refused_for_free() {
    let (mut refused, mut free, mut paid, mut nul) = (0, 0, 0, 0);
    for case in recordings().into_iter().flat_map(|(_, cases)| cases) {
        let answer = case["answer"].as_str().unwrap();
        let input = KycSubmitInput::from_json(&case["body"]);
        if nul_in_what_is_filed(&case) {
            assert!(input.is_none() && answer != "ok", "{case}");
            nul += 1;
            continue;
        }
        assert_eq!(input.is_none(), answer == "invalid_body", "{case}");
        let Some(input) = input else {
            refused += 1;
            continue;
        };
        let key = json!(format!("idv:challenge:{}", person(&case)));
        let had = case["kv"].as_array().unwrap().iter().any(|r| r["k"] == key);
        let kept = case["left"][2].as_array().unwrap().contains(&key);
        let read = read_document(&input, YEAR).err();
        if before_year_one(&case) {
            assert_eq!(read, Some(KycSubmitError::DocumentDetailsMissing));
        } else if had && kept {
            assert_eq!(read.map(KycSubmitError::as_str), Some(answer), "{case}");
            free += 1;
        } else {
            assert_eq!(read, None, "{case}");
            paid += 1;
        }
    }
    assert!(
        refused >= 30 && free >= 35 && paid >= 150 && nul >= 2,
        "{refused} {free} {paid} {nul}"
    );
}

#[test]
fn nothing_personal_in_a_debug_text() {
    let (_, cases) = recordings().remove(0);
    let input = KycSubmitInput::from_json(&cases[0]["body"]).unwrap();
    assert_eq!(format!("{input:?}"), "KycSubmitInput { .. }");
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

fn url() -> String {
    let url = std::env::var("AREA_SELLER_2_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    url
}

fn settings(pepper: bool) -> Arc<Config> {
    let pepper = pepper.then(|| ("IDENTITY_HASH_PEPPER".to_owned(), "pepper-".repeat(6)));
    Arc::new(Config::new(pepper))
}

/// `#{number|issuer}` stands for the hash of it.
fn with_hashes(config: &Config, rows: &Value) -> String {
    let rows = rows.to_string();
    let mut parts = rows.split("#{");
    let mut out = parts.next().unwrap().to_owned();
    for part in parts {
        let (token, rest) = part.split_once('}').unwrap();
        let (number, issuer) = token.split_once('|').unwrap();
        out += &hmac_subject(config, number, Some(issuer)).unwrap();
        out += rest;
    }
    out
}

async fn answer_of(ctx: &Cx, case: &Value, now: DbTime) -> String {
    let Some(input) = KycSubmitInput::from_json(&case["body"]) else {
        return "invalid_body".to_owned();
    };
    let account = case["account"].as_str().unwrap().to_owned();
    let fx = Arc::new(NoTeachers);
    match submit_kyc_for_review(ctx.clone(), fx, person(case), account, input, now).await {
        Err(_) => "throws".to_owned(),
        Ok(Err(code)) => code.as_str().to_owned(),
        Ok(Ok(case)) => {
            let there: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM identity_verifications WHERE id = $1)",
            )
            .bind(case.verification_id)
            .fetch_one(&ctx.db)
            .await
            .unwrap();
            if there { "ok" } else { "bad" }.to_owned()
        }
    }
}

/// The answer, the rows of all identities, the status on the profiles and the challenges left must be those of the TypeScript.
/// It needs `consume_challenge` (area:seller#1), the hash and the recompute (shared:lib/compliance#2) and what they call.
#[tokio::test]
#[ignore = "needs a throwaway database, and consume_challenge (area:seller#1)"]
async fn answers_and_leaves_what_the_typescript_does() {
    let mut raw = PgConnection::connect(&url()).await.unwrap();
    let config = DbConfig::new(&url()).unwrap().role_check(RoleCheck::Off);
    let mut ctx = Cx {
        db: Db::connect(&config).await.unwrap(),
        fetch: eno_fetch::Fetch::inside(eno_fetch::HangUp::Fails, &["http://127.0.0.1:1"]).unwrap(),
        bridge: eno_bridge::Bridge::new("http://127.0.0.1:1", &"x".repeat(32)).unwrap(),
        storage: None,
        config: settings(true),
    };
    let hashing = settings(true);
    let (mut compared, mut differ, mut wrong) = (0, 0, Vec::new());
    for (head, cases) in recordings() {
        let sql =
            |name: &str| -> Vec<String> { serde_json::from_value(head[name].clone()).unwrap() };
        let (clear, fill, left) = (sql("clear"), sql("fill"), sql("left"));
        for statement in sql("sql") {
            let statement = sqlx::raw_sql(AssertSqlSafe(statement));
            statement.execute(&mut raw).await.unwrap();
        }
        #[allow(clippy::cast_possible_truncation)]
        let now = js_compat::date::parse(head["now"].as_str().unwrap()).unwrap() as i64;
        let now = DbTime::from_millis(now).unwrap();
        for case in cases {
            for statement in &clear {
                let statement = sqlx::raw_sql(AssertSqlSafe(statement.clone()));
                statement.execute(&mut raw).await.unwrap();
            }
            for (statement, rows) in fill.iter().zip(["people", "rows", "kv"]) {
                let filled = sqlx::query(AssertSqlSafe(statement.clone()))
                    .bind(with_hashes(&hashing, &case[rows]));
                filled.execute(&mut raw).await.unwrap();
            }
            ctx.config = settings(case["pepper"] == true);
            let answer = answer_of(&ctx, &case, now).await;
            let mut rows = Vec::new();
            for statement in &left {
                let text: String = sqlx::query_scalar(AssertSqlSafe(statement.clone()))
                    .fetch_one(&mut raw)
                    .await
                    .unwrap();
                rows.push(serde_json::from_str::<Value>(&text).unwrap());
            }
            compared += 1;
            if before_year_one(&case) || nul_in_what_is_filed(&case) {
                // Nothing is filed on either side; here the challenge is still there too.
                let ours = if before_year_one(&case) {
                    "document_details_missing"
                } else {
                    "invalid_body"
                };
                assert_eq!(answer, ours);
                let before = case["kv"].as_array().unwrap().len();
                assert_eq!(rows[2].as_array().unwrap().len(), before);
                assert_eq!(rows[..2], case["left"].as_array().unwrap()[..2]);
                differ += 1;
            } else if json!(answer) != case["answer"] || json!(rows) != case["left"] {
                wrong.push(format!("{case}\n  got {answer}\n  left {}", json!(rows)));
            }
        }
    }
    println!(
        "{compared} cases, {differ} differ on purpose, {} wrong",
        wrong.len()
    );
    assert!(
        wrong.is_empty(),
        "{}",
        wrong[..wrong.len().min(3)].join("\n")
    );
    assert!(compared >= 261 && differ >= 5, "{compared} {differ}");
}
