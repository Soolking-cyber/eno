//! `oracle/pure.ts` and `oracle/hubs.ts` ran the TypeScript of `vehicle-hub-stats.ts` and `vehicle-hubs.ts`.
#![allow(clippy::unwrap_used, clippy::panic)]

use eno_base::edition::EditionConfig;
use eno_db::sqlx::{self, AssertSqlSafe, Connection, PgConnection};
use eno_db::{DbConfig, RoleCheck};
use js_compat::intl::{Zone, iso_day};
use serde_json::json;

use super::*;
use crate::vehicle_hub_stats::{link_state, quantile, reference_sources, summarize};

/// The lines kept here, or all of them from the folder `SHARED_LIB_64_FULL`.
fn lines(name: &str, kept: &str) -> Vec<Value> {
    let full = std::env::var("SHARED_LIB_64_FULL").ok();
    let full = full.map(|dir| std::fs::read_to_string(format!("{dir}/{name}.jsonl")).unwrap());
    let text = full.as_deref().unwrap_or(kept);
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

/// Every number a float.
fn plain(value: &Value) -> Value {
    match value {
        Value::Number(n) => json!(n.as_f64()),
        Value::Array(items) => items.iter().map(plain).collect(),
        Value::Object(map) => map.iter().map(|(k, v)| (k.clone(), plain(v))).collect(),
        other => other.clone(),
    }
}

fn text(value: &Value) -> String {
    value.as_str().unwrap().to_owned()
}

fn period(row: &HubRow) -> Option<&'static str> {
    row.period().map(|period| match period {
        RentalPeriod::Hourly => "hourly",
        RentalPeriod::Daily => "daily",
        RentalPeriod::Weekly => "weekly",
        RentalPeriod::Monthly => "monthly",
    })
}

/// `[price, unit, attributes, title, district, shop, partner, imported]`
fn vehicle(at: usize, r: &Value) -> (HubRow, Shop, bool) {
    let partner = r[6] == true;
    let row = HubRow {
        id: at.to_string(),
        price: r[0].as_f64().unwrap(),
        price_unit: text(&r[1]),
        attributes: attributes_of(r[2].as_str()),
        title: text(&r[3]),
        district: r[4].as_str().map(str::to_owned),
    };
    let shop = Shop {
        name: text(&r[5]),
        href: format!("/{}", text(&r[5])),
        partner,
    };
    (row.trusted(partner, r[2].as_str()), shop, r[7] == true)
}

fn models(rows: &[(HubRow, Shop, bool)]) -> Vec<ModelLine> {
    model_lines(rows.iter().map(|(row, shop, imported)| ModelRow {
        row,
        partner: shop.partner,
        imported: *imported,
    }))
}

/// Many rows at once: every figure.
fn figures(rows: &Value) -> Value {
    let rows = rows.as_array().unwrap().iter().enumerate();
    let rows: Vec<_> = rows.map(|(at, r)| vehicle(at, r)).collect();
    let only: Vec<HubRow> = rows.iter().map(|(row, ..)| row.clone()).collect();
    let of_row = |r: &HubRow| {
        json!([
            period(r),
            r.day_price(),
            r.seats(),
            r.transmission(),
            r.is_vinfast()
        ])
    };
    json!([
        car_cohorts(&only),
        bike_cohorts(&only),
        shop_lines(rows.iter().map(|(row, shop, _)| (row, shop))),
        models(&rows),
        district_counts(&only, 8),
        district_counts(&only, 200),
        only.iter().map(of_row).collect::<Vec<_>>(),
    ])
}

/// Titles beside three good models: what each becomes.
fn titles(asked: &Value) -> Value {
    let asked = asked.as_array().unwrap();
    let good = ["Honda Aa", "Honda Bb", "Honda Cc"]
        .map(|model| json!([format!("{model} motorbike rental"), true, 150_000]));
    let rows = asked.iter().chain(&good).enumerate().map(|(at, r)| {
        let row = json!([r[2], "VND/day", null, r[0], null, "Mile", true, r[1]]);
        vehicle(at, &row)
    });
    let rows: Vec<_> = rows.collect();
    let electric: Vec<bool> = rows.iter().map(|(row, ..)| row.is_vinfast()).collect();
    json!([models(&rows), electric[..asked.len()]])
}

/// One text of attributes on a row priced by the month.
fn attributes(asked: &Value, partner: bool) -> Value {
    let row = json!([5e6, "VND/month", asked, "", null, "", partner, false]);
    let (row, ..) = vehicle(0, &row);
    json!([
        period(&row),
        row.day_price(),
        row.seats(),
        row.transmission()
    ])
}

