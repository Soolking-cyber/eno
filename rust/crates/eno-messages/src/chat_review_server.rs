//! `src/lib/chat-review-server.ts`: what [`crate::chat_review::may_review_chat`] has to know beyond the thread and the listing.

#![warn(unused, clippy::all, clippy::todo)]

use eno_base::service_deal::is_missing_relation;
use eno_core::{cx::Cx, edition_scope::EditionScope};
use eno_db::{Db, DbError, DbTime};
use eno_listings::service_deal_server::is_eno_desk_thread;
use eno_trust::user_blocks::is_blocked_between;
use uuid::Uuid;

#[derive(Clone, Copy, Debug)]
pub struct ThreadRef<'a> {
    pub conversation_id: &'a str,
    pub buyer_profile_id: Uuid,
    pub seller_profile_id: Option<Uuid>,
    pub seller_id: &'a str,
    pub listing_id: Option<&'a str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatReviewFacts {
    pub seller_first_reply_at: Option<DbTime>,
    pub buyer_messages: i64,
    pub accepted_offer: bool,
    pub has_deal_row: bool,
    pub blocked: bool,
    pub eno_desk: bool,
    /// `None`: the profile is gone.
    pub buyer_created_at: Option<DbTime>,
    pub phone_verified: bool,
    pub seller_chat_reviewed: bool,
}

#[derive(sqlx::FromRow)]
struct Counted {
    first_reply: Option<DbTime>,
    buyer_messages: i64,
    accepted: bool,
    buyer_created_at: Option<DbTime>,
    phone_verified: bool,
    chat_reviewed: bool,
}

/// Recalled messages do not count, but an accepted offer does even then.
const COUNTED: &str = r#"
SELECT (SELECT min("createdAt") FROM "Message" WHERE "conversationId" = $1 AND "senderProfileId" = $3
          AND "deletedAt" IS NULL AND kind IN ('text', 'offer')) AS first_reply,
       (SELECT count(*) FROM "Message" WHERE "conversationId" = $1 AND "senderProfileId" = $2
          AND "deletedAt" IS NULL AND kind IN ('text', 'offer')) AS buyer_messages,
       EXISTS (SELECT 1 FROM "Message" WHERE "conversationId" = $1 AND kind = 'offer' AND "offerStatus" = 'accepted') AS accepted,
       (SELECT "createdAt" FROM "Profile" WHERE id = $2) AS buyer_created_at,
       EXISTS (SELECT 1 FROM "TrustEvent" WHERE "subjectProfileId" = $2 AND reason = 'phone_verified') AS phone_verified,
       EXISTS (SELECT 1 FROM "Review" WHERE "sellerId" = $4 AND "authorProfileId" = $2 AND basis = 'chat') AS chat_reviewed"#;

/// Read in the same way for the card and for the write, so that the card never offers what the route refuses. At most four queries at a
/// time.
///
/// # Errors
/// When a query fails. The look-up of eno's desks does not: it then answers yes.
pub async fn read_chat_review_facts(
    cx: &Cx,
    scope: &EditionScope,
    t: &ThreadRef<'_>,
) -> Result<ChatReviewFacts, DbError> {
    let counted = async {
        let counted: Counted = sqlx::query_as(COUNTED)
            .bind(t.conversation_id)
            .bind(t.buyer_profile_id)
            .bind(t.seller_profile_id)
            .bind(t.seller_id)
            .fetch_one(&cx.db)
            .await?;
        Ok((counted, has_deal_row(&cx.db, t.conversation_id).await?))
    };
    facts(cx, scope, t, counted).await
}

