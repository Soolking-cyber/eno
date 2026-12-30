//! Cases, the shops a person's blocks hide, and the own review of a school, on real tables, with the service's own login and exactly the rights
//! of `scripts/db-gate/grants.toml`, through the whole server on a real connection. The heart is that a stranger learns nothing of a case, the
//! reported side never who reported, and that a statement, a withdrawal and its notice are made once.

mod common;
mod signed_in;

use serde_json::{Value, json};
use signed_in::*;
use sqlx::{AssertSqlSafe, Connection, Executor, PgConnection};

/// OTHER reported ALPHA in it, and BETA has nothing to do with it.
const CASE: &str = "/api/disputes/own-alphamark-open";
const SAY: &str = "/api/disputes/own-alphamark-open/messages";
const WITHDRAW: &str = "/api/disputes/own-alphamark-open/withdraw";
const BLOCKS: &str = "/api/blocks?only=ids";
const REVIEW: &str = "/api/schools/own-school/review";
const NOTHING: &str = r#"{"error":"not_found"}"#;

/// Every row these routes may touch, as text.
const ROWS: &str = r#"
    SELECT 'case ' || id || ' ' || status || ' ' || coalesce("resolvedBy", '-') || ' ' || ("resolvedAt" IS NOT NULL) || ' ' || ("sellerRespondedAt" IS NOT NULL)
             || ' ' || ("lastMessageAt" IS NOT NULL) FROM "Report" WHERE id LIKE 'own-%'
    UNION ALL SELECT 'said ' || "reportId" || ' ' || right("senderProfileId"::text, 2) || ' ' || "senderRole" || ' ' || body || ' ' || coalesce(images, '-')
      FROM "DisputeMessage" WHERE "reportId" LIKE 'own-%'
    UNION ALL SELECT 'bell ' || right("recipientId"::text, 2) || ' ' || url || ' ' || title FROM "Notification"
     WHERE type = 'dispute' AND "recipientId"::text LIKE '00000000-0000-4000-8000-0000000000b_'
    UNION ALL SELECT 'file ' || path FROM "StorageTombstone" WHERE path LIKE 'disputes/own-%'
    UNION ALL SELECT 'review ' || right("profileId"::text, 2) || ' ' || status || ' ' || pros || ' ' || coalesce("replyText", '-') || ' ' || coalesce("payVnd"::text, '-')
      FROM "SchoolReview" WHERE "schoolId" LIKE 'own-%'
    UNION ALL SELECT 'helpful ' || right("profileId"::text, 2) || ' ' || value FROM "SchoolReviewVote" WHERE "reviewId" LIKE 'own-%'
    ORDER BY 1"#;

const RESET: [&str; 3] = [
    "DELETE FROM rl_window",
    r#"DELETE FROM "School" WHERE id LIKE 'own-%'"#,
    r#"DELETE FROM "StorageTombstone" WHERE path LIKE 'disputes/own-%'"#,
];

/// The tests of this file share their rows.
static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn seeded() -> Test {
    run(RESET.map(str::to_owned)).await;
    let mut test = Test::new(ROWS).await;
    test.sql(
        r#"UPDATE "Report" SET "evidenceUntil" = now() + interval '1 day', "conversationId" = 'own-alphamark-buys', "listingId" = 'own-alphamark-mine',
             detail = E'filed\n\n[Update 2026-12-26 09:30]\nadded later' WHERE id = 'own-alphamark-open'"#,
    )
    .await;
    test
}

async fn done() {
    run(RESET.map(str::to_owned)).await;
    run(CLEAR.map(str::to_owned)).await;
}

fn said(answer: &Answer) -> (u16, &str) {
    (answer.status, &answer.body)
}

fn json_of(answer: &Answer) -> Value {
    serde_json::from_str(&answer.body).expect("json")
}