#[test]
fn figures_as_typescript() {
    let kept = include_str!("../tests/fixtures/shared-lib-64-hub-stats.jsonl");
    let cases = lines("hub-stats", kept);
    assert!(cases.len() > 180, "{}", cases.len());
    for case in cases {
        let got = if case.get("models").is_some() {
            titles(&case["models"])
        } else if case.get("rows").is_some() {
            figures(&case["rows"])
        } else {
            attributes(&case["attrs"], case["partner"] == true)
        };
        assert_eq!(plain(&got), plain(&case["out"]), "{case}");
    }
}

#[test]
fn small_ones_as_typescript() {
    let numbers = |list: &Value| -> Vec<f64> {
        let list = list.as_array().unwrap().iter();
        list.map(|n| n.as_f64().unwrap()).collect()
    };
    let count = |n: &Value| usize::try_from(n.as_u64().unwrap()).unwrap();
    for line in include_str!("../tests/fixtures/shared-lib-64-hub-small.jsonl").lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let a = &case["a"];
        let got = match case["f"].as_str().unwrap() {
            "slug" => json!(vehicle_hub_kind_by_slug(a.as_str().unwrap())),
            "link" => json!(link_state(count(&a[0]), count(&a[1]))),
            "day" => json!(iso_day(a.as_f64().unwrap(), Zone::Vietnam)),
            // `NaN` is written as null on both sides.
            "quantile" => json!(quantile(&numbers(&a[0]), a[1].as_f64().unwrap())),
            "summarize" => {
                let odd = [f64::NAN, f64::INFINITY];
                json!(summarize(numbers(a).into_iter().chain(odd)))
            }
            "sources" => {
                let sources = a.as_array().unwrap().iter().map(|s| Source {
                    name: text(&s["name"]),
                    count: count(&s["count"]),
                    linked_count: count(&s["linkedCount"]),
                });
                json!(reference_sources(&sources.collect::<Vec<_>>()))
            }
            other => panic!("{other}"),
        };
        assert_eq!(plain(&got), plain(&case["out"]), "{line}");
    }
}

async fn seed(admin: &mut PgConnection, rows: &Value) {
    let clear =
        r#"TRUNCATE "Listing", "Handle", "Seller", "Profile", "Category", "Translation" CASCADE"#;
    sqlx::query(clear).execute(&mut *admin).await.unwrap();
    for (table, rows) in rows.as_object().unwrap() {
        let Some(first) = rows.get(0) else { continue };
        let columns = first.as_object().unwrap().keys();
        let columns: Vec<String> = columns.map(|c| format!("\"{c}\"")).collect();
        let columns = columns.join(", ");
        let sql = format!(
            r#"INSERT INTO "{table}" ({columns}) SELECT {columns} FROM jsonb_populate_recordset(NULL::"{table}", $1::jsonb)"#
        );
        let query = sqlx::query(AssertSqlSafe(sql)).bind(rows.to_string());
        query.execute(&mut *admin).await.unwrap();
    }
}

/// `ENO_SHARED_LIB_64_HUBS_DB="$(fleetdb shared-lib-64-hubs)"`: a throwaway database with the site's tables, which are emptied. The
/// cards also need `linked_seller.rs` (shared-lib-26).
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn pages_as_typescript() {
    let url = std::env::var("ENO_SHARED_LIB_64_HUBS_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let db = Db::open(&config).unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let edition = EditionConfig::from_env(|name: &str| match name {
        "NEXT_PUBLIC_ENO_EDITION" => Some("marketplace".to_owned()),
        "HIDDEN_DESK_OWNER_EMAILS" => Some("desk@example.test".to_owned()),
        _ => None,
    });
    let edition = edition.unwrap();
    let kept = include_str!("../tests/fixtures/shared-lib-64-hubs.jsonl");
    let (mut pages, mut cards) = (0, 0);
    for case in lines("hubs", kept) {
        seed(&mut admin, &case["seed"]).await;
        let scope = EditionScope::new(db.clone(), &edition);
        let kind: VehicleHubKind = serde_json::from_value(case["kind"].clone()).unwrap();
        let hub = load_vehicle_hub(&db, &scope, None, kind, DbTime::now()).await;
        let hub = hub.map_or_else(|_| json!("error"), |hub| json!(hub));
        cards += hub["listings"].as_array().map_or(0, Vec::len);
        let (got, want) = (plain(&hub), plain(&case["hub"]));
        if got != want {
            for name in want.as_object().into_iter().flat_map(|hub| hub.keys()) {
                assert_eq!(got[name], want[name], "{name} of {}", case["seed"]);
            }
        }
        assert_eq!(got, want);
        let live = vehicle_hub_live_count(&db, &scope, kind).await;
        let live = live.map_or_else(|_| json!("error"), |n| json!(n));
        assert_eq!(live, case["live"]);
        pages += 1;
    }
    assert!(pages > 8 && cards > 20, "{pages} {cards}");
    println!("{pages} pages, {cards} cards");
}
