//! Teachers and schools, on real tables, with the service's own login and exactly the rights of `scripts/db-gate/grants.toml`, through the whole
//! server on a real connection. The heart is who may read a teacher's phone and address: only the school the teacher shares them with, only
//! while that stands, never without the line that says so.

mod common;
mod signed_in;

use std::time::{Duration, Instant};

use serde_json::{Value, json};
use signed_in::*;
use sqlx::{AssertSqlSafe, Connection, Executor, PgConnection};
use tokio::{io::AsyncWriteExt, time::timeout};

/// The school, and a second one the teacher also writes with.
const SCHOOL: &str = ALPHA;
const TEACHER: &str = BETA;
const SECOND: &str = OTHER;

const CONTACT: &str = "/api/teachers/contact?conversationId=own-lesson";
const CV: &str = "/api/teachers/cv?conversationId=own-lesson&format=json";
const VIDEO: &str = "/api/teachers/video?conversationId=own-lesson";
const ASKED: &str = "/api/teachers/video-share?conversationId=own-lesson";
const PHONE: &str = "+84900000001";
const MAIL: &str = "teacher@own.example.test";

/// Every row these routes may touch, as text. Of profiles and listings only those of this file: others leave some behind.
const ROWS: &str = r#"
    SELECT 'reveal ' || "listingId" || ' ' || "viewerId" FROM "ContactReveal"
    UNION ALL SELECT 'profile ' || id || ' ' || status || ' ' || ("coverConfirmedAt" IS NOT NULL) FROM "TeacherProfile" WHERE id LIKE 'own-%'
    UNION ALL SELECT 'listing ' || id || ' ' || status || ' ' || ("availabilityConfirmedAt" IS NOT NULL) FROM "Listing" WHERE id LIKE 'own-%' AND "listingType" = 'teacher'
    UNION ALL SELECT 'private ' || "teacherProfileId" || ' ' || md5(p::text) FROM "TeacherPrivate" p
    UNION ALL SELECT 'share ' || "conversationId" || ' ' || md5(s::text) FROM "TeacherContactShare" s
    UNION ALL SELECT 'draft ' || "profileId" || ' ' || step || ' ' || rev || ' ' || (data->>'bio') FROM "TeacherDraft" WHERE data ? 'bio'
    UNION ALL SELECT 'jobs ' || "profileId" || ' ' || "optIn" || ' ' || coalesce("noticeVersion", '-') FROM "TeacherJobDmConsent"
    UNION ALL SELECT 'vote ' || "schoolId" || ' ' || "profileId" || ' ' || value FROM "SchoolVote"
    UNION ALL SELECT 'helpful ' || "reviewId" || ' ' || "profileId" || ' ' || value FROM "SchoolReviewVote"
    UNION ALL SELECT 'suggested ' || "profileId" || ' ' || name || ' ' || status FROM "SchoolSuggestion"
    UNION ALL SELECT 'told ' || "schoolId" || ' ' || coalesce("reviewId", '-') || ' ' || kind || ' ' || "reporterProfileId" || ' ' || reason FROM "SchoolReport"
    ORDER BY 1"#;

const LIMITS: &str = "DELETE FROM rl_window";

