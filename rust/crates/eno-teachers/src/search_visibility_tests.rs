//! The answers for real rows are recorded with the routes (`routes/video_tests.rs`).
#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig, RoleCheck};
use eno_fetch::Fetch;

use super::*;

#[tokio::test]
async fn a_database_that_is_down_is_an_error() {
    let nowhere = DbConfig::new("postgresql://postgres@127.0.0.1:1/none").unwrap();
    let cx = Cx {
        db: Db::open(&nowhere.role_check(RoleCheck::Off)).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"s".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::default()),
    };
    let answer = set_teacher_search_hidden(&cx, Uuid::nil(), true).await;
    assert!(answer.is_err());
}
