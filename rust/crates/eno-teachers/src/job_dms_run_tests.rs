//! The cases of `src/lib/teachers/job-dms/stop.integration.test.ts`, on the database of `job_dms_desk_tests.rs`.
#![allow(clippy::unwrap_used)]

use eno_db::sqlx::{Executor, PgConnection};

use super::*;
use crate::job_dms_consent::enrol_default_on;
use crate::job_dms_desk::tests::Replay;

const OPERATOR: Uuid = Uuid::from_u128(0x80);
const UNSURE: &str = "I don't want to receive these job messages anymore, please take note, thanks";
const OWN: &str = "2026-10-20";

/// What a teacher's consent row holds before the run.
#[derive(Clone, Copy, Default)]
struct Row {
    on: bool,
    on_days_ago: Option<i64>,
    version: Option<&'static str>,
    off_days_ago: Option<i64>,
    invited_days_ago: Option<i64>,
}

const fn on(days_ago: i64, version: &'static str) -> Option<Row> {
    Some(Row {
        on: true,
        on_days_ago: Some(days_ago),
        version: Some(version),
        off_days_ago: None,
        invited_days_ago: None,
    })
}

struct World {
    now: DbTime,
    next: u128,
}

impl World {
    fn ago(&self, days: i64) -> DbTime {
        DbTime::from_millis(self.now.millis() - days * DAY_MS).unwrap()
    }

    /// A teacher who wrote `body` to the jobs desk that many days ago. Without `profile` it is an account only.
    async fn teacher(
        &mut self,
        db: &mut PgConnection,
        body: &str,
        days_ago: i64,
        row: Option<Row>,
        profile: bool,
    ) -> Uuid {
        self.next += 1;
        let id = Uuid::from_u128(self.next);
        let name = format!("t{}", self.next);
        sqlx::query(
            r#"INSERT INTO "Profile" (id, "unsubscribeToken", "updatedAt") VALUES ($1, $2, $3)"#,
        )
        .bind(id)
        .bind(&name)
        .bind(self.now)
        .execute(&mut *db)
        .await
        .unwrap();
        if profile {
            sqlx::query(
                r#"INSERT INTO "Listing" (id, title, description, price, location, city, images, "categoryId", "sellerId", "listingType", verified, status, "updatedAt")
                   VALUES ($1, 't', 'd', 0, 'l', 'c', '[]', 'cat', 's1', 'teacher', true, 'active', $2)"#,
            )
            .bind(&name)
            .bind(self.now)
            .execute(&mut *db)
            .await
            .unwrap();
            sqlx::query(
                r#"INSERT INTO "TeacherProfile" (id, "profileId", "listingId", status, "fullName", headline, nationality, "currentCity", "consentPublicAt", "createdAt", "updatedAt")
                   VALUES ($1, $2, $1, 'live', 'Test Teacher', 'h', 'GB', 'hcmc', $3, $3, $3)"#,
            )
            .bind(&name)
            .bind(id)
            .bind(self.now)
            .execute(&mut *db)
            .await
            .unwrap();
        }
        if let Some(row) = row {
            sqlx::query(
                r#"INSERT INTO "TeacherJobDmConsent" ("profileId", "optIn", "optInAt", "noticeVersion", "withdrawnAt", "invitedAt", "updatedAt")
                   VALUES ($1, $2, $3, $4, $5, $6, $7)"#,
            )
            .bind(id)
            .bind(row.on)
            .bind(row.on_days_ago.map(|days| self.ago(days)))
            .bind(row.version)
            .bind(row.off_days_ago.map(|days| self.ago(days)))
            .bind(row.invited_days_ago.map(|days| self.ago(days)))
            .bind(self.now)
            .execute(&mut *db)
            .await
            .unwrap();
        }
        sqlx::query(
            r#"INSERT INTO "Conversation" (id, "buyerProfileId", "sellerId", "sellerProfileId", "lastMessageAt", "createdAt") VALUES ($1, $2, $3, $4, $5, $5)"#,
        )
        .bind(&name)
        .bind(id)
        .bind(JOBS_DESK_SELLER_ID)
        .bind(OPERATOR)
        .bind(self.now)
        .execute(&mut *db)
        .await
        .unwrap();
        self.say(db, id, &name, body, days_ago).await;
        id
    }

