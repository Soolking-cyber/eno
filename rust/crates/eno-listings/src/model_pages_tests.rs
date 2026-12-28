//! `model-pages.jsonl` (no database) and `model-rows.jsonl` (rows of one) are what `oracle/models.ts` and `oracle/modeldb.ts` recorded from
//! TypeScript. `MODEL_PAGES_FULL` and `MODEL_ROWS_FULL` name the unpacked full recordings, which then run too.

#![allow(clippy::unwrap_used, clippy::panic)]

use eno_base::edition::EditionConfig;
use eno_db::DbConfig;
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};

use super::*;

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::to_owned)
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap()
}

fn price_row(v: &[Value]) -> PriceRow {
    PriceRow {
        price: v[0].as_f64().unwrap(),
        currency: s(&v[1]).to_owned(),
        seller_id: s(&v[2]).to_owned(),
    }
}

fn index_row(v: &Value) -> IndexRow {
    let v = v.as_array().unwrap();
    IndexRow {
        brand_slug: text(&v[0]),
        model: text(&v[1]),
        subcategory_slug: text(&v[2]),
        category: s(&v[3]).to_owned(),
        price: price_row(&v[4..7]),
        own: v[7].is_null(),
        updated_at: DbTime::from_millis(v[8].as_i64().unwrap()).unwrap(),
    }
}

fn shown_band(band: Option<AskingBand>) -> Value {
    band.map_or(Value::Null, |b| {
        json!({
            "n": b.n, "sellers": b.sellers, "p25": b.p25, "p75": b.p75, "low": b.low, "high": b.high,
            "claim": b.claim, "ldLow": b.ld_low, "ldHigh": b.ld_high,
        })
    })
}

fn shown(p: &ModelPageEntry) -> Vec<Value> {
    vec![
        json!(p.slug),
        json!(p.brand_slug),
        json!(p.brand_name),
        json!(p.model),
        json!(p.name),
        json!(p.category_slug),
        json!(p.subcategory_slug),
        json!(p.n),
        json!(p.own),
        json!(p.claim),
        json!(p.lastmod.map(DbTime::millis)),
    ]
}

fn pages(index: &ModelPageIndex) -> Vec<&ModelPageEntry> {
    let mut pages: Vec<_> = index.by_slug.values().collect();
    pages.sort_by(|a, b| a.slug.cmp(&b.slug));
    pages
}

/// 9000000 and 9000000.0 are one number.
fn same(got: &Value, want: &Value, line: &str) {
    let plain = |v: &Value| {
        let text = js_compat::json::stringify(v).unwrap();
        js_compat::json::parse(&text).unwrap()
    };
    assert_eq!(plain(got), plain(want), "{line}");
}

fn check_index(c: &Value, line: &str) {
    let brands: Vec<(String, String)> = serde_json::from_value(c[1].clone()).unwrap();
    let rows: Vec<IndexRow> = c[2].as_array().unwrap().iter().map(index_row).collect();
    let index = build_model_page_index(&rows, &brands);
    let want = &c[3];
    let got: Vec<_> = pages(&index).into_iter().map(shown).collect();
    same(&json!(got), &want["pages"], line);
    let mut keys: Vec<_> = index.by_key.iter().collect();
    keys.sort_by(|a, b| compare_utf16(a.0, b.0));
    assert_eq!(json!(keys), want["keys"], "{line}");
    assert_eq!(index.len(), keys.len(), "{line}");
    let submitted: Vec<_> = index
        .submittable()
        .into_iter()
        .map(|p| (&p.slug, p.lastmod.map(DbTime::millis)))
        .collect();
    assert_eq!(json!(submitted), want["submitted"], "{line}");
    let linked: Vec<_> = index
        .linked()
        .into_iter()
        .map(|p| json!({ "slug": p.slug, "name": p.name }))
        .collect();
    assert_eq!(json!(linked), want["linked"], "{line}");
    for ask in want["where"].as_array().unwrap() {
        let keep = |p: &ModelPageEntry| ask[0].as_str().is_none_or(|c| p.category_slug == c);
        let take = usize::try_from(ask[1].as_u64().unwrap()).unwrap();
        let found: Vec<_> = index
            .pages_where(keep, take)
            .iter()
            .map(|p| &p.slug)
            .collect();
        assert_eq!(json!(found), ask[2], "{ask} {line}");
    }
    for ask in want["asks"].as_array().unwrap() {
        let found = index.slug_for(ListingOfModel {
            brand_slug: ask[0].as_str(),
            model: ask[1].as_str(),
            category_slug: s(&ask[2]),
            subcategory_slug: ask[3].as_str(),
            listing_type: s(&ask[4]),
            status: s(&ask[5]),
        });
        assert_eq!(json!(found), ask[6], "{ask} {line}");
    }
}

