//! Expected values: `w/shared-lib_core-2/oracle/onboarding.ts`.
#![allow(clippy::unwrap_used)]

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use axum::http::{HeaderName, HeaderValue};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::{Fetch, HangUp};
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

const RECORDED: &str = include_str!("../tests/fixtures/shared-lib_core-2-onboarding.jsonl");
const WRITES: &str = include_str!("../tests/fixtures/shared-lib_core-2-onboarding-write.jsonl");
const ID: Uuid = Uuid::from_u128(0x0000_0000_0000_4000_8000_0000_0000_0001);

fn lines(text: &str) -> impl Iterator<Item = Value> {
    // One cookie holds half a character.
    text.lines()
        .map(|line| js_compat::json::parse(line).unwrap())
}

fn at(value: &Value) -> DbTime {
    #[allow(clippy::cast_possible_truncation)]
    DbTime::from_millis(value.as_f64().unwrap() as i64).unwrap()
}

fn headers(of: &Value) -> HeaderMap {
    let header = |(name, value): (&String, &Value)| {
        let value = HeaderValue::from_bytes(value.as_str().unwrap().as_bytes()).unwrap();
        (name.parse::<HeaderName>().unwrap(), value)
    };
    of.as_object().unwrap().iter().map(header).collect()
}

#[test]
fn meta_hears_what_typescript_tells() {
    let mut recorded = lines(RECORDED);
    let now = at(&recorded.next().unwrap()[0]);
    let mut channels = 0;
    for line in recorded {
        let [headers_, _, account_type, _, _, told] = line.as_array().unwrap().as_slice() else {
            unreachable!("{line}")
        };
        let headers = headers(headers_);
        let channel = channel(&headers, now);
        channels += usize::from(channel.is_some());
        let expected = &told["events"][0];
        // A cookie of Meta with a broken escape: the event is lost there too.
        if expected.is_null() {
            assert_eq!(told["threw"][0], "after");
            let person = MetaIdentifiers::default();
            assert!(meta_user_data_from_headers(&headers, "anon", person).is_err());
            continue;
        }
        let custom = custom_data(account_type.as_str().unwrap(), channel);
        let custom = js_compat::json::stringify(&custom).unwrap();
        let told = js_compat::json::stringify(&expected[1]["customData"]).unwrap();
        assert_eq!(custom, told, "{headers_}");
        let url = header_text(&headers, "referer").filter(|url| !url.is_empty());
        assert_eq!(url.as_deref(), expected[1]["eventSourceUrl"].as_str());
    }
    assert!(channels > 40, "{channels}");
}

#[test]
fn an_individual_writes_what_typescript_writes() {
    for line in lines(WRITES) {
        let write = individual_onboarding_write(line[1].as_str(), line[2].as_str(), at(&line[0]));
        let data = &line[3]["data"];
        let tos = write.tos.map(|(at, version)| (at.to_string(), version));
        let expected = data["tosVersion"].as_str().map(|version| {
            let at = data["tosAcceptedAt"].as_str().unwrap();
            (at.to_owned(), version)
        });
        assert_eq!(tos, expected, "{line}");
        assert_eq!(write.name_if_none, line[3]["nameIfNone"] == true, "{line}");
        assert_eq!(data["accountType"], "individual");
    }
}

async fn database() -> (Db, PgConnection) {
    let url = std::env::var("SHARED_LIB_CORE_2_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let db = Db::connect(&config).await.unwrap();
    (db, PgConnection::connect(&url).await.unwrap())
}

async fn one_profile(admin: &mut PgConnection) {
    let sql = format!(
        r#"TRUNCATE "Profile", "Handle" CASCADE;
           INSERT INTO "Profile" (id, "unsubscribeToken", "updatedAt") VALUES ('{ID}', 't', '2026-01-01')"#
    );
    sqlx::raw_sql(AssertSqlSafe(sql))
        .execute(admin)
        .await
        .unwrap();
}

/// `SHARED_LIB_CORE_2_DB="$(fleetdb shared-lib_core-2)"`; its tables are emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_profile_keeps_what_typescript_keeps() {
    let (db, mut admin) = database().await;
    let mut recorded = lines(RECORDED);
    let head = recorded.next().unwrap();
    let mut kept = 0;
    for line in recorded {
        one_profile(&mut admin).await;
        let told = &line[5];
        let headers = headers(&line[0]);
        let failed = match channel(&headers, at(&head[0])) {
            Some(channel) => keep(&db, ID, &channel, DbTime::now()).await.is_err(),
            None => false,
        };
        let row = &told["row"];
        // ⚠️ Not as TypeScript: a landing after the year 9999, which only a forged cookie has, is no date here.
        let far = row[4].as_str().is_some_and(|day| day.find('-') > Some(4));
        let sql = AssertSqlSafe(head[1].as_str().unwrap().to_owned());
        let left: String = sqlx::query_scalar(sql).fetch_one(&mut admin).await.unwrap();
        let left: Value = serde_json::from_str(&left).unwrap();
        if far {
            assert!(failed && left[0].is_null(), "{line}");
            continue;
        }
        assert_eq!(left, *row, "{line}");
        assert_eq!(failed, told["persistFailed"] == 1.0, "{line}");
        kept += usize::from(!left[0].is_null());
    }
    assert!(kept > 25, "{kept}");
}

/// The whole step of a form that keeps its place: a handle, the channel, and one question about Apple only where Meta is told.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn an_onboarding_claims_a_handle_and_keeps_the_channel() {
    for (meta, asked_apple) in [(false, 0), (true, 1)] {
        let (db, mut admin) = database().await;
        one_profile(&mut admin).await;
        let pairs = [("META_PIXEL_ID", "1"), ("META_CAPI_TOKEN", "t")];
        let set = pairs.into_iter().filter(|_| meta);
        let cx = Cx {
            db: db.clone(),
            // Reaches nothing but this machine: the event itself is lost.
            fetch: Fetch::inside(HangUp::Fails, &["http://127.0.0.1:1"]).unwrap(),
            bridge: Bridge::new("http://127.0.0.1:1", &"x".repeat(32)).unwrap(),
            storage: None,
            config: Arc::new(Config::new(
                set.map(|(name, value)| (name.to_owned(), value.to_owned())),
            )),
        };
        let seconds = DbTime::now().millis() / 1000;
        let cookie = format!(
            "eno-consent-v2=v2.111.{seconds}.abcdefgh; eno_attr=%7B%22s%22%3A%22google%22%7D"
        );
        let mut headers = HeaderMap::new();
        headers.insert("cookie", cookie.parse().unwrap());
        let asked = AtomicUsize::new(0);
        let visitor = Visitor {
            headers: &headers,
            client_ip: "anon",
            apple_linked: Box::pin(async {
                asked.fetch_add(1, Ordering::Relaxed);
                true
            }),
        };
        let profile = OnboardingProfile {
            id: ID,
            email: None,
            phone: None,
            display_name: None,
            tos_version: None,
        };
        after_individual_onboarding(&cx, visitor, &profile, Some("Bea Example")).await;
        assert!(db.shutdown(LIMIT).await);
        assert_eq!(asked.load(Ordering::Relaxed), asked_apple);
        let left: (Option<String>, Option<String>, i64) = sqlx::query_as(
            r#"SELECT "attrSource", "attrMedium", (SELECT count(*) FROM "Handle" WHERE "profileId" = p.id) FROM "Profile" p"#,
        )
        .fetch_one(&mut admin)
        .await
        .unwrap();
        assert_eq!(
            left,
            (Some("google".to_owned()), Some("none".to_owned()), 1)
        );
    }
}
