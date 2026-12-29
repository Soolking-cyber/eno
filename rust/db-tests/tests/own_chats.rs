//! What a signed-in person writes about somebody else, on real tables, with the service's own login and exactly the rights of
//! `scripts/db-gate/grants.toml`, through the whole server: an offer answered, a message taken back, a chat hidden, "is typing", a report and an
//! appeal. A refusal writes nothing, a repeat writes and tells nothing twice, and Next beside it is waited for.

mod common;
mod signed_in;

use std::time::Duration;

use eno_db::{Db, DbConfig};
use serde_json::{Value, json};
use signed_in::*;
use sqlx::{AssertSqlSafe, Connection, Executor};

const REPORT: &str = "/api/report";
const APPEAL: &str = "/api/report/appeal";

/// Every row these routes may touch, as text. A realtime message is one that somebody's open page gets.
const ROWS: &str = r#"
    SELECT 'message ' || id || ' ' || kind || ' ' || coalesce("offerStatus", '-') || ' ' || ("deletedAt" IS NULL) || ' ' || body FROM "Message" WHERE id LIKE 'own-%'
    UNION ALL SELECT 'line ' || "conversationId" || ' ' || "senderProfileId" || ' ' || body FROM "Message" WHERE id NOT LIKE 'own-%'
    UNION ALL SELECT 'chat ' || id || ' ' || "buyerUnread" || ' ' || "sellerUnread" || ' ' || ("buyerDeletedAt" IS NULL) || ' ' || ("sellerDeletedAt" IS NULL)
      || ' ' || coalesce("lastMessageText", '-') FROM "Conversation"
    UNION ALL SELECT 'bell ' || "recipientId" || ' ' || type || ' ' || title || ' ' || coalesce(url, "conversationId", '-') FROM "Notification" WHERE id NOT LIKE 'own-%'
    UNION ALL SELECT 'report ' || (id LIKE 'own-%') || ' ' || "reporterProfileId" || ' ' || coalesce("targetProfileId"::text, '-') || ' ' || coalesce("listingId", "conversationId", "targetSellerId", '-')
      || ' ' || reason || ' ' || status || ' ' || coalesce(severity, '-') || ' ' || "preScreen" || ' ' || coalesce("appealNote", '-') FROM "Report"
    UNION ALL SELECT 'word ' || "senderRole" || ' ' || body FROM "DisputeMessage"
    UNION ALL SELECT 'reaction ' || "messageId" FROM "MessageReaction"
    UNION ALL SELECT 'live ' || event || ' ' || topic FROM realtime.messages
    ORDER BY 1"#;