fn check(lines: &str) -> usize {
    let mut seen = 0;
    for line in lines.lines() {
        let c: Value = serde_json::from_str(line).unwrap();
        match s(&c[0]) {
            "name" => {
                let name = model_page_name(s(&c[1]), s(&c[2]));
                let slugs = [model_page_slug(&name), model_page_slug(s(&c[2]))];
                assert_eq!(
                    json!([name, slugs[0], slugs[1]]),
                    json!([c[3], c[4], c[5]]),
                    "{line}"
                );
            }
            "path" => {
                let lang = match s(&c[1]) {
                    "vi" => ModelPageLang::Vi,
                    _ => ModelPageLang::En,
                };
                let paths = json!([model_hub_path(lang), model_page_path("a-b", lang)]);
                assert_eq!(paths, json!([c[2], c[3]]), "{line}");
            }
            "lineage" => {
                assert_eq!(canonical_model(s(&c[1]), s(&c[2])), s(&c[3]), "{line}");
                let mut spellings = model_spellings(s(&c[1]), s(&c[4]));
                assert_eq!(spellings[0], s(&c[4]));
                spellings.sort_unstable();
                assert_eq!(json!(spellings), c[5], "{line}");
            }
            "shelf" => assert_eq!(json!(model_shelf_ok(s(&c[1]), s(&c[2]))), c[3], "{line}"),
            "band" => {
                let rows = c[1].as_array().unwrap().iter();
                let rows: Vec<PriceRow> = rows.map(|r| price_row(r.as_array().unwrap())).collect();
                same(&shown_band(asking_band(&rows)), &c[2], line);
            }
            "index" => check_index(&c, line),
            other => panic!("{other}"),
        }
        seen += 1;
    }
    seen
}

#[test]
fn as_in_typescript() {
    let seen = check(include_str!("../tests/fixtures/model-pages.jsonl"));
    assert!(seen > 300, "{seen}");
    if let Ok(path) = std::env::var("MODEL_PAGES_FULL") {
        let seen = check(&std::fs::read_to_string(path).unwrap());
        assert!(seen > 4_000, "{seen}");
        println!("{seen} cases");
    }
}

#[test]
fn the_lineage_is_there() {
    assert!(MODEL_LINEAGE.len() > 50);
    assert!(
        MODEL_LINEAGE["apple"]
            .lines
            .iter()
            .any(|line| line == "iPhone")
    );
}

async fn execute(sql: &mut PgConnection, statement: &str) {
    let statement = sqlx::AssertSqlSafe(statement.to_owned());
    sqlx::query(statement).execute(sql).await.unwrap();
}

fn model_pages(url: &str, env: &Value) -> ModelPages {
    let get = |name: &str| match name {
        "NEXT_PUBLIC_ENO_EDITION" => Some("marketplace".to_owned()),
        name => text(&env[name]),
    };
    let config = EditionConfig::from_env(get).unwrap();
    let login = url.replacen("//postgres@", "//eno_rust_lib_31@", 1);
    let db = Db::open(&DbConfig::new(&login).unwrap()).unwrap();
    ModelPages::new(db.clone(), EditionScope::new(db, &config))
}

/// The same rows in the same database, read here and by the TypeScript with its real `buildFeedFilters`. Read with the rights of
/// `oracle/grants.toml` and no more; `role.mjs --apply` made the login.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_rows_give_the_same_pages() {
    let url = std::env::var("MODEL_PAGES_DB").unwrap();
    assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
    let recorded = std::env::var("MODEL_ROWS_FULL").map_or_else(
        |_| include_str!("../tests/fixtures/model-rows.jsonl").to_owned(),
        |path| std::fs::read_to_string(path).unwrap(),
    );
    let mut lines = recorded.lines();
    let head: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    let mut sql = PgConnection::connect(&url).await.unwrap();
    let (mut seen, mut refused) = (0, 0);
    for line in lines {
        let c: Value = serde_json::from_str(line).unwrap();
        for statement in head["setup"].as_array().unwrap() {
            execute(&mut sql, s(statement)).await;
        }
        sqlx::query(sqlx::AssertSqlSafe(s(&head["insert"]).to_owned()))
            .bind(c["rows"].to_string())
            .execute(&mut sql)
            .await
            .unwrap();
        let models = model_pages(&url, &c["env"]);
        seen += 1;
        let index = match models.model_page_index().await {
            Ok(index) => index,
            Err(ScopeError::Desk(_)) => {
                assert_eq!(c["out"], "DeskResolutionError", "{line}");
                refused += 1;
                continue;
            }
            Err(error) => panic!("{error}"),
        };
        let mut got = Vec::new();
        for page in pages(&index) {
            let mut one = shown(page);
            one.push(shown_band(models.load_model_band(page).await.unwrap()));
            got.push(one);
        }
        same(&json!(got), &c["out"]["pages"], line);
        let submitted = models.submittable_model_pages().await.unwrap();
        let submitted: Vec<_> = submitted.iter().map(|page| &page.slug).collect();
        assert_eq!(json!(submitted), c["out"]["submitted"], "{line}");
        let linked = models.linked_model_pages().await.unwrap();
        let linked: Vec<_> = linked.iter().map(|page| &page.name).collect();
        assert_eq!(json!(linked), c["out"]["linked"], "{line}");
    }
    assert!(seen > 5 && refused > 0, "{seen} {refused}");

    // One read serves an hour of callers, also those who come while it runs; an old index is read again, a failure is not kept.
    let models = model_pages(&url, &json!({}));
    let (a, b) = tokio::join!(models.model_page_index(), models.model_page_index());
    let first = a.unwrap();
    assert!(Arc::ptr_eq(&first, &b.unwrap()));
    execute(&mut sql, r#"ALTER TABLE "Brand" RENAME TO "Brand_away""#).await;
    let kept = models.clone().model_page_index().await;
    let old = ModelPages {
        keep: Duration::ZERO,
        ..models.clone()
    };
    let failed = old.model_page_index().await;
    execute(&mut sql, r#"ALTER TABLE "Brand_away" RENAME TO "Brand""#).await;
    assert!(Arc::ptr_eq(&first, &kept.unwrap()));
    assert!(matches!(failed, Err(ScopeError::Db(_))));
    let again = models.model_page_index().await.unwrap();
    assert!(!Arc::ptr_eq(&first, &again));
    assert_eq!(*first, *again);
}
