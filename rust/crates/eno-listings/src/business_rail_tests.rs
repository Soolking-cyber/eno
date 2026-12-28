//! Both rails of the home page on the rows and with the answers of `w/shared-lib_core-2/oracle/rails.ts`.
#![allow(clippy::unwrap_used)]

use eno_base::edition::EditionConfig;
use eno_db::{DbConfig, RoleCheck};
use js_compat::json::stringify;
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;
use crate::category_rails::{RailOpts, rails};

/// The kept recording, or the whole one in the folder `SHARED_LIB_CORE_2` (`oracle/full/*.gz`, unpacked).
fn recorded(name: &str, kept: &str) -> String {
    std::env::var("SHARED_LIB_CORE_2").map_or_else(
        |_| kept.to_owned(),
        |folder| std::fs::read_to_string(format!("{folder}/{name}.jsonl")).unwrap(),
    )
}

/// `[…call, ids, hash of the answer, the answer in the whole recording]`
fn same(line: &Value, at: usize, ids: &Value, answer: &impl Serialize) {
    let call = line[0].as_str().unwrap();
    assert_eq!(*ids, line[at], "{call} {}", line[at - 1]);
    let text = stringify(answer).unwrap();
    if let Some(whole) = line.get(at + 2) {
        assert_eq!(text, whole.to_string(), "{call}");
    }
    let hash = Sha256::digest(&text);
    let hash: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
    assert_eq!(hash, line[at + 1], "{call} {text}");
}

fn without_text(cards: &[SerializedListing]) -> (Value, Vec<Value>) {
    let ids = cards.iter().map(|card| card.id.as_str()).collect();
    let short = |card: &SerializedListing| {
        let mut card = serde_json::to_value(card).unwrap();
        let fields = card.as_object_mut().unwrap();
        fields.shift_remove("description").unwrap();
        fields.shift_remove("descriptionVi").unwrap();
        card
    };
    (ids, cards.iter().map(short).collect())
}

async fn replay(text: &str) {
    let url = std::env::var("SHARED_LIB_CORE_2_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let db = Db::connect(&config).await.unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let mut lines = text
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap());
    let head = lines.next().unwrap();
    let now = DbTime::from_millis(head[1].as_i64().unwrap()).unwrap();
    let edition = EditionConfig::from_env(|name| {
        let value = match name {
            "NEXT_PUBLIC_ENO_EDITION" => "marketplace",
            "HIDDEN_DESK_OWNER_EMAILS" => "desk@example.test",
            "MARKETPLACE_ALLOWED_OWNER_EMAILS" => head[0].as_str()?,
            _ => return None,
        };
        Some(value.to_owned())
    });
    let scope = EditionScope::new(db.clone(), &edition.unwrap());
    let mut calls = 0;
    for line in lines {
        match line[0].as_str().unwrap() {
            "seed" => {
                let sql = head[2].as_str().unwrap();
                let sql = sql
                    .replace("@SEED", &line[1].to_string())
                    .replace("@ROWS", &line[2].to_string())
                    .replace("@CROWD", &line[3].to_string())
                    .replace("@TEACHERS", line[4].as_str().unwrap());
                let sql = sqlx::raw_sql(AssertSqlSafe(sql));
                sql.execute(&mut admin).await.unwrap();
                continue;
            }
            "top" => {
                let (ids, cards) = without_text(&top(&db, &scope, None, now).await.unwrap());
                same(&line, 1, &ids, &cards);
            }
            "cards" => {
                let asked: Vec<String> = serde_json::from_value(line[1].clone()).unwrap();
                let cards = by_id(&db, &scope, None, &asked, now).await.unwrap();
                let (ids, cards) = without_text(&cards);
                same(&line, 2, &ids, &cards);
            }
            _ => {
                let above: Option<Result<Vec<String>, Error>> = match &line[3] {
                    Value::Null => None,
                    Value::String(_) => Some(Err(Error::Other("down".to_owned()))),
                    ids => Some(Ok(serde_json::from_value(ids.clone()).unwrap())),
                };
                let mut opts = RailOpts::default();
                if let Some(above) = above {
                    opts.exclude_ids = Some(Box::pin(async move { above }));
                }
                if let Some(per_rail) = line[2].as_u64() {
                    opts.per_rail = usize::try_from(per_rail).unwrap();
                }
                let lang = line[1].as_str();
                let shelves = rails(&db, &scope, None, lang, opts, now).await.unwrap();
                let ids = shelves.iter().map(|shelf| {
                    let ids: Vec<&str> = shelf.listings.iter().map(|l| l.id.as_str()).collect();
                    json!([shelf.slug, ids.join(" ")])
                });
                same(&line, 4, &ids.collect(), &shelves);
            }
        }
        calls += 1;
    }
    println!("{calls} calls");
    assert!(calls >= 44);
}

/// `SHARED_LIB_CORE_2_DB="$(fleetdb shared-lib_core-2)"`; its tables are emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_rails_are_those_of_typescript() {
    let all = include_str!("../tests/fixtures/shared-lib_core-2-rails.jsonl");
    replay(&recorded("rails", all)).await;
    let allowed = include_str!("../tests/fixtures/shared-lib_core-2-rails-allow.jsonl");
    replay(&recorded("rails-allow", allowed)).await;
    let bare = include_str!("../tests/fixtures/shared-lib_core-2-rails-no-teachers.jsonl");
    replay(&recorded("rails-no-teachers", bare)).await;
}
