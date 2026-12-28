#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::BTreeMap;

use eno_db::{DbConfig, RoleCheck};
use serde_json::json;
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use tokio::sync::{Mutex, MutexGuard};

use super::*;

static ONE_AT_A_TIME: Mutex<()> = Mutex::const_new(());

/// The throwaway database of the unit, for one test at a time: `SHARED_LIB_7_DB="$(fleetdb shared-lib-7)"`. The tables a test uses are
/// emptied.
pub(crate) struct Run {
    pub(crate) db: Db,
    url: String,
    _turn: MutexGuard<'static, ()>,
}

impl Run {
    pub(crate) async fn start() -> Self {
        let turn = ONE_AT_A_TIME.lock().await;
        let url = std::env::var("SHARED_LIB_7_DB").unwrap();
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not the throwaway database"
        );
        let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
        Self {
            db: Db::connect(&config).await.unwrap(),
            url,
            _turn: turn,
        }
    }

    pub(crate) async fn sql(&self, sql: &str) {
        let mut admin = PgConnection::connect(&self.url).await.unwrap();
        sqlx::raw_sql(AssertSqlSafe(sql.to_owned()))
            .execute(&mut admin)
            .await
            .unwrap();
    }
}

pub(crate) fn lines(text: &str) -> Vec<Value> {
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

type Row = (
    String,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    i32,
    String,
    bool,
);

async fn state(db: &Db) -> BTreeMap<String, Value> {
    let rows: Vec<Row> = sqlx::query_as(
        r#"SELECT normalized, slug, name, aliases, "iconSlug", "logoPath", "listingCount", status, "curatedAt" IS NOT NULL FROM "Brand""#,
    )
    .fetch_all(db)
    .await
    .unwrap();
    rows.into_iter()
        .map(|r| (r.0, json!([r.1, r.2, r.3, r.4, r.5, r.6, r.7, r.8])))
        .collect()
}

/// `oracle/db.ts brands`: the rows, then one call after another with its answer and the rows it changed.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_catalogue_grows_as_in_typescript() {
    let run = Run::start().await;
    let db = &run.db;
    let fetch = Fetch::public().unwrap();
    let mut steps = lines(include_str!("../tests/fixtures/shared-lib-7-brands.jsonl"));
    run.sql(steps.remove(0).as_str().unwrap()).await;
    let mut before = state(db).await;
    let mut written = 0;
    for step in &steps {
        let (args, first) = (&step[1], step[1][0].as_str().unwrap());
        let got = match step[0].as_str().unwrap() {
            "resolve" => json!(resolve_brand(db, first).await.unwrap()),
            "match" => {
                let most = usize::try_from(args[1].as_u64().unwrap()).unwrap();
                json!(match_brand(db, first, most).await.unwrap())
            }
            "bump" => {
                let delta = i32::try_from(args[1].as_i64().unwrap()).unwrap();
                bump_brand_count(db, first, delta).await;
                Value::Null
            }
            "enrich" => {
                // The site of the logos is out of reach here, so its answer is put in by hand.
                let force = args[1].as_bool().unwrap();
                let mut got = false;
                if wants_logo(db, first, force).await.unwrap().is_some()
                    && let Some(svg) = args[2].as_str()
                {
                    got = store_logo(db, first, svg).await;
                } else if args[2].is_null() {
                    let whole = enrich_brand_logo_if_missing(db, &fetch, first, force).await;
                    got = whole.unwrap();
                }
                json!(got)
            }
            call => panic!("{call}"),
        };
        assert_eq!(got, step[2], "{step}");
        let after = state(db).await;
        let changed: BTreeMap<_, _> = after
            .iter()
            .filter(|(key, row)| before.get(*key) != Some(*row))
            .collect();
        assert_eq!(json!(changed), step[3], "{step}");
        written += changed.len();
        before = after;
    }
    assert!(written > 50 && steps.len() > 700, "{written}");
}

#[test]
fn the_name_that_is_shown() {
    assert_eq!(
        shown_name("  Brand\u{a0}New\t\u{feff} Thing "),
        "Brand New Thing"
    );
    assert_eq!(shown_name(&"🏠".repeat(21)), "🏠".repeat(20));
    assert_eq!(
        shown_name(&format!("a{}", "🏠".repeat(21))),
        format!("a{}\u{fffd}", "🏠".repeat(19))
    );
}
