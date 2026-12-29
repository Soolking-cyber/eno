//! `outcome_store.rs` against what `oracle/db.ts` recorded: the TypeScript, through its own Prisma client, on the same rows.
#![allow(clippy::unwrap_used)]

use eno_db::{DbConfig, DbErrorKind, RoleCheck};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

struct Site {
    db: Db,
    admin: PgConnection,
    recorded: Value,
}

impl Site {
    async fn open() -> Self {
        let url = std::env::var("SHARED_LIB_36_DB").unwrap();
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not a throwaway database"
        );
        let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
        Self {
            db: Db::connect(&config).await.unwrap(),
            admin: PgConnection::connect(&url).await.unwrap(),
            recorded: serde_json::from_str(include_str!("../tests/fixtures/shared-lib-36-db.json"))
                .unwrap(),
        }
    }

    async fn raw(&mut self, sql: &str) {
        let sql = AssertSqlSafe(sql.to_owned());
        sqlx::raw_sql(sql).execute(&mut self.admin).await.unwrap();
    }

    /// Empties the tables and fills them, without sessions and their actions if so asked.
    async fn start(&mut self, sessions: bool) {
        let recorded = self.recorded.clone();
        for sql in recorded["setup"].as_array().unwrap() {
            self.raw(sql.as_str().unwrap()).await;
        }
        for step in recorded["fill"].as_array().unwrap() {
            let table = step[0].as_str().unwrap();
            if !sessions && matches!(table, "sessions" | "actions") {
                continue;
            }
            sqlx::query(AssertSqlSafe(step[1].as_str().unwrap().to_owned()))
                .bind(recorded["rows"][table].to_string())
                .execute(&mut self.admin)
                .await
                .unwrap();
        }
        self.raw("SET session_replication_role = origin").await;
    }

    async fn left(&mut self) -> String {
        let sql = AssertSqlSafe(self.recorded["state"].as_str().unwrap().to_owned());
        sqlx::query_scalar(sql)
            .fetch_one(&mut self.admin)
            .await
            .unwrap()
    }

    async fn count(&mut self, sql: &'static str) -> i64 {
        sqlx::query_scalar(sql)
            .fetch_one(&mut self.admin)
            .await
            .unwrap()
    }
}

/// The TypeScript has no order here; both sides are put in the order of their text.
fn sorted(list: Vec<Value>) -> Value {
    let mut texts: Vec<String> = list.iter().map(Value::to_string).collect();
    texts.sort();
    texts
        .iter()
        .map(|text| serde_json::from_str::<Value>(text).unwrap())
        .collect()
}

fn as_typescript(input: &CohortInput) -> Value {
    let sessions: Vec<Value> = input
        .sessions
        .iter()
        .map(|s| {
            assert!(s.consent.is_none());
            json!({ "id": s.id, "startedAt": s.started_at, "channel": s.channel, "family": s.family, "lang": s.lang, "market": s.market })
        })
        .collect();
    let listing = |e: &ListingEvent| {
        assert_eq!(e.flags, ActorFlags::default());
        assert!(e.attempt_key.is_none());
        let state = match e.state {
            ListingState::Public => "public",
            ListingState::Held => "held",
            ListingState::Removed => "removed",
            ListingState::Rejected => "rejected",
            ListingState::Draft => "draft",
        };
        json!({ "sellerId": e.seller_id, "listingId": e.listing_id, "publicAt": e.public_at, "state": state })
    };
    let message = |m: &MessageEvent| {
        assert_eq!(m.flags, ActorFlags::default());
        assert!(m.listing_state.is_none());
        let mut v = json!({ "messageId": m.message_id });
        if let Some(id) = &m.conversation_id {
            v["conversationId"] = json!(id);
        }
        v["buyerId"] = json!(m.buyer_id);
        v["sellerId"] = json!(m.seller_id);
        v["listingId"] = json!(m.listing_id);
        v["deliveredAt"] = json!(m.delivered_at);
        v
    };
    let reply = |r: &SellerReply| {
        assert!(!r.automated);
        json!({ "at": r.at, "body": r.body, "kind": r.kind })
    };
    json!({
        "sessions": sessions,
        "listingClaims": sorted(input.listing_claims.iter().map(|c| {
            json!({ "sessionId": c.session_id, "initiatedAt": c.initiated_at, "listingId": c.listing_id, "sellerId": c.seller_id })
        }).collect()),
        "sellerListings": sorted(input.seller_listings.iter().map(listing).collect()),
        "conversationClaims": sorted(input.conversation_claims.iter().map(|c| {
            json!({
                "sessionId": c.session_id,
                "initiatedAt": c.initiated_at,
                "messages": c.messages.iter().map(message).collect::<Vec<_>>(),
                "replies": c.replies.iter().map(reply).collect::<Vec<_>>(),
                "qualification": c.qualification_at,
            })
        }).collect()),
        "now": input.now,
    })
}

async fn loads(site: &mut Site) {
    site.start(true).await;
    let mut claims = 0;
    for line in include_str!("../tests/fixtures/shared-lib-36-load.jsonl").lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let at = |key: &str| case[key].as_i64().unwrap();
        let input = load_cohort_input(&site.db, at("from"), at("to"), at("now"))
            .await
            .unwrap();
        claims += input.conversation_claims.len();
        assert_eq!(as_typescript(&input), case["out"]);
        // Where TypeScript has no order there is one here.
        assert!(
            input
                .seller_listings
                .is_sorted_by_key(|e| e.listing_id.clone())
        );
        assert!(
            input
                .listing_claims
                .is_sorted_by_key(|c| (c.session_id.clone(), c.listing_id.clone()))
        );
    }
    assert!(claims > 50);
    for case in site.recorded["started"].as_array().unwrap() {
        let at = session_started_at(&site.db, case[0].as_str().unwrap()).await;
        assert_eq!(json!(at.unwrap()), case[1], "{case}");
    }
    assert!(load_cohort_input(&site.db, i64::MAX, 0, 0).await.is_err());
}