/// The same for the thread's buyer, with a live session of that person: the login of the service has no right on what is counted.
///
/// # Errors
/// As [`read_chat_review_facts`], and without such a session.
pub async fn read_own_chat_review_facts(
    cx: &Cx,
    scope: &EditionScope,
    t: &ThreadRef<'_>,
    session: Option<Uuid>,
) -> Result<ChatReviewFacts, DbError> {
    #[derive(sqlx::FromRow)]
    struct Own {
        #[sqlx(flatten)]
        counted: Counted,
        has_deal_row: bool,
    }
    let counted = async {
        let own = sqlx::query_as(
            "SELECT first_reply, buyer_messages, accepted, buyer_created_at, phone_verified, chat_reviewed, has_deal_row
               FROM public.own_talk($1, $2, $3)",
        );
        let own = own
            .bind(t.conversation_id)
            .bind(t.buyer_profile_id)
            .bind(session);
        let own: Own = own.fetch_one(&cx.db).await?;
        Ok((own.counted, own.has_deal_row))
    };
    facts(cx, scope, t, counted).await
}

async fn facts(
    cx: &Cx,
    scope: &EditionScope,
    t: &ThreadRef<'_>,
    counted: impl Future<Output = Result<(Counted, bool), DbError>>,
) -> Result<ChatReviewFacts, DbError> {
    let thread = async {
        let (counted, has_deal_row) = counted.await?;
        // Nobody is blocked in a thread without a seller's profile.
        let blocked = is_blocked_between(cx, Some(t.buyer_profile_id), t.seller_profile_id).await?;
        Ok::<_, DbError>((counted, has_deal_row, blocked))
    };
    let (thread, eno_desk) = tokio::join!(
        thread,
        is_eno_desk_thread(cx, scope, t.seller_id, t.listing_id)
    );
    let (counted, has_deal_row, blocked) = thread?;
    Ok(ChatReviewFacts {
        seller_first_reply_at: counted.first_reply,
        buyer_messages: counted.buyer_messages,
        accepted_offer: counted.accepted,
        has_deal_row,
        blocked,
        eno_desk,
        buyer_created_at: counted.buyer_created_at,
        phone_verified: counted.phone_verified,
        seller_chat_reviewed: counted.chat_reviewed,
    })
}

