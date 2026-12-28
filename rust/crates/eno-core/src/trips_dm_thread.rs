//! `src/lib/trips/dm-thread.ts`: the one place that ties a trip-assistance case to a chat thread. A trip thread is the thread on the
//! desk's anchor listing, never just any thread with the desk: the visa desk is the same account today.

use eno_db::{Db, DbError, DbErrorKind, DbTime, cuid};
use js_compat::text::{to_lower_case, trim};
use uuid::Uuid;

/// The support account: the only staffed one that was seen to have both a login and a profile.
const DEFAULT_DESK_OWNER: &str = "support@eno.forum";

/// `Listing.externalId` of the listing every trip thread hangs on.
pub const TRIP_ASSISTANCE_LISTING_EXTERNAL_ID: &str = "trip-assistance-anchor";

const TAKEOVER_STARTED: &str = "desk_takeover_started";
const TAKEOVER_ENDED: &str = "desk_takeover_ended";

/// Who writes in a case: the automatic cards, or a person who took it over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeskMode {
    Auto,
    Human,
}

/// The list in `TRIP_DESK_OWNER_EMAIL`. Unset or empty means the support account; `" , "` means nobody.
#[must_use]
pub fn trip_desk_owner_emails(env: Option<&str>) -> Vec<String> {
    env.filter(|list| !list.is_empty())
        .unwrap_or(DEFAULT_DESK_OWNER)
        .split(',')
        .map(|email| to_lower_case(trim(email)))
        .filter(|email| !email.is_empty())
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TripDesk {
    pub id: String,
    pub owner_id: Uuid,
    pub name: String,
}

/// The shop that answers trip threads: the oldest one of these owners. `None` also when the database fails, so that callers say
/// "unavailable" instead of breaking.
pub async fn get_trip_desk(db: &Db, emails: &[String]) -> Option<TripDesk> {
    let desk = sqlx::query_as::<_, (String, Uuid, String)>(
        r#"SELECT s.id, s."ownerId", s.name
             FROM "Seller" s JOIN "Profile" p ON p.id = s."ownerId"
            WHERE p.email = ANY($1)
            ORDER BY s."memberSince", s.id
            LIMIT 1"#,
    )
    .bind(emails)
    .fetch_optional(db)
    .await;
    match desk {
        Ok(desk) => desk.map(|(id, owner_id, name)| TripDesk { id, owner_id, name }),
        Err(error) => {
            tracing::error!(error = %DbError::from(error), "[trips] desk lookup");
            None
        }
    }
}

/// The anchor listing, `None` when there is no desk, no listing or no answer from the database.
pub async fn get_trip_assistance_listing_id(db: &Db, emails: &[String]) -> Option<String> {
    let desk = get_trip_desk(db, emails).await?;
    anchor_listing(db, &desk).await
}

async fn anchor_listing(db: &Db, desk: &TripDesk) -> Option<String> {
    let listing = sqlx::query_scalar::<_, String>(
        r#"SELECT id FROM "Listing" WHERE "sellerId" = $1 AND "externalId" = $2 ORDER BY id LIMIT 1"#,
    )
    .bind(&desk.id)
    .bind(TRIP_ASSISTANCE_LISTING_EXTERNAL_ID)
    .fetch_optional(db)
    .await;
    listing.unwrap_or_else(|error| {
        tracing::error!(error = %DbError::from(error), "[trips] assistance listing lookup");
        None
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindError {
    RequestNotFound,
    NotYourRequest,
    DeskUnavailable,
    ListingUnavailable,
    ThreadConflict,
}

impl BindError {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::RequestNotFound => "request_not_found",
            Self::NotYourRequest => "not_your_request",
            Self::DeskUnavailable => "desk_unavailable",
            Self::ListingUnavailable => "listing_unavailable",
            Self::ThreadConflict => "thread_conflict",
        }
    }
}

/// Ties a case to its thread and makes the thread if there is none. Answers the thread's id and whether it is new. `buyer` is the signed-in
/// visitor, never a field of the body. Goes on to its end when the visitor leaves.
///
/// # Errors
/// When a query fails, other than the look-ups of the desk and its listing. A thread that was already made then stays, untied, and the
/// next call takes it.
pub async fn bind_trip_thread(
    db: &Db,
    emails: &[String],
    request_id: &str,
    buyer: Uuid,
) -> Result<Result<(String, bool), BindError>, DbError> {
    let (own, emails, request_id) = (db.clone(), emails.to_vec(), request_id.to_owned());
    db.run_to_end(async move { bind(&own, &emails, &request_id, buyer).await })
        .await
}

async fn bind(
    db: &Db,
    emails: &[String],
    request_id: &str,
    buyer: Uuid,
) -> Result<Result<(String, bool), BindError>, DbError> {
    let request = sqlx::query_as::<_, (Uuid, Option<String>)>(
        r#"SELECT "profileId", "conversationId" FROM "TripAssistanceRequest" WHERE id = $1"#,
    )
    .bind(request_id)
    .fetch_optional(db)
    .await?;
    let Some((owner, bound)) = request else {
        return Ok(Err(BindError::RequestNotFound));
    };
    if owner != buyer {
        return Ok(Err(BindError::NotYourRequest));
    }
    let Some(desk) = get_trip_desk(db, emails).await else {
        return Ok(Err(BindError::DeskUnavailable));
    };
    // Before any thread is looked at: without the anchor nothing says which thread is a trip thread.
    let Some(listing) = anchor_listing(db, &desk).await else {
        return Ok(Err(BindError::ListingUnavailable));
    };
    if let Some(bound) = bound.filter(|id| !id.is_empty()) {
        return adopt(db, bound, buyer, desk.owner_id).await;
    }

    let (conversation, created) = match thread_on(db, &listing, buyer).await? {
        // Made for another owner of the desk: nobody the present desk controls answers there.
        Some((_, seller)) if seller != Some(desk.owner_id) => {
            return Ok(Err(BindError::ThreadConflict));
        }
        Some((id, _)) => (id, false),
        None => match open_thread(db, &listing, buyer, &desk).await {
            Ok(id) => (id, true),
            // A second tap was faster. Its thread is taken as it is.
            Err(error) if error.kind() == DbErrorKind::UniqueViolation => {
                match thread_on(db, &listing, buyer).await? {
                    Some((id, _)) => (id, false),
                    None => return Ok(Err(BindError::ThreadConflict)),
                }
            }
            Err(error) => return Err(error),
        },
    };

    // Only a case that is still untied and still this visitor's is written.
    let claimed = sqlx::query(
        r#"UPDATE "TripAssistanceRequest" SET "conversationId" = $2, "updatedAt" = $4
            WHERE id = $1 AND "conversationId" IS NULL AND "profileId" = $3"#,
    )
    .bind(request_id)
    .bind(&conversation)
    .bind(buyer)
    .bind(DbTime::now())
    .execute(db.one_write())
    .await?;
    if claimed.rows_affected() > 0 {
        return Ok(Ok((conversation, created)));
    }
    match bound_thread(db, request_id).await? {
        Some(winner) => adopt(db, winner, buyer, desk.owner_id).await,
        None => Ok(Err(BindError::ThreadConflict)),
    }
}

/// A thread that a case already names, if it is this traveller's with the present desk.
async fn adopt(
    db: &Db,
    conversation: String,
    buyer: Uuid,
    desk_owner: Uuid,
) -> Result<Result<(String, bool), BindError>, DbError> {
    let usable = thread_sides(db, &conversation)
        .await?
        .is_some_and(|sides| sides == (buyer, Some(desk_owner)));
    Ok(if usable {
        Ok((conversation, false))
    } else {
        Err(BindError::ThreadConflict)
    })
}

/// The visitor's thread on a listing, of which there is at most one, and who answers in it.
async fn thread_on(
    db: &Db,
    listing: &str,
    buyer: Uuid,
) -> Result<Option<(String, Option<Uuid>)>, DbError> {
    Ok(sqlx::query_as(
        r#"SELECT id, "sellerProfileId" FROM "Conversation" WHERE "listingId" = $1 AND "buyerProfileId" = $2"#,
    )
    .bind(listing)
    .bind(buyer)
    .fetch_optional(db)
    .await?)
}

async fn open_thread(
    db: &Db,
    listing: &str,
    buyer: Uuid,
    desk: &TripDesk,
) -> Result<String, DbError> {
    let id = cuid();
    sqlx::query(
        r#"INSERT INTO "Conversation" (id, "listingId", "buyerProfileId", "sellerId", "sellerProfileId", "lastMessageAt", "createdAt")
           VALUES ($1, $2, $3, $4, $5, $6, $6)"#,
    )
    .bind(&id)
    .bind(listing)
    .bind(buyer)
    .bind(&desk.id)
    .bind(desk.owner_id)
    .bind(DbTime::now())
    .execute(db.one_write())
    .await?;
    Ok(id)
}

/// The thread a case names, `None` for no case, no thread and an empty name.
async fn bound_thread(db: &Db, request_id: &str) -> Result<Option<String>, DbError> {
    let bound = sqlx::query_scalar::<_, Option<String>>(
        r#"SELECT "conversationId" FROM "TripAssistanceRequest" WHERE id = $1"#,
    )
    .bind(request_id)
    .fetch_optional(db)
    .await?;
    Ok(bound.flatten().filter(|id| !id.is_empty()))
}

/// The buyer's and the seller's profile of a thread.
async fn thread_sides(
    db: &Db,
    conversation: &str,
) -> Result<Option<(Uuid, Option<Uuid>)>, DbError> {
    Ok(sqlx::query_as(
        r#"SELECT "buyerProfileId", "sellerProfileId" FROM "Conversation" WHERE id = $1"#,
    )
    .bind(conversation)
    .fetch_optional(db)
    .await?)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TripThreadRef {
    pub conversation_id: String,
    pub buyer_profile_id: Uuid,
    pub desk_profile_id: Uuid,
}

/// The thread a case lives in, with both sides. `None` when nobody could write as the seller. Whether the seller is still the present desk
/// is not looked at.
///
/// # Errors
/// When a query fails.
pub async fn find_trip_thread(db: &Db, request_id: &str) -> Result<Option<TripThreadRef>, DbError> {
    let Some(conversation_id) = bound_thread(db, request_id).await? else {
        return Ok(None);
    };
    let Some((buyer_profile_id, Some(desk_profile_id))) =
        thread_sides(db, &conversation_id).await?
    else {
        return Ok(None);
    };
    Ok(Some(TripThreadRef {
        conversation_id,
        buyer_profile_id,
        desk_profile_id,
    }))
}

/// Read back from the newest takeover event of the case; other events do not count. `Auto` when the database fails: cards that go on are
/// less harm than a silent thread.
pub async fn trip_desk_mode(db: &Db, request_id: &str) -> DeskMode {
    let latest = sqlx::query_scalar::<_, String>(
        r#"SELECT event FROM "TripAssistanceEvent" WHERE "requestId" = $1 AND event IN ($2, $3)
            ORDER BY "createdAt" DESC, id DESC LIMIT 1"#,
    )
    .bind(request_id)
    .bind(TAKEOVER_STARTED)
    .bind(TAKEOVER_ENDED)
    .fetch_optional(db)
    .await;
    match latest {
        Ok(Some(event)) if event == TAKEOVER_STARTED => DeskMode::Human,
        Ok(_) => DeskMode::Auto,
        Err(error) => {
            tracing::error!(error = %DbError::from(error), "[trips] desk mode");
            DeskMode::Auto
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use eno_db::{DbConfig, RoleCheck};
    use serde::Deserialize;
    use serde_json::{Value, json};
    use sqlx::{Connection, PgConnection};
    use std::time::Duration;

    /// Written by the TypeScript on an empty database.
    #[derive(Deserialize)]
    struct Fixture {
        envs: Vec<Env>,
        /// Prints the threads and cases that are left.
        state: String,
        cases: Vec<Case>,
    }

    #[derive(Deserialize)]
    struct Env {
        env: Option<String>,
        emails: Vec<String>,
    }

    #[derive(Deserialize)]
    struct Case {
        name: String,
        call: String,
        emails: Vec<String>,
        id: String,
        buyer: Uuid,
        sql: Vec<String>,
        /// What another connection has written and commits once the call waits for it.
        hold: Option<String>,
        undo: Vec<String>,
        answer: Value,
        left: String,
    }

    fn fixture() -> Fixture {
        serde_json::from_str(include_str!("../tests/fixtures/shared-lib_trips-1.json")).unwrap()
    }

    #[test]
    fn the_desk_owners() {
        for case in fixture().envs {
            assert_eq!(
                trip_desk_owner_emails(case.env.as_deref()),
                case.emails,
                "{:?}",
                case.env
            );
        }
    }

    async fn answer(db: &Db, case: &Case) -> Value {
        match case.call.as_str() {
            "desk" => get_trip_desk(db, &case.emails).await.map_or(
                Value::Null,
                |d| json!({ "id": d.id, "ownerId": d.owner_id, "name": d.name }),
            ),
            "listing" => json!(get_trip_assistance_listing_id(db, &case.emails).await),
            "mode" => json!(match trip_desk_mode(db, &case.id).await {
                DeskMode::Auto => "auto",
                DeskMode::Human => "human",
            }),
            "find" => match find_trip_thread(db, &case.id).await {
                Err(_) => json!("throws"),
                Ok(found) => found.map_or(Value::Null, |t| {
                    json!({ "conversationId": t.conversation_id, "buyerProfileId": t.buyer_profile_id, "deskProfileId": t.desk_profile_id })
                }),
            },
            "bind" => match bind_trip_thread(db, &case.emails, &case.id, case.buyer).await {
                Err(_) => json!("throws"),
                Ok(Err(error)) => json!({ "ok": false, "error": error.as_str() }),
                Ok(Ok((id, created))) => {
                    let id = if id.starts_with("k-") { id } else { "NEW".into() };
                    json!({ "ok": true, "conversationId": id, "created": created })
                }
            },
            other => panic!("{other}"),
        }
    }

    async fn run(connection: &mut PgConnection, sql: &str) {
        let sql = sqlx::AssertSqlSafe(sql.to_owned());
        sqlx::raw_sql(sql).execute(connection).await.unwrap();
    }

    /// `TRIPS_DM_DB="$(fleetdb shared-lib_trips-1)"`: a throwaway database with the site's tables. It is emptied.
    #[tokio::test]
    #[ignore = "needs TRIPS_DM_DB, the address of an empty test database"]
    async fn the_same_answers_and_rows_as_typescript() {
        let url = std::env::var("TRIPS_DM_DB").unwrap();
        assert!(url.contains("/eno_gate_u_"), "not a throwaway database");
        let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
        let db = Db::connect(&config).await.unwrap();
        let mut admin = PgConnection::connect(&url).await.unwrap();
        let Fixture { state, cases, .. } = fixture();
        let count = cases.len();
        for case in cases {
            for sql in &case.sql {
                run(&mut admin, sql).await;
            }
            let got = if let Some(hold) = &case.hold {
                let mut other = PgConnection::connect(&url).await.unwrap();
                run(&mut other, "BEGIN").await;
                run(&mut other, hold).await;
                let release = async {
                    let mut waits = 0_i64;
                    for _ in 0..1000 {
                        waits = sqlx::query_scalar("SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() AND wait_event_type = 'Lock'")
                            .fetch_one(&mut admin).await.unwrap();
                        if waits > 0 {
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(5)).await;
                    }
                    assert!(waits > 0, "{}: never waited", case.name);
                    run(&mut other, "COMMIT").await;
                };
                tokio::join!(answer(&db, &case), release).0
            } else {
                answer(&db, &case).await
            };
            for sql in &case.undo {
                run(&mut admin, sql).await;
            }
            let left: String = sqlx::query_scalar(sqlx::AssertSqlSafe(state.clone()))
                .fetch_one(&mut admin)
                .await
                .unwrap();
            assert_eq!(got, case.answer, "{}", case.name);
            assert_eq!(left, case.left, "{}", case.name);
        }
        eprintln!("{count} cases compared");
    }
}
