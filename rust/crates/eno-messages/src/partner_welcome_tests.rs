//! `oracle/db.ts` recorded what `partner-welcome.ts` answers and leaves behind, one thread at a time on one database.
#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use eno_base::edition::EditionConfig;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use serde::Deserialize;
use serde_json::Value;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

/// Its name, the rows, what puts the tables right again; then the answer, how many errors were logged, what is left.
#[derive(Deserialize)]
struct Case(String, Vec<String>, Vec<String>, String, usize, Value);

async fn run(admin: &mut PgConnection, statements: &[String]) {
    for sql in statements {
        sqlx::raw_sql(AssertSqlSafe(sql.clone()))
            .execute(&mut *admin)
            .await
            .unwrap();
    }
}

/// `SHARED_LIB_39_DB="$(fleetdb shared-lib-39)"`: a throwaway database with the site's tables. It is emptied.
async fn site() -> (Cx, EditionScope, PgConnection) {
    let url = std::env::var("SHARED_LIB_39_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let env = [
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("NEXT_PUBLIC_APP_REVIEW_GATES", "ugc-safety"),
        ("HIDDEN_DESK_OWNER_EMAILS", "desk@x.test"),
        ("ADMIN_EMAILS", "staff@x.test"),
    ];
    let config = Config::new(env.map(|(name, value)| (name.to_owned(), value.to_owned())));
    let edition = EditionConfig::from_env(|name| config.get(name).map(str::to_owned)).unwrap();
    let db = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let db = Db::connect(&db).await.unwrap();
    let scope = EditionScope::new(db.clone(), &edition);
    let cx = Cx {
        db,
        fetch: eno_fetch::Fetch::public().unwrap(),
        bridge: eno_bridge::Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(config),
    };
    (cx, scope, PgConnection::connect(&url).await.unwrap())
}

/// Everything is the site's own, only the message is written here, as `messages.ts` does.
struct OwnInsert<'a>(Site<'a>);

impl Steps for OwnInsert<'_> {
    async fn buy_url(&self, listing: Option<&str>) -> Result<Option<String>, Error> {
        self.0.buy_url(listing).await
    }

    async fn insert(&self, convo: &ConvoForSend, shop: Uuid, line: &str) -> Result<(), Error> {
        assert_eq!(convo.seller_profile_id, Some(shop));
        sqlx::query(
            r#"WITH sent AS (INSERT INTO "Message" (id, "conversationId", "senderProfileId", body, kind) VALUES ('new', $1, $2, $3, 'partner_welcome'))
               UPDATE "Conversation" SET "buyerUnread" = "buyerUnread" + 1 WHERE id = $1"#,
        )
        .bind(&convo.id)
        .bind(shop)
        .bind(line)
        .execute(self.0.0.db.one_write())
        .await
        .map_err(DbError::from)?;
        Ok(())
    }
}

async fn check(cx: &Cx, steps: &impl Steps, admin: &mut PgConnection) {
    let mut lines = include_str!("../tests/fixtures/shared-lib-39-welcome.jsonl").lines();
    let mut head = || lines.next().unwrap();
    let setup: Vec<String> = serde_json::from_str(head()).unwrap();
    let wipe: Vec<String> = serde_json::from_str(head()).unwrap();
    let state: String = serde_json::from_str(head()).unwrap();
    let (now, _): (i64, String) = serde_json::from_str(head()).unwrap();
    let now = DbTime::from_millis(now).unwrap();
    run(admin, &setup).await;
    let (mut sent, mut skipped) = (0, 0);
    for line in lines {
        let Case(name, rows, after, answer, errors, left) = serde_json::from_str(line).unwrap();
        run(admin, &wipe).await;
        run(admin, &rows).await;
        let got = welcome(cx, steps, "c1", now).await;
        let state: String = sqlx::query_scalar(AssertSqlSafe(state.clone()))
            .fetch_one(&mut *admin)
            .await
            .unwrap();
        run(admin, &after).await;
        let want = if answer == "sent" {
            Welcome::Sent
        } else {
            Welcome::Skipped
        };
        assert_eq!(got, want, "{name}");
        assert_eq!(
            serde_json::from_str::<Value>(&state).unwrap(),
            left,
            "{name}"
        );
        // An error stops the welcome, unless it was the link's.
        assert!(errors == 0 || name.contains("cannot be"), "{name}");
        if got == Welcome::Sent {
            sent += 1;
        } else {
            skipped += 1;
        }
    }
    assert!(sent > 12 && skipped > 20, "{sent} {skipped}");

    // Three messages at one moment get one welcome.
    run(admin, &wipe).await;
    run(admin, &setup[..]).await;
    let mut first = include_str!("../tests/fixtures/shared-lib-39-welcome.jsonl").lines();
    let Case(_, rows, ..) = serde_json::from_str(first.nth(4).unwrap()).unwrap();
    run(admin, &rows).await;
    let once = || welcome(cx, steps, "c1", now);
    let (a, b, c) = tokio::join!(once(), once(), once());
    let sent = [a, b, c].iter().filter(|w| **w == Welcome::Sent).count();
    assert_eq!(sent, 1);
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_writes_as_typescript() {
    let (cx, scope, mut admin) = site().await;
    check(&cx, &OwnInsert(Site(&cx, &scope)), &mut admin).await;
}

#[tokio::test]
#[ignore = "needs a throwaway database and messages::insert_message (gap-lib#4)"]
async fn answers_and_writes_as_typescript_with_the_real_message() {
    let (cx, scope, mut admin) = site().await;
    check(&cx, &Site(&cx, &scope), &mut admin).await;
}

/// The caller spawns it.
#[allow(dead_code)]
fn can_be_spawned(cx: Cx, scope: EditionScope, id: String) {
    drop(tokio::spawn(async move {
        maybe_send_partner_welcome(&cx, &scope, &id, DbTime::now()).await
    }));
}
