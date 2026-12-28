#![allow(clippy::unwrap_used, clippy::panic)]

use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use eno_core::edition_scope::SellerFilter;
use eno_db::{DbConfig, RoleCheck};
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};

use super::*;

fn strings(v: &Value) -> Option<Vec<String>> {
    serde_json::from_value(v.clone()).unwrap()
}

fn as_json(f: &SiteFacts) -> Value {
    let [hcmc, hanoi, da_nang] = &f.by_city;
    json!({
        "live": f.live,
        "linked": f.linked,
        "homeFeed": f.home_feed,
        "byCategory": f.by_category,
        "motorbikes": f.motorbikes,
        "byCity": {"hcmc": hcmc, "hanoi": hanoi, "daNang": da_nang},
    })
}

fn grouped(v: &Value) -> Vec<Grouped> {
    let rows: Vec<(String, i64)> = serde_json::from_value(v.clone()).unwrap();
    rows.into_iter()
        .map(|(category_id, count)| Grouped { category_id, count })
        .collect()
}

/// Written by `w/shared-lib-53/oracle/facts.ts`, which runs the TypeScript. The texts are compared, so the order of the slugs counts.
#[test]
fn assembles_as_typescript() {
    let recorded = include_str!("../tests/fixtures/shared-lib-53-facts.jsonl");
    let mut seen = 0;
    for line in recorded.lines() {
        let c: Value = serde_json::from_str(line).unwrap();
        seen += 1;
        if let Some(cities) = c.get("cities") {
            let ours = City::ALL.map(|city| json!([city.province(), city.name()]));
            assert_eq!(json!(ours), *cities);
            continue;
        }
        if let Some(shares) = c.get("shares") {
            for share in shares.as_array().unwrap() {
                let got = share_of(share[0].as_u64().unwrap(), share[1].as_u64().unwrap());
                let word = got.map(|got| format!("{got:?}").to_lowercase());
                assert_eq!(json!(word), share[2], "{share}");
            }
            continue;
        }
        let categories: Vec<(String, String)> =
            serde_json::from_value(c["categories"].clone()).unwrap();
        let city = [&c["byCity"][0], &c["byCity"][1], &c["byCity"][2]].map(grouped);
        let facts = assemble_facts(
            &categories,
            &grouped(&c["live"]),
            &grouped(&c["linked"]),
            &grouped(&c["homeFeed"]),
            c["motorbikes"].as_u64().unwrap(),
            [&city[0], &city[1], &city[2]],
        );
        assert_eq!(facts.read_at_ms, None);
        assert_eq!(as_json(&facts).to_string(), c["out"].to_string(), "{line}");
        for ask in c["inCity"].as_array().unwrap() {
            let city = City::ALL[usize::try_from(ask[0].as_u64().unwrap()).unwrap()];
            assert_eq!(
                json!(facts.in_city(city, ask[1].as_str())),
                ask[2],
                "{ask} {line}"
            );
        }
    }
    assert!(seen > 90, "{seen}");
}

#[test]
fn a_share_of_huge_numbers_does_not_overflow() {
    assert_eq!(share_of(u64::MAX - 1, u64::MAX), Some(Share::Almost));
    assert_eq!(share_of(u64::MAX / 2, u64::MAX), Some(Share::Some));
}

fn run<T>(work: impl Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(work)
}

fn open(url: &str) -> Db {
    Db::open(&DbConfig::new(url).unwrap().role_check(RoleCheck::Off)).unwrap()
}

/// `loadSiteFacts` and [`read_counts`] on the same rows. The first line of the file holds the statements that make them and the spellings
/// of the three provinces, each other line a case with its rows and with the filter `scopedListingWhere` gave there.
/// The counts are read as the login `SITE_FACTS_ROLE`, made by `scripts/db-gate/role.mjs` from `grants.toml` under another name: a column
/// that is not granted, or a table without its policy, fails here.
#[test]
#[ignore = "needs a throwaway database"]
fn counts_as_typescript_on_the_same_rows() {
    let url = std::env::var("SITE_FACTS_DB").unwrap();
    assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
    let role = std::env::var("SITE_FACTS_ROLE").unwrap();
    assert_ne!(role, "postgres");
    let reader = url.replacen("postgres@", &format!("{role}@"), 1);
    let recorded = include_str!("../tests/fixtures/shared-lib-53-rows.jsonl");
    let mut lines = recorded.lines();
    let head: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    let places = [0, 1, 2].map(|i| {
        let aliases: Vec<&str> = head["aliases"][i]
            .as_array()
            .unwrap()
            .iter()
            .map(|alias| alias.as_str().unwrap())
            .collect();
        Place::new(City::ALL[i].province(), &aliases)
    });
    run(async {
        let db = open(&reader);
        let mut sql = PgConnection::connect(&url).await.unwrap();
        let mut seen = 0;
        for line in lines {
            let c: Value = serde_json::from_str(line).unwrap();
            for statement in head["setup"].as_array().unwrap() {
                let statement = sqlx::AssertSqlSafe(statement.as_str().unwrap().to_owned());
                sqlx::query(statement).execute(&mut sql).await.unwrap();
            }
            let insert = sqlx::AssertSqlSafe(head["insert"].as_str().unwrap().to_owned());
            sqlx::query(insert)
                .bind(c["rows"].to_string())
                .execute(&mut sql)
                .await
                .unwrap();
            let seller = c["scope"]["in"].is_array() || c["scope"]["notIn"].is_array();
            let scope = ListingScope {
                seller: seller.then(|| SellerFilter {
                    r#in: strings(&c["scope"]["in"]),
                    not_in: strings(&c["scope"]["notIn"]),
                }),
                category_not: c["scope"]["categoryNot"].as_str().map(str::to_owned),
            };
            let facts = read_counts(&db, &scope, &places).await.unwrap();
            // Database order in TypeScript: only the numbers are compared.
            assert_eq!(as_json(&facts), c["out"], "{line}");
            seen += 1;
        }
        assert!(seen > 20, "{seen}");
        // An error of the database is an error here, and `None` for the caller.
        let rename = r#"ALTER TABLE "Category" RENAME TO "Category_away""#;
        sqlx::query(rename).execute(&mut sql).await.unwrap();
        let scope = ListingScope {
            seller: None,
            category_not: None,
        };
        let failed = read_counts(&db, &scope, &places).await;
        let back = r#"ALTER TABLE "Category_away" RENAME TO "Category""#;
        sqlx::query(back).execute(&mut sql).await.unwrap();
        assert!(failed.is_err());
    });
}

