//! `-pure.jsonl` and `-db.jsonl` are what `oracle/pure.ts` and `oracle/db.ts` recorded from TypeScript.

#![allow(clippy::unwrap_used, clippy::panic)]

use std::time::Duration;

use eno_base::edition::EditionConfig;
use eno_core::edition_scope::EditionScope;
use eno_db::{Db, DbConfig};
use sqlx::{Connection, PgConnection};

use super::*;

const PURE: &str =
    include_str!("../tests/fixtures/area-page-iphone_prices_vietnam_csv-1-pure.jsonl");
const ROWS: &str = include_str!("../tests/fixtures/area-page-iphone_prices_vietnam_csv-1-db.jsonl");
/// One table, then rows change and the table is read again with the same model index.
const STALE: &str =
    include_str!("../tests/fixtures/area-page-iphone_prices_vietnam_csv-1-stale.jsonl");

fn row(v: &Value) -> IphonePriceRow {
    let text = |name: &str| v[name].as_str().unwrap().to_owned();
    let count = |name: &str| u32::try_from(v[name].as_u64().unwrap()).unwrap();
    IphonePriceRow {
        slug: text("slug"),
        name: text("name"),
        n: count("n"),
        sellers: count("sellers"),
        p25: v["p25"].as_f64().unwrap(),
        p75: v["p75"].as_f64().unwrap(),
    }
}

fn rows(v: &Value) -> Vec<IphonePriceRow> {
    v.as_array().unwrap().iter().map(row).collect()
}

#[test]
fn sorts_writes_and_describes_as_typescript() {
    let recorded = std::env::var("IPHONE_PRICES_FULL").map_or_else(
        |_| PURE.to_owned(),
        |path| std::fs::read_to_string(path).unwrap(),
    );
    let mut seen = 0;
    for line in recorded.lines() {
        let c: Value = serde_json::from_str(line).unwrap();
        let mut sorted = rows(&c["input"]);
        sort_iphone_rows(&mut sorted);
        assert_eq!(sorted, rows(&c["sorted"]), "{line}");
        let prices = IphonePrices {
            rows: sorted,
            computed_at: c["computedAt"].as_str().unwrap().to_owned(),
        };
        let csv = iphone_prices_csv(&prices, c["origin"].as_str().unwrap());
        assert_eq!(csv, c["csv"].as_str().unwrap(), "{line}");
        let site = |name: &str| c["site"][name].as_str().unwrap();
        let dataset = iphone_prices_dataset(&prices, site("origin"), site("url"), site("siteName"));
        assert_eq!(
            dataset.to_string(),
            c["dataset"].as_str().unwrap(),
            "{line}"
        );
        seen += 1;
    }
    assert!(seen == 26 || seen == 300, "{seen}");
}

#[test]
fn only_a_model_that_starts_with_the_word() {
    for yes in ["iPhone", "iphone 13", "IPHONE-13", "iPhoneé"] {
        assert!(is_iphone(yes), "{yes}");
    }
    for no in [
        "iPhone13", "iPhone_x", " iPhone", "iPad", "iPhon", "éPhone", "",
    ] {
        assert!(!is_iphone(no), "{no}");
    }
}

async fn execute(sql: &mut PgConnection, statement: &str) {
    let statement = sqlx::AssertSqlSafe(statement.to_owned());
    sqlx::query(statement).execute(sql).await.unwrap();
}

fn model_pages(url: &str) -> ModelPages {
    // As `oracle/db.ts` ran: eno.vn, with one made-up desk account to hide.
    let get = |name: &str| match name {
        "NEXT_PUBLIC_ENO_EDITION" => Some("marketplace".to_owned()),
        "HIDDEN_DESK_OWNER_EMAILS" => Some("desk@example.test".to_owned()),
        _ => None,
    };
    let config = EditionConfig::from_env(get).unwrap();
    // The login of `oracle/grants.toml`, which `role.mjs --apply` made.
    let login = url.replacen("//postgres@", "//eno_rust_iphone_csv@", 1);
    let db = Db::open(&DbConfig::new(&login).unwrap()).unwrap();
    ModelPages::new(db.clone(), EditionScope::new(db, &config))
}

/// 2026-12-11T03:00:00Z
const NOW: i64 = 1_796_958_000_000;

