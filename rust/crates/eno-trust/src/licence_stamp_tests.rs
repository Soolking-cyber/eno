//! What the TypeScript answered (`w/shared-lib-26/oracle/{pure,db}.ts`), for the four licence files. `SHARED_LIB_26_FULL=<folder>` reads the
//! large recording.
#![allow(clippy::unwrap_used, clippy::panic)]

use eno_db::sqlx::{self, AssertSqlSafe, Connection, PgConnection};
use serde_json::json;

use super::*;
use crate::licence_check_copy::*;
use crate::listing_guard::*;

fn cases() -> Vec<Value> {
    let text = match std::env::var("SHARED_LIB_26_FULL") {
        Ok(dir) => std::fs::read_to_string(format!("{dir}/trust.jsonl")).unwrap(),
        Err(_) => include_str!("../tests/fixtures/shared-lib-26-trust.jsonl").to_owned(),
    };
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn row(v: &Value) -> (LicenceRow<'_>, bool) {
    let row = LicenceRow {
        category_slug: v["categorySlug"].as_str().unwrap(),
        subcategory_slug: v["subcategorySlug"].as_str(),
        seller_id: v["sellerId"].as_str().unwrap(),
        attributes: v["attributes"].as_str(),
        verification_method: v["verificationMethod"].as_str(),
    };
    (row, v["verified"].as_bool().unwrap())
}

#[test]
fn as_the_typescript() {
    let mut seen = 0;
    for case in cases() {
        let c = &case;
        let (from, got) = match c[0].as_str().unwrap() {
            "copy" => (
                1,
                json!([LICENCE_CHECK_REQUIRED_COPY, LISTING_CHANGED_COPY]),
            ),
            "message" => (
                3,
                json!([provider_licence_api_message(
                    c[1].as_bool().unwrap(),
                    c[2].as_str()
                )]),
            ),
            "const" => {
                let whitelist = LICENCE_WHITELIST.map(
                    |w| json!({ "sellerId": w.seller_id, "name": w.name, "aisles": w.aisles }),
                );
                let g = LICENCE_GRANDFATHER;
                let numbers = json!([
                    whitelist,
                    LICENCE_STAMP_PREFIX,
                    LICENCE_HELD_NOTE,
                    g.seller_id,
                    g.handle,
                    g.subcategory_slug,
                    g.until,
                    licence_grandfather_ends_at(),
                    MIN_PRICE_VND as i64,
                    JEV_MODEL,
                    JEV_PROMO,
                    JEV_FAKE_PRICE,
                    JEV_DAILY_CAP,
                    JEV_SELLER_DAILY_CAP,
                ]);
                (1, numbers)
            }
            "white" => (
                3,
                json!([is_licence_whitelisted(c[1].as_str(), c[2].as_str())]),
            ),
            "stamp" => {
                let v = ProviderLicence {
                    legal_name: c[3]["legalName"].as_str().unwrap().to_owned(),
                    licence_no: c[3]["licenceNo"].as_str().unwrap().to_owned(),
                };
                (
                    4,
                    json!([licence_stamp_for(c[1].as_str().unwrap(), c[2].as_str(), &v)]),
                )
            }
            "row" => {
                let (r, verified) = row(&c[1]);
                let (desk, now) = (c[2].as_bool().unwrap(), c[3].as_f64().unwrap());
                // Whether the values can be accepted is recorded too: that rule needs `phone` (shared:lib#39).
                let acceptable = c[6].as_bool().unwrap();
                let got = json!([
                    licence_cleared(&r, desk),
                    licence_grandfathered(&r, verified, now),
                    acceptable,
                    state_with(&r, verified, desk, now, &|_, _| acceptable),
                ]);
                (4, got)
            }
            "grand" => {
                let (r, verified) = row(&c[1]);
                (
                    3,
                    json!([licence_grandfathered(&r, verified, c[2].as_f64().unwrap())]),
                )
            }
            "mark" => {
                let (verified, hold) = (c[1].as_bool().unwrap(), c[2].as_bool().unwrap());
                (4, json!([licence_held_mark(verified, hold, c[3].as_str())]))
            }
            "sql" => (2, json!([licence_cleared_sql(c[1].as_str().unwrap()).ok()])),
            other => panic!("{other}"),
        };
        assert_eq!(
            got.as_array().unwrap(),
            &c.as_array().unwrap()[from..],
            "{case}"
        );
        seen += 1;
    }
    assert!(seen > 300, "{seen}");
}

#[test]
fn the_states_with_the_real_rule() {
    for case in cases().iter().filter(|case| case[0] == "row") {
        let (r, verified) = row(&case[1]);
        let (desk, now) = (case[2].as_bool().unwrap(), case[3].as_f64().unwrap());
        let got = licence_state_of(&r, verified, desk, now);
        assert_eq!(json!(got), case[7], "{case}");
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_filters_find_the_same_rows() {
    let url = std::env::var("SHARED_LIB_26_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    let _alone = crate::listing_guard::tests::ALONE.lock().await;
    let mut db = PgConnection::connect(&url).await.unwrap();
    let file = include_str!("../tests/fixtures/shared-lib-26-licence-db.json");
    let file: Value = serde_json::from_str(file).unwrap();
    for sql in file["seed"].as_array().unwrap() {
        let sql = AssertSqlSafe(sql.as_str().unwrap().to_owned());
        sqlx::raw_sql(sql).execute(&mut db).await.unwrap();
    }
    const FROM: &str = r#"SELECT id FROM "Listing" l WHERE "#;
    for alias in ["", "l", "l."] {
        for case in file["cleared"].as_array().unwrap() {
            let desk: Vec<String> = serde_json::from_value(case[0].clone()).unwrap();
            let mut q = QueryBuilder::<Postgres>::new(FROM);
            push_licence_cleared(&mut q, alias, &desk);
            q.push(" ORDER BY id");
            let ids: Vec<String> = q.build_query_scalar().fetch_all(&mut db).await.unwrap();
            assert_eq!(json!(ids), case[1], "{desk:?}");
        }
        let mut q = QueryBuilder::<Postgres>::new(FROM);
        push_licence_whitelist(&mut q, alias);
        q.push(" ORDER BY id");
        let ids: Vec<String> = q.build_query_scalar().fetch_all(&mut db).await.unwrap();
        assert_eq!(json!(ids), file["whitelist"]);
    }
    let sql = format!("{FROM}{} ORDER BY id", licence_cleared_sql("l.").unwrap());
    let ids: Vec<String> = sqlx::query_scalar(AssertSqlSafe(sql))
        .fetch_all(&mut db)
        .await
        .unwrap();
    assert_eq!(json!(ids), file["sql"]);
}
