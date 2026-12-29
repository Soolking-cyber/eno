//! The recordings of `oracle/pure.ts` and `oracle/db.ts`, and the cases of `src/lib/teachers/job-dms/stop.integration.test.ts`; both on the
//! database of `job_dms_desk_tests.rs`.
#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::fmt::{self, Write as _};
use std::sync::{Arc, Mutex};

use eno_core::cx::Config;
use eno_db::sqlx::{Executor, PgConnection};
use serde_json::json;

use super::*;
use crate::job_dms_desk::tests::{Replay, millis};
use crate::job_dms_facts::tests::{from, recorded, time};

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

/// The lines this thread logs, with every field.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<String>>>);

impl tracing::Subscriber for Log {
    fn enabled(&self, m: &tracing::Metadata<'_>) -> bool {
        m.target().starts_with("eno_teachers")
    }
    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }
    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn event(&self, event: &tracing::Event<'_>) {
        struct Line(String);
        impl tracing::field::Visit for Line {
            fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn fmt::Debug) {
                write!(self.0, "{field}={value:?} ").unwrap();
            }
        }
        let mut line = Line(String::new());
        event.record(&mut line);
        self.0.lock().unwrap().push(line.0);
    }
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

impl Log {
    /// How many lines each of these is in. None names an account in full.
    fn lines(&self, of: [&str; 4]) -> [usize; 4] {
        let lines = self.0.lock().unwrap();
        for line in lines.iter() {
            assert!(!line.contains("00000000-0000-"), "{line}");
        }
        of.map(|what| lines.iter().filter(|line| line.contains(what)).count())
    }
}

/// The names of the lines about one teacher.
const LINES: [&str; 4] = [
    "[job-dms] withdrawn",
    "[job-dms] paused",
    "[job-dms] reply",
    "[job-dms] send",
];

