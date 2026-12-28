//! The fixtures are what the TypeScript did on the same rows (`oracle/gen.ts`). The database tests empty the tables they
//! use: `DEAD_STOCK_DB="$(fleetdb area-cron-dead-stock-1)"`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use eno_bridge::Bridge;
use eno_core::cx::{Config, Cx};
use eno_db::sqlx::{self, AssertSqlSafe, Connection, PgConnection, Row};
use eno_db::{Db, DbConfig, DbTime, RoleCheck};
use eno_fetch::{Fetch, storage::Storage};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{DeadStockOptions, brotli_stored, purge_dead_stock};

/// One database for all tests of this unit.
pub(crate) static DATABASE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
pub(crate) const HOST: &str = "https://files.example/";

const SETUP: [&str; 3] = [
    r#"create table if not exists "ListingArchive" (id text primary key, "archivedAt" timestamp(3) not null, "keepUntil" timestamp(3) not null, encoding text not null, rows integer not null, sha256 text not null, data bytea not null)"#,
    r#"create table if not exists "_hide_secondhand_20261016" (id text primary key, hidden_at timestamptz default now())"#,
    r#"truncate "Listing", "Seller", "Profile", "Category", "Conversation", "Order", "Report", "PartnerPurchaseLink", "TeacherProfile", takedown_orders, "_hide_secondhand_20261016", "ListingArchive", "DeadStockSeen", "DeadStockRun", "StorageTombstone", "AdCreative", compliance_audit restart identity cascade"#,
];
const ORDER: [&str; 16] = [
    "Category",
    "Profile",
    "Seller",
    "takedown_orders",
    "Listing",
    "Conversation",
    "Order",
    "Report",
    "PartnerPurchaseLink",
    "TeacherProfile",
    "_hide_secondhand_20261016",
    "ListingArchive",
    "DeadStockSeen",
    "DeadStockRun",
    "StorageTombstone",
    "AdCreative",
];
const SNAPSHOT: &str = r#"select jsonb_build_object(
  'listings', (select coalesce(jsonb_agg(id order by id), '[]') from "Listing"),
  'seen', (select coalesce(jsonb_agg(jsonb_build_array("listingId", "firstSeenAt"::text, status) order by "listingId"), '[]') from "DeadStockSeen"),
  'run', (select coalesce(jsonb_agg(jsonb_build_array(id, "lastRunAt"::text)), '[]') from "DeadStockRun"),
  'archive', (select coalesce(jsonb_agg(jsonb_build_array("archivedAt"::text, "keepUntil"::text, encoding, rows) order by rows desc, "archivedAt"), '[]') from "ListingArchive"),
  'tombstones', (select coalesce(jsonb_agg(jsonb_build_array(bucket, path, reason) order by bucket, path), '[]') from "StorageTombstone"),
  'audit', (select coalesce(jsonb_agg(jsonb_build_array("actorType", "actorId", "actorIp", action, "subjectType", "legalBasis", detail - 'ids', (detail->'ids') ? "subjectId", jsonb_array_length(detail->'ids')) order by id), '[]') from compliance_audit),
  'auditIds', (select coalesce(jsonb_agg(x order by x), '[]') from compliance_audit, jsonb_array_elements_text(detail->'ids') x)
)::text as s"#;

