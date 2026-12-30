//! Against what `oracle/sale.ts` recorded: the TypeScript on the same rows.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::sync::{Arc, Mutex};

use eno_base::edition::EditionConfig;
use eno_db::{DbConfig, RoleCheck};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;
use crate::sale_withdraw::withdraw_sale_questions;

const ROWS: &str = include_str!("../tests/fixtures/shared-lib_core-5-sale-rows.jsonl");
const THREADS: &str = include_str!("../tests/fixtures/shared-lib_core-5-sale-threads.json");
const CASES: &str = include_str!("../tests/fixtures/shared-lib_core-5-sale-cases.jsonl");

async fn run(admin: &mut PgConnection, sql: &str, rows: Option<&Value>) {
    let query = sqlx::query(AssertSqlSafe(sql.to_owned()));
    let query = match rows {
        Some(rows) => query.bind(rows),
        None => query,
    };
    query.execute(admin).await.unwrap();
}

/// `SHARED_LIB_CORE_5_DB="$(fleetdb shared-lib_core-5)"`: a throwaway database with the site's tables. It is emptied.
async fn setup() -> (Db, PgConnection, Value) {
    let url = std::env::var("SHARED_LIB_CORE_5_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let mut lines = ROWS
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap());
    let head = lines.next().unwrap();
    let listings = lines.collect::<Value>();
    let threads: Value = serde_json::from_str(THREADS).unwrap();
    let emails = head["profiles"].as_array().unwrap().iter().enumerate();
    let profiles: Value = emails
        .map(|(i, id)| {
            let name = if i == 0 {
                "desk".to_owned()
            } else {
                format!("p{i}")
            };
            json!([id, format!("{name}@example.test")])
        })
        .collect();
    run(&mut admin, r#"TRUNCATE rl_window, "Notification", "Conversation", "Listing", "Seller", "Profile", "Category" CASCADE"#, None).await;
    let sql = |name: &str| head[name].as_str().unwrap();
    for (sql, rows) in [
        (
            r#"INSERT INTO "Profile" (id, email, "unsubscribeToken", "updatedAt") SELECT (r->>0)::uuid, r->>1, r->>0, now() FROM jsonb_array_elements($1) r"#,
            &profiles,
        ),
        (
            r#"INSERT INTO "Category" (id, slug, name, "nameVi", icon, color) SELECT r->>0, r->>1, 'n', 'n', 'i', 'c' FROM jsonb_array_elements($1) r"#,
            &head["cats"],
        ),
        (
            r#"INSERT INTO "Seller" (id, name, "ownerId") SELECT r->>0, 'n', (r->>1)::uuid FROM jsonb_array_elements($1) r"#,
            &head["sellers"],
        ),
        (sql("listings"), &listings),
        (sql("threads"), &threads["threads"]),
        (sql("bells"), &threads["bells"]),
    ] {
        run(&mut admin, sql, Some(rows)).await;
    }
    (db, admin, head)
}

fn scope(db: &Db, desk: &'static str) -> EditionScope {
    let config = EditionConfig::from_env(|key| {
        let value = match key {
            "NEXT_PUBLIC_ENO_EDITION" => "marketplace",
            "VISA_SHOP_OWNER_EMAIL" | "TRIP_DESK_OWNER_EMAIL" => desk,
            _ => return None,
        };
        Some(value.to_owned())
    });
    EditionScope::new(db.clone(), &config.unwrap())
}

fn args<T: serde::de::DeserializeOwned>(value: &Value) -> T {
    serde_json::from_value(value.clone()).unwrap()
}

fn time(ms: i64) -> DbTime {
    DbTime::from_millis(ms).unwrap()
}

async fn facts(db: &Db, id: &str) -> SaleFacts {
    let sql = format!(r#"SELECT {SALE_FACTS_COLUMNS} FROM "Listing" l WHERE l.id = $1"#);
    let row: SaleFactsRow = sqlx::query_as(AssertSqlSafe(sql))
        .bind(id)
        .fetch_one(db)
        .await
        .unwrap();
    row.0
}

async fn unchanged(db: &Db, id: &str, f: &SaleFacts) -> i64 {
    let mut q = QueryBuilder::new(r#"SELECT count(*) FROM "Listing" l WHERE l.id = "#);
    q.push_bind(id);
    push_facts_unchanged(&mut q, f);
    q.build_query_scalar().fetch_one(db).await.unwrap()
}

async fn left(admin: &mut PgConnection) -> Value {
    let ids: Vec<String> = sqlx::query_scalar(
        r#"SELECT id FROM "Notification" WHERE id LIKE 'w%' ORDER BY id COLLATE "C""#,
    )
    .fetch_all(admin)
    .await
    .unwrap();
    json!(ids)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Ask {
    buyer_profile_id: Uuid,
    listing_id: String,
    conversation_id: String,
    seller_name: String,
    listing_title: String,
    price: Option<f64>,
    currency: String,
}

type Bell = (
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    bool,
    Option<String>,
);

/// The session of a person has the id of the person.
fn live(id: Uuid) -> Own {
    Own {
        id,
        session: Some(id),
    }
}

async fn ask(db: &Db, admin: &mut PgConnection, a: Ask) -> Value {
    let pushes = Arc::new(Mutex::new(Vec::new()));
    let (sent, seen) = tokio::sync::oneshot::channel();
    let listing = a.listing_id.clone();
    let push = {
        let pushes = Arc::clone(&pushes);
        move |to: Uuid, payload: PushPayload| async move {
            pushes.lock().unwrap().push(json!([to, payload]));
            sent.send(()).unwrap();
        }
    };
    let ask = SaleAsk {
        buyer_profile_id: a.buyer_profile_id,
        listing_id: a.listing_id,
        conversation_id: a.conversation_id,
        seller_name: a.seller_name,
        listing_title: a.listing_title,
        price: a.price,
        currency: a.currency,
    };
    let got = notify_sale_question(db, push, ask).await;
    // An error is the sender dropped unused.
    assert_eq!(seen.await.is_ok(), got);
    let bell: Vec<Bell> = sqlx::query_as(
        r#"SELECT "recipientId"::text, type, title, body, "actorName", "conversationId", "listingId", read, url
           FROM "Notification" WHERE type = 'sale_confirm' AND "listingId" = $1 ORDER BY "recipientId", body"#,
    )
    .bind(listing)
    .fetch_all(admin)
    .await
    .unwrap();
    let pushes = pushes.lock().unwrap().clone();
    json!([got, pushes, bell])
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_answers_and_rows_as_typescript() {
    let (db, mut admin, head) = setup().await;
    let sessions = r#"SET session_replication_role = replica; DELETE FROM auth.sessions;
        INSERT INTO auth.sessions (id, user_id) SELECT id, id FROM "Profile"; SET session_replication_role = origin"#;
    sqlx::raw_sql(sessions).execute(&mut admin).await.unwrap();
    let scope = scope(&db, "desk@example.test");
    let mut withdrawing = false;
    let mut count = 0;
    for line in CASES.lines() {
        let (what, a, expected): (String, Value, Value) = serde_json::from_str(line).unwrap();
        if what.starts_with("withdraw") && !withdrawing {
            withdrawing = true;
            let sql = r#"INSERT INTO "Notification" (id, "recipientId", type, title, "listingId")
                SELECT 'w' || n || p, p::uuid, CASE WHEN n = 9 THEN 'offer' ELSE 'sale_confirm' END, 't', 'l' || (200 + n)
                FROM generate_series(1, 9) n, jsonb_array_elements_text($1) p"#;
            let two = json!([head["profiles"][3], head["profiles"][4]]);
            run(&mut admin, sql, Some(&two)).await;
        }
        let got = match what.as_str() {
            "offers" => {
                let (seller, listing): (Uuid, String) = args(&a);
                json!(offer_thread_ids_for(&db, seller, &listing).await.unwrap())
            }
            "thread" => {
                let (seller, owner, listing, buyer): (String, Uuid, String, Uuid) = args(&a);
                json!(
                    buyer_thread_for(&db, &seller, owner, &listing, buyer)
                        .await
                        .unwrap()
                )
            }
            "nobody" => {
                let (seller, at): (String, i64) = args(&a);
                json!(nobody_ever_messaged(&db, &seller, time(at)).await.unwrap())
            }
            "open" => {
                let (buyer, seller, owner, now): (Uuid, String, Option<Uuid>, i64) = args(&a);
                let open = open_sale_questions(&db, &scope, live(buyer), &seller, owner, time(now));
                let open = js_compat::json::stringify(&open.await.unwrap()).unwrap();
                assert_eq!(open, js_compat::json::stringify(&expected).unwrap());
                expected.clone()
            }
            "asks" => {
                let (seller, kind, category): (String, Option<String>, Option<String>) = args(&a);
                json!(asks_buyer_about(&scope, &seller, kind.as_deref(), category.as_deref()).await)
            }
            "facts" => {
                let id = a.as_str().unwrap();
                let f = facts(&db, id).await;
                let mut declined: Vec<String> = declined_buyer_ids(&f).into_iter().collect();
                declined.sort();
                json!([declined, unchanged(&db, id, &f).await])
            }
            "guard" => {
                let guard = json!([head["guard"]]);
                run(&mut admin, head["listings"].as_str().unwrap(), Some(&guard)).await;
                let f = facts(&db, "guard").await;
                let set = a.as_str().unwrap();
                run(
                    &mut admin,
                    &format!(r#"UPDATE "Listing" SET {set} WHERE id = 'guard'"#),
                    None,
                )
                .await;
                let found = unchanged(&db, "guard", &f).await;
                run(
                    &mut admin,
                    r#"DELETE FROM "Listing" WHERE id = 'guard'"#,
                    None,
                )
                .await;
                json!(found)
            }
            "notify" => {
                let [done, pushes, _, bell] = args::<[Value; 4]>(&expected);
                assert_eq!(
                    ask(&db, &mut admin, args(&a)).await,
                    json!([done, pushes, bell]),
                    "{line}"
                );
                expected.clone()
            }
            "withdraw" => {
                let (buyer, listing): (Uuid, String) = args(&a);
                withdraw_sale_question(&db, buyer, &listing).await;
                left(&mut admin).await
            }
            "withdrawAll" => {
                withdraw_sale_questions(&db, &args::<Vec<String>>(&a)).await;
                left(&mut admin).await
            }
            other => panic!("{other}"),
        };
        assert_eq!(got, expected, "{line}");
        count += 1;
    }
    assert!(count > 450, "{count}");

    // A desk that cannot be resolved counts as the desk.
    let lost = self::scope(&db, "nobody@example.test");
    assert!(!asks_buyer_about(&lost, "s1", Some("sell"), Some("electronics")).await);
    let buyer = args(&head["profiles"][3]);
    let owner = args(&head["profiles"][1]);
    let now = time(1_797_760_800_000);
    let open = open_sale_questions(&db, &lost, live(buyer), "s1", Some(owner), now).await;
    assert_eq!(open.unwrap(), []);
}
