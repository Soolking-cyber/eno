//! `oracle/guard.ts` of shared-lib-4 ran the TypeScript on these steps: the answers and the counters left must be equal.
#![allow(clippy::unwrap_used, clippy::panic)]

use eno_db::sqlx::{self, Connection, PgConnection, Row};
use eno_db::{DbConfig, RoleCheck};
use serde_json::json;

use super::*;

async fn answer(result: Result<(), Box<Response>>) -> Value {
    let Err(response) = result else {
        return json!(true);
    };
    let status = response.status().as_u16();
    let kind = response.headers()["content-type"].to_str().unwrap();
    assert!(kind.starts_with("application/json"), "{kind}");
    let body = axum::body::to_bytes(response.into_body(), 1000)
        .await
        .unwrap();
    json!([status, String::from_utf8(body.to_vec()).unwrap()])
}

async fn fill(admin: &mut PgConnection, step: &Value) {
    sqlx::query(
        "insert into rl_window(name, key, window_start, count, expires_at) values ($1, $2, to_timestamp(floor(extract(epoch from now()) / $3::int) * $3::int), $4::int, now() + interval '2 days')",
    )
    .bind(step[1].as_str())
    .bind(step[2].as_str())
    .bind(i32::try_from(step[3].as_i64().unwrap()).unwrap())
    .bind(i32::try_from(step[4].as_i64().unwrap()).unwrap())
    .execute(admin)
    .await
    .unwrap();
}

fn lane(name: &Value) -> PhotoCheckLane {
    let named = |lane: &PhotoCheckLane| name == lane.as_str();
    PhotoCheckLane::ALL.into_iter().find(named).unwrap()
}

async fn once(db: &Db, step: &Value) -> Value {
    let text = |at: usize| step[at].as_str().unwrap();
    let hourly = |at: usize| i32::try_from(step[at].as_i64().unwrap()).unwrap();
    match text(0) {
        "global" => json!(charge_ai_global(db, text(1)).await),
        "teachers" => json!(charge_ai_teacher_reserve(db).await),
        "account" => json!(charge_account_photo_check(db, text(1)).await),
        "photo" => json!(charge_ai_photo_check(db, lane(&step[1])).await),
        "guard" => {
            let skip = step[4] == true;
            answer(ai_guard(db, step[1].as_str(), text(2), hourly(3), skip).await).await
        }
        "guest" => {
            let ip = ClientIp(text(2).trim().into());
            answer(ai_guard_or_guest(db, step[1].as_str(), &ip, text(3), hourly(4)).await).await
        }
        other => panic!("{other}"),
    }
}

/// Bun's own `Response.json` names the character set another way; the status and the body count.
fn recorded(answers: &Value) -> Vec<Value> {
    let plain = |v: &Value| v.get(2).map_or(v.clone(), |body| json!([v[0], body]));
    answers.as_array().unwrap().iter().map(plain).collect()
}

/// `ENO_SHARED_LIB_4_DB="$(fleetdb shared-lib-4)"`: a throwaway database with the site's tables; the counters are emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_counters_as_typescript() {
    let url = std::env::var("ENO_SHARED_LIB_4_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let mut n = 0;
    for line in include_str!("../tests/fixtures/shared-lib-4-guard.jsonl").lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        for table in ["delete from rl_window", "delete from kv_store"] {
            sqlx::query(table).execute(&mut admin).await.unwrap();
        }
        let mut answers = Vec::new();
        for step in case["steps"].as_array().unwrap() {
            match step[0].as_str().unwrap() {
                "fill" => fill(&mut admin, step).await,
                "kv" => {
                    let key = lane(&step[1]).key(DbTime::now());
                    sqlx::query("insert into kv_store(key, value) values ($1, $2::text::jsonb) on conflict (key) do update set value = excluded.value")
                        .bind(key)
                        .bind(step[2].to_string())
                        .execute(&mut admin)
                        .await
                        .unwrap();
                }
                "open" => answers.push(json!(photo_lane_open(&db, lane(&step[1])).await)),
                _ => {
                    for _ in 0..step.as_array().unwrap().last().unwrap().as_i64().unwrap() {
                        answers.push(once(&db, step).await);
                    }
                }
            }
        }
        assert_eq!(answers, recorded(&case["answers"]), "{}", case["steps"]);
        let rows = sqlx::query(
            "select name, key, sum(count)::int as n from rl_window group by 1, 2 order by name collate \"C\", key collate \"C\"",
        );
        let rows = rows.fetch_all(&mut admin).await.unwrap().into_iter();
        let rows: Vec<Value> = rows
            .map(|r| {
                json!([
                    r.get::<String, _>(0),
                    r.get::<String, _>(1),
                    r.get::<i32, _>(2)
                ])
            })
            .collect();
        assert_eq!(json!(rows), case["rows"], "{}", case["steps"]);
        let kv = sqlx::query(
            "select left(key, -11), value::text, case when expires_at is null then -1 else round(extract(epoch from expires_at - now()) / 3600)::int end from kv_store order by key collate \"C\"",
        );
        let kv = kv.fetch_all(&mut admin).await.unwrap().into_iter();
        let kv: Vec<Value> = kv
            .map(|r| {
                json!([
                    r.get::<String, _>(0),
                    r.get::<String, _>(1),
                    r.get::<i32, _>(2)
                ])
            })
            .collect();
        assert_eq!(json!(kv), case["kv"], "{}", case["steps"]);
        n += 1;
    }
    assert_eq!(n, 29);
}

/// Every limit is strict: without a database nothing is spent.
#[tokio::test]
async fn without_a_database_nothing_is_spent() {
    let url = "postgresql://nobody@127.0.0.1:9/none";
    let db = Db::open(&DbConfig::new(url).unwrap().role_check(RoleCheck::Off)).unwrap();
    assert!(!charge_ai_photo_check(&db, PhotoCheckLane::Sweep).await);
    assert!(!photo_lane_open(&db, PhotoCheckLane::Pass).await);
    assert!(!charge_ai_teacher_reserve(&db).await);
    let refused = answer(ai_guard(&db, Some("p1"), "x", 5, false).await).await;
    assert_eq!(refused, json!([429, r#"{"error":"rate_limited"}"#]));
}

#[test]
fn budgets() {
    assert_eq!(AI_GLOBAL_DAILY_LIMIT + AI_TEACHER_RESERVE_DAILY, 2000);
    assert_eq!(AI_LISTING_PHOTO_DAILY, 16_000);
    let at = DbTime::from_millis(1_798_329_599_999).unwrap();
    assert_eq!(
        PhotoCheckLane::Pass.key(at),
        "ai-global-listing-photos-pass:2026-12-26"
    );
}