/// The same rows, read here and by the TypeScript with its real `buildFeedFilters`; then the hour of the memory.
/// ⚠️ It needs `price_guidance::percentile_cont` (unit `shared:lib#40`), still `todo!()` when this was written: it ran over a
/// temporary copy with the body of `model_pages_tests.rs::stand_in`.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_rows_give_the_same_table() {
    let url = std::env::var("IPHONE_PRICES_DB").unwrap();
    assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
    let mut sql = PgConnection::connect(&url).await.unwrap();
    let mut seen = 0;
    for line in ROWS.lines() {
        let c: Value = serde_json::from_str(line).unwrap();
        for statement in c["setup"].as_array().unwrap() {
            execute(&mut sql, statement.as_str().unwrap()).await;
        }
        let got = IphoneSnapshot::default()
            .load(&model_pages(&url), NOW)
            .await
            .unwrap();
        assert_eq!(got.rows, rows(&c["rows"]), "case {seen}");
        assert_eq!(got.computed_at, c["computedAt"].as_str().unwrap());
        assert_eq!(
            iphone_prices_csv(&got, "https://eno.vn"),
            c["csv"].as_str().unwrap()
        );
        let dataset = iphone_prices_dataset(
            &got,
            "https://eno.vn",
            "https://eno.vn/buying-a-used-iphone-vietnam",
            "eno.vn",
        );
        assert_eq!(dataset.to_string(), c["dataset"].as_str().unwrap());
        seen += 1;
    }
    assert_eq!(seen, 8);

    // The index may be up to an hour older than the bands: what lost its claim since then is left out by the band alone.
    let c: Value = serde_json::from_str(STALE).unwrap();
    let (snapshot, models) = (IphoneSnapshot::default(), model_pages(&url));
    for (statements, now, want) in [("setup", NOW, "before"), ("change", NOW + TTL_MS, "after")] {
        for statement in c[statements].as_array().unwrap() {
            execute(&mut sql, statement.as_str().unwrap()).await;
        }
        let got = snapshot.load(&models, now).await.unwrap();
        assert_eq!(got.rows, rows(&c[want]["rows"]), "{want}");
        assert_eq!(got.computed_at, c[want]["computedAt"].as_str().unwrap());
    }

    for statement in serde_json::from_str::<Value>(ROWS.lines().next().unwrap()).unwrap()["setup"]
        .as_array()
        .unwrap()
    {
        execute(&mut sql, statement.as_str().unwrap()).await;
    }
    let (snapshot, models) = (IphoneSnapshot::default(), model_pages(&url));

    // A failure reaches every waiter and is not kept.
    execute(&mut sql, r#"ALTER TABLE "Brand" RENAME TO "Brand_away""#).await;
    let (a, b) = tokio::join!(snapshot.load(&models, NOW), snapshot.load(&models, NOW));
    execute(&mut sql, r#"ALTER TABLE "Brand_away" RENAME TO "Brand""#).await;
    assert!(matches!(a, Err(ScopeError::Db(_))) && matches!(b, Err(ScopeError::Db(_))));

    // One read for callers at the same time, kept for less than an hour, also seen from an earlier clock.
    let (a, b) = tokio::join!(snapshot.load(&models, NOW), snapshot.load(&models, NOW));
    let first = a.unwrap();
    assert!(Arc::ptr_eq(&first, &b.unwrap()));
    assert!(!first.rows.is_empty());
    execute(&mut sql, r#"DELETE FROM "Listing""#).await;
    for later in [NOW + TTL_MS - 1, NOW - 5] {
        let kept = snapshot.clone().load(&models, later).await.unwrap();
        assert!(Arc::ptr_eq(&first, &kept));
    }
    // The index has an hour of its own, by the process clock: a new one stands for its end.
    let fresh = model_pages(&url);
    let next = snapshot.load(&fresh, NOW + TTL_MS).await.unwrap();
    assert!(next.rows.is_empty() && next.computed_at == "2026-12-11T04:00:00.000Z");
    // A table without a row is kept too.
    let kept = snapshot.load(&fresh, NOW + TTL_MS + 1).await.unwrap();
    assert!(Arc::ptr_eq(&next, &kept));

    // A caller that goes away does not stop the read.
    let (snapshot, late) = (IphoneSnapshot::default(), model_pages(&url));
    let gone = tokio::time::timeout(Duration::ZERO, snapshot.load(&late, NOW)).await;
    assert!(gone.is_err());
    let value = Arc::clone(&lock(&snapshot.memo).as_ref().unwrap().value);
    for _ in 0..500 {
        if value.initialized() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(value.initialized());
}
