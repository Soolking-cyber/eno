#![allow(clippy::unwrap_used)] // a test that cannot read its recording fails

use eno_base::edition::{Edition, EditionConfig};
use eno_base::taxonomy::RangeColumn;
use eno_db::sqlx::{AssertSqlSafe, Connection, PgConnection, raw_sql};
use eno_db::{DbConfig, RoleCheck};

use super::*;

const SEED: &str = include_str!("../tests/fixtures/area-cron-saved-search-alerts-1-seed.sql");
const SEED_2: &str = include_str!("../tests/fixtures/area-cron-saved-search-alerts-1-seed-2.sql");
const WHERE: &str = include_str!("../tests/fixtures/area-cron-saved-search-alerts-1-where.jsonl");
const POSTED: &str = include_str!("../tests/fixtures/area-cron-saved-search-alerts-1-posted.jsonl");

/// Its first line changes the rows, as do those of [`POSTED`].
const PROBES: &str = include_str!("../tests/fixtures/area-cron-saved-search-alerts-1-probes.jsonl");

/// The tests that fill the database take turns.
pub(crate) static DATABASE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn throwaway() -> String {
    let url = std::env::var("AREA_CRON_SAVED_SEARCH_ALERTS_1_DB").unwrap();
    assert!(
        url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    url
}

fn open(url: &str) -> Db {
    Db::open(&DbConfig::new(url).unwrap().role_check(RoleCheck::Off)).unwrap()
}

/// The database as the code under test sees it: with the login of `oracle/grants.toml` when `…_LOGIN` names it (`LOGIN=1 oracle/joint.sh`).
pub(crate) fn service() -> Db {
    let Ok(login) = std::env::var("AREA_CRON_SAVED_SEARCH_ALERTS_1_LOGIN") else {
        return open(&throwaway());
    };
    assert!(
        login.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    open(&login)
}

async fn run(sql: String) {
    let mut admin = PgConnection::connect(&throwaway()).await.unwrap();
    raw_sql(AssertSqlSafe(sql))
        .execute(&mut admin)
        .await
        .unwrap();
}

/// The database of `fleetdb area-cron-saved-search-alerts-1` with the recorded rows.
pub(crate) async fn seeded() -> Db {
    let url = throwaway();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    raw_sql(PROBES_BACK).execute(&mut admin).await.unwrap();
    raw_sql(
        r#"SET client_min_messages = warning; TRUNCATE "Listing", "SavedSearch", "Notification", "Seller", "Profile", "Category" CASCADE"#,
    )
    .execute(&mut admin)
    .await
    .unwrap();
    for seed in [SEED, SEED_2] {
        raw_sql(seed).execute(&mut admin).await.unwrap();
    }
    open(&url)
}

async fn ids(reads: Reads<'_>, stored: &str, alert: bool) -> Option<String> {
    let value = js_compat::json::parse(stored).unwrap();
    if refused_types(&value).is_some() {
        return None;
    }
    let p = SavedSearchParams::from_stored(stored).unwrap()?;
    let filter = build_listing_where(reads, &p, alert).await.ok()?;
    let filter = scoped(reads, filter).await.unwrap();
    let mut q = QueryBuilder::<Postgres>::new(r#"SELECT l.id FROM "Listing" l WHERE "#);
    filter.push_sql(&mut q, "l");
    let found: Vec<String> = q.build_query_scalar().fetch_all(reads.db).await.unwrap();
    assert_eq!(
        count(reads.db, &filter).await.unwrap(),
        i64::try_from(found.len()).unwrap()
    );
    let mut numbers: Vec<u32> = found.iter().map(|id| id[1..].parse().unwrap()).collect();
    numbers.sort_unstable();
    let words: Vec<String> = numbers.iter().map(ToString::to_string).collect();
    Some(words.join(" "))
}

fn edition_of(db: &Db) -> EditionScope {
    let config = EditionConfig {
        edition: Edition::Marketplace,
        hidden_desk_emails: vec!["desk@example.test".to_owned()],
        allowed_emails: Vec::new(),
        trip_emails: Vec::new(),
        visa_emails: Vec::new(),
    };
    EditionScope::new(db.clone(), &config)
}

async fn as_recorded(recording: &str) {
    let _turn = DATABASE.lock().await;
    seeded().await;
    let db = service();
    let edition = edition_of(&db);
    let districts = DistrictDirectory::new(db.clone(), edition.clone());
    let memo = RequestMemo::new();
    let reads = Reads {
        db: &db,
        edition: &edition,
        districts: &districts,
        memo: &memo,
    };
    let mut wrong = Vec::new();
    for line in recording.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        if let Some(sql) = case["sql"].as_str() {
            run(sql.to_owned()).await;
            continue;
        }
        let stored = case["in"].as_str().unwrap();
        for (name, alert) in [("plain", false), ("alert", true)] {
            let got = ids(reads, stored, alert).await;
            if got.as_deref() != case[name].as_str() {
                wrong.push(format!(
                    "{stored} {name}: {got:?}, recorded {:?}",
                    case[name].as_str()
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn matches_the_listings_typescript_matches() {
    assert!(WHERE.lines().count() > 130);
    as_recorded(WHERE).await;
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_posted_window_matches_as_typescript() {
    assert_eq!(POSTED.lines().count(), 22);
    as_recorded(POSTED).await;
}

/// "Listing" as it was before [`probe_fails`].
const PROBES_BACK: &str = r#"DO $$ BEGIN
    IF to_regclass('public."Listing_kept"') IS NOT NULL THEN
        DROP VIEW "Listing";
        DROP FUNCTION probe_answers();
        ALTER TABLE "Listing_kept" RENAME TO "Listing";
    END IF;
END $$"#;

/// From here on the probe of the district reading (1) or that of the plain words (2) is an error, and nothing else is: only the first
/// names the district, and only probes stop at one row.
async fn probe_fails(which: i64) {
    let names_it = if which == 1 { "LIKE" } else { "NOT LIKE" };
    let view = r#"ALTER TABLE "Listing" RENAME TO "Listing_kept";
        CREATE FUNCTION probe_answers() RETURNS boolean LANGUAGE plpgsql STABLE AS $f$ BEGIN
            IF current_query() LIKE '% LIMIT 1' AND current_query() NAMES_IT '%"district"%' THEN RAISE EXCEPTION 'away'; END IF;
            RETURN true;
        END $f$;
        CREATE VIEW "Listing" AS SELECT * FROM "Listing_kept" WHERE probe_answers();"#;
    run(view.replace("NAMES_IT", names_it)).await;
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_probe_that_fails_keeps_the_district_reading() {
    let _turn = DATABASE.lock().await;
    let db = seeded().await;
    let mut count = 0;
    for line in PROBES.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        if let Some(sql) = case["sql"].as_str() {
            run(sql.to_owned()).await;
            continue;
        }
        let failing = case["failing"].as_i64().unwrap();
        if failing > 0 {
            probe_fails(failing).await;
        }
        let edition = edition_of(&db);
        let districts = DistrictDirectory::new(db.clone(), edition.clone());
        let reads = Reads {
            db: &db,
            edition: &edition,
            districts: &districts,
            memo: &RequestMemo::new(),
        };
        let got = ids(reads, case["in"].as_str().unwrap(), true).await;
        run(PROBES_BACK.to_owned()).await;
        assert_eq!(got.as_deref(), case["ids"].as_str(), "{case}");
        count += 1;
    }
    assert_eq!(count, 12);
}

#[test]
fn a_stored_value_of_the_wrong_type_is_named() {
    let refused = |text: &str| refused_types(&serde_json::from_str(text).unwrap());
    assert_eq!(refused(r#"{"category":5}"#), Some("category"));
    assert_eq!(refused(r#"{"q":["a"]}"#), Some("q"));
    assert_eq!(refused(r#"{"district":"d1","model":true}"#), Some("model"));
    for fine in [
        r#"{"category":0,"q":"","district":false,"brand":null,"condition":5,"priceMin":"1"}"#,
        "null",
        "5",
        "[1]",
    ] {
        assert_eq!(refused(fine), None, "{fine}");
    }
}

#[test]
fn a_whole_column_takes_a_cut_bound_of_32_bits() {
    let range = |gte| {
        range_clause(RangeClause {
            column: RangeColumn::Year,
            gte: Some(gte),
            lte: None,
        })
    };
    let at_least = |n| ListingWhere::And(vec![is(Column::Year, Test::AtLeast(Scalar::Whole(n)))]);
    assert_eq!(range(2018.5).unwrap(), at_least(2018));
    assert_eq!(range(2_147_483_647.0).unwrap(), at_least(2_147_483_647));
    assert!(range(2_147_483_648.0).is_err());
}