async fn get(test: &Test, path: &str, who: &str) -> Answer {
    test.line().await.get(path, By::App(who)).await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_case_is_read_by_its_two_sides_and_never_names_the_reporter() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    let [reporter, reported, stranger] = [OTHER, ALPHA, BETA].map(|who| test.stand.sign_in(who));

    let room = json_of(&get(&test, CASE, &reporter).await);
    assert_eq!(
        [
            &room["role"],
            &room["counterparty"],
            &room["conversationId"],
            &room["listing"]["id"]
        ],
        [
            &json!("reporter"),
            &json!("alphamark name"),
            &json!("own-alphamark-buys"),
            &json!("own-alphamark-mine")
        ]
    );
    assert_eq!(
        room["timeline"][0]["body"],
        "filed\n\n[Update 2026-12-26 09:30]\nadded later"
    );
    let answer = get(&test, CASE, &reported).await;
    let room = json_of(&answer);
    assert_eq!(
        [
            &room["role"],
            &room["counterparty"],
            &room["conversationId"],
            &room["timeline"][0]["body"]
        ],
        [
            &json!("respondent"),
            &Value::Null,
            &Value::Null,
            &json!("filed")
        ]
    );
    let mail = email(OTHER);
    for never in [
        OTHER,
        "Other person",
        "Other shop",
        mail.as_str(),
        "added later",
        "own-alphamark-buys",
    ] {
        assert!(!answer.body.contains(never), "{never}: {}", answer.body);
    }

    // The lists: OTHER has filed four of these, each of the two has two, and nobody sees those of somebody else.
    for (who, role, ids) in [
        (&reporter, "reporter", 4),
        (&reported, "respondent", 2),
        (&stranger, "respondent", 2),
    ] {
        let answer = get(&test, "/api/disputes", who).await;
        let list = json_of(&answer);
        let list = list["cases"].as_array().expect("cases");
        assert_eq!(list.len(), ids);
        assert!(
            list.iter().all(|case| case["role"] == role),
            "{}",
            answer.body
        );
        assert!(role == "reporter" || !answer.body.contains(OTHER));
    }
    let theirs = get(&test, "/api/disputes", &stranger).await;
    assert!(!theirs.body.contains("alphamark"), "{}", theirs.body);

    // ⛔ A stranger, a case that is not there, and a person whose session is over: nothing tells that the id is real.
    let before = test.rows().await;
    let words = json!({ "body": "x" });
    for path in [
        CASE,
        "/api/disputes/own-no-such",
        "/api/disputes/own-alphamark-open%00",
    ] {
        assert_eq!(
            said(&get(&test, path, &stranger).await),
            (404, NOTHING),
            "{path}"
        );
        for write in ["messages", "withdraw"] {
            let answer = test
                .post(&format!("{path}/{write}"), &stranger, words.clone())
                .await;
            assert_eq!(said(&answer), (404, NOTHING), "{path} {write}");
        }
    }
    let ended = test.stand.sign_in(OTHER);
    test.sql(&format!(
        "DELETE FROM auth.sessions WHERE user_id = '{OTHER}'"
    ))
    .await;
    let over = (401, r#"{"error":"auth_required"}"#);
    for path in [CASE, "/api/disputes"] {
        assert_eq!(said(&get(&test, path, &ended).await), over, "{path}");
    }
    for path in [SAY, WITHDRAW] {
        let answer = test.post(path, &ended, words.clone()).await;
        assert_eq!(said(&answer), over, "{path}");
    }
    assert_eq!(test.rows().await, before);
    assert!(test.handed_over().await.is_empty());

    // The shop's owner is the reported side too, when only the shop is named.
    test.sql(r#"UPDATE "Report" SET "targetProfileId" = NULL, "targetSellerId" = 'own-alphamark' WHERE id = 'own-alphamark-open'"#).await;
    assert_eq!(
        json_of(&get(&test, CASE, &reported).await)["role"],
        "respondent"
    );
    done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_side_speaks_once_and_the_other_hears_of_it_once() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    let [reporter, reported] = [OTHER, ALPHA].map(|who| test.stand.sign_in(who));
    let mine = "disputes/own-alphamark-open/1-a.webp";
    test.sql(&format!(
        r#"INSERT INTO "StorageTombstone" (id, bucket, path, reason, "notBefore") VALUES ('own-1', 'evidence', '{mine}', 'x', now()),
             ('own-2', 'evidence', 'disputes/own-alphamark-open/2-b.webp', 'x', now())"#
    ))
    .await;
    // Eight at once, on eight connections.
    let body = json!({ "body": "my side", "images": [mine, "disputes/own-betamark-open/1-a.webp", "https://x.test/a.webp"] });
    let sends = (0..8).map(|_| test.post(SAY, &reported, body.clone()));
    let mut got: Vec<u16> = futures_util::future::join_all(sends)
        .await
        .iter()
        .map(|answer| answer.status)
        .collect();
    got.sort_unstable();
    assert_eq!(got, [201, 409, 409, 409, 409, 409, 409, 409]);
    assert_eq!(
        test.rows_of("said").await,
        [format!(
            r#"said own-alphamark-open b1 respondent my side ["{mine}"]"#
        )]
    );
    assert_eq!(
        test.rows_of("bell").await,
        ["bell b3 /disputes/own-alphamark-open New message in your dispute case"]
    );
    assert_eq!(
        test.rows_of("file").await,
        ["file disputes/own-alphamark-open/2-b.webp"]
    );
    assert_eq!(
        test.rows_of("case own-alphamark-open").await,
        ["case own-alphamark-open open - false true true"]
    );
    let told = test.handed_over().await;
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(
        [&told[0]["to"], &told[0]["push"]["url"]],
        [&json!(OTHER), &json!("/disputes/own-alphamark-open")]
    );

    // A room with a private picture is Next's, for both.
    for who in [&reporter, &reported] {
        let answer = get(&test, CASE, who).await;
        assert_eq!(answer.header("x-accel-redirect"), ["@eno_rs_to_next"]);
        assert!(answer.body.is_empty());
    }
    // The other side, with words alone; then nobody any more.
    assert_eq!(
        test.post(SAY, &reporter, json!({ "body": "and mine" }))
            .await
            .status,
        201
    );
    assert_eq!(test.handed_over().await[0]["to"], ALPHA);
    let answer = test.post(SAY, &reporter, json!({ "body": "again" })).await;
    assert_eq!(said(&answer), (409, r#"{"error":"already_submitted"}"#));

    // The window, and a case that was decided.
    for shut in [
        r#""evidenceUntil" = now() - interval '1 minute'"#,
        "status = 'confirmed'",
    ] {
        test.sql(&format!(
            r#"DELETE FROM "DisputeMessage" WHERE "reportId" = 'own-alphamark-open'"#
        ))
        .await;
        test.sql(&format!(
            r#"UPDATE "Report" SET {shut} WHERE id = 'own-alphamark-open'"#
        ))
        .await;
        let answer = test.post(SAY, &reported, json!({ "body": "late" })).await;
        assert_eq!(
            said(&answer),
            (409, r#"{"error":"window_closed"}"#),
            "{shut}"
        );
        test.sql(r#"UPDATE "Report" SET "evidenceUntil" = now() + interval '1 day' WHERE id = 'own-alphamark-open'"#).await;
    }
    assert!(test.rows_of("said").await.is_empty());
    done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_reporter_takes_a_case_back_and_only_once() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    let [reporter, reported] = [OTHER, ALPHA].map(|who| test.stand.sign_in(who));
    let answer = test.post(WITHDRAW, &reported, json!({})).await;
    assert_eq!(said(&answer), (403, r#"{"error":"forbidden"}"#));
    // ⛔ Under appeal only the team decides.
    let appeal = |at: &str| {
        format!(r#"UPDATE "Report" SET "appealedAt" = {at} WHERE id = 'own-alphamark-open'"#)
    };
    test.sql(&appeal("now()")).await;
    let resolved = (409, r#"{"error":"already_resolved"}"#);
    assert_eq!(
        said(&test.post(WITHDRAW, &reporter, json!({})).await),
        resolved
    );
    test.sql(&appeal("NULL")).await;
    let sends = (0..6).map(|_| test.post(WITHDRAW, &reporter, json!({})));
    let mut got: Vec<u16> = futures_util::future::join_all(sends)
        .await
        .iter()
        .map(|answer| answer.status)
        .collect();
    got.sort_unstable();
    assert_eq!(got, [200, 409, 409, 409, 409, 409]);
    assert_eq!(
        test.rows_of("case own-alphamark-open").await,
        ["case own-alphamark-open dismissed withdrawn-by-reporter true false false"]
    );
    assert_eq!(
        test.rows_of("bell").await,
        ["bell b1 /disputes/own-alphamark-open Dispute case withdrawn"]
    );
    let told = test.handed_over().await;
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0]["to"], ALPHA);
    assert_eq!(
        json_of(&get(&test, CASE, &reporter).await)["withdrawn"],
        true
    );
    done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_hidden_shops_are_those_of_the_own_blocks() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    let [alpha, beta] = [ALPHA, BETA].map(|who| test.stand.sign_in(who));
    let none = r#"{"enabled":true,"hiddenSellerIds":[]}"#;
    assert_eq!(said(&get(&test, BLOCKS, &alpha).await), (200, none));
    test.sql(&format!(
        r#"INSERT INTO "SellerBlock" ("blockerProfileId", "sellerId", "createdAt") VALUES ('{ALPHA}', 'own-betamark', now()), ('{ALPHA}', 'own-desk', now())"#
    ))
    .await;
    // Alpha has bought from OTHER, whom Alpha now blocks; the desk is of the other site and is not named here.
    test.sql(&format!(
        r#"INSERT INTO "ForumUserBlock" ("blockerProfileId", "blockedProfileId") VALUES ('{ALPHA}', '{OTHER}')"#
    ))
    .await;
    let both = r#"{"enabled":true,"hiddenSellerIds":["own-betamark","own-other"]}"#;
    assert_eq!(said(&get(&test, BLOCKS, &alpha).await), (200, both));
    assert_eq!(said(&get(&test, BLOCKS, &beta).await), (200, none));
    let guest = test.line().await.get(BLOCKS, By::Nobody).await;
    assert_eq!(said(&guest), (401, r#"{"error":"auth_required"}"#));
    // The list of the settings page is Next's.
    for path in ["/api/blocks", "/api/blocks?only=x"] {
        let answer = get(&test, path, &alpha).await;
        assert_eq!(
            answer.header("x-accel-redirect"),
            ["@eno_rs_to_next"],
            "{path}"
        );
        assert!(answer.body.is_empty());
    }
    // Signed out elsewhere: never an empty list, which would show the shops again.
    test.sql(&format!(
        "DELETE FROM auth.sessions WHERE user_id = '{ALPHA}'"
    ))
    .await;
    let answer = get(&test, BLOCKS, &alpha).await;
    assert_eq!(said(&answer), (401, r#"{"error":"auth_required"}"#));
    done().await;
}

fn review(pros: &str) -> Value {
    json!({ "confirm": true, "current": true, "tenure": "lt1", "role": "teacher", "employment": "full_time", "pros": pros,
            "cons": "twenty letters and a few more", "goodTags": [], "badTags": [], "pay": { "amount": 25_000_000, "currency": "VND", "period": "month" } })
}

const FIRST: &str = "the first twenty letters of it";
const SECOND: &str = "the second text of this review";

#[tokio::test(flavor = "multi_thread")]
async fn a_review_of_a_school_is_the_writers_and_waits_for_a_moderator() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    let [writer, owner, pupil] = [ALPHA, BETA, OTHER].map(|who| test.stand.sign_in(who));
    for sql in [
        r#"INSERT INTO "School" (id, slug, name, kind, status, "sellerId", "updatedAt") VALUES ('own-school', 'own-school', 'S', 'international_school', 'active', 'own-betamark', now())"#.to_owned(),
        format!(r#"UPDATE "Profile" SET "accountType" = 'individual', "enforcementState" = 'good_standing', "createdAt" = now() - interval '1 year' WHERE id IN ('{ALPHA}', '{BETA}', '{OTHER}')"#),
        format!(r#"INSERT INTO "TeacherProfile" (id, "profileId", "listingId", status, "fullName", headline, nationality, "currentCity", "consentPublicAt", "updatedAt") VALUES
                     ('own-a', '{ALPHA}', 'own-alphamark-mine', 'live', 'F', 'H', 'GB', 'x', now(), now()), ('own-b', '{BETA}', 'own-betamark-mine', 'live', 'F', 'H', 'GB', 'x', now(), now())"#),
    ] {
        test.sql(&sql).await;
    }
    // The owner of the school's shop, somebody who is no teacher, and a school that is not listed.
    assert_eq!(test.post(REVIEW, &owner, review(FIRST)).await.status, 403);
    assert_eq!(test.post(REVIEW, &pupil, review(FIRST)).await.status, 403);
    assert_eq!(
        test.post("/api/schools/own-none/review", &writer, review(FIRST))
            .await
            .status,
        404
    );
    assert!(test.rows_of("review").await.is_empty());

    let known = test.stand.known.clone();
    let asked = || {
        known
            .shown_to_next
            .load(std::sync::atomic::Ordering::Relaxed)
    };
    let before = asked();
    let answer = test.post(REVIEW, &writer, review(FIRST)).await;
    assert_eq!(answer.status, 200, "{}", answer.body);
    assert_eq!(json_of(&answer)["review"]["status"], "pending");
    assert_eq!(asked(), before, "no page shows a new review");
    let row = |text: &str| format!("review b1 pending {text} - 25000000");
    assert_eq!(test.rows_of("review").await, [row(FIRST)]);

    // Six at once, and none is there yet: one review, by the unique key of the school and the person.
    test.sql(r#"DELETE FROM "SchoolReview" WHERE "schoolId" = 'own-school'"#)
        .await;
    let sends = (0..6).map(|_| test.post(REVIEW, &writer, review(FIRST)));
    let got = futures_util::future::join_all(sends).await;
    assert!(got.iter().all(|answer| answer.status == 200), "{got:?}");
    assert_eq!(test.rows_of("review").await, [row(FIRST)]);
    // The hour has ten of them.
    test.sql("DELETE FROM rl_window").await;
    let before = asked();

    // Public, answered and voted for: a new text takes all of that away, and has its page refreshed.
    for sql in [
        r#"UPDATE "SchoolReview" SET id = 'own-review', status = 'published', "replyText" = 'thanks' WHERE "schoolId" = 'own-school'"#.to_owned(),
        format!(r#"INSERT INTO "SchoolReviewVote" ("reviewId", "profileId", value, "updatedAt") VALUES ('own-review', '{OTHER}', 1, now())"#),
    ] {
        test.sql(&sql).await;
    }
    let answer = test.post(REVIEW, &writer, review(SECOND)).await;
    assert_eq!(json_of(&answer)["review"]["id"], "own-review");
    assert_eq!(test.rows_of("review").await, [row(SECOND)]);
    assert!(test.rows_of("helpful").await.is_empty());
    assert!(asked() > before);

    // Nobody takes away what is another person's.
    for who in [&owner, &pupil] {
        assert_eq!(
            said(&test.ask("DELETE", REVIEW, By::App(who), "", "").await),
            (404, NOTHING)
        );
    }
    assert_eq!(test.rows_of("review").await, [row(SECOND)]);
    // Taken back four times at once: one of them did it, and the others find nothing.
    let sends = (0..4).map(|_| test.ask("DELETE", REVIEW, By::App(&writer), "", ""));
    let got = futures_util::future::join_all(sends).await;
    let mut got: Vec<u16> = got.iter().map(|answer| answer.status).collect();
    got.sort_unstable();
    assert_eq!(got, [200, 404, 404, 404]);
    assert!(test.rows_of("review").await.is_empty());
    done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_browser_whose_session_ends_is_handed_on_with_nothing_done() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    let token = test.stand.sign_in(OTHER);
    let before = test.rows().await;
    for (method, path) in [
        ("GET", "/api/disputes"),
        ("GET", CASE),
        ("POST", SAY),
        ("POST", WITHDRAW),
        ("GET", BLOCKS),
        ("POST", REVIEW),
        ("DELETE", REVIEW),
    ] {
        let answer = test
            .ask(method, path, By::Ended(&token), "", r#"{"body":"x"}"#)
            .await;
        assert_eq!(
            answer.header("x-accel-redirect"),
            ["@eno_rs_to_next"],
            "{method} {path}"
        );
        assert!(answer.body.is_empty(), "{method} {path}");
    }
    assert_eq!(test.rows().await, before);
    let counted: i64 = sqlx::query_scalar("SELECT count(*) FROM rl_window")
        .fetch_one(&mut test.owner)
        .await
        .expect("count");
    assert_eq!(counted, 0);
    done().await;
}

/// The login itself: no table of these, and each function only for a live session of the person it names.
#[tokio::test(flavor = "multi_thread")]
async fn the_login_reads_no_case_without_the_persons_session() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    let mut service = PgConnection::connect(&common::url("eno_rust"))
        .await
        .expect("connect");
    for table in [
        r#"SELECT detail FROM "Report""#,
        r#"SELECT body FROM "DisputeMessage""#,
        r#"SELECT "sellerId" FROM "SellerBlock""#,
        r#"SELECT pros FROM "SchoolReview""#,
        r#"UPDATE "Report" SET status = 'dismissed'"#,
        r#"DELETE FROM "SchoolReview""#,
        "SELECT public.side_in_case('own-alphamark-open', NULL)",
        r#"INSERT INTO "DisputeMessage" (id, "reportId", "senderRole", body) VALUES ('own-x', 'own-alphamark-open', 'admin', 'x')"#,
    ] {
        let refused = service.execute(table).await.expect_err(table);
        assert!(
            refused.to_string().contains("permission denied")
                || refused.to_string().contains("row-level security"),
            "{table}: {refused}"
        );
    }
    let (own, other) = (session_id(OTHER, 1), session_id(BETA, 1));
    let before = test.rows().await;
    // Somebody else's session, one that is over, and none.
    for session in [
        format!("'{other}'"),
        "'00000000-0000-4000-9000-000000000000'".to_owned(),
        "NULL".to_owned(),
    ] {
        for read in [
            format!("own_cases('{OTHER}', {session})"),
            format!("own_case('{OTHER}', {session}, 'own-alphamark-open')"),
            format!("own_case_messages('{OTHER}', {session}, 'own-alphamark-open')"),
        ] {
            let sql = format!("SELECT count(*) FROM public.{read}");
            let seen: i64 = sqlx::query_scalar(AssertSqlSafe(sql))
                .fetch_one(&mut service)
                .await
                .expect("read");
            assert_eq!(seen, 0, "{read}");
        }
        for write in [
            format!(
                "own_case_statement('{OTHER}', {session}, 'own-alphamark-open', 'c{:0>24}', 'x', '{{}}')",
                1
            ),
            format!("own_shops_to_hide('{OTHER}', {session}, ARRAY['{ALPHA}']::uuid[])"),
            format!("own_case_withdraw('{OTHER}', {session}, 'own-alphamark-open')"),
            format!(
                "own_school_review_save('{OTHER}', {session}, 'c{:0>24}', 'own-school', '{{}}')",
                1
            ),
            format!("own_school_review_drop('{OTHER}', {session}, 'own-school')"),
        ] {
            let refused = service
                .execute(AssertSqlSafe(format!("SELECT * FROM public.{write}")))
                .await
                .expect_err(&write);
            assert!(
                refused.to_string().contains("not a session of this person"),
                "{write}: {refused}"
            );
        }
    }
    // With the own session: a picture of another case, or one spelled in another way, is no statement.
    for file in [
        "disputes/own-betamark-open/a.webp",
        "disputes/own-alphamark-open/./a.webp",
        "disputes/own-alphamark-open/a",
        "https://x.test/a.webp",
    ] {
        let sql = format!(
            "SELECT * FROM public.own_case_statement('{OTHER}', '{own}', 'own-alphamark-open', 'c{:0>24}', 'x', ARRAY['{file}'])",
            1
        );
        let refused = service.execute(AssertSqlSafe(sql)).await.expect_err(file);
        assert!(
            refused.to_string().contains("not a statement"),
            "{file}: {refused}"
        );
    }
    // Each function looks itself, with a live session of its own: the service may ask for the wrong person, or too late.
    let [wrong, reported] = [(BETA, 1), (ALPHA, 1)].map(|(who, n)| session_id(who, n));
    let filed: String = one(
        &mut service,
        &format!("detail FROM public.own_case('{ALPHA}', '{reported}', 'own-alphamark-open')"),
    )
    .await;
    assert_eq!(
        filed, "filed",
        "what the reporter added later is the team's"
    );
    test.sql(r#"INSERT INTO "DisputeMessage" (id, "reportId", "senderProfileId", "senderRole", body) VALUES ('own-said', 'own-alphamark-open', '00000000-0000-4000-8000-0000000000b1', 'respondent', 'secret')"#)
        .await;
    for (who, session, seen) in [(OTHER, &own, 1), (ALPHA, &reported, 1), (BETA, &wrong, 0)] {
        let read = format!(
            "count(*) FROM public.own_case_messages('{who}', '{session}', 'own-alphamark-open')"
        );
        assert_eq!(one::<i64>(&mut service, &read).await, seen, "{who}");
    }
    test.sql(r#"DELETE FROM "DisputeMessage" WHERE id = 'own-said'"#)
        .await;
    for (who, session) in [(ALPHA, &reported), (BETA, &wrong)] {
        let write = format!(
            "count(*) FROM public.own_case_withdraw('{who}', '{session}', 'own-alphamark-open')"
        );
        assert_eq!(one::<i64>(&mut service, &write).await, 0, "{who}");
    }
    assert_eq!(test.rows().await, before);
    // The case may be decided, or its window end, between the route's look and the statement.
    let state = "outcome FROM public.own_case_statement";
    for (shut, open) in [
        ("status = 'confirmed'", "status = 'open'"),
        (
            r#""evidenceUntil" = now() - interval '1 minute'"#,
            r#""evidenceUntil" = now() + interval '1 day'"#,
        ),
    ] {
        let set = |to: &str| format!(r#"UPDATE "Report" SET {to} WHERE id = 'own-alphamark-open'"#);
        test.sql(&set(shut)).await;
        let late = format!(
            "{state}('{OTHER}', '{own}', 'own-alphamark-open', 'c{:0>24}', 'x', '{{}}')",
            1
        );
        assert_eq!(one::<String>(&mut service, &late).await, "closed", "{shut}");
        test.sql(&set(open)).await;
    }
    assert_eq!(test.rows().await, before);
    // Somebody in good standing, but no teacher, whose review the route refuses before.
    for sql in [
        r#"INSERT INTO "School" (id, slug, name, kind, status, "updatedAt") VALUES ('own-school', 'own-school', 'S', 'international_school', 'active', now())"#.to_owned(),
        format!(r#"UPDATE "Profile" SET "accountType" = 'individual', "createdAt" = now() - interval '1 year' WHERE id = '{OTHER}'"#),
    ] {
        test.sql(&sql).await;
    }
    let text = "twenty letters and a few more";
    let said = json!({ "current": true, "tenure": "lt1", "showLeftYear": false, "role": "teacher", "employment": "full_time", "pros": text,
        "cons": text, "goodTags": [], "badTags": [], "flags": [] });
    let save = format!(
        "count(*) FROM public.own_school_review_save('{OTHER}', '{own}', 'c{:0>24}', 'own-school', '{said}')",
        1
    );
    assert_eq!(one::<i64>(&mut service, &save).await, 0);
    // The same words are taken once the account is a teacher's.
    test.sql(&format!(
        r#"INSERT INTO "TeacherProfile" (id, "profileId", "listingId", status, "fullName", headline, nationality, "currentCity", "consentPublicAt", "updatedAt")
           VALUES ('own-o', '{OTHER}', 'own-alphamark-saved', 'live', 'F', 'H', 'GB', 'x', now(), now())"#
    ))
    .await;
    assert_eq!(one::<i64>(&mut service, &save).await, 1);
    done().await;
}

/// The one value of `SELECT <what>`, asked by the service's login.
async fn one<T>(service: &mut PgConnection, what: &str) -> T
where
    T: Send + Unpin,
    (T,): for<'r> sqlx::FromRow<'r, sqlx::postgres::PgRow>,
{
    sqlx::query_as::<_, (T,)>(AssertSqlSafe(format!("SELECT {what}")))
        .fetch_one(service)
        .await
        .unwrap_or_else(|error| panic!("{what}: {error}"))
        .0
}