/// A database without the table has no deal.
async fn has_deal_row(db: &Db, conversation_id: &str) -> Result<bool, DbError> {
    let found = sqlx::query_scalar::<_, bool>(
        r#"SELECT EXISTS (SELECT 1 FROM "DealConfirmation" WHERE "conversationId" = $1)"#,
    )
    .bind(conversation_id)
    .fetch_one(db)
    .await
    .map_err(DbError::from);
    match found {
        Err(error) if is_missing_relation(&error) => Ok(false),
        found => found,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::Arc;

    use eno_base::edition::{Edition, EditionConfig};
    use eno_core::cx::Config;
    use eno_db::{DbConfig, RoleCheck};
    use serde_json::{Value, json};
    use sqlx::{AssertSqlSafe, Connection, PgConnection};

    use super::*;

    fn answer(facts: &ChatReviewFacts) -> Value {
        let ms = |time: Option<DbTime>| time.map(DbTime::millis);
        json!([
            ms(facts.seller_first_reply_at),
            facts.buyer_messages,
            facts.accepted_offer,
            facts.has_deal_row,
            facts.blocked,
            facts.eno_desk,
            ms(facts.buyer_created_at),
            facts.phone_verified,
            facts.seller_chat_reviewed,
        ])
    }

    /// `oracle/db.ts`: the rows, then threads with the answer. `SHARED_LIB_7_DB="$(fleetdb shared-lib-7)"`; the tables it uses are
    /// emptied. `SHARED_LIB_7` names a folder with the unpacked `oracle/full/facts.jsonl.gz`.
    #[tokio::test]
    #[ignore = "needs a throwaway database"]
    async fn the_same_facts_as_in_typescript() {
        let url = std::env::var("SHARED_LIB_7_DB").unwrap();
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not the throwaway database"
        );
        let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
        let db = Db::connect(&config).await.unwrap();
        let mut admin = PgConnection::connect(&url).await.unwrap();
        let recorded = std::env::var("SHARED_LIB_7").map_or_else(
            |_| include_str!("../tests/fixtures/shared-lib-7-facts.jsonl").to_owned(),
            |folder| std::fs::read_to_string(format!("{folder}/facts.jsonl")).unwrap(),
        );
        let mut cases = recorded
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap());
        let rows = cases.next().unwrap().as_str().unwrap().to_owned();
        sqlx::raw_sql(AssertSqlSafe(rows))
            .execute(&mut admin)
            .await
            .unwrap();
        let desk = vec!["desk@example.test".to_owned()];
        let edition = EditionConfig {
            edition: Edition::Marketplace,
            hidden_desk_emails: desk.clone(),
            allowed_emails: Vec::new(),
            visa_emails: desk.clone(),
            trip_emails: desk,
        };
        let scope = EditionScope::new(db.clone(), &edition);
        // The recording's environment.
        let settings = |switches: &str| {
            let settings = [
                ("VISA_SHOP_OWNER_EMAIL", "desk@example.test"),
                ("TRIP_DESK_OWNER_EMAIL", "desk@example.test"),
                ("NEXT_PUBLIC_APP_REVIEW_GATES", switches),
            ];
            Config::new(settings.map(|(name, value)| (name.to_owned(), value.to_owned())))
        };
        let cx = Cx {
            db,
            fetch: eno_fetch::Fetch::public().unwrap(),
            bridge: eno_bridge::Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
            storage: None,
            config: Arc::new(settings("ugc-safety")),
        };
        let id = |v: &Value| v.as_str().map(|id| Uuid::parse_str(id).unwrap());
        let ask = async |cx: &Cx, t: &Value| {
            let thread = ThreadRef {
                conversation_id: t["conversationId"].as_str().unwrap(),
                buyer_profile_id: id(&t["buyerProfileId"]).unwrap(),
                seller_profile_id: id(&t["sellerProfileId"]),
                seller_id: t["sellerId"].as_str().unwrap(),
                listing_id: t["listingId"].as_str(),
            };
            read_chat_review_facts(cx, &scope, &thread).await
        };
        let mut threads = Vec::new();
        for case in cases {
            let got = ask(&cx, &case[0]).await.unwrap();
            assert_eq!(answer(&got), case[1], "{case}");
            threads.push((case[0].clone(), got));
        }
        assert!(threads.len() > 100);

        // With the switch off TypeScript answers the same, only that nobody is blocked.
        let off: Vec<Value> = serde_json::from_str(include_str!(
            "../tests/fixtures/shared-lib-7-facts-off.json"
        ))
        .unwrap();
        let blocked = threads.iter().filter(|(_, facts)| facts.blocked);
        let blocked: Vec<_> = blocked.take(off.len()).collect();
        assert!(blocked.len() > 5);
        let without_switch = Cx {
            config: Arc::new(settings("")),
            ..cx.clone()
        };
        for ((thread, _), recorded) in blocked.iter().zip(&off) {
            assert_eq!(*thread, recorded[0]);
            let got = ask(&without_switch, thread).await.unwrap();
            assert_eq!(answer(&got), recorded[1], "{thread}");
        }

        // Without the table there is no deal; without another one there is no answer.
        let (thread, facts) = threads
            .iter()
            .find(|(_, facts)| facts.has_deal_row)
            .unwrap();
        let mut without = facts.clone();
        without.has_deal_row = false;
        let mut run = async |sql: &'static str| sqlx::raw_sql(sql).execute(&mut admin).await;
        run(r#"ALTER TABLE "DealConfirmation" RENAME TO away"#)
            .await
            .unwrap();
        let got = ask(&cx, thread).await;
        run(
            r#"ALTER TABLE away RENAME TO "DealConfirmation"; ALTER TABLE "Review" RENAME TO away"#,
        )
        .await
        .unwrap();
        let failed = ask(&cx, thread).await;
        run(r#"ALTER TABLE away RENAME TO "Review""#).await.unwrap();
        assert_eq!(got.unwrap(), without);
        assert!(failed.is_err());
    }
}
