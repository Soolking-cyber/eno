//! The recordings of `w/shared-lib-26/oracle/{pure,db}.ts`: what the TypeScript answered. `SHARED_LIB_26_FULL=<folder>` reads the large one.
#![allow(clippy::unwrap_used, clippy::panic)]

use eno_db::sqlx::{self, AssertSqlSafe, Connection, PgConnection, Postgres, QueryBuilder};
use serde_json::json;

use super::*;
use crate::last_seen::{day_coarse, last_seen_bucket};
use crate::listing_condition::*;
use crate::listing_ids::*;

const HOST: &str = "https://proj.supabase.co//";

fn cases() -> Vec<Value> {
    let text = match std::env::var("SHARED_LIB_26_FULL") {
        Ok(dir) => std::fs::read_to_string(format!("{dir}/base.jsonl")).unwrap(),
        Err(_) => include_str!("../tests/fixtures/shared-lib-26-base.jsonl").to_owned(),
    };
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn object(key: Option<ObjectKey>) -> Value {
    key.map_or(
        Value::Null,
        |o| json!({ "bucket": o.bucket, "key": o.key, "url": o.url }),
    )
}

#[test]
fn as_the_typescript() {
    let mut seen = 0;
    for case in cases() {
        let c = &case;
        let got = match c[0].as_str().unwrap() {
            "day" => json!([day_coarse(c[1].as_f64())]),
            "seen" => json!([last_seen_bucket(c[1].as_str(), c[2].as_f64().unwrap())]),
            "image" => {
                let url = c[1].as_str().unwrap();
                json!([
                    is_listing_image_url(&c[1], HOST),
                    is_listing_video_url(&c[1], HOST),
                    object(listing_object_key(url, HOST)),
                    is_first_party_storage_url(&c[1], HOST),
                    is_mock_image_url(url),
                    listing_image_source(url, HOST),
                ])
            }
            "odd" => json!([
                is_listing_image_url(&c[1], HOST),
                is_listing_video_url(&c[1], HOST),
                is_first_party_storage_url(&c[1], HOST),
            ]),
            "const" => json!([
                storage_host(HOST),
                RASTER_EXTENSIONS,
                VIDEO_EXTENSIONS,
                IDS_FAST_PATH_MAX,
                SAVED_KEEPABLE_STATUSES,
                SAVED_IDS_PER_WRITE,
                CONDITION_CHOICES,
            ]),
            "id" => json!([is_saved_listing_id(c[1].as_str().unwrap())]),
            "cond" => {
                let word = c[1].as_str().unwrap();
                json!([
                    condition_filter(Some(word)).map(|c| match c {
                        Condition::New => "new",
                        Condition::Used => "used",
                    }),
                    canonical_condition(word),
                    condition_choice(Some(word)).map(|c| c.value),
                ])
            }
            other => panic!("{other}"),
        };
        let want = &c.as_array().unwrap()[match c[0].as_str().unwrap() {
            "const" => 1,
            "seen" => 3,
            _ => 2,
        }..];
        assert_eq!(got.as_array().unwrap(), want, "{case}");
        seen += 1;
    }
    assert!(seen > 350, "{seen}");
}

/// Without a storage address nothing is ours, as in TypeScript, where the prefix is then null.
#[test]
fn without_a_storage_address() {
    let url = "/storage/v1/object/public/listings/a.webp";
    for host in ["", "/", "//"] {
        assert_eq!(listing_object_key(url, host), None);
        assert!(!is_first_party_storage_url(&json!(url), host));
        assert_eq!(listing_image_source(url, host), url);
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_condition_filter_finds_the_same_rows() {
    let url = std::env::var("SHARED_LIB_26_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    let mut db = PgConnection::connect(&url).await.unwrap();
    let file: Value = serde_json::from_str(include_str!(
        "../tests/fixtures/shared-lib-26-condition-db.json"
    ))
    .unwrap();
    for sql in file["seed"].as_array().unwrap() {
        let sql = AssertSqlSafe(sql.as_str().unwrap().to_owned());
        sqlx::raw_sql(sql).execute(&mut db).await.unwrap();
    }
    for case in file["cases"].as_array().unwrap() {
        for alias in ["", "l", "l."] {
            let mut q = QueryBuilder::<Postgres>::new(r#"SELECT id FROM "Listing" l WHERE TRUE"#);
            if let Some(c) = condition_filter(case[0].as_str()) {
                q.push(" AND ");
                push_condition(&mut q, alias, c);
            }
            q.push(" ORDER BY id");
            let ids: Vec<String> = q.build_query_scalar().fetch_all(&mut db).await.unwrap();
            assert_eq!(json!(ids), case[1], "{case}");
        }
    }
}
