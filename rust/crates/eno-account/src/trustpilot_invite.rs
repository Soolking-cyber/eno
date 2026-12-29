//! `src/lib/trustpilot-invite.ts`; unit `area:cron-trustpilot-invite#1`, note `area-cron-trustpilot-invite-1.md`.
//!
//! One bell for each account that asks for a review on Trustpilot. In the app only: no push, ever.
//!
//! ⛔ Never twice: one statement writes a hidden record and the bell, and a bell only for a record it wrote itself. A second run, two runs
//! at once or a bell the person deleted never ask again. Whoever deletes the records makes the job ask everybody anew.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use eno_db::{Db, DbError};
use serde::Deserialize;

pub const INVITE_TYPE: &str = "trustpilot_invite";

/// The hidden record: `eno_base::notification_scope` keeps it out of every bell and from being deleted.
pub const RECORD_TYPE: &str = "trustpilot_invited";

/// `startsAt`, 17 November 2026 in Vietnam, as the columns hold it: UTC without a zone. Nobody whose day was earlier is asked.
pub const STARTS_AT_SQL: &str = "2026-11-16 17:00:00.000";

/// The rest waits for the next day's run.
pub const MAX_PER_RUN: i32 = 200;

/// `TRUSTPILOT_INVITE`, exported.
#[derive(Deserialize)]
struct Invite {
    title: String,
    url: String,
}

/// `None` only if the file is broken; it is compiled in, and a test reads it.
static INVITE: LazyLock<Option<Invite>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contract/trustpilot-invite.json")).ok()
});

/// `ELIGIBLE_SQL`, word for word. $1 = [`STARTS_AT_SQL`], $2 = the excluded addresses in small letters, $3 = the most, or NULL for all.
///
/// An account is due seven days after the earlier of its first message as a buyer about a listing, and its first listing that was live.
/// - A listing since hidden, sold or removed still counts, or an old seller would look new. For a removed one its audit says that it was
///   live; one that was never approved does not count.
/// - A message about a listing of an excluded address does not count: eno.vn never shows eno's own visa desk.
/// - ⛔ An account without an address is asked. `NULL <> ALL(…)` alone would drop it.
/// - Held, suspended, flagged and restricted accounts wait, and are asked once that is lifted.
macro_rules! eligible {
    () => {
        r#"
WITH firsts AS (
  SELECT m."senderProfileId" AS pid, m."createdAt" AS at
    FROM "Message" m JOIN "Conversation" c ON c.id = m."conversationId"
    JOIN "Listing" bl ON bl.id = c."listingId" JOIN "Seller" bs ON bs.id = bl."sellerId" LEFT JOIN "Profile" bo ON bo.id = bs."ownerId"
   WHERE m."senderProfileId" = c."buyerProfileId" AND (bo.email IS NULL OR lower(bo.email) <> ALL($2::text[]))
  UNION ALL
  SELECT s."ownerId", GREATEST(l."createdAt", COALESCE(s."claimedAt", l."createdAt"))
    FROM "Listing" l JOIN "Seller" s ON s.id = l."sellerId"
   WHERE s."ownerId" IS NOT NULL AND (l.verified OR l.status = 'sold' OR (l.status = 'removed' AND EXISTS (
     SELECT 1 FROM compliance_audit a WHERE a."subjectType" = 'listing' AND a."subjectId" = l.id AND a.action = 'listing.removed'
        AND (a.detail->>'priorVerified' = 'true' OR a.detail->>'priorStatus' = 'sold'))))
), due AS (SELECT pid, min(at) + interval '7 days' AS at FROM firsts GROUP BY pid)
SELECT p.id FROM due d
  JOIN "Profile" p ON p.id = d.pid
  LEFT JOIN "Seller" s ON s."ownerId" = p.id
 WHERE d.at >= $1::timestamp AND d.at <= (now() AT TIME ZONE 'UTC')
   AND NOT EXISTS (SELECT 1 FROM "Notification" n WHERE n.id = 'trustpilot-invite-' || p.id::text)
   AND p."enforcementState" NOT IN ('held','suspended') AND p."complianceFlag" IS NULL
   AND p."trustTier" <> 'restricted' AND s."trustTier" IS DISTINCT FROM 'restricted'
   AND s."officialPartner" IS NOT TRUE
   AND (p.email IS NULL OR (lower(p.email) <> ALL($2::text[]) AND split_part(lower(p.email),'@',2) NOT IN ('eno.vn','eno.forum')))
 ORDER BY d.at, p.id
 LIMIT $3::int"#
    };
}