    async fn say(&self, db: &mut PgConnection, who: Uuid, thread: &str, body: &str, days_ago: i64) {
        sqlx::query(
            r#"INSERT INTO "Message" (id, "conversationId", "senderProfileId", body, "createdAt") VALUES ($1, $2, $3, $4, $5)"#,
        )
        .bind(eno_db::cuid())
        .bind(thread)
        .bind(who)
        .bind(body)
        .bind(self.ago(days_ago))
        .execute(db)
        .await
        .unwrap();
    }
}

/// `optIn`, `withdrawnAt`, `pausedAt`.
async fn row_of(db: &Db, id: Uuid) -> Option<(bool, Option<DbTime>, Option<DbTime>)> {
    sqlx::query_as(
        r#"SELECT "optIn", "withdrawnAt", "pausedAt" FROM "TeacherJobDmConsent" WHERE "profileId" = $1"#,
    )
    .bind(id)
    .fetch_optional(db)
    .await
    .unwrap()
}

async fn world(admin: &mut PgConnection) -> World {
    for table in [
        "Conversation",
        "TeacherProfile",
        "Listing",
        "Seller",
        "TeacherJobDmConsent",
        "Profile",
        "Category",
    ] {
        let sql = format!(r#"DELETE FROM "{table}""#);
        admin.execute(sqlx::AssertSqlSafe(sql)).await.unwrap();
    }
    let now = DbTime::now();
    admin
        .execute(
            r#"INSERT INTO "Category" (id, name, "nameVi", slug, icon, color) VALUES ('cat', 'n', 'n', 'teachers', 'i', 'c');
               INSERT INTO "Seller" (id, name) VALUES ('s1', 'Eno'), ('eno-jobs-desk', 'Desk')"#,
        )
        .await
        .unwrap();
    sqlx::query(r#"INSERT INTO "Profile" (id, "unsubscribeToken", "updatedAt") VALUES ($1, 'operator', $2)"#)
        .bind(OPERATOR)
        .bind(now)
        .execute(admin)
        .await
        .unwrap();
    World { now, next: 0x100 }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_stop_counts_whenever_it_was_written() {
    let mut replay = Replay::new("null").await;
    let db = replay.cx.db.clone();
    let admin = &mut replay.admin;
    let mut world = world(admin).await;
    let now = world.now;
    let invite = Some(Row {
        invited_days_ago: Some(2),
        ..Row::default()
    });
    let was_off = Some(Row {
        on_days_ago: Some(5),
        version: Some(JOB_DM_DEFAULT_ON),
        off_days_ago: Some(2),
        ..Row::default()
    });
    let by_eno = |days| on(days, JOB_DM_DEFAULT_ON);
    let none = world.teacher(admin, "STOP", 90, None, true).await;
    let invited = world.teacher(admin, "STOP", 1, invite, true).await;
    let before = world.teacher(admin, "STOP", 3, by_eno(1), true).await;
    let long_before = world.teacher(admin, "STOP", 90, by_eno(70), true).await;
    let account_only = world.teacher(admin, "STOP", 1, on(2, OWN), false).await;
    let own = world.teacher(admin, "STOP", 3, on(1, OWN), true).await;
    let off = world.teacher(admin, "STOP", 1, was_off, true).await;
    let unsure = world.teacher(admin, UNSURE, 1, None, true).await;
    let unsure_before = world.teacher(admin, UNSURE, 3, by_eno(1), true).await;

    let first = process_stops(&db, OPERATOR, now).await.unwrap();
    assert_eq!((first.n, first.failed, first.paused), (5, 0, 1));
    assert_eq!(first.pending, HashSet::from([unsure, unsure_before]));
    for id in [none, invited, before, long_before, account_only] {
        assert_eq!(row_of(&db, id).await, Some((false, Some(now), None)));
    }
    assert_eq!(row_of(&db, own).await, Some((true, None, None)));
    let since = Some(world.ago(2));
    assert_eq!(row_of(&db, off).await, Some((false, since, None)));
    assert_eq!(row_of(&db, unsure).await, None);
    assert_eq!(
        row_of(&db, unsure_before).await,
        Some((true, None, Some(now)))
    );

    // Said once: the next run finds nothing to do.
    let second = process_stops(&db, OPERATOR, now).await.unwrap();
    assert_eq!((second.n, second.failed, second.paused), (0, 0, 0));
    let said: i64 =
        sqlx::query_scalar(r#"SELECT count(*) FROM "Message" WHERE "senderProfileId" = $1"#)
            .bind(OPERATOR)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(said, 6);

    // The teacher switched on themselves while the run was working: the newer choice stays.
    let thread = format!("t{}", own.as_u128());
    let late = honour_stop(&db, own, OPERATOR, &thread, world.ago(3), now).await;
    assert!(!late.unwrap());
    assert_eq!(row_of(&db, own).await, Some((true, None, None)));

    // Nobody whose last word is an opt-out, or may be one, is switched on.
    assert_eq!(
        enrol_default_on(&db, now, &second.pending).await.unwrap(),
        0
    );
    assert_eq!(row_of(&db, unsure).await, None);
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_last_word_decides_and_a_failure_stops_nobody_else() {
    let mut replay = Replay::new("null").await;
    let db = replay.cx.db.clone();
    let admin = &mut replay.admin;
    let mut world = world(admin).await;
    let now = world.now;
    let keeps = world.teacher(admin, "STOP", 3, on(5, OWN), true).await;
    let thread = format!("t{}", keeps.as_u128());
    world
        .say(admin, keeps, &thread, "Keep sending jobs", 2)
        .await;
    let paused = world.teacher(admin, UNSURE, 3, on(5, OWN), true).await;
    let broken = world.teacher(admin, "STOP", 3, on(5, OWN), true).await;
    let stops = world.teacher(admin, "STOP", 2, on(5, OWN), true).await;
    let resumes = world.teacher(admin, "Keep sending jobs", 1, on(5, OWN), true);
    let resumes = resumes.await;
    sqlx::query(r#"UPDATE "TeacherJobDmConsent" SET "pausedAt" = $2 WHERE "profileId" = $1"#)
        .bind(resumes)
        .bind(world.ago(2))
        .execute(&mut *admin)
        .await
        .unwrap();
    // After their own switch-on, an answer counts for 60 days.
    let long_ago = world.teacher(admin, "STOP", 61, on(70, OWN), true).await;
    let in_time = world.teacher(admin, "STOP", 59, on(70, OWN), true).await;
    // A refused write of one teacher's row.
    let refuse = format!(
        r#"ALTER TABLE "TeacherJobDmConsent" ADD CONSTRAINT refuse CHECK ("profileId" <> '{broken}' OR "optIn")"#
    );
    admin.execute(sqlx::AssertSqlSafe(refuse)).await.unwrap();
    let first = process_stops(&db, OPERATOR, now).await;
    // Two weeks later nobody has lifted the pause.
    let later = DbTime::from_millis(now.millis() + 15 * DAY_MS).unwrap();
    let second = process_stops(&db, OPERATOR, later).await;
    admin
        .execute(r#"ALTER TABLE "TeacherJobDmConsent" DROP CONSTRAINT refuse"#)
        .await
        .unwrap();

    let first = first.unwrap();
    assert_eq!((first.n, first.failed, first.paused), (2, 1, 1));
    assert_eq!(first.pending, HashSet::from([paused, broken]));
    assert_eq!(row_of(&db, keeps).await, Some((true, None, None)));
    assert_eq!(row_of(&db, broken).await, Some((true, None, None)));
    for id in [resumes, long_ago] {
        assert_eq!(row_of(&db, id).await, Some((true, None, None)));
    }
    for id in [stops, in_time] {
        assert_eq!(row_of(&db, id).await, Some((false, Some(now), None)));
    }
    let second = second.unwrap();
    assert_eq!((first.lapsed, second.lapsed), (0, 1));
    assert_eq!(row_of(&db, paused).await, Some((false, Some(later), None)));
}