#[test]
fn an_account_in_the_log_is_not_its_id() {
    let id = Uuid::from_u128(0x0a1b_2c3d_4000_8000_0000_0000_0000_0001);
    assert_eq!(masked(id), "0a1b2c3d***");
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
    let log = Log::default();
    let guard = tracing::subscriber::set_default(log.clone());
    let first = process_stops(&db, OPERATOR, now).await;
    drop(guard);
    // Two weeks later nobody has lifted the pause.
    let later = DbTime::from_millis(now.millis() + 15 * DAY_MS).unwrap();
    let second = process_stops(&db, OPERATOR, later).await;
    admin
        .execute(r#"ALTER TABLE "TeacherJobDmConsent" DROP CONSTRAINT refuse"#)
        .await
        .unwrap();

    let first = first.unwrap();
    assert_eq!((first.n, first.failed, first.paused), (2, 1, 1));
    assert_eq!(log.lines(LINES), [2, 1, 1, 0]);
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

fn post_row(v: &Value) -> PostRow {
    PostRow {
        id: from(&v["id"]),
        source: from(&v["source"]),
        external_key: from(&v["externalKey"]),
        source_name: from(&v["sourceName"]),
        title: from(&v["title"]),
        url: from(&v["url"]),
        apply_text: from(&v["applyText"]),
        posted_at: v["postedAt"].is_number().then(|| time(&v["postedAt"])),
        received_at: time(&v["receivedAt"]),
    }
}

fn listing_row(v: &Value) -> ListingRow {
    ListingRow {
        id: from(&v["id"]),
        title: from(&v["title"]),
        description: from(&v["description"]),
        city: from(&v["city"]),
        salary_m: from(&v["salaryM"]),
        attributes: from(&v["attributes"]),
        created_at: time(&v["createdAt"]),
        seller_id: from(&v["sellerId"]),
        external_id: from(&v["externalId"]),
    }
}

/// As `JSON.stringify` has it: what is `undefined` there is left out.
fn as_recorded(job: &Job) -> Value {
    let (f, it) = (&job.facts, &job.item);
    assert_eq!(f.key, it.key);
    let mut out = json!({
        "key": f.key, "kind": f.kind, "employment": f.employment, "places": f.places, "pay": f.pay, "schedule": f.schedule,
        "ageGroups": f.age_groups, "subjects": f.subjects, "languages": f.languages, "requirements": f.requirements,
        "postedAt": f.posted_at.millis(), "vacancy": job.vacancy,
        "item": { "title": it.title, "asks": it.asks, "source": it.source },
    });
    if let Some(audience) = &f.audience {
        out["audience"] = json!(audience);
    }
    let maybe = [
        ("when", &it.when),
        ("pay", &it.pay),
        ("link", &it.link),
        ("apply", &it.apply),
    ];
    for (name, value) in maybe {
        if let Some(value) = value {
            out["item"][name] = json!(value);
        }
    }
    out
}

fn as_plan(picks: &[Pick<'_>]) -> Value {
    let picks = picks
        .iter()
        .map(|p| json!([p.job.facts.key, p.score, p.reasons]));
    picks.collect()
}

#[test]
fn signatures_jobs_and_plans_as_the_typescript() {
    let small = include_str!("../tests/fixtures/job_dms_run.jsonl");
    let mut seen = [0; 3];
    for case in recorded("job_dms_run", small) {
        match case[0].as_str().unwrap() {
            "sig" => {
                assert_eq!(text_sig(case[1].as_str().unwrap()), case[2], "{case}");
                seen[0] += 1;
            }
            "quiet" => {
                assert_eq!(is_quiet(case[1].as_i64().unwrap()), case[2], "{case}");
                seen[1] += 1;
            }
            _ => {
                let now = time(&case[1]);
                let posts = case[2].as_array().unwrap().iter();
                let posts = posts.map(|p| {
                    let facts: Option<RuleFacts> = from(&p[1]);
                    job_from_post(&post_row(&p[0]), facts.as_ref())
                });
                let listings = case[3].as_array().unwrap().iter();
                let listings = listings.map(|l| job_from_listing(&listing_row(l)));
                let jobs: Vec<Option<Job>> = posts.chain(listings).collect();
                for (job, expected) in jobs.iter().zip(case[4].as_array().unwrap()) {
                    assert_eq!(&json!(job.as_ref().map(as_recorded)), expected);
                }
                assert_eq!(jobs.len(), case[4].as_array().unwrap().len());
                let jobs: Vec<Job> = jobs.into_iter().flatten().collect();
                let ids: Vec<(String, Vec<String>)> = from(&case[5]);
                let ids = ids.into_iter().collect();
                for plan in case[6].as_array().unwrap() {
                    let (offered, emailed) = (from(&plan[1]), from(&plan[2]));
                    let got = plan_for(&from(&plan[0]), &jobs, &offered, &emailed, now, &ids);
                    let got = json!([as_plan(&got.jobs), as_plan(&got.cover)]);
                    assert_eq!(got, plan[3], "{}", plan[0]);
                }
                seen[2] += 1;
            }
        }
    }
    assert!(seen[0] >= 25 && seen[1] >= 25 && seen[2] >= 10, "{seen:?}");
}

#[test]
fn what_leaves_the_job_to_another_copy() {
    for reason in [
        "group-private",
        "group-privacy-unknown",
        "no-link",
        "undated",
        "no-apply-path",
    ] {
        assert!(!takes_the_job(Some(reason)), "{reason}");
    }
    for reason in [
        None,
        Some(""),
        Some("mention:age"),
        Some("no-place"),
        Some("not-an-offer@0.22"),
        Some("cover-poster:unknown"),
    ] {
        assert!(takes_the_job(reason), "{reason:?}");
    }
    assert!(SEE_MORE.is_some());
}

/// Jev's answer stands in the post, as in the recording.
fn scripted(text: &str) -> Option<f64> {
    let (_, rest) = text.split_once("jev:")?;
    let end = rest.find(|c: char| !c.is_ascii_digit() && c != '.');
    rest[..end.unwrap_or(rest.len())].parse().ok()
}

fn answer_of(done: Result<RunResult, Error>) -> Value {
    let Ok(r) = done else {
        return json!("THROWS");
    };
    json!([
        r.mode.as_str(),
        r.stops,
        r.read,
        r.ready,
        r.held,
        r.dropped,
        r.expired,
        r.teachers,
        r.sent,
        r.shadow,
        r.skipped,
        r.failed,
        r.paused,
        r.lapsed,
        r.enrolled,
        r.stopped.map(Stopped::as_str)
    ])
}

/// Taken twice, released twice.
async fn locks(replay: &mut Replay, now: DbTime) -> Value {
    let db = replay.cx.db.clone();
    let first = take_job_dms_run_lock(&db, now).await.unwrap();
    let second = take_job_dms_run_lock(&db, now).await.unwrap();
    let (value, life): (String, bool) = sqlx::query_as(
        r#"SELECT value #>> '{}', extract(epoch FROM expires_at - now()) BETWEEN 1190 AND 1200 FROM kv_store WHERE key = 'job-dms:run'"#,
    )
    .fetch_one(&mut replay.admin)
    .await
    .unwrap();
    let mine = first.unwrap();
    assert_eq!(mine.token, value);
    assert_eq!(format!("{mine:?}"), "RunLock { .. }");
    mine.clone().release(&db).await;
    let third = take_job_dms_run_lock(&db, now).await.unwrap();
    // Not mine any more: the lock of the next run stays.
    mine.release(&db).await;
    let started = value.split('#').next();
    json!([true, second.is_some(), started, life, third.is_some()])
}

/// See [`Replay`]. The token of a lock is random, so it is compared only here and never as a row.
async fn runs(recorded: &str, allowed: Option<&str>) -> usize {
    let mut replay = Replay::new(recorded).await;
    let mut settings = vec![(
        "NEXT_PUBLIC_ENO_EDITION".to_owned(),
        "marketplace".to_owned(),
    )];
    let allowed = allowed.map(|list| ("MARKETPLACE_ALLOWED_OWNER_EMAILS", list));
    settings.extend(allowed.map(|(name, list)| (name.to_owned(), list.to_owned())));
    replay.cx.config = Arc::new(Config::new(settings));
    let cx = replay.cx.clone();
    let offers = Offers::Scripted(scripted);
    let mut compared = 0;
    while let Some(case) = replay.next().await {
        let a = &case.args;
        let got = match case.call.as_str() {
            "run" => {
                let dry = a[0].as_bool().unwrap();
                answer_of(run(&cx, dry, millis(&a[1]), &offers, RUN_LIMIT).await)
            }
            "purge" => {
                purge_job_posts(&cx.db, millis(&a[0])).await.unwrap();
                Value::Null
            }
            "lock" => locks(&mut replay, millis(&a[0])).await,
            call => panic!("{call}"),
        };
        replay.compare(&case, &got).await;
        compared += 1;
    }
    compared
}

/// `JOB_DMS_FULL` as for [`recorded`]: then the whole recording, random worlds too.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn whole_runs_as_the_typescript() {
    if let Ok(dir) = std::env::var("JOB_DMS_FULL") {
        let full = std::fs::read_to_string(format!("{dir}/job_dms_run_db.jsonl")).unwrap();
        let compared = runs(&full, None).await;
        assert!(compared > 500, "{compared}");
        return;
    }
    let mut compared = 0;
    for part in [
        include_str!("../tests/fixtures/job_dms_run_db_1.jsonl"),
        include_str!("../tests/fixtures/job_dms_run_db_2.jsonl"),
        include_str!("../tests/fixtures/job_dms_run_db_3.jsonl"),
        include_str!("../tests/fixtures/job_dms_run_db_4.jsonl"),
        include_str!("../tests/fixtures/job_dms_run_db_5.jsonl"),
    ] {
        compared += runs(part, None).await;
    }
    assert!(compared >= 60, "{compared}");
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn with_a_list_of_allowed_sellers_as_the_typescript() {
    let recorded = include_str!("../tests/fixtures/job_dms_run_db_allowed.jsonl");
    assert_eq!(runs(recorded, Some("ally@x.test")).await, 2);
}

/// The first step of a recording with a message to send, then what the recording cannot show: the clock, a stop of the service, a
/// store that does not answer.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn out_of_time_stopping_and_without_a_store() {
    let mut replay = Replay::new("null").await;
    let config = [("NEXT_PUBLIC_ENO_EDITION", "marketplace")];
    let config = config.map(|(name, value)| (name.to_owned(), value.to_owned()));
    replay.cx.config = Arc::new(Config::new(config));
    let cx = replay.cx.clone();
    let admin = &mut replay.admin;
    let mut world = world(admin).await;
    // Ten in the morning in Vietnam, of a day that has begun: the clock of the messages is the real one.
    let day = world.now.millis().div_euclid(DAY_MS) * DAY_MS;
    world.now = DbTime::from_millis(day + 3 * 3_600_000).unwrap();
    let now = world.now;
    let sam = world.teacher(admin, "hi", 1, on(5, OWN), true).await;
    sqlx::query(
        r#"UPDATE "TeacherProfile" SET "livesIn" = 'city', "teachAreas" = '{d7}', "jobTypes" = '{parttime}', "ageGroups" = '{kids}', "englishLevel" = 'c1'
            WHERE "profileId" = $1"#,
    )
    .bind(sam)
    .execute(&mut *admin)
    .await
    .unwrap();
    admin
        .execute(
            r#"DELETE FROM "ExternalJobPost"; DELETE FROM kv_store; INSERT INTO kv_store (key, value) VALUES ('job-dms:mode', '"live"');
               UPDATE "Profile" SET email = 'support@eno.forum' WHERE "unsubscribeToken" = 'operator';
               INSERT INTO "Seller" (id, name, "ownerId") SELECT 'desk', 'd', id FROM "Profile" WHERE email = 'support@eno.forum'"#,
        )
        .await
        .unwrap();
    sqlx::query(
        r#"INSERT INTO "ExternalJobPost" (id, source, "externalKey", "sourceName", text, "postedAt", "receivedAt", "groupPublic", url, "updatedAt")
           VALUES ('p', 'fb', 'p', 'g', 'Our English centre in District 7 is hiring a part-time teacher for kids, 400k/hour, weekday evenings. Send your CV.', $1, $1, true, 'https://x.test/p', $1)"#,
    )
    .bind(DbTime::from_millis(now.millis() - 3_600_000))
    .execute(&mut *admin)
    .await
    .unwrap();
    let none = Offers::Scripted(|_| None);
    let late = run(&cx, false, now, &none, Duration::ZERO).await.unwrap();
    assert_eq!(
        (late.ready, late.teachers, late.sent, late.stopped),
        (1, 1, 0, Some(Stopped::Deadline))
    );
    // A message that cannot be stored: counted, logged, and the run goes on.
    admin
        .execute(r#"ALTER TABLE "Message" ADD CONSTRAINT refuse CHECK (body = '') NOT VALID"#)
        .await
        .unwrap();
    let log = Log::default();
    let guard = tracing::subscriber::set_default(log.clone());
    let failed = run(&cx, false, now, &none, RUN_LIMIT).await;
    drop(guard);
    admin
        .execute(r#"ALTER TABLE "Message" DROP CONSTRAINT refuse"#)
        .await
        .unwrap();
    let failed = failed.unwrap();
    assert_eq!((failed.sent, failed.failed, failed.stopped), (0, 1, None));
    assert_eq!(log.lines(LINES), [0, 0, 0, 1]);
    // The lock is free again, and the public function sends: without a key nobody is asked about the post.
    let sent = run_job_dms(cx.clone(), false, Some(now)).await.unwrap();
    assert_eq!((sent.sent, sent.failed, sent.stopped), (1, 0, None));

    admin
        .execute("ALTER TABLE kv_store RENAME TO kv_store_away")
        .await
        .unwrap();
    let mode = read_mode(&cx.db).await;
    let blind = run(&cx, false, now, &none, RUN_LIMIT).await;
    admin
        .execute("ALTER TABLE kv_store_away RENAME TO kv_store")
        .await
        .unwrap();
    assert_eq!(mode, JobDmsMode::Shadow);
    let blind = blind.unwrap();
    assert_eq!(
        (blind.read, blind.failed, blind.stopped),
        (0, 1, Some(Stopped::LockError))
    );

    // Nothing more is read or sent once the service stops.
    admin
        .execute(r#"UPDATE "ExternalJobPost" SET status = 'new'; DELETE FROM "TeacherJobDm"; DELETE FROM "TeacherJobDmDay""#)
        .await
        .unwrap();
    cx.db.stop_jobs();
    let stopped = run(&cx, false, now, &none, RUN_LIMIT).await.unwrap();
    assert_eq!(
        (stopped.ready, stopped.sent, stopped.stopped),
        (0, 0, Some(Stopped::Deadline))
    );
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM kv_store WHERE key = 'job-dms:run'")
        .fetch_one(admin)
        .await
        .unwrap();
    assert_eq!(left, 0);
}
