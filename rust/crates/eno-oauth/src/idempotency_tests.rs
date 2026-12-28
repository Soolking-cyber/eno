#![allow(clippy::unwrap_used)]

use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use axum::body::to_bytes;
use eno_db::{BoxFuture, DbConfig, RoleCheck, sqlx};
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

const RATE: RateLimit = RateLimit {
    success: true,
    limit: 600,
    remaining: 7,
    reset_sec: 42,
    window_sec: 60,
};

#[derive(Deserialize)]
struct Case {
    name: String,
    steps: Vec<Step>,
    answers: Vec<Value>,
    left: Option<String>,
}

#[derive(Clone, Deserialize)]
struct Step {
    /// The header.
    key: Option<String>,
    #[serde(default)]
    id: String,
    /// 0: the work fails.
    #[serde(default)]
    status: u16,
    #[serde(default)]
    body: Value,
    /// A call that comes while this one is at work.
    during: Option<Box<Step>>,
    sql: Option<String>,
}

fn database() -> String {
    let url = std::env::var("AREA_V1_2_DB").unwrap();
    let ours = "postgresql://postgres@127.0.0.1:5571/eno_gate_u_";
    assert!(url.starts_with(ours), "not a throwaway database");
    url
}

fn open(url: &str) -> Db {
    let config = DbConfig::new(url).unwrap().role_check(RoleCheck::Off);
    Db::open(&config).unwrap()
}

/// Status, headers, body, how often the work ran, and the answer to the call in between.
fn call(db: Db, step: Step, runs: Arc<AtomicUsize>) -> BoxFuture<'static, Value> {
    Box::pin(async move {
        let mut headers = HeaderMap::new();
        if let Some(key) = &step.key {
            // As Node writes a header.
            let key: Vec<u8> = key.chars().map(|c| c as u8).collect();
            headers.insert("idempotency-key", HeaderValue::from_bytes(&key).unwrap());
        }
        let before = runs.load(Ordering::SeqCst);
        let (tell, told) = tokio::sync::oneshot::channel();
        let (inner_db, count) = (db.clone(), runs.clone());
        let Step {
            during,
            status,
            body,
            id,
            ..
        } = step;
        let work = async move {
            count.fetch_add(1, Ordering::SeqCst);
            if let Some(during) = during {
                let _ = tell.send(call(inner_db, *during, count).await);
            }
            if status == 0 {
                return Err(DbError::from(sqlx::Error::RowNotFound));
            }
            Ok(Outcome { status, body })
        };
        let answer = with_idempotency(&db, &headers, &id, &RATE, work).await;
        let inner = told.await.unwrap_or_default();
        let ran = runs.load(Ordering::SeqCst) - before;
        let Ok(answer) = answer else {
            return json!([0, {}, "", ran, inner]);
        };
        let shown = answer.headers().iter().map(|(name, value)| {
            let id = name == "x-request-id" && value.len() == 36;
            let value = if id { "ID" } else { value.to_str().unwrap() };
            (name.to_string(), value.to_owned())
        });
        let shown: BTreeMap<String, String> = shown.collect();
        let status = answer.status().as_u16();
        let body = to_bytes(answer.into_body(), 9999).await.unwrap();
        let body = String::from_utf8(body.to_vec()).unwrap();
        json!([status, shown, body, ran, inner])
    })
}

/// `AREA_V1_2_DB="$(fleetdb area-v1-2)"`. The steps of `oracle/idem.ts`, which ran the TypeScript on such a database.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_call_runs_once_as_in_typescript() {
    let url = database();
    let db = open(&url);
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let runs = Arc::new(AtomicUsize::new(0));
    for line in include_str!("../tests/fixtures/idempotency.jsonl").lines() {
        let case: Case = serde_json::from_str(line).unwrap();
        let clear = sqlx::raw_sql("TRUNCATE kv_store");
        clear.execute(&mut admin).await.unwrap();
        for (n, (step, expected)) in case.steps.into_iter().zip(case.answers).enumerate() {
            if let Some(sql) = step.sql {
                let sql = sqlx::raw_sql(AssertSqlSafe(sql));
                sql.execute(&mut admin).await.unwrap();
                continue;
            }
            let got = call(db.clone(), step, runs.clone()).await;
            assert_eq!(got, expected, "{} {n}", case.name);
        }
        let left: Option<String> = sqlx::query_scalar(
            "SELECT json_agg(json_build_array(key, value, ceil(extract(epoch FROM expires_at - now()) / 10)::int) ORDER BY key)::text
             FROM kv_store WHERE key NOT LIKE 'idem:k1:gone%'",
        )
        .fetch_one(&mut admin)
        .await
        .unwrap();
        assert_eq!(left, case.left, "{}", case.name);
    }
    // The partner hangs up: the work goes on, and the repeat gets its answer.
    let mut headers = HeaderMap::new();
    headers.insert("idempotency-key", HeaderValue::from_static("left"));
    let work = async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        Ok::<_, DbError>(Outcome {
            status: 201,
            body: json!(1),
        })
    };
    let first = with_idempotency(&db, &headers, "k1", &RATE, work);
    let gone = tokio::time::timeout(Duration::from_millis(100), first).await;
    assert!(gone.is_err());
    tokio::time::sleep(Duration::from_millis(500)).await;
    let never = async { Ok::<_, DbError>(in_progress().0) };
    let again = with_idempotency(&db, &headers, "k1", &RATE, never).await;
    assert_eq!(again.unwrap().status(), 201);
    a_key_that_names_a_claim_has_to_wait(&db).await;
}

/// The claim of `z` is no stored answer: on purpose (decision 27).
async fn a_key_that_names_a_claim_has_to_wait(db: &Db) {
    let claim = "idem:k2:z:running";
    db.kv().set(claim, &"1", Some(CLAIMED)).await.unwrap();
    let mut headers = HeaderMap::new();
    headers.insert("idempotency-key", HeaderValue::from_static("z:running"));
    let never = async { Ok::<_, DbError>(in_progress().0) };
    let answer = with_idempotency(db, &headers, "k2", &RATE, never).await;
    let answer = answer.unwrap();
    assert_eq!(answer.status(), 409);
    assert!(!answer.headers().contains_key("idempotency-replayed"));
    db.kv().delete(claim).await.unwrap();
}
