//! Against answers recorded from the TypeScript route (oracle/po.ts) over the same rows, both with the same scripted restore, pass and
//! cache. Real on the Rust side: the checks, the two reads and the choice of the photos.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use axum::body::to_bytes;
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

const CASES: &str = include_str!("../../tests/fixtures/area-admin-listings-1-override.jsonl");

pub(in super::super) mod neighbours {
    use std::cell::RefCell;

    use eno_core::cx::Cx;
    use eno_db::{Db, DbError};
    use eno_trust::{
        ai_guard::PhotoCheckLane,
        listing_photo_check::Refused,
        listing_photo_pass::{PhotoPassOptions, PhotoPassResult, Skip, Wrote},
        listing_photo_verdict::PhotoClearance,
    };
    use serde_json::{Value, json};

    #[derive(Default)]
    pub(in super::super::super) struct World {
        pub(in super::super::super) case: Value,
        pub(in super::super) restored: usize,
        pub(in super::super) calls: Vec<Value>,
    }

    thread_local! {
        pub(in super::super::super) static WORLD: RefCell<World> = RefCell::default();
    }

    fn called(call: Value) {
        WORLD.with_borrow_mut(|w| w.calls.push(call));
    }

    fn name(rule: Refused) -> &'static str {
        match rule {
            Refused::Flyer => "flyer",
            Refused::Contact => "contact",
        }
    }

    fn written(clearances: &[PhotoClearance]) -> Vec<Value> {
        clearances
            .iter()
            .map(|c| json!({ "key": c.key, "sha": c.sha, "rule": name(c.rule) }))
            .collect()
    }

    pub(in super::super) async fn photo_clearances(
        _: &Db,
        key: &str,
        rules: &[Refused],
    ) -> Vec<PhotoClearance> {
        let names: Vec<&str> = rules.iter().map(|r| name(*r)).collect();
        called(json!(["clearances", key, names]));
        let mut once = Vec::new();
        for rule in rules {
            if !once.contains(rule) {
                once.push(*rule);
            }
        }
        once.into_iter()
            .map(|rule| PhotoClearance {
                key: key.to_owned(),
                sha: "s".to_owned(),
                rule,
            })
            .collect()
    }

    pub(in super::super) async fn restore_stripped_photos(
        _: &Cx,
        listing: &str,
        keys: &[String],
        admin: &str,
        clearances: &[PhotoClearance],
    ) -> Result<Option<Vec<String>>, DbError> {
        called(json!([
            "restore",
            listing,
            keys,
            admin,
            written(clearances)
        ]));
        let next = WORLD.with_borrow_mut(|w| {
            w.restored += 1;
            w.case["restores"][w.restored - 1].clone()
        });
        Ok(serde_json::from_value(next).ok())
    }

    pub(in super::super) async fn clear_photo_content(
        _: &Db,
        clearances: &[PhotoClearance],
        admin: &str,
    ) -> bool {
        called(json!(["clear", written(clearances), admin]));
        true
    }

    pub(in super::super) async fn photo_pass_by_id(
        _: &Cx,
        id: &str,
        lane: PhotoCheckLane,
        _: &PhotoPassOptions,
    ) -> PhotoPassResult {
        let lane = match lane {
            PhotoCheckLane::Pass => "pass",
            _ => "another",
        };
        called(json!(["pass", id, lane]));
        let pass = WORLD.with_borrow(|w| w.case["pass"].clone());
        if let Some(skip) = pass["skip"].as_str() {
            let skip = match skip {
                "gone" => Skip::Gone,
                "not_public" => Skip::NotPublic,
                _ => Skip::Failed,
            };
            return PhotoPassResult::Skipped { skip };
        }
        let released = pass["wrote"].as_array().is_some_and(|w| !w.is_empty());
        PhotoPassResult::Done {
            dry_run: pass["dryRun"] == true,
            wrote: released.then_some(Wrote::Released).into_iter().collect(),
            plan: eno_trust::listing_photo_pass::PhotoPlan {
                hold: None,
                strip: None,
                release: None,
                pending: None,
            },
            breaker: None,
            budget: None,
        }
    }
}

#[test]
fn ids_and_keys() {
    assert!(is_listing_id(&"a1".repeat(10)) && !is_listing_id(&"a".repeat(41)));
    assert!(is_object_key("a/b.webp") && !is_object_key("a/../b") && !is_object_key("/a"));
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn as_the_typescript_route_on_the_same_rows() {
    let url = std::env::var("TEST_DATABASE_URL").expect("TEST_DATABASE_URL");
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let cx = Cx {
        db,
        fetch: Fetch::public().unwrap(),
        bridge: eno_bridge::Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(eno_core::cx::Config::default()),
    };
    let mut lines = CASES
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap());
    let head = lines.next().unwrap();
    let mut raw = PgConnection::connect(&url).await.unwrap();
    for statement in head["seed"].as_array().unwrap() {
        let statement = statement.as_str().unwrap().to_owned();
        sqlx::raw_sql(AssertSqlSafe(statement))
            .execute(&mut raw)
            .await
            .unwrap();
    }
    let mut wrong = Vec::new();
    for case in lines {
        neighbours::WORLD.with_borrow_mut(|w| {
            w.case = case.clone();
            w.restored = 0;
            w.calls.clear();
        });
        // As `post` reads it: what is no JSON is null.
        let text = case["body"].as_str().unwrap();
        let body = js_compat::json::parse(text).unwrap_or(Value::Null);
        let answer = override_photo(&cx, "admin@example.test", &body).await;
        let status = answer.status().as_u16();
        let answer = to_bytes(answer.into_body(), 1 << 20).await.unwrap();
        let answer = String::from_utf8(answer.to_vec()).unwrap();
        let calls = neighbours::WORLD.with_borrow(|w| Value::Array(w.calls.clone()));
        let wanted = case["answer"].to_string();
        if case["status"] != status || answer != wanted || calls != case["calls"] {
            wrong.push(format!("{text}: {status} {answer} {calls}\n  want {case}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
