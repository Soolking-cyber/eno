#![allow(clippy::unwrap_used)]

use std::fmt::Write as _;

use eno_base::{edition::EditionConfig, lang_pinned::VI_PILOT};
use eno_db::{
    Db, DbConfig, RoleCheck,
    sqlx::{self, AssertSqlSafe, Connection, PgConnection},
};
use serde_json::Value;

use super::*;

/// What `listingSitemapEntries` answered over the rows of the seed (`w/shared-app_sitemaps_file_-1/oracle/db.ts`).
const RECORDED: &str = include_str!("../tests/fixtures/shared-app_sitemaps_file_-1-db.jsonl");
const SEED: &str = include_str!("../tests/fixtures/shared-app_sitemaps_file_-1-seed.sql");

fn fnv(entries: &[String]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in entries.iter().flat_map(|e| e.bytes()) {
        h = (h ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
    }
    let mut out = String::new();
    write!(out, "{h:x}").unwrap();
    out
}

/// `SITEMAPS_FILE_DB`: a database of `fleetdb`, empty or holding the seed.
/// Needs `teachers_search_index` (teachers#10) joined too.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn slices_as_typescript() {
    let url = std::env::var("SITEMAPS_FILE_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let rows: i64 = sqlx::query_scalar(r#"SELECT count(*) FROM "Listing""#)
        .fetch_one(&db)
        .await
        .unwrap();
    if rows == 0 {
        let mut admin = PgConnection::connect(&url).await.unwrap();
        sqlx::raw_sql(AssertSqlSafe(SEED))
            .execute(&mut admin)
            .await
            .unwrap();
    }
    let edition = EditionConfig::from_env(|name| match name {
        "NEXT_PUBLIC_ENO_EDITION" => Some("marketplace".to_owned()),
        "HIDDEN_DESK_OWNER_EMAILS" => Some("desk@example.test".to_owned()),
        _ => None,
    })
    .unwrap();
    let scope = EditionScope::new(db.clone(), &edition);
    for line in RECORDED.lines() {
        let want: Value = serde_json::from_str(line).unwrap();
        let k = u32::try_from(want["k"].as_u64().unwrap()).unwrap();
        let got = listing_entries(&db, &scope, "https://eno.vn", k, &VI_PILOT)
            .await
            .unwrap();
        assert_eq!(got.len() as u64, want["count"].as_u64().unwrap(), "k={k}");
        let head: Vec<&String> = got.iter().take(6).collect();
        assert_eq!(serde_json::to_value(head).unwrap(), want["head"], "k={k}");
        let tail = &got[got.len().saturating_sub(3)..];
        assert_eq!(serde_json::to_value(tail).unwrap(), want["tail"], "k={k}");
        assert_eq!(fnv(&got), want["hash"].as_str().unwrap(), "k={k}");
    }
}

#[test]
fn an_entry_has_milliseconds_and_no_escaping() {
    let at = DbTime::from_millis(1_767_225_600_000).unwrap();
    let words = ListingWords {
        id: "a&b".to_owned(),
        title: String::new(),
        title_vi: None,
        description: None,
        description_vi: None,
        created_at: at,
        seller_id: String::new(),
    };
    let row = Submitted {
        words,
        listing_type: "sell".to_owned(),
        updated_at: at,
    };
    assert_eq!(
        row.entry("https://eno.vn//listings/a&b"),
        "  <url><loc>https://eno.vn//listings/a&b</loc><lastmod>2026-01-01T00:00:00.000Z</lastmod></url>\n"
    );
}