pub(crate) fn url() -> String {
    let url = std::env::var("DEAD_STOCK_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    url
}

pub(crate) async fn db() -> Db {
    let config = DbConfig::new(&url()).unwrap().role_check(RoleCheck::Off);
    Db::connect(&config).await.unwrap()
}

pub(crate) fn cx(db: Db, storage: Option<&str>) -> Cx {
    Cx {
        db,
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: storage.map(|at| Storage::new(HOST, Some(at), "a-login-for-files").unwrap()),
        config: Arc::new(Config::new([
            ("NEXT_PUBLIC_SUPABASE_URL".to_owned(), HOST.to_owned()),
            ("CRON_SECRET".to_owned(), "a-word-for-tests".to_owned()),
        ])),
    }
}

pub(crate) async fn run(sql: &str) {
    let mut conn = PgConnection::connect(&url()).await.unwrap();
    sqlx::query(AssertSqlSafe(sql.to_owned()))
        .execute(&mut conn)
        .await
        .unwrap();
}

pub(crate) async fn text_of(sql: &str) -> String {
    let mut conn = PgConnection::connect(&url()).await.unwrap();
    let row = sqlx::query(AssertSqlSafe(sql.to_owned()))
        .fetch_one(&mut conn)
        .await
        .unwrap();
    row.get("s")
}

/// The rows of a fixture, then its own statements.
pub(crate) async fn load(case: &Value) {
    for sql in SETUP {
        run(sql).await;
    }
    let mut conn = PgConnection::connect(&url()).await.unwrap();
    for table in ORDER {
        let Some(rows) = case["rows"][table].as_array().filter(|r| !r.is_empty()) else {
            continue;
        };
        let mut columns: Vec<String> = Vec::new();
        for name in rows.iter().flat_map(|row| row.as_object().unwrap().keys()) {
            let name = format!("\"{name}\"");
            if !columns.contains(&name) {
                columns.push(name);
            }
        }
        let columns = columns.join(", ");
        let sql = format!(
            r#"insert into "{table}" ({columns}) select {columns} from json_populate_recordset(null::"{table}", $1::text::json)"#
        );
        sqlx::query(AssertSqlSafe(sql))
            .bind(case["rows"][table].to_string())
            .execute(&mut conn)
            .await
            .unwrap();
    }
    for sql in case["extra"].as_array().into_iter().flatten() {
        run(sql.as_str().unwrap()).await;
    }
}

pub(crate) fn sha(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub(crate) fn fixture(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

/// Reads what [`brotli_stored`] writes, and nothing else.
fn stored(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut at = 0;
    let mut first = true;
    if data == [0x06] {
        return out;
    }
    while data[at..] != [0x03] {
        let v = u32::from_le_bytes([data[at], data[at + 1], data[at + 2], 0]);
        let shift = if first { 4 } else { 3 };
        assert_eq!(v & ((1 << shift) - 1), 0);
        assert_eq!(v >> (shift + 16), 1, "not an uncompressed block");
        let length = ((v >> shift) & 0xffff) as usize + 1;
        out.extend_from_slice(&data[at + 3..at + 3 + length]);
        at += 3 + length;
        first = false;
    }
    out
}

/// `BROTLI_OUT=<folder>` leaves the streams there for `oracle/brotli.ts`.
#[test]
fn the_archive_keeps_every_byte() {
    for size in [0_usize, 1, 2, 255, 65_535, 65_536, 65_537, 131_072, 200_001] {
        let data: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
        let packed = brotli_stored(&data);
        assert_eq!(stored(&packed), data, "{size}");
        if let Ok(folder) = std::env::var("BROTLI_OUT") {
            std::fs::write(format!("{folder}/{size}.br"), packed).unwrap();
        }
    }
}

async fn archive_lines() -> Vec<String> {
    let mut conn = PgConnection::connect(&url()).await.unwrap();
    let rows = sqlx::query(
        r#"select rows, sha256, data from "ListingArchive" where encoding = 'jsonl+br'"#,
    )
    .fetch_all(&mut conn)
    .await
    .unwrap();
    let mut lines = Vec::new();
    for row in rows {
        let data: Vec<u8> = row.get("data");
        let sha256: String = Sha256::digest(&data)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(row.get::<String, _>("sha256"), sha256);
        let text = String::from_utf8(stored(&data)).unwrap();
        let text = text.strip_suffix('\n').unwrap();
        assert_eq!(text.split('\n').count() as i32, row.get::<i32, _>("rows"));
        lines.extend(text.split('\n').map(str::to_owned));
    }
    lines.sort();
    lines
}

/// Runs the case and compares the answer, every row left and the archived text.
async fn replay(case: &Value, rows: &Value) {
    let _one = DATABASE.lock().await;
    let mut case = case.clone();
    case["rows"] = rows.clone();
    load(&case).await;
    let cx = cx(db().await, None);
    let now = DbTime::from_millis(case["now"].as_i64().unwrap()).unwrap();
    let dry_run = case["dryRun"].as_bool().unwrap();
    let result = purge_dead_stock(&cx, now, DeadStockOptions { dry_run })
        .await
        .unwrap();
    assert_eq!(serde_json::to_value(result).unwrap(), case["result"]);
    let snap = fixture(&text_of(SNAPSHOT).await);
    for (name, expected) in case["snap"].as_object().unwrap() {
        assert_eq!(&snap[name], expected, "{name}");
    }
    let lines = archive_lines().await;
    assert_eq!(json!(lines.len()), case["lineCount"]);
    assert_eq!(json!(sha(&lines.join("\n"))), case["linesSha"]);
}

const MAIN: &str = include_str!("../tests/fixtures/area-cron-dead-stock-1-main.json");

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn takes_what_the_typescript_takes() {
    let case = fixture(MAIN);
    replay(&case, &case["rows"]).await;
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_dry_run_counts_and_writes_nothing() {
    let case = fixture(include_str!(
        "../tests/fixtures/area-cron-dead-stock-1-dry.json"
    ));
    replay(&case, &fixture(MAIN)["rows"]).await;
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn after_a_day_without_a_run_every_clock_restarts() {
    let case = fixture(include_str!(
        "../tests/fixtures/area-cron-dead-stock-1-gap.json"
    ));
    replay(&case, &case["rows"]).await;
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_backlog_goes_in_batches() {
    let case = fixture(include_str!(
        "../tests/fixtures/area-cron-dead-stock-1-big.json"
    ));
    replay(&case, &case["rows"]).await;
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn queues_the_pictures_of_what_it_takes() {
    let case = fixture(include_str!(
        "../tests/fixtures/area-cron-dead-stock-1-media.json"
    ));
    replay(&case, &case["rows"]).await;
}
