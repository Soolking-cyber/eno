#![allow(clippy::unwrap_used)]

use eno_db::{DbConfig, RoleCheck};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;
use crate::released_charge_copy::{
    RELEASED_CHARGE_CAP_CODE, RELEASED_CHARGE_CAP_MESSAGE, RELEASED_CHARGE_MAX_ACTIVE,
};

#[test]
fn the_list_is_the_typescript_one() {
    let lists: Value =
        serde_json::from_str(include_str!("../../../contract/small-lists.json")).unwrap();
    assert_eq!(lists["reactionEmoji"], json!(&REACTION_EMOJI[..]));
}

/// Written by `w/shared-lib-44/oracle/lists.ts`.
#[test]
fn the_gate_and_constants_of_the_typescript() {
    #[derive(Deserialize)]
    struct Recorded {
        primary: String,
        count: i64,
        cap: Value,
        is: Vec<(String, bool)>,
    }
    let recorded: Recorded = serde_json::from_str(include_str!(
        "../tests/fixtures/shared-lib-44-reactions.json"
    ))
    .unwrap();
    assert_eq!(recorded.primary, PRIMARY_REACTION);
    assert_eq!(recorded.count, TOP_REACTION_COUNT);
    let cap = json!([
        RELEASED_CHARGE_CAP_CODE,
        RELEASED_CHARGE_MAX_ACTIVE,
        RELEASED_CHARGE_CAP_MESSAGE
    ]);
    assert_eq!(recorded.cap, cap);
    assert!(recorded.is.len() > 150);
    for (text, want) in &recorded.is {
        assert_eq!(is_reaction_emoji(text), *want, "{text:?}");
    }
}

async fn run(admin: &mut PgConnection, sql: &[String]) {
    for sql in sql {
        sqlx::query(AssertSqlSafe(sql.clone()))
            .execute(&mut *admin)
            .await
            .unwrap();
    }
}

/// `SHARED_LIB_44_DB="$(fleetdb shared-lib-44)"`: it is emptied. The tests of the unit run one after the other.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_tally_is_kept_for_an_hour_as_in_the_typescript() {
    /// Written by `w/shared-lib-44/oracle/db.ts`; `at` is in milliseconds.
    #[derive(Deserialize)]
    struct Recorded {
        setup: Vec<String>,
        steps: Vec<Step>,
    }
    #[derive(Deserialize)]
    struct Step {
        at: u64,
        sql: Vec<String>,
        got: Vec<String>,
    }
    let url = std::env::var("SHARED_LIB_44_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let db = Db::connect(&config).await.unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let recorded: Recorded =
        serde_json::from_str(include_str!("../tests/fixtures/shared-lib-44-tally.json")).unwrap();
    run(&mut admin, &recorded.setup).await;
    let (top, start) = (TopReactions::default(), Instant::now());
    for step in &recorded.steps {
        run(&mut admin, &step.sql).await;
        let got = top.at(&db, start + Duration::from_millis(step.at)).await;
        assert_eq!(got, step.got, "{}", step.at);
    }

    // Equal counts, which TypeScript leaves to chance: in the order of the emoji.
    let all_once = r#"INSERT INTO "MessageReaction" (id, "messageId", "profileId", emoji)
        SELECT e, 'm', '00000000-0000-4000-8000-000000000001', e FROM unnest(ARRAY['f', 'b', 'e', 'a', 'd', 'c']) e"#;
    run(
        &mut admin,
        &[
            r#"DELETE FROM "MessageReaction""#.to_owned(),
            all_once.to_owned(),
        ],
    )
    .await;
    assert_eq!(
        TopReactions::default().get(&db).await,
        ["a", "b", "c", "d", "e"]
    );
}
