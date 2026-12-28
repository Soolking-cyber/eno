#![allow(clippy::unwrap_used)]

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
};

use eno_db::{DbConfig, RoleCheck};
use serde::Deserialize;
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};

use super::*;

/// What `store.ts` answered, step by step, and the rows it left in a real Postgres.
const FIXTURE: &str = include_str!("../tests/fixtures/area-page-visits-1-store.jsonl");

#[derive(Deserialize)]
struct Head {
    ua: HashMap<String, String>,
}

static HEAD: LazyLock<Head> =
    LazyLock::new(|| serde_json::from_str(FIXTURE.lines().next().unwrap()).unwrap());

static LOGS: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn test_log(_: ErrorInfo, context: Map<String, Value>) {
    LOGS.lock()
        .unwrap()
        .push(context["op"].as_str().unwrap().to_owned());
}

const TEST: Ports = Ports { log: test_log };

fn open(url: &str) -> Db {
    Db::open(&DbConfig::new(url).unwrap().role_check(RoleCheck::Off)).unwrap()
}

fn nowhere() -> PageVisits {
    PageVisits::with(open("postgresql://postgres@127.0.0.1:9/none"), TEST).unwrap()
}

fn database() -> String {
    let url = std::env::var("PAGE_VISITS_DB").unwrap();
    assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
    url
}

fn run<T>(work: impl Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(work)
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Step {
    Record {
        rec: (String, String, String, i64),
        got: bool,
    },
    Many {
        many: (usize, bool, String, i64),
        got: usize,
    },
    Flush {
        flush: i64,
        got: u64,
        logs: Vec<String>,
        rows: Value,
    },
    Sql {
        sql: String,
    },
    Reset {
        #[serde(rename = "reset")]
        _reset: u8,
    },
}

fn steps() -> impl Iterator<Item = (&'static str, Step)> {
    FIXTURE
        .lines()
        .skip(1)
        .map(|line| (line, serde_json::from_str(line).unwrap()))
}

fn many(visits: &PageVisits, (n, same, prefix, now): &(usize, bool, String, i64)) -> usize {
    let ua = HEAD.ua.keys().find(|ua| ua.contains("iPhone")).unwrap();
    (0..*n)
        .filter(|i| {
            let (page, ip) = if *same {
                (prefix.clone(), format!("{prefix}-{i}"))
            } else {
                (format!("{prefix}{i}"), "1".to_owned())
            };
            visits.record_visit(&page, &ip, ua, *now)
        })
        .count()
}

/// Without a database: the answers of `recordVisit` up to the first flush, and the two bounds.
#[test]
fn a_visit_counts_once_in_half_an_hour() {
    for (ua, coarse) in &HEAD.ua {
        assert_eq!(coarse_user_agent(ua), *coarse, "{ua}");
    }
    run(async {
        let visits = nowhere();
        let mut cases = 0;
        for (line, step) in steps().skip(1) {
            let Step::Record { rec, got } = step else {
                break;
            };
            let (page, ip, ua, now) = rec;
            assert_eq!(visits.record_visit(&page, &ip, &ua, now), got, "{line}");
            cases += 1;
        }
        assert!(cases >= 13, "{cases}");
        let mut bounds = 0;
        for (line, step) in steps() {
            if let Step::Many { many: asked, got } = step {
                assert_eq!(many(&nowhere(), &asked), got, "{line}");
                bounds += 1;
            }
        }
        assert_eq!(bounds, 2);
    });
}

#[test]
fn another_key_for_every_store() {
    run(async {
        let (a, b) = (nowhere(), nowhere());
        assert_ne!(a.0.key, b.0.key);
        assert!(a.record_visit("/a", "1", "", 0));
        assert!(b.record_visit("/a", "1", "", 0));
        assert_eq!(format!("{a:?}"), "PageVisits");
    });
}

async fn rows(sql: &mut PgConnection) -> Value {
    let query = "select page, n::int8, (now() at time zone 'Asia/Ho_Chi_Minh')::date - first_day, \
                 (now() at time zone 'Asia/Ho_Chi_Minh')::date - last_day from page_visits order by page collate \"C\"";
    let rows = sqlx::query(query).fetch_all(sql).await.unwrap();
    if rows.len() > 30 {
        let total: i64 = rows.iter().map(|row| row.get::<i64, _>(1)).sum();
        return serde_json::json!([rows.len(), total]);
    }
    rows.iter()
        .map(|row| {
            serde_json::json!([
                row.get::<String, _>(0),
                row.get::<i64, _>(1),
                row.get::<i32, _>(2),
                row.get::<i32, _>(3)
            ])
        })
        .collect()
}

async fn execute(sql: &mut PgConnection, statement: &str) {
    sqlx::raw_sql(AssertSqlSafe(statement.to_owned()))
        .execute(sql)
        .await
        .unwrap();
}

/// Every step of the scenario against Postgres, then what TypeScript does not fix: which of equal rows make room.
#[test]
#[ignore = "needs a throwaway database"]
fn the_rows_left_behind() {
    let url = database();
    run(async {
        let db = open(&url);
        let mut sql = PgConnection::connect(&url).await.unwrap();
        let fresh = || PageVisits::with(db.clone(), TEST).unwrap();
        let mut visits = fresh();
        let mut flushes = 0;
        for (line, step) in steps() {
            match step {
                Step::Record { rec, got } => {
                    let (page, ip, ua, now) = rec;
                    assert_eq!(visits.record_visit(&page, &ip, &ua, now), got, "{line}");
                }
                Step::Many { many: asked, got } => assert_eq!(many(&visits, &asked), got, "{line}"),
                Step::Flush {
                    flush,
                    got,
                    logs,
                    rows: expected,
                } => {
                    LOGS.lock().unwrap().clear();
                    assert_eq!(visits.flush(flush).await, got, "{line}");
                    assert_eq!(*LOGS.lock().unwrap(), logs, "{line}");
                    if !expected.is_null() {
                        assert_eq!(rows(&mut sql).await, expected, "{line}");
                    }
                    flushes += 1;
                }
                Step::Sql { sql: statement } => execute(&mut sql, &statement).await,
                Step::Reset { .. } => {
                    visits = fresh();
                    execute(&mut sql, "truncate page_visits; analyze page_visits").await;
                }
            }
        }
        assert!(flushes >= 18, "{flushes}");

        // 20,005 equal rows and room for 20,000 to go: the five highest addresses stay.
        execute(
            &mut sql,
            "truncate page_visits; insert into page_visits select '/t' || lpad(i::text, 5, '0'), 1, current_date - 9, current_date - 9 \
             from generate_series(20005, 1, -1) i; \
             update pg_class set reltuples = 200000 where oid = 'public.page_visits'::regclass",
        )
        .await;
        let visits = fresh();
        assert!(visits.record_visit("/new", "1", "", 0));
        assert_eq!(visits.flush(now_ms()).await, 0);
        let left = rows(&mut sql).await;
        let left: Vec<&str> = left
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row[0].as_str().unwrap())
            .collect();
        assert_eq!(
            left,
            ["/t20001", "/t20002", "/t20003", "/t20004", "/t20005"]
        );
        execute(&mut sql, "truncate page_visits; analyze page_visits").await;
    });
}