/// `SEND_SQL`. $4 = the bell's title, $5 = its link. The command's count is the bells.
const SEND: &str = concat!(
    "\nWITH e AS (",
    eligible!(),
    r#"),
rec AS (INSERT INTO "Notification" (id,"recipientId",type,title,read,"createdAt")
        SELECT 'trustpilot-invite-' || e.id::text, e.id, 'trustpilot_invited', '', true, (now() AT TIME ZONE 'UTC') FROM e
        ON CONFLICT (id) DO NOTHING RETURNING "recipientId")
INSERT INTO "Notification" (id,"recipientId",type,title,url,read,"createdAt")
SELECT 'trustpilot-bell-' || r."recipientId"::text, r."recipientId", 'trustpilot_invite', $4, $5, false, (now() AT TIME ZONE 'UTC') FROM rec r
ON CONFLICT (id) DO NOTHING"#
);

/// How many accounts are due now, without a limit. Writes nothing. `excluded`: in small letters.
///
/// # Errors
/// The database's.
pub async fn count_trustpilot_invites(db: &Db, excluded: &[String]) -> Result<i64, DbError> {
    let count: i32 = sqlx::query_scalar(concat!(
        "SELECT count(*)::int AS n FROM (",
        eligible!(),
        ") e"
    ))
    .bind(STARTS_AT_SQL)
    .bind(excluded)
    .bind(None::<i32>)
    .fetch_one(db)
    .await?;
    Ok(count.into())
}

/// Asks the next [`MAX_PER_RUN`] accounts, who has waited longest first, and says how many bells it wrote. All or nothing.
/// Call it inside [`Db::run_to_end`].
///
/// # Errors
/// The database's; then nothing is written.
pub async fn send_trustpilot_invites(db: &Db, excluded: &[String]) -> Result<u64, DbError> {
    let Some(invite) = &*INVITE else {
        return Err(sqlx::Error::Protocol("trustpilot-invite.json is broken".to_owned()).into());
    };
    let done = sqlx::query(SEND)
        .bind(STARTS_AT_SQL)
        .bind(excluded)
        .bind(MAX_PER_RUN)
        .bind(&invite.title)
        .bind(&invite.url)
        .execute(db.one_write())
        .await?;
    Ok(done.rows_affected())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use eno_base::notification_scope::RECORD_ONLY_NOTIFICATION_TYPES;
    use serde_json::Value;

    #[test]
    fn the_constants_of_typescript() {
        let invite: Value =
            serde_json::from_str(include_str!("../../../contract/trustpilot-invite.json")).unwrap();
        assert_eq!(invite["type"], INVITE_TYPE);
        assert_eq!(invite["recordType"], RECORD_TYPE);
        assert_eq!(invite["maxPerRun"], MAX_PER_RUN);
        let starts_at = js_compat::date::parse(invite["startsAt"].as_str().unwrap()).unwrap();
        let starts_at = js_compat::date::to_iso_string(starts_at).unwrap();
        let utc = starts_at.replace('T', " ").replace('Z', "");
        assert_eq!(utc, STARTS_AT_SQL);
        let words = INVITE.as_ref().unwrap();
        assert_eq!(invite["title"], words.title.as_str());
        assert_eq!(invite["url"], words.url.as_str());
        assert!(RECORD_ONLY_NOTIFICATION_TYPES.contains(&RECORD_TYPE));
    }

    #[test]
    fn the_statements_of_typescript() {
        let cases = include_str!("../tests/fixtures/area-cron-trustpilot-invite-1-db.jsonl");
        let first: Value = serde_json::from_str(cases.lines().next().unwrap()).unwrap();
        assert_eq!(first["eligible"], eligible!());
        assert_eq!(first["send"], SEND);
        assert!(SEND.contains(&format!("'{INVITE_TYPE}'")));
        assert!(SEND.contains(&format!("'{RECORD_TYPE}'")));
    }
}
