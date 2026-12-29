//! `dashboardAds` against what the TypeScript answered (`oracle/run.ts`). The orders beside it: `bank_tests.rs`. A whole request with the
//! service's own login: `rust/db-tests/tests/own_ads.rs`.
#![allow(clippy::unwrap_used, clippy::panic)]

use axum::{
    body::{Body, to_bytes},
    http::{Method, Request, header},
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{
    DbConfig, RoleCheck,
    sqlx::{self, AssertSqlSafe, Connection, PgConnection},
};
use eno_fetch::Fetch;
use js_compat::{json, text::utf16_len};
use serde_json::Value;
use tower::ServiceExt;

use super::*;
use crate::bank_config::tests::sha;

/// The owners of the shops s1 and s2, and somebody without one.
const PEOPLE: [(&str, u128); 3] = [
    ("s1", 0x4000_8000_0000_0000_0001),
    ("s2", 0x4000_8000_0000_0000_0002),
    ("no", 0x4000_8000_0000_0000_0003),
];

async fn run(admin: &mut PgConnection, sql: &Value) {
    for sql in sql.as_array().into_iter().flatten() {
        let sql = AssertSqlSafe(sql.as_str().unwrap().to_owned());
        sqlx::raw_sql(sql).execute(&mut *admin).await.unwrap();
    }
}

/// `ENO_AREA_ADS_DB`: a throwaway database with the functions of `scripts/rust-login-ads.sql`. It is emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn boards_as_in_typescript() {
    let url = std::env::var("ENO_AREA_ADS_DB").unwrap();
    assert!(
        url.starts_with("postgresql://postgres@127.0.0.1:") && url.contains("/eno_gate_u_"),
        "not a throwaway database"
    );
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let db = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let db = Db::open(&db).unwrap();
    // `T0` in `oracle/scenarios.ts`: 2026-11-25T08:00:00Z.
    let now = DbTime::from_millis(1_795_593_600_000).unwrap();
    let recorded = include_str!("../../tests/fixtures/area-ads-1-boards.jsonl");
    let mut lines = recorded.lines().map(|line| json::parse(line).unwrap());
    let head = lines.next().unwrap();
    run(&mut admin, &head["seed"]).await;
    run(&mut admin, &head["reset"]).await;
    for (_, person) in PEOPLE {
        for sql in [
            "INSERT INTO auth.users (id) VALUES ($1) ON CONFLICT DO NOTHING",
            "INSERT INTO auth.sessions (id, user_id) VALUES ($1, $1) ON CONFLICT DO NOTHING",
        ] {
            let done = sqlx::query(sql).bind(Uuid::from_u128(person));
            done.execute(&mut admin).await.unwrap();
        }
    }
    let mut compared = 0;
    for scenario in lines {
        run(&mut admin, &head["reset"]).await;
        for step in scenario["steps"].as_array().unwrap() {
            run(&mut admin, &step["sql"]).await;
            let shop = PEOPLE.into_iter().find(|(shop, _)| step["dash"] == *shop);
            let person = Uuid::from_u128(shop.unwrap().1);
            let owner = |session| Owner { person, session };
            let board = dashboard_ads(&db, owner(Some(person)), now).await;
            let mut got = board.map_or("throws".to_owned(), |ads| json::stringify(&ads).unwrap());
            if scenario["short"] == true {
                got = format!("{} {}", utf16_len(&got), &sha(&got)[..12]);
            }
            assert_eq!(step["out"], got, "{}", scenario["name"]);
            // Somebody else's session, one that is over, and none.
            for session in [Some(Uuid::from_u128(PEOPLE[2].1)), Some(Uuid::nil()), None] {
                if session != Some(person) {
                    assert_eq!(dashboard_ads(&db, owner(session), now).await.unwrap(), []);
                }
            }
            compared += 1;
        }
    }
    assert!(compared >= 11, "{compared}");
    run(&mut admin, &head["reset"]).await;
}

/// Without a sign-in service nobody is signed in.
#[tokio::test]
async fn only_a_get_of_somebody_signed_in() {
    let nowhere = DbConfig::new("postgresql://nobody@127.0.0.1:1/none").unwrap();
    let cx = Cx {
        db: Db::open(&nowhere.role_check(RoleCheck::Off)).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new([])),
    };
    for (method, status, body) in [
        (Method::GET, 401, r#"{"error":"auth_required"}"#),
        (Method::POST, 405, ""),
        (Method::DELETE, 405, ""),
        (Method::OPTIONS, 204, ""),
    ] {
        let request = Request::builder().method(method.clone()).uri(PATH);
        let request = request.body(Body::empty()).unwrap();
        let answer = routes().with_state(cx.clone()).oneshot(request).await;
        let (head, got) = answer.unwrap().into_parts();
        let got = to_bytes(got, 1000).await.unwrap();
        assert_eq!((head.status.as_u16(), &got[..]), (status, body.as_bytes()));
        if method == Method::OPTIONS {
            assert_eq!(head.headers[header::ALLOW], "GET, HEAD, OPTIONS");
        }
    }
}
