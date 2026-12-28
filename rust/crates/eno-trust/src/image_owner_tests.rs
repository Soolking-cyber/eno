//! `src/lib/image-owner.ts` ran the same calls against the same table (`w/shared-lib-21/oracle/db.ts`).
#![allow(clippy::unwrap_used, clippy::panic)]

use eno_db::sqlx::{self, AssertSqlSafe, Connection, PgConnection};
use eno_db::{DbConfig, RoleCheck};
use serde::Deserialize;

use super::*;

#[derive(Deserialize)]
struct Recorded {
    kept: String,
    /// Address, the key TypeScript took from it, account.
    writes: Vec<(String, Option<String>, String)>,
    stored: Value,
    more: Vec<String>,
    /// Address, key, owner.
    answers: Vec<(String, Option<String>, Option<String>)>,
}

fn recorded() -> Recorded {
    serde_json::from_str(include_str!("../tests/fixtures/shared-lib-21-owner.json")).unwrap()
}

async fn database() -> (Db, PgConnection) {
    let url = std::env::var("ENO_SL21_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    run(&mut admin, "TRUNCATE kv_store").await;
    (db, admin)
}

async fn run(admin: &mut PgConnection, sql: &str) {
    let sql = AssertSqlSafe(sql.to_owned());
    sqlx::raw_sql(sql).execute(admin).await.unwrap();
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn keeps_and_reads_as_the_typescript() {
    let (db, mut admin) = database().await;
    let r = recorded();
    for (_, key, owner) in &r.writes {
        if let Some(key) = key {
            store(&db, key, owner).await.unwrap();
        }
    }
    let stored: String = sqlx::query_scalar(AssertSqlSafe(r.kept))
        .fetch_one(&mut admin)
        .await
        .unwrap();
    assert_eq!(serde_json::from_str::<Value>(&stored).unwrap(), r.stored);
    for sql in &r.more {
        run(&mut admin, sql).await;
    }
    for (url, key, owner) in &r.answers {
        if let Some(key) = key {
            assert_eq!(&owner_of(&db, key).await, owner, "{url}");
        }
    }
    // Without the table's functions: an error for the writer to log, no owner for the reader.
    run(&mut admin, "ALTER FUNCTION kv_get(text) RENAME TO kv_get_away; ALTER FUNCTION kv_set(text, jsonb, integer, boolean) RENAME TO kv_set_away").await;
    let failed = (
        store(&db, "image-owner:x", "x").await,
        owner_of(&db, "image-owner:b.JPG").await,
    );
    run(&mut admin, "ALTER FUNCTION kv_get_away(text) RENAME TO kv_get; ALTER FUNCTION kv_set_away(text, jsonb, integer, boolean) RENAME TO kv_set").await;
    assert!(failed.0.is_err() && failed.1.is_none(), "{failed:?}");
}

/// The two public functions, address to answer.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn only_photos_of_our_bucket_have_an_owner() {
    use eno_core::cx::Config;
    let (db, _admin) = database().await;
    let host = ("NEXT_PUBLIC_SUPABASE_URL", "https://sb.eno.vn");
    let cx = Cx {
        db,
        fetch: eno_fetch::Fetch::public().unwrap(),
        bridge: eno_bridge::Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: std::sync::Arc::new(Config::new([(host.0.to_owned(), host.1.to_owned())])),
    };
    for (url, key, _) in &recorded().answers {
        record_image_owner(&cx, url, "somebody").await;
        let want = key.as_ref().map(|_| "somebody".to_owned());
        assert_eq!(image_owner(&cx, url).await, want, "{url}");
    }
}
