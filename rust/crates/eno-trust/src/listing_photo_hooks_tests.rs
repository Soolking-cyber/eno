//! `listing_photo_hooks.rs` and `listing_photo_desk.rs` against what the TypeScript answered and left on the same rows (`w/shared-lib-27/oracle/db.ts`).
#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use eno_bridge::Bridge;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;
use crate::listing_photo_desk::{forget, is_photo_desk_seller};

fn url() -> String {
    let url = std::env::var("SL27_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    url
}

fn recorded() -> Value {
    serde_json::from_str(include_str!("../tests/fixtures/shared-lib-27-db.json")).unwrap()
}

async fn run(admin: &mut PgConnection, statements: &Value) {
    for sql in statements.as_array().unwrap() {
        let sql = AssertSqlSafe(sql.as_str().unwrap().to_owned());
        sqlx::raw_sql(sql).execute(&mut *admin).await.unwrap();
    }
}

fn cx(url: &str, env: impl IntoIterator<Item = (String, String)>) -> Cx {
    Cx {
        db: Db::open(&DbConfig::new(url).unwrap().role_check(RoleCheck::Off)).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(env)),
    }
}

fn words(v: &Value) -> Vec<String> {
    serde_json::from_value(v.clone()).unwrap()
}

/// Key, value and the minutes left of every row.
async fn store(admin: &mut PgConnection) -> Value {
    let rows: Option<Value> = sqlx::query_scalar(
        r#"SELECT jsonb_agg(jsonb_build_array(key, value, round(extract(epoch FROM expires_at - now()) / 60)::int) ORDER BY key COLLATE "C")
           FROM kv_store"#,
    )
    .fetch_one(admin)
    .await
    .unwrap();
    rows.unwrap_or_else(|| json!([]))
}

/// The desk of each setting: one that failed is not kept, one that was read is.
async fn desk(url: &str, admin: &mut PgConnection, recorded: &Value) {
    let away = json!([r#"ALTER TABLE "Seller" RENAME TO "away""#]);
    let back = json!([r#"ALTER TABLE "away" RENAME TO "Seller""#]);
    for case in recorded["desk"].as_array().unwrap() {
        let env = case["env"].as_object().unwrap().iter();
        let edition = (
            "NEXT_PUBLIC_ENO_EDITION".to_owned(),
            "marketplace".to_owned(),
        );
        let env = env.map(|(k, v)| (k.clone(), v.as_str().unwrap().to_owned()));
        let cx = cx(url, env.chain([edition]));
        forget().await;
        run(admin, &away).await;
        let (a, b) = tokio::join!(
            is_photo_desk_seller(&cx, "s0"),
            is_photo_desk_seller(&cx, "s1")
        );
        run(admin, &back).await;
        let failed = [a, b].map(|r| r.map_or_else(|_| json!("error"), Value::from));
        // Without an address TypeScript asks nothing, so nothing fails.
        assert_eq!(json!(failed), case["failed"], "{case}");
        let mut yes = Vec::new();
        for id in words(&recorded["asked"]) {
            if is_photo_desk_seller(&cx, &id).await.unwrap() {
                yes.push(id);
            }
        }
        assert_eq!(json!(yes), case["yes"], "{case}");
        run(admin, &away).await;
        let kept = is_photo_desk_seller(&cx, "s0").await;
        run(admin, &back).await;
        assert_eq!(json!(kept.unwrap()), case["kept"], "{case}");
    }
    forget().await;
}

#[test]
fn live_only_when_it_says_1() {
    for (value, live) in [("1", true), ("true", false), (" 1", false), ("", false)] {
        let config = Config::new([("PHOTO_RULES_WRITE".to_owned(), value.to_owned())]);
        assert_eq!(photo_rules_live(&config), live, "{value}");
    }
    assert!(!photo_rules_live(&Config::default()));
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn as_the_typescript() {
    let url = url();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let recorded = recorded();
    run(&mut admin, &recorded["setup"]).await;
    let cx = cx(&url, []);
    let db = &cx.db;

    for case in recorded["held"].as_array().unwrap() {
        let held = photo_held_ids(db, &words(&case["ids"])).await.unwrap();
        let mut held: Vec<_> = held.into_iter().collect();
        held.sort();
        assert_eq!(json!(held), case["held"], "{case}");
    }
    for case in recorded["queue"].as_array().unwrap() {
        let ids = words(&case["ids"]);
        if case["what"] == "add" {
            enqueue_photo_checks(db, &ids).await;
        } else {
            photo_check_done(db, &ids[0]).await;
        }
        assert_eq!(store(&mut admin).await, case["left"], "{case}");
    }
    let away = json!([
        "ALTER FUNCTION kv_set(text, jsonb, integer, boolean) RENAME TO kv_set_away",
        "ALTER FUNCTION kv_del(text) RENAME TO kv_del_away"
    ]);
    let back = json!([
        "ALTER FUNCTION kv_set_away(text, jsonb, integer, boolean) RENAME TO kv_set",
        "ALTER FUNCTION kv_del_away(text) RENAME TO kv_del"
    ]);
    run(&mut admin, &away).await;
    enqueue_photo_checks(db, &["z".to_owned()]).await;
    photo_check_done(db, "a").await;
    run(&mut admin, &back).await;
    assert_eq!(store(&mut admin).await, recorded["down"]["left"]);

    desk(&url, &mut admin, &recorded).await;

    // Writes off, or no ids: nothing is started.
    run(&mut admin, &json!(["DELETE FROM kv_store"])).await;
    photo_pass_soon(&cx, vec!["p1".to_owned()], PhotoCheckLane::Sweep);
    let live = Cx {
        config: Arc::new(Config::new([(
            "PHOTO_RULES_WRITE".to_owned(),
            "1".to_owned(),
        )])),
        ..cx.clone()
    };
    photo_pass_soon(&live, Vec::new(), PhotoCheckLane::Sweep);
    assert!(db.shutdown(Duration::from_secs(5)).await);
    assert_eq!(store(&mut admin).await, json!([]));
}