async fn step(db: &Db, name: &str, args: &Value) -> Result<Value, DbError> {
    let text = |key: &str| args[key].as_str();
    match name {
        "session" => {
            let session = NewSession {
                id: text("id").unwrap(),
                channel: text("channel").unwrap(),
                family: text("family").unwrap(),
                lang: text("lang").unwrap(),
                market: text("market").unwrap(),
            };
            Ok(json!(insert_session(db.one_write(), &session).await?))
        }
        "action" => {
            let action = NewAction {
                session_id: text("sessionId").unwrap(),
                kind: if text("kind") == Some("listing") {
                    ActionKind::Listing
                } else {
                    ActionKind::Contact
                },
                listing_id: text("listingId").unwrap(),
                conversation_id: text("conversationId"),
                seller_id: text("sellerId"),
            };
            insert_action(db.one_write(), &action).await?;
            Ok(Value::Null)
        }
        other => {
            assert_eq!(other, "purge");
            purge_session(db.one_write(), args.as_str().unwrap()).await?;
            Ok(Value::Null)
        }
    }
}

async fn writes(site: &mut Site) {
    site.start(false).await;
    for op in site.recorded["ops"].clone().as_array().unwrap() {
        let out = match step(&site.db, op["op"].as_str().unwrap(), &op["args"]).await {
            Ok(out) => out,
            Err(error) => json!({ "error": error.sqlstate() }),
        };
        assert_eq!(out, op["out"], "{op}");
        assert_eq!(site.left().await, op["left"], "{op}");
    }
}

async fn withdrawals(site: &mut Site) {
    for (n, case) in site.recorded["profile"]
        .clone()
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
    {
        site.start(true).await;
        let id = Uuid::parse_str(case["id"].as_str().unwrap()).unwrap();
        let erasing = case["erasing"].as_bool().unwrap();
        if n % 4 < 2 {
            purge_profile_sessions(site.db.one_write(), id, erasing)
                .await
                .unwrap();
        } else {
            let work = site.db.transaction::<(), DbError, _>(move |tx| {
                Box::pin(async move { purge_profile_sessions(&mut **tx, id, erasing).await })
            });
            work.await.unwrap();
        }
        let kept: Vec<String> = sqlx::query_scalar("SELECT id FROM outcome_session ORDER BY id")
            .fetch_all(&mut site.admin)
            .await
            .unwrap();
        assert_eq!(kept.join(" "), case["kept"], "{case}");
        let actions = site.count("SELECT count(*) FROM outcome_action").await;
        assert_eq!(actions, case["actions"], "{case}");
    }
}

async fn retention(site: &mut Site) {
    site.start(false).await;
    let recorded = site.recorded["expired"].clone();
    for sql in recorded["setup"].as_array().unwrap() {
        site.raw(sql.as_str().unwrap()).await;
    }
    let purge = async |site: &Site| purge_expired_outcome_sessions(site.db.one_write()).await;
    assert_eq!(json!(purge(site).await.unwrap()), recorded["out"]);
    assert_eq!(site.left().await, recorded["left"]);
    let events = site
        .count("SELECT count(*) FROM rental_journey_event")
        .await;
    assert_eq!(events, recorded["events"]);
    assert_eq!(json!(purge(site).await.unwrap()), recorded["again"]);
    for case in recorded["broken"].as_array().unwrap() {
        site.raw(case["do"].as_str().unwrap()).await;
        let out = purge(site).await;
        site.raw(case["undo"].as_str().unwrap()).await;
        match out {
            Ok(n) => assert_eq!(json!(n), case["out"], "{case}"),
            Err(_) => assert_eq!("throws", case["out"], "{case}"),
        }
    }
}

/// `SHARED_LIB_36_DB="$(fleetdb shared-lib-36)"`: a throwaway database with the site's tables. It is emptied. One test, because all its
/// parts use the same tables.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_answers_and_rows_as_typescript() {
    let mut site = Site::open().await;
    loads(&mut site).await;
    writes(&mut site).await;
    withdrawals(&mut site).await;
    retention(&mut site).await;
    // The error of an unknown session is one a caller can tell.
    let nobody = NewAction {
        session_id: "nobody",
        kind: ActionKind::Contact,
        listing_id: "l",
        conversation_id: None,
        seller_id: None,
    };
    let error = insert_action(site.db.one_write(), &nobody).await;
    assert_eq!(error.unwrap_err().kind(), DbErrorKind::ForeignKeyViolation);
}

#[test]
fn only_a_verified_listing_was_public() {
    for status in ["active", "sold", "expired", "stale"] {
        assert_eq!(listing_state(true, status), ListingState::Public);
        assert_eq!(listing_state(false, status), ListingState::Held);
    }
    for verified in [true, false] {
        assert_eq!(listing_state(verified, "removed"), ListingState::Removed);
        assert_eq!(listing_state(verified, "hidden"), ListingState::Held);
        assert_eq!(listing_state(verified, "ACTIVE"), ListingState::Held);
    }
}