const SHORT: Limits = Limits {
    keep: Duration::from_secs(600),
    wait: Duration::from_millis(50),
    read: Duration::from_secs(60),
};
const PATIENT: Limits = Limits {
    wait: Duration::from_secs(20),
    ..SHORT
};

/// Nothing connects to that address before a query is sent.
fn memory() -> Memory {
    Memory {
        db: open("postgresql://postgres@127.0.0.1:9/none"),
        state: Arc::default(),
    }
}

async fn good(reads: Arc<AtomicUsize>, after: Duration) -> Result<SiteFacts, Arc<str>> {
    let motorbikes = reads.fetch_add(1, Relaxed) as u64 + 1;
    tokio::time::sleep(after).await;
    Ok(assemble_facts(
        &[],
        &[],
        &[],
        &[],
        motorbikes,
        [&[], &[], &[]],
    ))
}

const NOW: Duration = Duration::ZERO;
const SLOW: Duration = Duration::from_millis(300);

fn now_ms() -> i64 {
    (time::OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000) as i64
}

#[test]
fn callers_share_a_read_and_its_counts_are_kept() {
    run(async {
        let (memory, reads) = (memory(), Arc::new(AtomicUsize::new(0)));
        let before = now_ms();
        let callers: Vec<_> = (0..20)
            .map(|_| {
                let (memory, reads) = (memory.clone(), reads.clone());
                tokio::spawn(async move { memory.load(PATIENT, good(reads, SLOW)).await.unwrap() })
            })
            .collect();
        let mut answers = Vec::new();
        for caller in callers {
            answers.push(caller.await.unwrap());
        }
        answers.push(
            memory
                .load(PATIENT, good(reads.clone(), NOW))
                .await
                .unwrap(),
        );
        assert_eq!(reads.load(Relaxed), 1);
        assert!(answers.iter().all(|one| Arc::ptr_eq(one, &answers[0])));
        // Dated by the end of the read.
        let at = answers[0].read_at_ms.unwrap();
        assert!(at >= before + 290 && at <= now_ms(), "{before} {at}");
    });
}

#[test]
fn old_counts_are_not_served_and_a_failure_is_not_kept() {
    run(async {
        let (memory, reads) = (memory(), Arc::new(AtomicUsize::new(0)));
        let fail = async || memory.load(PATIENT, async { Err("away".into()) }).await;
        assert!(fail().await.is_none());
        let first = memory
            .load(PATIENT, good(reads.clone(), NOW))
            .await
            .unwrap();
        assert!(Arc::ptr_eq(&first, &fail().await.unwrap()));
        let old = Limits {
            keep: Duration::ZERO,
            ..PATIENT
        };
        assert!(
            memory
                .load(old, async { Err("away".into()) })
                .await
                .is_none()
        );
        let next = memory.load(old, good(reads.clone(), NOW)).await.unwrap();
        assert_eq!((first.motorbikes, next.motorbikes), (1, 2));
    });
}

#[test]
fn a_slow_read_goes_on_without_its_callers() {
    run(async {
        let (memory, reads) = (memory(), Arc::new(AtomicUsize::new(0)));
        assert!(
            memory
                .load(SHORT, good(reads.clone(), SLOW))
                .await
                .is_none()
        );
        // Another caller joins the same read, and one leaves before it ends.
        let left = memory.load(PATIENT, good(reads.clone(), SLOW));
        assert!(
            tokio::time::timeout(Duration::from_millis(20), left)
                .await
                .is_err()
        );
        let facts = memory
            .load(PATIENT, good(reads.clone(), NOW))
            .await
            .unwrap();
        assert_eq!((facts.motorbikes, reads.load(Relaxed)), (1, 1));
    });
}

#[test]
fn a_read_that_panics_or_hangs_makes_room_for_another() {
    run(async {
        let (memory, reads) = (memory(), Arc::new(AtomicUsize::new(0)));
        let broken = memory.load(PATIENT, async { panic!("in the read") }).await;
        assert!(broken.is_none());
        let ended = Limits {
            read: Duration::from_millis(100),
            ..PATIENT
        };
        assert!(memory.load(ended, std::future::pending()).await.is_none());
        let facts = memory.load(PATIENT, good(reads, NOW)).await;
        assert_eq!(facts.unwrap().motorbikes, 1);
    });
}
