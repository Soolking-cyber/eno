//! `awards.ts` and the database half of `employment.ts`: the worlds `oracle/db.ts` seeded and ran, replayed on an empty
//! database, answers and rows left compared.

#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::HashSet;

use eno_db::{Db, DbConfig, RoleCheck};
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};

use super::*;
use crate::testkit::{Differences, cases, fixtures, int, str_of};

async fn database() -> (Db, PgConnection) {
    let url = std::env::var("ENO_SCHOOLS_1_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    // The seeding statements are sent as text, which the site's pool refuses.
    let mut admin = PgConnection::connect(&url).await.unwrap();
    // The recordings were made at another time than now.
    let functions = include_str!("../../../../scripts/rust-login-timers.sql")
        .lines()
        .filter(|line| !line.ends_with("-- the clock"))
        .collect::<Vec<_>>()
        .join("\n");
    sqlx::raw_sql(sqlx::AssertSqlSafe(functions))
        .execute(&mut admin)
        .await
        .unwrap();
    (db, admin)
}

fn standings_json(st: &Standings) -> Value {
    let categories: serde_json::Map<String, Value> = st
        .categories
        .iter()
        .map(|(kind, ranked)| {
            let rows = ranked.iter().map(|q| {
                let t = &q.standing.tally;
                json!({ "schoolId": t.school_id, "name": t.name, "up": t.up, "down": t.down, "reviews": t.reviews,
                    "voters": q.standing.voters, "score": q.standing.score, "slug": q.slug })
            });
            (kind.as_str().to_owned(), rows.collect())
        })
        .collect();
    json!({ "categories": categories, "voters": st.voters, "reviews": st.reviews })
}

/// The time of the run differs.
fn without_clock(mut page: Value) -> Value {
    if let Some(at) = page.get_mut("finalisedAt") {
        assert!(
            at.as_str()
                .is_some_and(|at| at.len() == 24 && at.ends_with('Z'))
        );
        *at = Value::Null;
    }
    page
}

async fn replay(
    db: &Db,
    admin: &mut PgConnection,
    switches: Switches,
    files: &[&str],
    d: &mut Differences,
) {
    let config = crate::employment::tests::config();
    for case in cases(files) {
        let what = str_of(&case[0]);
        let i = &case[1];
        let time = |v: &Value| DbTime::from_millis(int(v)).unwrap();
        let verified: HashSet<Uuid> = case[3]
            .as_array()
            .into_iter()
            .flatten()
            .map(|id| str_of(id).parse().unwrap())
            .collect();
        let failed = json!({ "error": true });
        let got = match what {
            "sql" => {
                sqlx::raw_sql(sqlx::AssertSqlSafe(str_of(i).to_owned()))
                    .execute(&mut *admin)
                    .await
                    .unwrap();
                continue;
            }
            "dump" => {
                let sql = str_of(i).to_owned();
                let text: String = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
                    .fetch_one(db)
                    .await
                    .unwrap();
                serde_json::from_str(&text).unwrap()
            }
            "standings" => {
                let year = i32::try_from(int(&i[0])).unwrap();
                standings_json(
                    &standings(db, switches, year, time(&i[1]), Some(&verified))
                        .await
                        .unwrap(),
                )
            }
            "page" => {
                let year = i[0].as_f64().unwrap();
                match page(db, switches, year, time(&i[1]), Some(&verified)).await {
                    Ok(page) => without_clock(json!(page)),
                    Err(_) => failed,
                }
            }
            "finalise" => {
                let year = i[0].as_f64().unwrap();
                let by = str_of(&i[1]);
                match finalise(db, switches, year, by, time(&i[2]), Some(&verified)).await {
                    Ok(result) => json!(result),
                    Err(_) => failed,
                }
            }
            other => {
                crate::employment::tests::step(db, &config, switches.reviews_need_proof, other, i)
                    .await
            }
        };
        let want = if what == "page" {
            without_clock(case[2].clone())
        } else {
            case[2].clone()
        };
        d.check(&json!([what, i]), &got, &want);
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn worlds_as_typescript() {
    let (db, mut admin) = database().await;
    let mut d = Differences::default();
    let site = fixtures!(
        "db-site-0-0",
        "db-site-2-0",
        "db-site-2-1",
        "db-site-3-0",
        "db-site-4-0",
        "db-site-4-1",
        "db-site-9-0",
        "db-site-9-1",
    );
    replay(&db, &mut admin, Switches::SITE, &site, &mut d).await;
    let strict = Switches {
        eligible_account_age_days: 7,
        require_phone: true,
        votes_need_identity: true,
        reviews_need_proof: true,
    };
    let files = fixtures!(
        "db-strict-1-0",
        "db-strict-1-1",
        "db-strict-3-0",
        "db-strict-3-1"
    );
    replay(&db, &mut admin, strict, &files, &mut d).await;
    replay(
        &db,
        &mut admin,
        Switches::SITE,
        &fixtures!("db-key"),
        &mut d,
    )
    .await;
    d.done();
}