/// The tests of this file share their rows.
static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// A teacher with everything a school could want, one chat with each school, nothing shared; and a school with two reviews.
async fn seeded() -> Test {
    // The rows of a run that stopped halfway go with their people and the shop.
    run([r#"DELETE FROM "School" WHERE id LIKE 'own-%'"#.to_owned()]).await;
    let mut test = Test::new(ROWS).await;
    for sql in [
        LIMITS.to_owned(),
        format!(r#"UPDATE "Profile" SET "accountType" = 'individual', "enforcementState" = 'good_standing' WHERE id IN ('{SCHOOL}', '{TEACHER}', '{SECOND}')"#),
        r#"INSERT INTO "Listing" (id, title, description, price, images, location, city, "categoryId", "sellerId", "listingType", status, verified, "updatedAt")
           VALUES ('own-lessons', 'T', 'd', 0, '[]', 'x', 'x', (SELECT id FROM "Category" WHERE slug = 'electronics'), 'own-betamark', 'teacher', 'active', true, now())"#.to_owned(),
        format!(r#"INSERT INTO "TeacherProfile" (id, "profileId", "listingId", status, "fullName", headline, nationality, "currentCity", "consentPublicAt", "coverOpen",
                     "coverRateVnd", "coverConsentVersion", "coverSlots", "coverAreas", "coverConsentAt", "videoOnRequest", "updatedAt") VALUES ('own-tp', '{TEACHER}', 'own-lessons', 'live', 'F', 'H', 'GB', 'x', now(), true, 200000, 'v', '{{mon_am}}', '{{q1}}', now(), true, now())"#),
        format!(r#"INSERT INTO "TeacherPrivate" ("teacherProfileId", phone, email, "cvPath", "cvFileName", "videoPath", "updatedAt")
                   VALUES ('own-tp', '{PHONE}', '{MAIL}', 'own-tp/cv.pdf', 'My CV.pdf', 'own-tp/me.mp4', now())"#),
        format!(r#"INSERT INTO "Conversation" (id, "listingId", "buyerProfileId", "sellerId", "sellerProfileId") VALUES
                     ('own-lesson', 'own-lessons', '{SCHOOL}', 'own-betamark', '{TEACHER}'), ('own-lesson-2', 'own-lessons', '{SECOND}', 'own-betamark', '{TEACHER}')"#),
        r#"INSERT INTO "School" (id, slug, name, kind, status, website, "updatedAt") VALUES
             ('own-school-1', 'own-school-1', 'Own School', 'international_school', 'active', 'https://own-school.example', now()),
             ('own-school-2', 'own-school-2', 'Gone School', 'international_school', 'hidden', NULL, now())"#.to_owned(),
        r#"INSERT INTO "SchoolAlias" (alias, "schoolId") VALUES ('own school', 'own-school-1')"#.to_owned(),
        format!(r#"INSERT INTO "SchoolReview" (id, "schoolId", "profileId", "current", tenure, role, employment, pros, cons, status, "updatedAt") VALUES
                     ('own-review-1', 'own-school-1', '{TEACHER}', true, 'lt1', 'teacher', 'full_time', 'the first twenty letters', 'the first twenty letters', 'published', now()),
                     ('own-review-2', 'own-school-1', '{SCHOOL}', true, 'lt1', 'teacher', 'full_time', 'waiting twenty letters', 'waiting twenty letters', 'pending', now())"#),
    ] {
        test.sql(&sql).await;
    }
    test
}

async fn share(test: &mut Test, with_phone: bool) {
    test.sql(&format!(
        r#"INSERT INTO "TeacherContactShare" (id, "conversationId", "phoneShared") VALUES ('own-share', 'own-lesson', {with_phone})
           ON CONFLICT ("conversationId") DO UPDATE SET "phoneShared" = {with_phone}, "revokedAt" = NULL"#
    ))
    .await;
}

async fn read(test: &Test, path: &str, token: &str) -> (u16, String) {
    let answer = test.line().await.get(path, By::App(token)).await;
    if answer.status == 200 {
        assert_eq!(answer.header("cache-control"), ["private, no-store"]);
    }
    (answer.status, answer.body)
}

fn refused(status: u16, code: &str) -> (u16, String) {
    (status, json!({ "error": code }).to_string())
}

fn shown(phone: Option<&str>) -> (u16, String) {
    let phone = phone.map_or("null".to_owned(), |phone| format!("\"{phone}\""));
    (
        200,
        format!(r#"{{"phone":{phone},"email":"{MAIL}","hasCv":true}}"#),
    )
}

/// The three that a share opens, and that nobody else gets.
const PRIVATE: [&str; 2] = [CONTACT, CV];

#[tokio::test(flavor = "multi_thread")]
async fn a_teachers_contact_is_for_the_school_they_share_it_with() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    let (school, second, teacher) = (
        test.stand.sign_in(SCHOOL),
        test.stand.sign_in(SECOND),
        test.stand.sign_in(TEACHER),
    );
    // Not shared yet.
    for path in PRIVATE {
        assert_eq!(
            read(&test, path, &school).await,
            refused(403, "share_required"),
            "{path}"
        );
        let guest = test.line().await.get(path, By::Nobody).await;
        assert_eq!(
            (guest.status, guest.body),
            refused(401, "auth_required"),
            "{path}"
        );
    }
    assert!(test.rows_of("reveal").await.is_empty());

    share(&mut test, false).await;
    // ⛔ The other school, the teacher, and a thread that is not there: all the same answer.
    for (who, path) in [
        (&second, CONTACT),
        (&second, CV),
        (&teacher, CONTACT),
        (&teacher, CV),
        (&school, "/api/teachers/contact?conversationId=own-lesson-2"),
        (
            &school,
            "/api/teachers/contact?conversationId=own-alphamark-buys",
        ),
        (&school, "/api/teachers/contact?conversationId=nope"),
        (
            &school,
            "/api/teachers/contact?conversationId=own-lesson%00",
        ),
        (&school, "/api/teachers/contact"),
    ] {
        assert_eq!(
            read(&test, path, who).await,
            refused(404, "not_found"),
            "{path}"
        );
    }
    assert!(test.rows_of("reveal").await.is_empty());
    assert!(test.stand.known.signed.lock().expect("lock").is_empty());

    // Shared without the phone, then with it; one line however often it is read.
    assert_eq!(read(&test, CONTACT, &school).await, shown(None));
    share(&mut test, true).await;
    for _ in 0..3 {
        assert_eq!(read(&test, CONTACT, &school).await, shown(Some(PHONE)));
    }
    let line = format!("reveal own-lessons {SCHOOL}");
    assert_eq!(test.rows_of("reveal").await, [line.clone()]);
    test.sql(r#"DELETE FROM "ContactReveal""#).await;
    let head = test.ask("GET", CONTACT, By::Browser(&school), "", "").await;
    assert_eq!((head.status, head.body), shown(Some(PHONE)));
    assert_eq!(test.rows_of("reveal").await, [line]);
    let (status, link) = read(&test, CV, &school).await;
    assert_eq!(status, 200, "{link}");
    assert!(link.contains("/teacher-cvs/own-tp/cv.pdf?token="), "{link}");
    // As a page opens it.
    let page = "/api/teachers/cv?conversationId=own-lesson";
    let moved = test.line().await.get(page, By::Browser(&school)).await;
    assert_eq!(moved.status, 302);
    assert!(moved.header("location")[0].contains("/teacher-cvs/own-tp/cv.pdf?token="));

    who_is_refused(&mut test, &school).await;
    when_the_session_has_ended(&mut test, &school).await;
}

/// Each reason to refuse, one after the other, on a share that stands; none leaves a line.
async fn who_is_refused(test: &mut Test, school: &str) {
    let seat = eno_base::review_seat_accounts::STORE_REVIEW_SEAT_EMAILS[0];
    let mail = email(SCHOOL);
    let on = |table: &str, set: &str, id: &str| {
        format!(r#"UPDATE "{table}" SET {set}, "updatedAt" = now() WHERE id = '{id}'"#)
    };
    let block = |a: &str, b: &str| {
        (
            format!(
                r#"INSERT INTO "ForumUserBlock" ("blockerProfileId", "blockedProfileId") VALUES ('{a}', '{b}')"#
            ),
            format!(r#"DELETE FROM "ForumUserBlock" WHERE "blockerProfileId" = '{a}'"#),
        )
    };
    let by_teacher = block(TEACHER, SCHOOL);
    let by_school = block(SCHOOL, TEACHER);
    let cases = [
        (
            r#"UPDATE "TeacherContactShare" SET "revokedAt" = now()"#.to_owned(),
            r#"UPDATE "TeacherContactShare" SET "revokedAt" = NULL"#.to_owned(),
            "share_required",
        ),
        (
            on("TeacherProfile", "status = 'hidden'", "own-tp"),
            on("TeacherProfile", "status = 'live'", "own-tp"),
            "share_required",
        ),
        (
            on("Listing", "status = 'sold'", "own-lessons"),
            on("Listing", "status = 'active'", "own-lessons"),
            "share_required",
        ),
        (
            on("Listing", "verified = false", "own-lessons"),
            on("Listing", "verified = true", "own-lessons"),
            "share_required",
        ),
        (
            on("Profile", r#""enforcementState" = 'suspended'"#, SCHOOL),
            on("Profile", r#""enforcementState" = 'good_standing'"#, SCHOOL),
            "account_suspended",
        ),
        (
            on("Profile", &format!("email = '{seat}'"), SCHOOL),
            on("Profile", &format!("email = '{mail}'"), SCHOOL),
            "forbidden",
        ),
        (by_teacher.0, by_teacher.1, "blocked"),
        (by_school.0, by_school.1, "blocked"),
    ];
    test.sql(r#"DELETE FROM "ContactReveal""#).await;
    test.stand.known.signed.lock().expect("lock").clear();
    for (change, back, code) in cases {
        test.sql(&change).await;
        test.sql(LIMITS).await;
        for path in PRIVATE {
            assert_eq!(
                read(test, path, school).await,
                refused(403, code),
                "{path}: {change}"
            );
        }
        test.sql(&back).await;
    }
    assert!(test.rows_of("reveal").await.is_empty());
    assert!(test.stand.known.signed.lock().expect("lock").is_empty());
    // All of it undone: the share stands again.
    assert_eq!(read(test, CONTACT, school).await, shown(Some(PHONE)));

    // Sixty an hour, and then nobody is shown anything.
    test.sql(LIMITS).await;
    let mut line = test.line().await;
    for n in 0..60 {
        let answer = line.get(CONTACT, By::App(school)).await;
        assert_eq!(answer.status, 200, "{n}");
    }
    let more = line.get(CONTACT, By::App(school)).await;
    assert_eq!(more.status, 429, "{}", more.body);
    assert_eq!(more.header("retry-after").len(), 1);
    test.sql(LIMITS).await;
}

/// The auth server still says yes to the token, but the session is over: the functions show nothing.
async fn when_the_session_has_ended(test: &mut Test, school: &str) {
    test.sql(r#"DELETE FROM "ContactReveal""#).await;
    test.sql(&format!(
        "DELETE FROM auth.sessions WHERE user_id = '{SCHOOL}'"
    ))
    .await;
    for path in [CONTACT, CV, VIDEO, ASKED, "/api/teachers/me/draft"] {
        let (status, body) = read(test, path, school).await;
        assert!(status == 401 || status == 404, "{path}: {status} {body}");
        assert!(!body.contains(MAIL) && !body.contains(PHONE), "{body}");
    }
    assert!(test.rows_of("reveal").await.is_empty());
}

async fn as_the_service() -> PgConnection {
    let url = common::url("eno_rust");
    PgConnection::connect(&url).await.expect("connect")
}

/// What the login may do by itself, whatever the service around it does.
#[tokio::test(flavor = "multi_thread")]
async fn the_login_reaches_a_teachers_details_through_the_share_alone() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    share(&mut test, true).await;
    let mut db = as_the_service().await;
    let session = |who: &str| session_id(who, 1);
    let asked = |who: &str, session: &str, thread: &str| {
        format!(
            "SELECT count(*) FROM public.teacher_contact('{who}', '{session}', '{thread}', 'c{}')",
            "a".repeat(24)
        )
    };
    let count = async |db: &mut PgConnection, sql: String| -> i64 {
        let n = sqlx::query_scalar(AssertSqlSafe(sql.clone()));
        n.fetch_one(db)
            .await
            .unwrap_or_else(|error| panic!("{error}: {sql}"))
    };
    for (who, with, thread) in [
        // Somebody else's session, and none of these is a party.
        (SCHOOL, session(SECOND), "own-lesson"),
        (SCHOOL, SCHOOL.to_owned(), "own-lesson"),
        (SECOND, session(SECOND), "own-lesson"),
        (TEACHER, session(TEACHER), "own-lesson"),
        (SCHOOL, session(SCHOOL), "own-lesson-2"),
    ] {
        assert_eq!(count(&mut db, asked(who, &with, thread)).await, 0, "{who}");
        for f in ["teacher_cv_file", "own_teacher_thread"] {
            let shown = count(
                &mut db,
                format!("SELECT count(*) FROM public.{f}('{who}', '{with}', '{thread}')"),
            )
            .await;
            let own_thread = f == "own_teacher_thread" && who == TEACHER;
            assert_eq!(shown, i64::from(own_thread), "{f} {who}");
        }
    }
    // Changed between the look of the service and this statement.
    let block = |a: &str, b: &str| {
        format!(
            r#"INSERT INTO "ForumUserBlock" ("blockerProfileId", "blockedProfileId") VALUES ('{a}', '{b}')"#
        )
    };
    let unblock = format!(
        r#"DELETE FROM "ForumUserBlock" WHERE '{TEACHER}' IN ("blockerProfileId", "blockedProfileId")"#
    );
    let state = |state: &str| {
        format!(r#"UPDATE "Profile" SET "enforcementState" = '{state}' WHERE id = '{SCHOOL}'"#)
    };
    for (change, back) in [
        (block(SCHOOL, TEACHER), unblock.clone()),
        (block(TEACHER, SCHOOL), unblock),
        (state("suspended"), state("good_standing")),
        (
            r#"UPDATE "TeacherProfile" SET status = 'hidden'"#.to_owned(),
            r#"UPDATE "TeacherProfile" SET status = 'live'"#.to_owned(),
        ),
        (
            r#"UPDATE "TeacherContactShare" SET "revokedAt" = now()"#.to_owned(),
            r#"UPDATE "TeacherContactShare" SET "revokedAt" = NULL"#.to_owned(),
        ),
    ] {
        test.sql(&change).await;
        let shown = count(&mut db, asked(SCHOOL, &session(SCHOOL), "own-lesson")).await;
        assert_eq!(shown, 0, "{change}");
        test.sql(&back).await;
    }
    assert!(test.rows_of("reveal").await.is_empty());
    let shown = count(&mut db, asked(SCHOOL, &session(SCHOOL), "own-lesson")).await;
    assert_eq!((shown, test.rows_of("reveal").await.len()), (1, 1));
    // ⛔ The name of the video's file: not for the teacher's own look at the thread, nor for a school it was not sent to.
    let path = |who: &str| {
        format!(
            r#"SELECT count("videoPath") FROM public.own_teacher_thread('{who}', '{}', 'own-lesson')"#,
            session(who)
        )
    };
    for (sql, for_school) in [
        ("SELECT 1", 0),
        (
            r#"INSERT INTO "TeacherVideoShare" (id, "conversationId", "requestedAt") VALUES ('own-v', 'own-lesson', now())"#,
            0,
        ),
        (r#"UPDATE "TeacherVideoShare" SET "sharedAt" = now()"#, 1),
        (
            r#"UPDATE "Profile" SET "enforcementState" = 'suspended' WHERE id = '00000000-0000-4000-8000-0000000000b1'"#,
            0,
        ),
        (
            r#"UPDATE "Profile" SET "enforcementState" = 'good_standing' WHERE id = '00000000-0000-4000-8000-0000000000b1'"#,
            1,
        ),
        (r#"UPDATE "TeacherProfile" SET "videoOnRequest" = false"#, 0),
        (r#"UPDATE "TeacherProfile" SET "videoOnRequest" = true"#, 1),
        (r#"UPDATE "TeacherVideoShare" SET "revokedAt" = now()"#, 0),
    ] {
        test.sql(sql).await;
        assert_eq!(count(&mut db, path(SCHOOL)).await, for_school, "{sql}");
        assert_eq!(count(&mut db, path(TEACHER)).await, 0, "{sql}");
    }
    test.sql(&format!(
        r#"INSERT INTO "SchoolVote" ("schoolId", "profileId", value, "updatedAt") VALUES ('own-school-1', '{TEACHER}', 1, now());
           INSERT INTO "SchoolReviewVote" ("reviewId", "profileId", value, "updatedAt") VALUES ('own-review-1', '{TEACHER}', 1, now())"#
    ))
    .await;
    closed_doors(&mut db).await;
}

/// Tables and helpers that are behind the functions.
async fn closed_doors(db: &mut PgConnection) {
    let me = format!("'{SCHOOL}', '{}'", session_id(SCHOOL, 1));
    let mut closed: Vec<String> = [
        "TeacherPrivate",
        "TeacherProfile",
        "TeacherContactShare",
        "TeacherVideoShare",
        "TeacherDraft",
        "TeacherZaloReveal",
        "TeacherJobDmConsent",
        "ContactReveal",
        "SchoolReview",
        "SchoolVote",
        "SchoolReviewVote",
        "SchoolReport",
        "SchoolSuggestion",
        "SchoolEmployment",
    ]
    .iter()
    .map(|table| format!(r#"SELECT 1 FROM "{table}" LIMIT 1"#))
    .collect();
    closed.extend([
        format!("SELECT public.is_own_session({me})"),
        format!("SELECT public.want_own_session({me})"),
        format!("SELECT * FROM public.teacher_shared_with({me}, 'own-lesson')"),
        format!("SELECT public.counts_for_school('{SCHOOL}', NULL)"),
        format!("SELECT public.may_be_shown('{SCHOOL}', '{TEACHER}')"),
        format!(r#"INSERT INTO "ContactReveal" (id, "listingId", "viewerId") VALUES ('x', 'own-lessons', '{SCHOOL}')"#),
        r#"UPDATE "Listing" SET "availabilityConfirmedAt" = now()"#.to_owned(),
        r#"SELECT 1 FROM auth.sessions"#.to_owned(),
    ]);
    for sql in closed {
        let error = db.execute(AssertSqlSafe(sql.clone())).await.err();
        let error = error.unwrap_or_else(|| panic!("open: {sql}"));
        let code = error
            .as_database_error()
            .and_then(|e| e.code().map(|c| c.into_owned()));
        assert_eq!(code.as_deref(), Some("42501"), "{sql}: {error}");
    }
    // Who wrote a review and who voted how: with a session of that person only.
    let teacher = |session: &str| format!("'{TEACHER}', '{session}'");
    for (session, seen) in [
        (session_id(TEACHER, 1), true),
        (session_id(SCHOOL, 1), false),
    ] {
        let who = teacher(&session);
        for sql in [
            format!("SELECT count(*) FROM public.school_review_for({who}, 'own-review-1')"),
            format!("SELECT count(*) FROM public.own_school_votes({who}, '{{own-school-1}}')"),
            format!("SELECT count(*) FROM public.own_review_votes({who}, '{{own-review-1}}')"),
            format!("SELECT count(*) FROM public.own_school_review({who}, 'own-school-1')"),
            format!("SELECT count(*) FROM public.own_school_standing({who})"),
        ] {
            let count: i64 = sqlx::query_scalar(AssertSqlSafe(sql.clone()))
                .fetch_one(&mut *db)
                .await
                .unwrap_or_else(|error| panic!("{error}: {sql}"));
            assert_eq!(count == 1, seen, "{sql}");
        }
    }
    // A write for somebody whose session it is not, and one with values the service never sends.
    let other = format!("'{SCHOOL}', '{}'", session_id(SECOND, 1));
    let id = format!("c{}", "b".repeat(24));
    for (sql, code) in [
        (
            format!("SELECT * FROM public.own_check_in_yes({other})"),
            "42501",
        ),
        (
            format!("SELECT * FROM public.own_draft_save({other}, '{{}}', 'plans', 0, NULL)"),
            "42501",
        ),
        (
            format!("SELECT public.own_draft_drop({other}, 1, NULL)"),
            "42501",
        ),
        (
            format!("SELECT public.own_job_messages_set({other}, true, '2026-10-20')"),
            "42501",
        ),
        (
            format!("SELECT public.own_school_vote_set({other}, 'own-school-1', 1)"),
            "42501",
        ),
        (
            format!("SELECT public.own_review_vote_set({other}, 'own-review-1', 1)"),
            "42501",
        ),
        (
            format!(
                "SELECT * FROM public.own_school_suggest({other}, '{id}', 'ab', 'k', NULL, '{{}}', '', 'k', NULL)"
            ),
            "42501",
        ),
        (
            format!(
                "SELECT public.own_school_report({other}, '{id}', false, 'own-school-1', NULL, 'reply', 'x', 'x')"
            ),
            "42501",
        ),
        (
            format!("SELECT * FROM public.teacher_contact({me}, 'own-lesson', 'x')"),
            "22023",
        ),
        (
            format!("SELECT * FROM public.own_draft_save({me}, '[]', 'plans', 0, NULL)"),
            "22023",
        ),
        (
            format!("SELECT * FROM public.own_draft_save({me}, '{{}}', 'nowhere', 0, NULL)"),
            "22023",
        ),
        (
            format!("SELECT public.own_job_messages_set({me}, true, 'no notice')"),
            "22023",
        ),
        (
            format!("SELECT public.own_job_messages_set({me}, NULL, '2026-10-20')"),
            "22023",
        ),
        (
            format!("SELECT public.own_school_vote_set({me}, 'own-school-1', 5)"),
            "22023",
        ),
        (
            format!("SELECT public.own_review_vote_set({me}, 'own-review-1', NULL)"),
            "22023",
        ),
        (
            format!(
                "SELECT * FROM public.own_school_suggest({me}, '{id}', 'ab', 'k', NULL, '{{}}', '{}', 'k', NULL)",
                "x".repeat(501)
            ),
            "22023",
        ),
        (
            format!(
                "SELECT public.own_school_report({me}, '{id}', false, 'own-school-1', NULL, 'reply', '{}', 'x')",
                "x".repeat(3001)
            ),
            "22023",
        ),
    ] {
        let error = db.execute(AssertSqlSafe(sql.clone())).await.err();
        let error = error.unwrap_or_else(|| panic!("open: {sql}"));
        let got = error
            .as_database_error()
            .and_then(|e| e.code().map(|c| c.into_owned()));
        assert_eq!(got.as_deref(), Some(code), "{sql}: {error}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_video_is_seen_by_the_school_it_was_sent_to() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    let (school, second, teacher) = (
        test.stand.sign_in(SCHOOL),
        test.stand.sign_in(SECOND),
        test.stand.sign_in(TEACHER),
    );
    let standing = |shared: bool, requested: bool| {
        json!({ "available": true, "shareOn": shared, "shared": shared, "requested": requested, "askAgain": false }).to_string()
    };
    for who in [&school, &teacher] {
        let (status, body) = read(&test, ASKED, who).await;
        assert_eq!((status, body), (200, standing(false, false)));
    }
    assert_eq!(read(&test, ASKED, &second).await, refused(404, "not_found"));
    assert_eq!(
        read(&test, VIDEO, &school).await,
        refused(403, "share_required")
    );
    test.sql(r#"INSERT INTO "TeacherVideoShare" (id, "conversationId", "requestedAt", "sharedAt") VALUES ('own-v', 'own-lesson', now(), now())"#)
        .await;
    assert_eq!(
        read(&test, ASKED, &school).await,
        (200, standing(true, true))
    );
    let (status, link) = read(&test, VIDEO, &school).await;
    assert_eq!(status, 200, "{link}");
    assert!(
        link.contains("/teacher-videos/own-tp/me.mp4?token="),
        "{link}"
    );
    for who in [&second, &teacher] {
        assert_eq!(read(&test, VIDEO, who).await, refused(404, "not_found"));
    }
    // The own video, whatever is shared.
    let own = "/api/teachers/me/video";
    let (status, link) = read(&test, own, &teacher).await;
    assert_eq!(status, 200, "{link}");
    assert!(
        link.contains("/teacher-videos/own-tp/me.mp4?token="),
        "{link}"
    );
    assert_eq!(
        read(&test, own, &school).await,
        refused(404, "video_missing")
    );
    // A block tells the school nothing; the teacher still sees the own share.
    test.sql(&format!(r#"INSERT INTO "ForumUserBlock" ("blockerProfileId", "blockedProfileId") VALUES ('{TEACHER}', '{SCHOOL}')"#))
        .await;
    for path in [VIDEO, ASKED] {
        assert_eq!(read(&test, path, &school).await, refused(403, "blocked"));
    }
    assert_eq!(
        read(&test, ASKED, &teacher).await,
        (200, standing(true, true))
    );
}

fn json_of(answer: &(u16, String)) -> Value {
    assert_eq!(answer.0, 200, "{}", answer.1);
    serde_json::from_str(&answer.1).expect("json")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_teacher_keeps_the_own_profile() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    let (school, teacher) = (test.stand.sign_in(SCHOOL), test.stand.sign_in(TEACHER));
    let check_in = "/api/teachers/me/check-in";
    let view = json_of(&read(&test, check_in, &teacher).await);
    assert_eq!(
        (&view["live"], &view["confirmedAt"]),
        (&json!(true), &Value::Null)
    );
    assert_eq!(
        json_of(&read(&test, check_in, &school).await)["teacher"],
        false
    );
    let yes = test.post(check_in, &school, json!({})).await;
    assert_eq!(
        (yes.status, yes.body),
        refused(404, "teacher_profile_missing")
    );
    let yes = test.post(check_in, &teacher, json!({})).await;
    let said: Value = serde_json::from_str(&yes.body).expect("json");
    assert_eq!((yes.status, &said["cover"]), (200, &json!(true)));
    let view = json_of(&read(&test, check_in, &teacher).await);
    assert_eq!(view["confirmedAt"], said["confirmedAt"]);
    assert_eq!(
        test.rows_of("listing").await,
        ["listing own-lessons active true"]
    );
    assert_eq!(test.rows_of("profile").await, ["profile own-tp live true"]);
    test.sql(r#"UPDATE "TeacherProfile" SET status = 'hidden'"#)
        .await;
    let yes = test.post(check_in, &teacher, json!({})).await;
    assert_eq!(
        (yes.status, yes.body),
        refused(409, "teacher_profile_not_live")
    );

    job_messages(&mut test, &school, &teacher).await;
    let zalo = json_of(&read(&test, "/api/teachers/me/cover-zalo", &teacher).await);
    assert_eq!(
        (&zalo["on"], &zalo["seenByTotal"]),
        (&json!(false), &json!(0))
    );
    assert_eq!(
        read(&test, "/api/teachers/me/cover-zalo", &school).await,
        refused(404, "teacher_profile_missing")
    );
    a_draft(&mut test, &school, &teacher).await;
}

/// eno switched the job messages of most teachers on itself. Such a row is on, goes off, and on again under the teacher's own word.
async fn on_by_default(test: &mut Test, teacher: &str) {
    let path = "/api/teachers/me/job-dms";
    let by_eno = eno_base::teachers_job_dms_constants::JOB_DM_DEFAULT_ON;
    let notice = eno_base::teachers_job_dms_constants::JOB_DM_NOTICE_VERSION;
    let state = |on: bool, notice: &str| json!({ "on": on, "noticeVersion": notice, "current": on, "teacher": true, "paused": false });
    let kept = r#"SELECT concat_ws(' ', "optIn", "noticeVersion", "optInAt" = '2026-10-21', "withdrawnAt" IS NOT NULL) FROM "TeacherJobDmConsent""#;
    let by_eno_row = format!(
        r#"DELETE FROM "TeacherJobDmConsent"; INSERT INTO "TeacherJobDmConsent" ("profileId", "optIn", "optInAt", "noticeVersion", "updatedAt")
           VALUES ('{TEACHER}', true, '2026-10-21', '{by_eno}', '2026-10-21')"#
    );
    // Off and on again; and on without an off, which is the teacher's own word too.
    let (off, on) = (
        json!({ "on": false }),
        json!({ "on": true, "notice": notice }),
    );
    let gone_off = (off, state(false, by_eno), format!("f {by_eno} t t"));
    let back_on = (on.clone(), state(true, notice), format!("t {notice} f t"));
    let at_once = (on, state(true, notice), format!("t {notice} f f"));
    for steps in [vec![gone_off, back_on], vec![at_once]] {
        test.sql(&by_eno_row).await;
        assert_eq!(
            json_of(&read(test, path, teacher).await),
            state(true, by_eno)
        );
        for (said, shown, row) in steps {
            let answer = test.post(path, teacher, said).await;
            assert_eq!(answer.status, 200, "{}", answer.body);
            assert_eq!(serde_json::from_str::<Value>(&answer.body).unwrap(), shown);
            assert_eq!(json_of(&read(test, path, teacher).await), shown);
            let now: String = sqlx::query_scalar(kept)
                .fetch_one(&mut test.owner)
                .await
                .unwrap();
            assert_eq!(now, row);
        }
    }
    test.sql(r#"DELETE FROM "TeacherJobDmConsent""#).await;
}

async fn job_messages(test: &mut Test, school: &str, teacher: &str) {
    let path = "/api/teachers/me/job-dms";
    on_by_default(test, teacher).await;
    let notice = eno_base::teachers_job_dms_constants::JOB_DM_NOTICE_VERSION;
    assert_eq!(json_of(&read(test, path, school).await)["teacher"], false);
    let on = json!({ "on": true, "notice": notice });
    assert_eq!(test.post(path, school, on.clone()).await.status, 404);
    let old = json!({ "on": true, "notice": "2020-01-01" });
    assert_eq!(test.post(path, teacher, old).await.status, 409);
    assert!(test.rows_of("jobs").await.is_empty());
    let answer = test.post(path, teacher, on).await;
    let state: Value = serde_json::from_str(&answer.body).expect("json");
    assert_eq!(
        (&state["on"], &state["current"]),
        (&json!(true), &json!(true))
    );
    assert_eq!(
        test.rows_of("jobs").await,
        [format!("jobs {TEACHER} true {notice}")]
    );
    // Off goes through for everybody, and is kept.
    for (who, token) in [(TEACHER, teacher), (SCHOOL, school)] {
        assert_eq!(
            test.post(path, token, json!({ "on": false })).await.status,
            200
        );
        let row = format!("jobs {who} false");
        let rows = test.rows_of("jobs").await;
        assert!(rows.iter().any(|kept| kept.starts_with(&row)), "{rows:?}");
    }
}

async fn a_draft(test: &mut Test, school: &str, teacher: &str) {
    let path = "/api/teachers/me/draft";
    test.sql(r#"DELETE FROM "TeacherDraft""#).await;
    assert_eq!(
        json_of(&read(test, path, school).await)["draft"],
        Value::Null
    );
    let put = async |test: &Test, token: &str, body: Value| {
        let body = body.to_string();
        test.ask("PUT", path, By::App(token), "", &body).await
    };
    let first = json!({ "t": { "bio": "mine" }, "step": "about", "rev": 0 });
    // Somebody with a profile has no draft.
    let refusal = put(test, teacher, first.clone()).await;
    assert_eq!(
        (refusal.status, refusal.body),
        refused(409, "teacher_exists")
    );
    let saved = put(test, school, first.clone()).await;
    assert_eq!(saved.status, 200, "{}", saved.body);
    let saved: Value = serde_json::from_str(&saved.body).expect("json");
    let second =
        json!({ "t": { "bio": "changed" }, "step": "about", "rev": 1, "gen": saved["gen"] });
    assert_eq!(put(test, school, second.clone()).await.status, 200);
    for (body, code) in [(first, "draft_stale"), (second, "draft_stale")] {
        let stale = put(test, school, body).await;
        assert_eq!((stale.status, stale.body), refused(409, code));
    }
    assert_eq!(
        test.rows_of("draft").await,
        [format!("draft {SCHOOL} about 2 changed")]
    );
    let shown = json_of(&read(test, path, school).await);
    assert_eq!(shown["draft"]["t"]["bio"], "changed");
    assert_eq!(
        json_of(&read(test, path, teacher).await)["draft"],
        Value::Null
    );
    // Longer than the body of another route may be, and still a draft.
    let third =
        json!({ "t": { "bio": "changed" }, "step": "about", "rev": 2, "gen": saved["gen"] });
    let padded = format!("{third}{}", " ".repeat(70_000));
    let kept = test.ask("PUT", path, By::App(school), "", &padded).await;
    assert_eq!(kept.status, 200, "{}", kept.body);
    // More than a body may have.
    let long = json!({ "t": { "bio": "x".repeat(140_000) }, "rev": 0 });
    assert_eq!(put(test, school, long).await.status, 413);
    let old = format!("{path}?rev=1&gen={}", saved["gen"].as_str().expect("gen"));
    let newest = old.replace("rev=1", "rev=3");
    assert_eq!(
        test.ask("DELETE", &old, By::App(school), "", "")
            .await
            .status,
        409
    );
    assert_eq!(
        test.ask("DELETE", &newest, By::App(school), "", "")
            .await
            .status,
        200
    );
    assert!(test.rows_of("draft").await.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_school_is_voted_on_and_reported() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    let (school, teacher) = (test.stand.sign_in(SCHOOL), test.stand.sign_in(TEACHER));
    let state =
        "/api/schools/state?ids=own-school-1,own-school-2&reviews=own-review-1,own-review-2";
    let vote = "/api/schools/own-school-1/vote";
    let up = json!({ "value": 1, "confirm": true });
    // Without a teacher profile nobody votes; the refusal writes nothing.
    let refusal = test.post(vote, &school, up.clone()).await;
    assert_eq!(
        (refusal.status, refusal.body),
        refused(403, "teacher_profile_required")
    );
    let refusal = test
        .post("/api/schools/own-school-2/vote", &teacher, up.clone())
        .await;
    assert_eq!(refusal.status, 404);
    let cast = test.post(vote, &teacher, up).await;
    assert_eq!(cast.status, 200, "{}", cast.body);
    assert_eq!(
        test.rows_of("vote").await,
        [format!("vote own-school-1 {TEACHER} 1")]
    );
    // The writer of a review does not vote on it, nor does anybody on one that waits.
    let helpful = |id: &str| format!("/api/schools/reviews/{id}/vote");
    for (id, status) in [("own-review-1", 403), ("own-review-2", 404), ("nope", 404)] {
        let answer = test
            .post(&helpful(id), &teacher, json!({ "value": 1 }))
            .await;
        assert_eq!(answer.status, status, "{id}");
    }
    assert!(test.rows_of("helpful").await.is_empty());

    let guest = test.line().await.get(state, By::Nobody).await;
    let guest: Value = serde_json::from_str(&guest.body).expect("json");
    assert_eq!(
        guest,
        json!({ "counts": { "own-school-1": { "up": 1, "down": 0 }, "own-school-2": { "up": 0, "down": 0 } }, "mine": {}, "verified": null,
            "myReviews": {}, "reviewCounts": { "own-review-1": { "up": 0, "down": 0 } }, "signedIn": false })
    );
    let mine = json_of(&read(&test, state, &teacher).await);
    assert_eq!(mine["mine"], json!({ "own-school-1": 1 }));
    // A vote of an account that is held is no longer counted, and comes back with it.
    test.sql(&format!(
        r#"UPDATE "Profile" SET "enforcementState" = 'suspended' WHERE id = '{TEACHER}'"#
    ))
    .await;
    let held = test.line().await.get(state, By::Nobody).await;
    assert!(held.body.contains(r#""own-school-1":{"up":0,"down":0}"#));
    // Taking it back is never refused.
    let back = test.post(vote, &teacher, json!({ "value": 0 })).await;
    assert_eq!(back.status, 200, "{}", back.body);
    assert!(test.rows_of("vote").await.is_empty());
    words_to_the_moderators(&mut test, &school, &teacher).await;
    a_suggestion(&mut test, &school).await;
}

async fn words_to_the_moderators(test: &mut Test, school: &str, teacher: &str) {
    let report = "/api/schools/reviews/own-review-1/report";
    let why = eno_base::schools_constants::REPORT_REASONS[0];
    let body = json!({ "reason": why });
    assert_eq!(test.post(report, teacher, body.clone()).await.status, 400);
    for duplicate in [false, true] {
        let answer = test.post(report, school, body.clone()).await;
        assert_eq!(answer.status, 200, "{}", answer.body);
        assert_eq!(answer.body.contains("duplicate"), duplicate);
    }
    let waiting = "/api/schools/reviews/own-review-2/report";
    assert_eq!(test.post(waiting, teacher, body).await.status, 404);
    let complaint = json!({ "reason": "reply", "detail": "x".repeat(20), "contactEmail": "a@own.example.test" });
    // A hidden school may complain too; of a school that is not there nobody.
    for (id, status) in [("own-school-2", 200), ("nope", 404)] {
        let path = format!("/api/schools/{id}/complaint");
        assert_eq!(
            test.post(&path, school, complaint.clone()).await.status,
            status,
            "{id}"
        );
    }
    assert_eq!(
        test.rows_of("told").await,
        [
            format!("told own-school-1 own-review-1 review_report {SCHOOL} {why}"),
            format!("told own-school-2 - school_complaint {SCHOOL} reply"),
        ]
    );
    // The own review for its form, and nobody else's.
    let own = "/api/schools/own-school-1/review";
    let mine = json_of(&read(test, own, school).await);
    assert_eq!(
        (&mine["review"]["pros"], &mine["teacher"]),
        (&json!("waiting twenty letters"), &json!(false))
    );
}

async fn a_suggestion(test: &mut Test, school: &str) {
    let path = "/api/schools/suggest";
    let one = |name: &str| json!({ "name": name, "kind": "international_school" });
    for (name, status) in [
        ("Green Valley Academy", 200),
        ("Green Valley Academy", 409),
        ("Blue Valley Academy", 200),
        ("Red Valley Academy", 200),
        ("White Valley Academy", 429),
    ] {
        let answer = test.post(path, school, one(name)).await;
        assert_eq!(answer.status, status, "{name}: {}", answer.body);
    }
    let listed = json!({ "name": "Another Name Academy", "kind": "international_school", "website": "https://own-school.example/x" });
    let answer = test.post(path, school, listed).await;
    assert!(
        answer.body.contains(r#""possible":{"slug":"own-school-1""#),
        "{}",
        answer.body
    );
    // As long as the route takes them, and longer where they are kept.
    test.sql(r#"DELETE FROM "SchoolSuggestion""#).await;
    test.sql(LIMITS).await;
    let site = format!("https://long.example/{}", "ệ".repeat(270));
    let long = format!("Green{}", "&b".repeat(57));
    let longest = json!({ "name": long, "kind": "international_school", "website": site });
    let answer = test.post(path, school, longest).await;
    assert_eq!(answer.status, 200, "{}", answer.body);
    let kept = r#"SELECT length(website) || ' ' || length("nameKey") FROM "SchoolSuggestion""#;
    let kept: String = sqlx::query_scalar(kept)
        .fetch_one(&mut test.owner)
        .await
        .unwrap();
    assert_eq!(kept, "2451 347");
    test.sql(r#"DELETE FROM "SchoolSuggestion""#).await;
    test.sql(LIMITS).await;
    for name in [
        "Green Valley Academy",
        "Blue Valley Academy",
        "Red Valley Academy",
    ] {
        assert_eq!(
            test.post(path, school, one(name)).await.status,
            200,
            "{name}"
        );
    }
    let shown = json_of(&read(test, path, school).await);
    assert_eq!(shown["suggestions"].as_array().map(Vec::len), Some(3));
    assert_eq!(test.rows_of("suggested").await.len(), 3);
}

/// Somebody signed in who owns none of it: every route of a person's own things shows nothing of the others, and no write reaches them.
#[tokio::test(flavor = "multi_thread")]
async fn another_signed_in_person_sees_and_changes_nothing() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    share(&mut test, true).await;
    test.sql(r#"DELETE FROM "TeacherDraft""#).await;
    test.sql(r#"INSERT INTO "TeacherVideoShare" (id, "conversationId", "sharedAt") VALUES ('own-v', 'own-lesson', now())"#)
        .await;
    let (school, teacher, other) = (
        test.stand.sign_in(SCHOOL),
        test.stand.sign_in(TEACHER),
        test.stand.sign_in(SECOND),
    );
    let draft = "/api/teachers/me/draft";
    let first = json!({ "t": { "bio": "mine" }, "step": "about", "rev": 0 }).to_string();
    let saved = test.ask("PUT", draft, By::App(&school), "", &first).await;
    let saved: Value = serde_json::from_str(&saved.body).expect("json");
    let generation = saved["gen"].as_str().expect("gen");
    let vote = json!({ "value": 1, "confirm": true });
    let on = json!({ "on": true, "notice": eno_base::teachers_job_dms_constants::JOB_DM_NOTICE_VERSION });
    let new = json!({ "name": "Green Valley Academy", "kind": "international_school" });
    for (path, who, body) in [
        ("/api/schools/own-school-1/vote", &teacher, vote.clone()),
        ("/api/teachers/me/job-dms", &teacher, on.clone()),
        ("/api/schools/suggest", &school, new),
    ] {
        let answer = test.post(path, who, body).await;
        assert_eq!(answer.status, 200, "{path}: {}", answer.body);
    }
    test.sql(&format!(
        r#"INSERT INTO "SchoolReviewVote" ("reviewId", "profileId", value, "updatedAt") VALUES ('own-review-1', '{SCHOOL}', 1, now())"#
    ))
    .await;
    let before = test.rows().await;
    for kind in [
        "helpful",
        "draft",
        "vote",
        "jobs",
        "suggested",
        "private",
        "share",
    ] {
        assert!(before.iter().any(|row| row.starts_with(kind)), "{kind}");
    }

    let state = "/api/schools/state?ids=own-school-1&reviews=own-review-1";
    let seen = json_of(&read(&test, state, &other).await);
    assert_eq!(seen["signedIn"], true);
    assert_eq!(
        (&seen["mine"], &seen["myReviews"]),
        (&json!({}), &json!({}))
    );
    for (path, name, nothing) in [
        ("/api/schools/suggest", "suggestions", json!([])),
        ("/api/schools/own-school-1/review", "review", Value::Null),
        ("/api/teachers/me/check-in", "teacher", json!(false)),
        ("/api/teachers/me/job-dms", "teacher", json!(false)),
        (draft, "draft", Value::Null),
    ] {
        assert_eq!(
            json_of(&read(&test, path, &other).await)[name],
            nothing,
            "{path}"
        );
    }
    for (path, code) in [
        ("/api/teachers/me/cover-zalo", "teacher_profile_missing"),
        ("/api/teachers/me/video", "video_missing"),
        (CONTACT, "not_found"),
        (ASKED, "not_found"),
        (CV, "not_found"),
        (VIDEO, "not_found"),
    ] {
        assert_eq!(
            read(&test, path, &other).await,
            refused(404, code),
            "{path}"
        );
    }

    // With everything a stranger could have learned: the number and the generation of the draft, the ids of the school and its review.
    let theirs =
        json!({ "t": { "bio": "taken" }, "step": "about", "rev": saved["rev"], "gen": generation });
    let drop = format!("{draft}?rev={}&gen={generation}", saved["rev"]);
    for (method, path, body) in [
        ("PUT", draft, theirs),
        ("DELETE", &*drop, json!({})),
        ("POST", "/api/teachers/me/check-in", json!({})),
        ("POST", "/api/teachers/me/job-dms", on),
        ("POST", "/api/teachers/me/job-dms", json!({ "on": false })),
        ("POST", "/api/schools/own-school-1/vote", vote.clone()),
        (
            "POST",
            "/api/schools/own-school-1/vote",
            json!({ "value": 0 }),
        ),
        ("POST", "/api/schools/reviews/own-review-1/vote", vote),
    ] {
        let body = body.to_string();
        let answer = test.ask(method, path, By::App(&other), "", &body).await;
        // It came as far as the question whose it is.
        let done = [200, 403, 404, 409].contains(&answer.status);
        assert!(done, "{method} {path}: {} {}", answer.status, answer.body);
        let after = test.rows().await;
        for row in &before {
            assert!(after.contains(row), "{method} {path} changed: {row}");
        }
    }
    assert!(test.rows_of("reveal").await.is_empty());
}

/// Each function is needed: without its right a route that uses it fails, and nothing else opens instead.
#[tokio::test(flavor = "multi_thread")]
async fn each_right_is_needed() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    share(&mut test, true).await;
    test.sql(r#"INSERT INTO "TeacherVideoShare" (id, "conversationId", "sharedAt") VALUES ('own-v', 'own-lesson', now())"#)
        .await;
    let (school, teacher) = (test.stand.sign_in(SCHOOL), test.stand.sign_in(TEACHER));
    let state = "/api/schools/state?ids=own-school-1&reviews=own-review-1";
    let reads: [(&str, &str, &str); 14] = [
        ("own_teacher_thread(uuid, uuid, text)", CONTACT, &school),
        ("teacher_contact(uuid, uuid, text, text)", CONTACT, &school),
        ("teacher_cv_file(uuid, uuid, text)", CV, &school),
        (
            "own_video_file(uuid, uuid)",
            "/api/teachers/me/video",
            &teacher,
        ),
        (
            "own_check_in(uuid, uuid)",
            "/api/teachers/me/check-in",
            &teacher,
        ),
        ("own_draft(uuid, uuid)", "/api/teachers/me/draft", &teacher),
        (
            "own_cover_zalo(uuid, uuid)",
            "/api/teachers/me/cover-zalo",
            &teacher,
        ),
        (
            "own_zalo_seen_by(uuid, uuid, bigint)",
            "/api/teachers/me/cover-zalo",
            &teacher,
        ),
        (
            "own_job_messages(uuid, uuid, text[])",
            "/api/teachers/me/job-dms",
            &teacher,
        ),
        ("school_vote_counts(text[])", state, &teacher),
        ("school_review_vote_counts(text[])", state, &teacher),
        ("own_school_votes(uuid, uuid, text[])", state, &teacher),
        (
            "own_school_review(uuid, uuid, text)",
            "/api/schools/own-school-1/review",
            &teacher,
        ),
        (
            "own_school_suggestions(uuid, uuid)",
            "/api/schools/suggest",
            &teacher,
        ),
    ];
    for (function, path, who) in reads {
        assert_eq!(read(&test, path, who).await.0, 200, "{path}");
        test.sql(&format!(
            "REVOKE EXECUTE ON FUNCTION public.{function} FROM eno_rust"
        ))
        .await;
        let without = read(&test, path, who).await;
        test.sql(&format!(
            "GRANT EXECUTE ON FUNCTION public.{function} TO eno_rust"
        ))
        .await;
        assert_eq!(without, refused(500, "internal_error"), "{function}");
    }
}

/// The question of an assistant, with this login: a teacher is never an answer, and one address has one search at a time.
#[tokio::test(flavor = "multi_thread")]
async fn a_question_finds_goods_and_never_a_teacher() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    test.sql(
        r#"UPDATE "Listing" SET "searchText" = 'quokka lamp', title = 'Quokka lamp' WHERE id IN ('own-lessons', 'own-never-shown', 'own-alphamark-mine')"#,
    )
    .await;
    let mut answer = None;
    for time in ["first", "second", "third"] {
        let began = Instant::now();
        let path = "/ask?q=quokka+lamp";
        answer = Some(test.line().await.get(path, By::Nobody).await);
        println!("/ask, the {time}: {} ms", began.elapsed().as_millis());
    }
    let answer = answer.expect("answer");
    assert_eq!(answer.status, 200, "{}", answer.body);
    assert_eq!(answer.header("access-control-allow-origin"), ["*"]);
    assert!(
        answer.body.contains("own-alphamark-mine"),
        "{}",
        answer.body
    );
    // Neither the teacher nor the shop that is not shown.
    for id in ["own-lessons", "own-never-shown"] {
        assert!(!answer.body.contains(id), "{id}: {}", answer.body);
    }
    let none = test.line().await.get("/ask?q=", By::Nobody).await;
    assert_eq!(none.status, 400);
    test.sql(LIMITS).await;
    let long = json!({ "query": { "text": "x".repeat(5000) } }).to_string();
    let long = test.ask("POST", "/ask", By::Nobody, "", &long).await;
    assert_eq!(long.status, 413);
}

/// Different questions, and everybody hangs up: the searches go on in the database, and hold no more than their share of it.
#[tokio::test(flavor = "multi_thread")]
async fn those_who_ask_and_hang_up_leave_room_for_others() {
    let _turn = TURN.lock().await;
    let test = seeded().await;
    let teacher = test.stand.sign_in(TEACHER);
    // No search comes to an end before this is let go.
    let mut owner = common::owner().await;
    let mut held = owner.begin().await.expect("begin");
    held.execute(r#"LOCK TABLE "Listing" IN ACCESS EXCLUSIVE MODE"#)
        .await
        .expect("lock");
    let mut asked = Vec::new();
    for n in 0..40 {
        let mut line = test.line().await;
        let head = format!(
            "GET /ask?q=lamp{n} HTTP/1.1\r\nHost: eno.vn\r\nX-Eno-Edge: edge\r\nCF-Connecting-IP: 198.51.100.{n}\r\n\r\n"
        );
        line.0.write_all(head.as_bytes()).await.expect("ask");
        asked.push(line);
        if asked.len() == 4 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            asked.clear();
        }
    }
    // Neither needs the table that is locked.
    for path in ["/api/teachers/me/draft", "/api/schools/suggest"] {
        let answer = timeout(Duration::from_secs(2), read(&test, path, &teacher)).await;
        assert_eq!(answer.map(|a| a.0), Ok(200), "{path}");
    }
    held.rollback().await.expect("rollback");
}

/// The storage server works as this role: it finds a file of the two private buckets and does nothing else.
#[tokio::test]
async fn the_login_for_private_files_only_reads_the_two_buckets() {
    let mut db = common::owner().await;
    let members = "SELECT array_agg(rolname::text) FROM pg_roles
        WHERE NOT rolsuper AND rolname <> 'eno_rust_private_files' AND pg_has_role(oid, 'eno_rust_private_files', 'MEMBER')";
    let members: Vec<String> = sqlx::query_scalar(members)
        .fetch_one(&mut db)
        .await
        .expect("members");
    assert_eq!(members, ["supabase_storage_admin"]);
    let mut tx = db.begin().await.expect("begin");
    let setup = "INSERT INTO storage.buckets (id, name) SELECT b, b FROM unnest(ARRAY['listings', 'teacher-cvs', 'teacher-videos', 'evidence']) b ON CONFLICT DO NOTHING;
        INSERT INTO storage.objects (id, bucket_id, name) SELECT gen_random_uuid(), b, 'private-test' FROM unnest(ARRAY['listings', 'teacher-cvs', 'teacher-videos', 'evidence']) b;
        CREATE POLICY everybody ON storage.objects USING (true) WITH CHECK (true);
        SET LOCAL ROLE eno_rust_private_files";
    tx.execute(sqlx::raw_sql(setup)).await.expect("setup");
    let seen = "SELECT array_agg(bucket_id ORDER BY bucket_id) FROM storage.objects WHERE name = 'private-test'";
    let seen: Vec<String> = sqlx::query_scalar(seen)
        .fetch_one(&mut *tx)
        .await
        .expect("see");
    assert_eq!(seen, ["teacher-cvs", "teacher-videos"]);
    for sql in [
        "INSERT INTO storage.objects (id, bucket_id, name) VALUES (gen_random_uuid(), 'teacher-cvs', 'new')",
        "UPDATE storage.objects SET name = 'x'",
        "DELETE FROM storage.objects",
    ] {
        let mut one = tx.begin().await.expect("savepoint");
        assert!(one.execute(sql).await.is_err(), "{sql}");
        one.rollback().await.expect("back");
    }
}

/// What the reads cost through the whole server, for whoever reads the log. No time is too long here: the machine is not the server's.
#[tokio::test(flavor = "multi_thread")]
async fn how_long_the_reads_take() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    share(&mut test, true).await;
    let (school, teacher) = (test.stand.sign_in(SCHOOL), test.stand.sign_in(TEACHER));
    let state = "/api/schools/state?ids=own-school-1&reviews=own-review-1";
    for (path, who) in [
        (state, &teacher),
        (CONTACT, &school),
        (CV, &school),
        ("/api/teachers/me/draft", &teacher),
        ("/api/teachers/me/check-in", &teacher),
        ("/ask?q=lamp", &school),
    ] {
        let mut line = test.line().await;
        let mut took = Vec::new();
        for n in 0..200 {
            if n % 20 == 0 {
                test.sql(LIMITS).await;
            }
            let began = Instant::now();
            let answer = line.get(path, By::App(who)).await;
            assert_eq!(answer.status, 200, "{path}: {}", answer.body);
            took.push(began.elapsed().as_micros());
        }
        took.sort_unstable();
        println!("{path}: p50 {} µs, p95 {} µs", took[100], took[190]);
    }
}