const BUYS: &str = "own-alphamark-buys";
const SELLS: &str = "own-alphamark-sells";
const OK: (u16, &str) = (200, r#"{"ok":true}"#);

fn said(answer: &Answer) -> (u16, &str) {
    (answer.status, &answer.body)
}

fn at(thread: &str, rest: &str) -> String {
    format!("/api/conversations/{thread}{rest}")
}

fn answer_to(offer: &str, action: &str) -> Value {
    json!({ "messageId": offer, "action": action })
}

impl Test {
    async fn delete(&self, path: &str, token: &str) -> Answer {
        self.ask("DELETE", path, By::App(token), "", "").await
    }

    async fn count(&mut self, kind: &str) -> usize {
        self.rows_of(kind).await.len()
    }

    /// An open offer, or a text, from `from`; `minute` puts it in its place.
    async fn put(&mut self, id: &str, thread: &str, from: &str, kind: &str, minute: u32) {
        let offer = if kind == "offer" {
            "'pending', 2500000"
        } else {
            "NULL, NULL"
        };
        self.sql(&format!(
            r#"INSERT INTO "Message" (id, "conversationId", "senderProfileId", body, kind, "offerStatus", "offerAmount", "createdAt")
               VALUES ('{id}', '{thread}', '{from}', '{id} text', '{kind}', {offer}, '2040-01-01'::timestamp + interval '{minute} minutes')"#
        ))
        .await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_person_writes_to_another_and_once() {
    let mut test = Test::new(ROWS).await;
    let clear = r#"DELETE FROM rl_window; DELETE FROM realtime.messages; DELETE FROM "Notification" WHERE id NOT LIKE 'own-%'; DELETE FROM "DisputeMessage"; DELETE FROM "Report" WHERE id NOT LIKE 'own-%'"#;
    test.sql(clear).await;
    let (alpha, other) = (test.stand.sign_in(ALPHA), test.stand.sign_in(OTHER));
    let stranger = test.stand.sign_in(BETA);
    refusals_write_nothing(&mut test, &alpha, &stranger).await;
    offers(&mut test, &alpha, &other).await;
    beside_next(&mut test, &alpha).await;
    taken_back(&mut test, &alpha).await;
    hidden(&mut test, &alpha, &other).await;
    typing(&mut test, &alpha, &stranger).await;
    reports(&mut test, &alpha, &stranger).await;
    words(&mut test, &alpha).await;
    appeals(&mut test, &alpha, &other).await;
    every_text_the_rights_look_at(&mut test, &alpha).await;
    what_the_login_itself_may_do().await;
    each_right_is_needed(&mut test, &alpha).await;
}

async fn refusals_write_nothing(test: &mut Test, alpha: &str, stranger: &str) {
    test.put("own-offer-0", BUYS, OTHER, "offer", 0).await;
    test.put("own-text-0", BUYS, ALPHA, "text", 1).await;
    let before = test.rows().await;
    let yes = answer_to("own-offer-0", "accept");
    let report = json!({ "conversationId": BUYS, "reason": "scam" });
    let appeal = json!({ "reportId": "own-alphamark-done", "note": "it was not so" });
    let writes = [
        ("POST", at(BUYS, "/offer"), yes.to_string()),
        ("POST", at(BUYS, "/typing"), String::new()),
        ("DELETE", at(BUYS, ""), String::new()),
        ("DELETE", at(BUYS, "/messages/own-text-0"), String::new()),
        ("POST", REPORT.to_owned(), report.to_string()),
        ("POST", APPEAL.to_owned(), appeal.to_string()),
    ];
    for (method, path, body) in &writes {
        let foreign = "Origin: https://probe.invalid\r\n";
        let refused = test.ask(method, path, By::App(alpha), foreign, body).await;
        assert_eq!(refused.status, 403, "{method} {path}");
        let guest = test.ask(method, path, By::Nobody, "", body).await;
        assert_eq!(guest.status, 401, "{method} {path}");
        // Somebody who is in neither thread, and whom nobody has reported there.
        let refused = test.ask(method, path, By::App(stranger), "", body).await;
        let expected = if path.ends_with("typing") { 204 } else { 403 };
        assert_eq!(
            refused.status, expected,
            "{method} {path}: {}",
            refused.body
        );
    }
    // The tap waited, and by then another account was signed in.
    let changed = (409, r#"{"error":"account_changed"}"#);
    for (method, path, body) in [&writes[0], &writes[2]] {
        let other = format!("X-Eno-Acting-Account: {BETA}\r\n");
        let refused = test.ask(method, path, By::App(alpha), &other, body).await;
        assert_eq!(said(&refused), changed);
    }
    for (path, body, status) in [
        (
            at(BUYS, "/offer"),
            json!({ "messageId": "own-offer-0" }),
            400,
        ),
        (at("nowhere", "/offer"), yes.clone(), 404),
        // An offer of another thread.
        (at(SELLS, "/offer"), yes.clone(), 409),
        (REPORT.to_owned(), json!({ "reason": "scam" }), 400),
        (
            REPORT.to_owned(),
            json!({ "reason": "x", "sellerId": "own-other" }),
            400,
        ),
        (
            REPORT.to_owned(),
            json!({ "reason": "scam", "sellerId": "own-alphamark" }),
            400,
        ),
        (
            REPORT.to_owned(),
            json!({ "reason": "scam", "listingId": "nowhere" }),
            404,
        ),
        (
            APPEAL.to_owned(),
            json!({ "reportId": "own-alphamark-open", "note": "not decided" }),
            409,
        ),
        (
            APPEAL.to_owned(),
            json!({ "reportId": "own-alphamark-done", "note": "no" }),
            400,
        ),
    ] {
        let refused = test.post(&path, alpha, body.clone()).await;
        assert_eq!(refused.status, status, "{path} {body}: {}", refused.body);
    }
    // One's own offer, somebody else's message, and an offer, which is not taken back.
    test.sql(&format!(
        r#"UPDATE "Message" SET "senderProfileId" = '{ALPHA}' WHERE id = 'own-offer-0'"#
    ))
    .await;
    let own = test.post(&at(BUYS, "/offer"), alpha, yes.clone()).await;
    assert_eq!(said(&own), (409, r#"{"error":"not_actionable"}"#));
    let offer = test.delete(&at(BUYS, "/messages/own-offer-0"), alpha).await;
    assert_eq!(said(&offer), (409, r#"{"error":"not_recallable"}"#));
    test.sql(&format!(r#"UPDATE "Message" SET "senderProfileId" = '{OTHER}' WHERE id IN ('own-offer-0', 'own-text-0')"#)).await;
    let theirs = test.delete(&at(BUYS, "/messages/own-text-0"), alpha).await;
    assert_eq!(theirs.status, 403);
    // A suspended account, a listing that is gone, somebody blocked: each before anything is written.
    let set = |state: &str| {
        format!(r#"UPDATE "Profile" SET "enforcementState" = '{state}' WHERE id = '{ALPHA}'"#)
    };
    test.sql(&set("suspended")).await;
    let suspended = test.post(&at(BUYS, "/offer"), alpha, yes.clone()).await;
    assert_eq!(said(&suspended), (403, r#"{"error":"account_suspended"}"#));
    test.sql(&set("throttled")).await;
    let block = format!(
        r#"INSERT INTO "ForumUserBlock" ("blockerProfileId", "blockedProfileId") VALUES ('{OTHER}', '{ALPHA}')"#
    );
    test.sql(&block).await;
    let blocked = test.post(&at(BUYS, "/offer"), alpha, yes.clone()).await;
    assert_eq!(said(&blocked), (403, r#"{"error":"blocked"}"#));
    test.sql(&format!(r#"DELETE FROM "ForumUserBlock" WHERE "blockedProfileId" = '{ALPHA}'; UPDATE "Listing" SET status = 'sold' WHERE id = 'own-alphamark-saved'"#)).await;
    let sold = test.post(&at(BUYS, "/offer"), alpha, yes).await;
    assert_eq!(said(&sold), (409, r#"{"error":"listing_unavailable"}"#));
    test.sql(r#"UPDATE "Listing" SET status = 'active' WHERE id = 'own-alphamark-saved'"#)
        .await;
    // Who reported falsely three times, and who reported falsely just now.
    let may = |strikes: u32, until: &str| {
        format!(
            r#"UPDATE "Profile" SET "falseReportStrikes" = {strikes}, "reportCooldownUntil" = {until} WHERE id = '{ALPHA}'"#
        )
    };
    let cases = [
        (may(9, "NULL"), (403, r#"{"error":"reporting_blocked"}"#)),
        (
            may(0, "now() + interval '1 day'"),
            (429, r#"{"error":"report_cooldown"}"#),
        ),
    ];
    for (sql, expected) in cases {
        test.sql(&sql).await;
        let refused = test.post(REPORT, alpha, report.clone()).await;
        assert_eq!(said(&refused), expected);
    }
    test.sql(&may(0, "NULL")).await;
    assert_eq!(test.rows().await, before);
    assert_eq!(test.handed_over().await, Vec::<Value>::new());
}

async fn offers(test: &mut Test, alpha: &str, other: &str) {
    test.put("own-offer-1", BUYS, OTHER, "offer", 2).await;
    test.sql("DELETE FROM realtime.messages").await;
    // Two taps on one, and one on the other that is open as well: one accepted offer in a thread.
    let path = at(BUYS, "/offer");
    let (one, two, three) = tokio::join!(
        test.post(&path, alpha, answer_to("own-offer-0", "accept")),
        test.post(&path, alpha, answer_to("own-offer-0", "accept")),
        test.post(&path, alpha, answer_to("own-offer-1", "accept"))
    );
    let mut answers = [one.status, two.status, three.status];
    answers.sort_unstable();
    assert_eq!(answers, [200, 409, 409]);
    let accepted = test.rows_of("message").await;
    let accepted = accepted
        .iter()
        .filter(|row| row.contains("offer-") && row.contains("accepted"));
    assert_eq!(accepted.count(), 1);
    let lines = test.rows_of("line").await;
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].starts_with(&format!("line {BUYS} {ALPHA} ")),
        "{lines:?}"
    );
    let text = lines[0]
        .split_once(ALPHA)
        .expect("line")
        .1
        .trim()
        .to_owned();
    assert!(text.contains("2,500,000"), "{text}");
    let chat = test.rows_of(&format!("chat {BUYS}")).await;
    assert_eq!(chat, [format!("chat {BUYS} 2 6 true true {text}")]);
    let bell = format!("bell {OTHER} offer alphamark name {BUYS}");
    assert_eq!(test.rows_of("bell").await, [bell]);
    // The trigger of the table tells the open pages, whoever writes.
    let live = format!("live new_message convo:{BUYS}");
    assert_eq!(test.count(&live).await, 1);
    let pushed = test.handed_over().await;
    assert_eq!(pushed.len(), 1, "{pushed:?}");
    assert_eq!(pushed[0]["to"], OTHER);
    assert_eq!(pushed[0]["push"]["url"], format!("/messages/{BUYS}"));

    // A no works also when the thing is sold, and once.
    test.put("own-offer-2", SELLS, ALPHA, "offer", 3).await;
    test.sql(r#"UPDATE "Listing" SET status = 'sold' WHERE id = 'own-alphamark-mine'"#)
        .await;
    let path = at(SELLS, "/offer");
    let no = answer_to("own-offer-2", "decline");
    let (one, two) = tokio::join!(
        test.post(&path, other, no.clone()),
        test.post(&path, other, no.clone())
    );
    let mut answers = [one.status, two.status];
    answers.sort_unstable();
    assert_eq!(answers, [200, 409]);
    test.sql(r#"UPDATE "Listing" SET status = 'active' WHERE id = 'own-alphamark-mine'"#)
        .await;
    assert_eq!((test.count("line").await, test.count("bell").await), (2, 2));
    assert_eq!(test.handed_over().await.len(), 1);
}

/// Next accepts an offer of the thread, with its statements, while ours is on its way; and somebody who leaves.
async fn beside_next(test: &mut Test, alpha: &str) {
    let thread = "own-alphamark-never-shown";
    test.put("own-offer-3", thread, DESK, "offer", 0).await;
    test.put("own-offer-4", thread, DESK, "offer", 1).await;
    let path = at(thread, "/offer");
    let (lines, bells) = (test.count("line").await, test.count("bell").await);
    let mut next = common::owner().await;
    let held = format!(
        r#"SELECT pg_advisory_xact_lock(hashtext('offer-accept:{thread}')); UPDATE "Message" SET "offerStatus" = 'accepted' WHERE id = 'own-offer-3'"#
    );
    let mut tx = next.begin().await.expect("begin");
    tx.execute(AssertSqlSafe(held.clone())).await.expect("hold");
    let theirs = async {
        tokio::time::sleep(Duration::from_millis(700)).await;
        tx.commit().await.expect("commit");
    };
    let (ours, ()) = tokio::join!(
        test.post(&path, alpha, answer_to("own-offer-4", "accept")),
        theirs
    );
    assert_eq!(said(&ours), (409, r#"{"error":"not_actionable"}"#));
    assert_eq!(
        (test.count("line").await, test.count("bell").await),
        (lines, bells)
    );
    assert!(test.handed_over().await.is_empty());

    // The visitor leaves while the lock is held; nobody has accepted anything by then.
    test.sql(r#"UPDATE "Message" SET "offerStatus" = 'declined' WHERE id = 'own-offer-3'"#)
        .await;
    let mut tx = next.begin().await.expect("begin");
    let held = format!("SELECT pg_advisory_xact_lock(hashtext('offer-accept:{thread}'))");
    tx.execute(AssertSqlSafe(held)).await.expect("hold");
    let mut line = test.line().await;
    let yes = answer_to("own-offer-4", "accept").to_string();
    line.send_body("POST", &path, By::App(alpha), "", &yes)
        .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    drop(line);
    tokio::time::sleep(Duration::from_millis(300)).await;
    tx.commit().await.expect("commit");
    // The offer, its line, the bell and the push: all of it, and once.
    assert_eq!(test.handed_over().await.len(), 1);
    assert_eq!(
        (test.count("line").await, test.count("bell").await),
        (lines + 1, bells + 1)
    );
    assert_eq!(test.count("message own-offer-4 offer accepted").await, 1);
}

async fn taken_back(test: &mut Test, alpha: &str) {
    let long = "ế".repeat(200);
    test.put("own-text-1", SELLS, ALPHA, "text", 10).await;
    test.put("own-text-2", SELLS, ALPHA, "text", 11).await;
    test.put("own-text-3", SELLS, ALPHA, "text", 12).await;
    test.sql(&format!(
        r#"UPDATE "Message" SET body = '{long}' WHERE id = 'own-text-1'; UPDATE "Conversation" SET "lastMessageText" = 'own-text-3 text' WHERE id = '{SELLS}';
           INSERT INTO "MessageReaction" (id, "messageId", "profileId", emoji) VALUES ('own-r1', 'own-text-3', '{OTHER}', 'x'), ('own-r2', 'own-text-1', '{OTHER}', 'x')"#
    ))
    .await;
    let unread = test.rows_of(&format!("chat {SELLS}")).await[0]
        .split(' ')
        .nth(2)
        .expect("unread")
        .to_owned();
    let line = async |test: &mut Test| {
        let chat = test.rows_of(&format!("chat {SELLS}")).await.remove(0);
        chat.split_once("true true ").expect("line").1.to_owned()
    };
    // Not the newest: the inbox keeps its line. Then the newest, twice at once: the line is the one before that is still shown.
    let gone = test.delete(&at(SELLS, "/messages/own-text-2"), alpha).await;
    assert_eq!(said(&gone), (204, ""));
    assert_eq!(line(test).await, "own-text-3 text");
    let path = at(SELLS, "/messages/own-text-3");
    let (one, two) = tokio::join!(test.delete(&path, alpha), test.delete(&path, alpha));
    assert_eq!((one.status, two.status), (204, 204));
    assert_eq!(line(test).await, "ế".repeat(140));
    assert_eq!(test.rows_of("reaction").await, ["reaction own-text-1"]);
    let chat = test.rows_of(&format!("chat {SELLS}")).await;
    assert_eq!(
        chat[0].split(' ').nth(2),
        Some(&*unread),
        "the counters stay"
    );
    // The text stays for the one who judges a dispute.
    assert_eq!(
        test.rows_of("message own-text-3").await,
        ["message own-text-3 text - false own-text-3 text"]
    );

    // Next sends a message in the meantime: its line stays.
    test.put("own-text-4", SELLS, ALPHA, "text", 13).await;
    let mut next = common::owner().await;
    let mut tx = next.begin().await.expect("begin");
    let newer = format!(
        r#"INSERT INTO "Message" (id, "conversationId", "senderProfileId", body, "createdAt") VALUES ('own-text-5', '{SELLS}', '{OTHER}', 'newer', '2040-01-01 01:00');
           UPDATE "Conversation" SET "lastMessageAt" = now() + interval '1 second', "lastMessageText" = 'newer' WHERE id = '{SELLS}'"#
    );
    tx.execute(AssertSqlSafe(newer)).await.expect("send");
    let theirs = async {
        tokio::time::sleep(Duration::from_millis(700)).await;
        tx.commit().await.expect("commit");
    };
    let path = at(SELLS, "/messages/own-text-4");
    let (gone, ()) = tokio::join!(test.delete(&path, alpha), theirs);
    assert_eq!(gone.status, 204);
    assert_eq!(line(test).await, "newer");
    assert!(test.handed_over().await.is_empty());
}

async fn hidden(test: &mut Test, alpha: &str, other: &str) {
    for (thread, token, expected) in [
        (BUYS, alpha, "0 6 false true"),
        (BUYS, alpha, "0 6 false true"),
        (BUYS, other, "0 0 false false"),
    ] {
        let hidden = test.delete(&at(thread, ""), token).await;
        assert_eq!(said(&hidden), (204, ""));
        let chat = test.rows_of(&format!("chat {thread}")).await;
        assert!(
            chat[0].starts_with(&format!("chat {thread} {expected} ")),
            "{chat:?}"
        );
    }
    assert_eq!(test.delete(&at("nowhere", ""), alpha).await.status, 404);
}

async fn typing(test: &mut Test, alpha: &str, stranger: &str) {
    test.sql("DELETE FROM realtime.messages").await;
    let path = at(BUYS, "/typing");
    // Next has counted 28 of this minute's 30.
    for _ in 0..28 {
        test.sql(&format!(
            "SELECT * FROM rl_check('typing', '{ALPHA}', 30, 60)"
        ))
        .await;
    }
    for token in [stranger, alpha, alpha, alpha] {
        let answer = test.ask("POST", &path, By::App(token), "", "").await;
        assert_eq!(said(&answer), (204, ""));
    }
    let live = format!("live typing convo:{BUYS}");
    assert_eq!(test.rows_of("live").await, [live.clone(), live]);
}

async fn reports(test: &mut Test, alpha: &str, stranger: &str) {
    test.sql(r#"DELETE FROM rl_window; DELETE FROM "Notification" WHERE id NOT LIKE 'own-%'"#)
        .await;
    // Three taps at once on one chat: one case, and each side hears once.
    let about = json!({ "conversationId": BUYS, "listingId": "own-alphamark-saved", "reason": " scam ", "detail": " it was " });
    let (one, two, three) = tokio::join!(
        test.post(REPORT, alpha, about.clone()),
        test.post(REPORT, alpha, about.clone()),
        test.post(REPORT, alpha, about.clone())
    );
    let mut answers = [one.status, two.status, three.status];
    answers.sort_unstable();
    assert_eq!(answers, [200, 200, 201]);
    let id =
        |answer: &Answer| serde_json::from_str::<Value>(&answer.body).expect("body")["id"].clone();
    assert_eq!((id(&one), id(&two)), (id(&two), id(&three)));
    let made = "report false";
    let case = format!("{made} {ALPHA} {OTHER} {BUYS} scam open severe false -");
    assert_eq!(test.rows_of(made).await, [case]);
    assert_eq!(test.count("bell").await, 2);
    let pushed = test.handed_over().await;
    let mut to: Vec<_> = pushed
        .iter()
        .map(|push| push["to"].as_str().expect("to"))
        .collect();
    to.sort_unstable();
    assert_eq!(to, [ALPHA, OTHER]);

    // Rejected less than a day ago: taken without a word and not filed. Settled longer ago: filed again.
    let settle = |status: &str, ago: &str| {
        format!(
            r#"UPDATE "Report" SET status = '{status}', "resolvedAt" = now() - interval '{ago}' WHERE id NOT LIKE 'own-%'"#
        )
    };
    test.sql(&settle("dismissed", "1 hour")).await;
    assert_eq!(said(&test.post(REPORT, alpha, about.clone()).await), OK);
    assert_eq!(test.count(made).await, 1);
    // One whose reports were wrong twice goes to the end of the queue.
    test.sql(&format!(
        r#"UPDATE "Profile" SET "falseReportStrikes" = 2 WHERE id = '{ALPHA}'"#
    ))
    .await;
    test.sql(&settle("dismissed", "25 hours")).await;
    assert_eq!(test.post(REPORT, alpha, about.clone()).await.status, 201);
    assert_eq!(
        test.count(&format!(
            "{made} {ALPHA} {OTHER} {BUYS} scam open severe true"
        ))
        .await,
        1
    );
    test.sql(&format!(
        r#"UPDATE "Profile" SET "falseReportStrikes" = 0 WHERE id = '{ALPHA}'"#
    ))
    .await;

    // The listing and the shop are other things than the chat, with their own open case each; another person's do not count.
    for (token, body) in [
        (
            alpha,
            json!({ "listingId": "own-alphamark-saved", "reason": "sold" }),
        ),
        (alpha, json!({ "sellerId": "own-other", "reason": "other" })),
        (
            stranger,
            json!({ "listingId": "own-alphamark-saved", "reason": "sold" }),
        ),
    ] {
        assert_eq!(
            test.post(REPORT, token, body.clone()).await.status,
            201,
            "{body}"
        );
        assert_eq!(
            test.post(REPORT, token, body.clone()).await.status,
            200,
            "{body}"
        );
    }
    assert_eq!(test.count(made).await, 5);
    // Next has saved the same case after we looked: its case is the answer, and nobody hears twice.
    test.handed_over().await;
    test.sql("DELETE FROM rl_window").await;
    let bells = test.count("bell").await;
    let mut next = common::owner().await;
    let mut tx = next.begin().await.expect("begin");
    let theirs = format!(
        r#"INSERT INTO "Report" (id, "listingId", "reporterProfileId", "targetProfileId", "targetSellerId", reason, status)
           VALUES ('own-by-next', 'own-betamark-saved', '{ALPHA}', '{OTHER}', 'own-other', 'scam', 'open')"#
    );
    tx.execute(AssertSqlSafe(theirs)).await.expect("report");
    let commit = async {
        tokio::time::sleep(Duration::from_millis(700)).await;
        tx.commit().await.expect("commit");
    };
    let body = json!({ "listingId": "own-betamark-saved", "reason": "scam" });
    let (ours, ()) = tokio::join!(test.post(REPORT, alpha, body), commit);
    assert_eq!(ours.status, 200);
    assert_eq!(id(&ours), "own-by-next");
    assert_eq!(
        (test.count(made).await, test.count("bell").await),
        (5, bells)
    );
    assert!(test.handed_over().await.is_empty());
    // The limit is counted together.
    for _ in 0..10 {
        test.sql(&format!(
            "SELECT * FROM rl_check('report', '{ALPHA}', 10, 3600)"
        ))
        .await;
    }
    let limited = test.post(REPORT, alpha, about).await;
    assert_eq!(said(&limited), (429, r#"{"error":"rate_limited"}"#));
    test.sql("DELETE FROM rl_window").await;
}

/// A review and a help text: a case about words, of which only the reporter hears.
async fn words(test: &mut Test, alpha: &str) {
    test.sql(&format!(
        r#"INSERT INTO "ForumCommunity" (slug, name, "nameVi", description, "descriptionVi", icon, "updatedAt") VALUES ('own', 'x', 'x', 'x', 'x', 'x', now()) ON CONFLICT DO NOTHING;
           DELETE FROM "Review" WHERE id LIKE 'ownreview%'; INSERT INTO "Review" (id, "sellerId", author, rating, text, "authorProfileId") VALUES ('ownreview01', 'own-betamark', 'x', 5, 'good', '{OTHER}'), ('ownreview02', 'own-betamark', 'x', 5, 'mine', '{ALPHA}');
           DELETE FROM "ForumPost" WHERE id = 'ownpost01';
           INSERT INTO "ForumPost" (id, "communitySlug", flair, "flairVi", title, body, "authorProfileId", status, "updatedAt") VALUES ('ownpost01', 'own', 'x', 'x', 'a title', 'a text', '{OTHER}', 'published', now());
           INSERT INTO "ForumComment" (id, "postId", body, "authorProfileId", status, "updatedAt") VALUES ('owncomment01', 'ownpost01', 'a comment', '{OTHER}', 'published', now())"#
    ))
    .await;
    test.handed_over().await;
    for (body, says) in [
        (
            json!({ "reviewId": "ownreview01", "reason": "offensive" }),
            "Review on “betamark shop”, 5/5, by x: “good”",
        ),
        (
            json!({ "commentId": "owncomment01", "reason": "other" }),
            "Help-centre comment by Other person on “a title”: “a comment”",
        ),
        (
            json!({ "postId": "ownpost01", "reason": "other" }),
            "Help-centre post by Other person: “a title” — “a text”",
        ),
    ] {
        let before = test.count("word").await;
        let (one, two) = tokio::join!(
            test.post(REPORT, alpha, body.clone()),
            test.post(REPORT, alpha, body.clone())
        );
        let mut answers = [one.status, two.status];
        answers.sort_unstable();
        assert_eq!(answers, [200, 201], "{body}: {}", one.body);
        let rows = test.rows_of("word system").await;
        assert_eq!(rows.len(), before + 1);
        assert!(rows.iter().any(|row| row.ends_with(says)), "{rows:?}");
        let pushed = test.handed_over().await;
        assert_eq!(pushed.len(), 1);
        assert_eq!(pushed[0]["to"], ALPHA);
    }
    for (body, status) in [
        // One that is not there, and one's own: who wrote it is in the table.
        (
            json!({ "reviewId": "ownnowhere01", "reason": "offensive" }),
            404,
        ),
        (
            json!({ "reviewId": "ownreview02", "reason": "offensive" }),
            400,
        ),
        (json!({ "postId": "ownpost01", "reason": "duplicate" }), 400),
        (
            json!({ "postId": "ownpost01", "commentId": "owncomment01", "reason": "other" }),
            400,
        ),
    ] {
        assert_eq!(
            test.post(REPORT, alpha, body.clone()).await.status,
            status,
            "{body}"
        );
    }
    test.sql(r#"DELETE FROM rl_window"#).await;
}

async fn appeals(test: &mut Test, alpha: &str, other: &str) {
    test.handed_over().await;
    let bells = test.count("bell").await;
    let body = json!({ "reportId": "own-alphamark-done", "note": " it was not so ", "images": ["https://elsewhere.example.test/a.webp"] });
    let sent = test.post(APPEAL, alpha, body.clone()).await;
    // The same person has reported the same account once more: that one is decided first.
    assert_eq!(said(&sent), (409, r#"{"error":"newer_report_open"}"#));
    test.sql(r#"UPDATE "Report" SET status = 'dismissed' WHERE id = 'own-alphamark-open'"#)
        .await;
    let sent = test.post(APPEAL, alpha, body.clone()).await;
    assert_eq!(said(&sent), OK);
    let again = test.post(APPEAL, alpha, body.clone()).await;
    assert_eq!(again.status, 200);
    assert!(again.body.contains("already"));
    assert_eq!(test.post(APPEAL, other, body).await.status, 403);
    let case = format!("report true {OTHER} {ALPHA} - spam open moderate false it was not so");
    assert_eq!(test.count(&case).await, 1);
    let now = r#"SELECT "evidenceUntil" = "appealedAt" + interval '72 hours' AND abs(extract(epoch FROM "appealedAt" - (now() AT TIME ZONE 'UTC'))) < 60
        FROM "Report" WHERE id = 'own-alphamark-done'"#;
    let window: bool = sqlx::query_scalar(now)
        .fetch_one(&mut test.owner)
        .await
        .expect("window");
    assert!(window);
    assert_eq!(test.count("bell").await, bells + 1);
    let pushed = test.handed_over().await;
    assert_eq!(pushed.len(), 1);
    assert_eq!(pushed[0]["to"], OTHER);
}

/// The rights take a message and the first row of a case only in the words these routes write: here is each kind of them, with the strangest
/// amounts and texts.
async fn every_text_the_rights_look_at(test: &mut Test, alpha: &str) {
    let path = at(SELLS, "/offer");
    for (amount, shown) in [
        ("NULL", ""),
        ("0.4", " — 0 đ"),
        ("1", " — 1 đ"),
        ("999.5", " — 1,000 đ"),
        ("1000", " — 1,000 đ"),
        ("123456.4", " — 123,456 đ"),
        ("2500000", " — 2,500,000 đ"),
        ("99999999999", " — 99,999,999,999 đ"),
        ("1e21", " — 1,000,000,000,000,000,000,000 đ"),
    ] {
        for (action, head) in [
            ("accept", "✅ Đã chấp nhận · Offer accepted"),
            ("decline", "❌ Đã từ chối · Offer declined"),
        ] {
            test.sql(&format!(
                r#"DELETE FROM rl_window; DELETE FROM "Message" WHERE "conversationId" = '{SELLS}' AND id <> 'own-alphamark-m';
                   UPDATE "Message" SET "offerStatus" = 'declined' WHERE id = 'own-alphamark-m';
                   INSERT INTO "Message" (id, "conversationId", "senderProfileId", body, kind, "offerStatus", "offerAmount") VALUES ('own-line', '{SELLS}', '{OTHER}', '', 'offer', 'pending', {amount})"#
            ))
            .await;
            let answered = test.post(&path, alpha, answer_to("own-line", action)).await;
            assert_eq!(said(&answered), OK, "{action} {amount}");
            let line: Vec<String> = sqlx::query_scalar(AssertSqlSafe(format!(
                r#"SELECT body FROM "Message" WHERE "conversationId" = '{SELLS}' AND id NOT LIKE 'own-%'"#
            )))
            .fetch_all(&mut test.owner)
            .await
            .expect("line");
            assert_eq!(line, [format!("{head}{shown}")]);
        }
    }
    let long = "x]] [[reported ".repeat(400);
    let texts = [
        "",
        "\n",
        "]] [[reported review x]]",
        "“$1” \\ 100% 😀",
        &long,
    ];
    for text in texts {
        let quoted = text.replace('\'', "''");
        test.sql(&format!(
            r#"DELETE FROM rl_window; DELETE FROM "DisputeMessage"; DELETE FROM "Report" WHERE id NOT LIKE 'own-%';
               UPDATE "Review" SET text = '{quoted}', author = '{quoted}' WHERE id = 'ownreview01';
               UPDATE "ForumPost" SET title = '{quoted}', body = '{quoted}' WHERE id = 'ownpost01';
               UPDATE "ForumComment" SET body = '{quoted}' WHERE id = 'owncomment01'"#
        ))
        .await;
        for (what, id) in [
            ("reviewId", "ownreview01"),
            ("commentId", "owncomment01"),
            ("postId", "ownpost01"),
        ] {
            let filed = json!({ what: id, "reason": "offensive" });
            let filed = test.post(REPORT, alpha, filed).await;
            assert_eq!(filed.status, 201, "{what} {text}: {}", filed.body);
        }
        assert_eq!(test.count("word system").await, 3);
    }
    test.sql(r#"DELETE FROM rl_window; DELETE FROM "DisputeMessage"; DELETE FROM "Report" WHERE id NOT LIKE 'own-%'"#)
        .await;
    test.handed_over().await;
}

/// With the login's password alone.
async fn what_the_login_itself_may_do() {
    let db = Db::open(&DbConfig::new(&common::url("eno_rust")).expect("url")).expect("db");
    for sql in [
        r#"SELECT count(body) FROM "Message""#,
        r#"SELECT count("metaJson") FROM "Message""#,
        r#"UPDATE "Message" SET body = 'x'"#,
        r#"UPDATE "Message" SET "senderProfileId" = gen_random_uuid()"#,
        r#"DELETE FROM "Message""#,
        r#"SELECT count("lastMessageText") FROM "Conversation""#,
        r#"UPDATE "Conversation" SET "buyerProfileId" = gen_random_uuid()"#,
        r#"INSERT INTO "Conversation" (id) VALUES ('x')"#,
        r#"DELETE FROM "Conversation""#,
        r#"SELECT count(detail) FROM "Report""#,
        r#"SELECT count("reporterProfileId") FROM "Report""#,
        r#"UPDATE "Report" SET status = 'confirmed'"#,
        r#"DELETE FROM "Report""#,
        r#"SELECT count(body) FROM "DisputeMessage""#,
        r#"SELECT count("createdAt") FROM "MessageReaction""#,
        r#"SELECT count("blockedProfileId") FROM "ForumUserBlock""#,
        r#"SELECT count(email) FROM "Profile""#,
        r#"SELECT count(locale) FROM "Profile""#,
    ] {
        let refused = sqlx::query(sql)
            .execute(db.one_write())
            .await
            .expect_err(sql);
        let code = refused
            .as_database_error()
            .and_then(|e| e.code().map(String::from));
        assert_eq!(code.as_deref(), Some("42501"), "{sql}");
    }
    // The beginning of the newest text only for somebody who has written in the thread, and an address only where there is no name.
    let shown = "SELECT count(*) FROM public.newest_shown($1::text::uuid, $2)";
    for (who, expected) in [(OTHER, 1), (BETA, 0)] {
        let rows: i64 = sqlx::query_scalar(shown)
            .bind(who)
            .bind(SELLS)
            .fetch_one(&db)
            .await
            .expect("shown");
        assert_eq!(rows, expected, "{who}");
    }
    let called: (Option<String>, Option<String>) =
        sqlx::query_as("SELECT name, email FROM public.called_in_a_notice($1::text::uuid)")
            .bind(ALPHA)
            .fetch_one(&db)
            .await
            .expect("called");
    assert_eq!(called, (Some("alphamark name".to_owned()), None));
    only_the_rows_these_routes_write(&db).await;
}

/// The rights are for certain rows only: with the columns of the grants, other rows are refused, or not found.
async fn only_the_rows_these_routes_write(db: &Db) {
    let message = |kind: &str, body: &str| {
        format!(
            r#"INSERT INTO "Message" (id, "conversationId", "senderProfileId", body, kind) VALUES ('own-forged', '{SELLS}', '{OTHER}', '{body}', '{kind}')"#
        )
    };
    let line = "✅ Đã chấp nhận · Offer accepted";
    let case = |role: &str, body: &str| {
        format!(
            r#"INSERT INTO "DisputeMessage" (id, "reportId", "senderRole", body) VALUES ('own-forged', 'own-alphamark-open', '{role}', '{body}')"#
        )
    };
    let bell = |kind: &str, url: &str| {
        format!(
            r#"INSERT INTO "Notification" (id, "recipientId", type, title, url) VALUES ('own-forged', '{BETA}', '{kind}', 'x', {url})"#
        )
    };
    let mut own = common::owner().await;
    let rows = format!(
        r#"INSERT INTO "Message" (id, "conversationId", "senderProfileId", body, kind, "offerStatus", "deletedAt") VALUES
             ('own-rule-open', '{SELLS}', '{OTHER}', 'x', 'offer', 'pending', NULL), ('own-rule-done', '{SELLS}', '{OTHER}', 'x', 'offer', 'declined', NULL),
             ('own-rule-text', '{SELLS}', '{OTHER}', 'x', 'text', NULL, NULL), ('own-rule-gone', '{SELLS}', '{OTHER}', 'x', 'text', NULL, now()),
             ('own-rule-card', '{SELLS}', '{OTHER}', '', 'visa_step', NULL, NULL);
           INSERT INTO "Notification" (id, "recipientId", type, title) VALUES ('own-rule-1', '{BETA}', 'trustpilot_invited', 'x'), ('own-rule-2', '{BETA}', 'job_apply_by_noticed', 'x')"#
    );
    own.execute(AssertSqlSafe(rows)).await.expect("rows");
    let refused = [
        message("offer", line),
        message("partner_welcome", line),
        message("visa_result", line),
        message("text", "x"),
        message("text", ""),
        message("text", &format!("{line} x")),
        message("text", &format!("{line}\n")),
        message("text", &format!("x\n{line}")),
        message("text", &format!("{line} — 1,000 đ, call me")),
        message("text", &format!("{line} — 0900000000 đ")),
        message("text", &format!("{line} — đ")),
        bell("system", "NULL"),
        bell("offer", "'/messages/x'"),
        bell("dispute", "NULL"),
        bell("dispute", "'/x'"),
        bell("dispute", "'/disputes/a/../../x'"),
        bell("dispute", "'https://probe.invalid/disputes/a'"),
        format!(
            r#"INSERT INTO "Report" (id, "reporterProfileId", reason, status) VALUES ('own-forged', '{ALPHA}', 'scam', 'confirmed')"#
        ),
        case("admin", "[[reported review ownreview01]] x"),
        case("system", "x"),
        case("system", "x\n[[reported review ownreview01]] x"),
        case("system", "[[reported listing ownreview01]] x"),
        case("system", "[[reported review own-review]] x"),
        case("system", "[[reported review ownreview01] x"),
        r#"UPDATE "Message" SET "offerStatus" = 'countered' WHERE id = 'own-rule-open'"#.to_owned(),
        r#"UPDATE "Message" SET "offerStatus" = 'accepted', "deletedAt" = now() WHERE id = 'own-rule-open'"#.to_owned(),
        r#"UPDATE "Message" SET "offerStatus" = 'accepted' WHERE id = 'own-rule-text'"#.to_owned(),
    ];
    for sql in refused {
        let error = sqlx::query(AssertSqlSafe(sql.clone()));
        let error = error.execute(db.one_write()).await.expect_err(&sql);
        assert!(
            error.to_string().contains("row-level security"),
            "{sql}: {error}"
        );
    }
    for sql in [
        r#"UPDATE "Message" SET "offerStatus" = 'accepted' WHERE id = 'own-rule-done'"#,
        r#"UPDATE "Message" SET "deletedAt" = NULL WHERE id = 'own-rule-gone'"#,
        r#"UPDATE "Message" SET "deletedAt" = now() WHERE id = 'own-rule-card'"#,
        r#"UPDATE "Report" SET "preScreen" = true WHERE id = 'own-betamark-done'"#,
        r#"DELETE FROM "Notification" WHERE id LIKE 'own-rule-%'"#,
    ] {
        let done = sqlx::query(sql).execute(db.one_write()).await.expect(sql);
        assert_eq!(done.rows_affected(), 0, "{sql}");
    }
    // A message somebody else has written, or one written before, moves no thread; an open case is not opened again.
    for sql in [
        "SELECT public.touch_thread('own-rule-text')".to_owned(),
        "SELECT public.touch_thread('nowhere')".to_owned(),
        format!("SELECT public.appeal_report('own-betamark-open', '{BETA}', 'x', NULL)"),
    ] {
        let sql = AssertSqlSafe(sql);
        let moved: bool = sqlx::query_scalar(sql)
            .fetch_one(db.one_write())
            .await
            .expect("asked");
        assert!(!moved);
    }
    own.execute(r#"DELETE FROM "Message" WHERE id LIKE 'own-rule-%'; DELETE FROM "Notification" WHERE id LIKE 'own-rule-%'"#)
        .await
        .expect("clear");
}

/// Without any one of them the route says so. What is saved before what follows it stays, as in TypeScript; everything else leaves nothing.
async fn each_right_is_needed(test: &mut Test, alpha: &str) {
    let offer = answer_to("own-offer-9", "accept").to_string();
    let chat = json!({ "conversationId": "own-alphamark-blocked", "reason": "scam" }).to_string();
    let review = json!({ "reviewId": "ownreview01", "reason": "scam" }).to_string();
    let listing = json!({ "listingId": "own-betamark-mine", "reason": "scam" }).to_string();
    let post = json!({ "postId": "ownpost01", "reason": "scam" }).to_string();
    let appeal = json!({ "reportId": "own-alphamark-done", "note": "not so" }).to_string();
    let (offers, unsend, hide) = (
        at("own-alphamark-blocked", "/offer"),
        at("own-alphamark-blocked", "/messages/own-text-9"),
        at("own-alphamark-blocked", ""),
    );
    let nothing = String::new();
    let function = |name: &str| format!("EXECUTE ON FUNCTION public.{name}");
    let column =
        |right: &str, name: &str, table: &str| format!(r#"{right} ("{name}") ON "{table}""#);
    let mut rights: Vec<(String, &str, &str, &str)> = Vec::new();
    for name in [
        "id",
        "conversationId",
        "senderProfileId",
        "kind",
        "offerAmount",
        "offerStatus",
    ] {
        rights.push((column("SELECT", name, "Message"), "POST", &offers, &offer));
    }
    for name in [
        "id",
        "conversationId",
        "senderProfileId",
        "body",
        "kind",
        "createdAt",
    ] {
        rights.push((column("INSERT", name, "Message"), "POST", &offers, &offer));
    }
    rights.push((
        column("UPDATE", "offerStatus", "Message"),
        "POST",
        &offers,
        &offer,
    ));
    rights.push((
        column("SELECT", "sellerProfileId", "Conversation"),
        "POST",
        &offers,
        &offer,
    ));
    rights.push((function("touch_thread(text)"), "POST", &offers, &offer));
    rights.push((
        function("blocked_between(uuid, uuid)"),
        "POST",
        &offers,
        &offer,
    ));
    rights.push((
        function("has_one_of_the_addresses(uuid, text[])"),
        "POST",
        &offers,
        &offer,
    ));
    rights.push((
        column("SELECT", "deletedAt", "Message"),
        "DELETE",
        &unsend,
        &nothing,
    ));
    rights.push((
        column("UPDATE", "deletedAt", "Message"),
        "DELETE",
        &unsend,
        &nothing,
    ));
    rights.push((
        column("SELECT", "messageId", "MessageReaction"),
        "DELETE",
        &unsend,
        &nothing,
    ));
    rights.push((
        r#"DELETE ON "MessageReaction""#.to_owned(),
        "DELETE",
        &unsend,
        &nothing,
    ));
    rights.push((
        function("newest_shown(uuid, text)"),
        "DELETE",
        &unsend,
        &nothing,
    ));
    rights.push((
        column("SELECT", "lastMessageAt", "Conversation"),
        "DELETE",
        &unsend,
        &nothing,
    ));
    rights.push((
        column("UPDATE", "lastMessageText", "Conversation"),
        "DELETE",
        &unsend,
        &nothing,
    ));
    for name in ["sellerDeletedAt", "sellerUnread"] {
        rights.push((
            column("UPDATE", name, "Conversation"),
            "DELETE",
            &hide,
            &nothing,
        ));
    }
    for name in [
        "id",
        "listingId",
        "conversationId",
        "reporterProfileId",
        "targetProfileId",
        "targetSellerId",
        "reason",
        "detail",
        "severity",
        "status",
        "evidenceUntil",
        "createdAt",
    ] {
        rights.push((column("INSERT", name, "Report"), "POST", REPORT, &chat));
    }
    for name in ["id", "reportId", "senderRole", "body", "createdAt"] {
        rights.push((
            column("INSERT", name, "DisputeMessage"),
            "POST",
            REPORT,
            &post,
        ));
    }
    rights.push((function("own_reporting(uuid)"), "POST", REPORT, &chat));
    rights.push((
        function("own_reports_about(uuid, text, text, uuid, text, text[])"),
        "POST",
        REPORT,
        &chat,
    ));
    rights.push((function("open_reports_on(text)"), "POST", REPORT, &listing));
    rights.push((function("reportable_review(text)"), "POST", REPORT, &review));
    rights.push((
        function("reportable_help_text(text, boolean)"),
        "POST",
        REPORT,
        &post,
    ));
    rights.push((
        function("own_reports_about_words(uuid, text, text[])"),
        "POST",
        REPORT,
        &post,
    ));
    rights.push((function("report_to_appeal(text)"), "POST", APPEAL, &appeal));
    rights.push((
        function("appeal_report(text, uuid, text, text)"),
        "POST",
        APPEAL,
        &appeal,
    ));

    // A chat of one's own shop, with an open offer and a text to take back; and nobody has reported anything.
    let fresh = format!(
        r#"DELETE FROM "Message" WHERE id = 'own-offer-9' OR id = 'own-text-9'; UPDATE "Conversation" SET "listingId" = 'own-alphamark-mine' WHERE id = 'own-alphamark-blocked';
           DELETE FROM "ForumUserBlock" WHERE "blockerProfileId" = '{ALPHA}'; DELETE FROM "Report" WHERE id NOT LIKE 'own-%'; UPDATE "Report" SET status = 'confirmed', "appealedAt" = NULL WHERE id = 'own-alphamark-done'"#
    );
    test.sql(&fresh).await;
    test.put("own-text-9", "own-alphamark-blocked", ALPHA, "text", 21)
        .await;
    test.put("own-offer-9", "own-alphamark-blocked", BLOCKED, "offer", 20)
        .await;
    test.handed_over().await;
    for (right, method, path, body) in rights {
        test.sql("DELETE FROM rl_window").await;
        let before = test.rows().await;
        test.sql(&format!("REVOKE {right} FROM eno_rust")).await;
        let refused = test.ask(method, path, By::App(alpha), "", body).await;
        test.sql(&format!("GRANT {right} TO eno_rust")).await;
        assert_eq!(
            refused.status, 500,
            "{right} is not needed for {method} {path}"
        );
        assert_eq!(test.rows().await, before, "{right}: {method} {path}");
    }
    assert!(test.handed_over().await.is_empty());

    // The notice comes after the save, and a failure of it takes nothing back.
    test.sql(&format!(
        r#"UPDATE "Profile" SET "falseReportStrikes" = 2 WHERE id = '{ALPHA}'"#
    ))
    .await;
    let mut after: Vec<String> = [
        "id",
        "recipientId",
        "type",
        "title",
        "body",
        "actorName",
        "url",
        "read",
        "createdAt",
    ]
    .map(|name| column("INSERT", name, "Notification"))
    .into();
    after.push(function("language_of(uuid)"));
    let prescreen = [
        column("SELECT", "id", "Report"),
        column("UPDATE", "preScreen", "Report"),
    ];
    for right in after.iter().chain(&prescreen) {
        test.sql(r#"DELETE FROM rl_window; DELETE FROM "Report" WHERE id NOT LIKE 'own-%'"#)
            .await;
        let bells = test.count("bell").await;
        test.sql(&format!("REVOKE {right} FROM eno_rust")).await;
        let filed = test
            .post(REPORT, alpha, serde_json::from_str(&chat).expect("body"))
            .await;
        test.sql(&format!("GRANT {right} TO eno_rust")).await;
        assert_eq!(filed.status, 201, "{right}");
        let said = !after.contains(right);
        assert_eq!(test.count("bell").await == bells, !said, "{right}");
        assert_eq!(test.count("report false").await, 1);
        let last = test.rows_of("report false").await.remove(0);
        assert_eq!(last.contains("true"), !said, "{right}: {last}");
    }
    test.handed_over().await;
    for right in [
        column("INSERT", "conversationId", "Notification"),
        column("INSERT", "listingId", "Notification"),
        function("called_in_a_notice(uuid)"),
    ] {
        test.sql(r#"UPDATE "Message" SET "offerStatus" = 'pending' WHERE id = 'own-offer-9'"#)
            .await;
        let bells = test.count("bell").await;
        test.sql(&format!("REVOKE {right} FROM eno_rust")).await;
        let answered = test
            .post(&offers, alpha, serde_json::from_str(&offer).expect("body"))
            .await;
        test.sql(&format!("GRANT {right} TO eno_rust")).await;
        assert_eq!(said(&answered), OK, "{right}");
        assert_eq!(test.count("bell").await, bells, "{right}");
        test.sql(r#"UPDATE "Message" SET "offerStatus" = 'declined' WHERE id = 'own-offer-9'"#)
            .await;
    }
    assert!(test.handed_over().await.is_empty());
    // "Is typing" never says that it failed.
    test.sql("DELETE FROM realtime.messages").await;
    let right = function("broadcast_typing(text, uuid)");
    test.sql(&format!("REVOKE {right} FROM eno_rust")).await;
    let quiet = test
        .ask("POST", &at(SELLS, "/typing"), By::App(alpha), "", "")
        .await;
    test.sql(&format!("GRANT {right} TO eno_rust")).await;
    assert_eq!((quiet.status, test.count("live").await), (204, 0));
    // As the buyer.
    for name in ["buyerDeletedAt", "buyerUnread"] {
        let right = column("UPDATE", name, "Conversation");
        test.sql(&format!("REVOKE {right} FROM eno_rust")).await;
        let refused = test.delete(&at(BUYS, ""), alpha).await;
        test.sql(&format!("GRANT {right} TO eno_rust")).await;
        assert_eq!(refused.status, 500, "{right}");
    }
}
