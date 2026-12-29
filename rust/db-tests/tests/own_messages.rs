//! Messages, offers, reactions and additions to a report, on real tables, with the service's own login and exactly the rights of
//! `scripts/db-gate/grants.toml`, through the whole server. A refusal writes nothing, a repeat writes and tells nothing twice, and a visitor who
//! leaves loses nothing.

mod common;
mod signed_in;

use std::time::Duration;

use eno_db::{Db, DbConfig};
use serde_json::{Value, json};
use signed_in::*;
use sqlx::{AssertSqlSafe, Connection, Executor};

/// Every row these routes may touch, as text. A realtime message is one that somebody's open page gets.
const ROWS: &str = r#"
    SELECT 'message ' || id || ' ' || kind || ' ' || coalesce("offerStatus", '-') || ' ' || ("deletedAt" IS NULL) || ' ' || body FROM "Message" WHERE id LIKE 'own-%'
    UNION ALL SELECT 'sent ' || "conversationId" || ' ' || "senderProfileId" || ' ' || kind || ' ' || coalesce("offerStatus", '-') || ' '
      || coalesce("offerAmount"::text, '-') || ' ' || coalesce("replyToId", '-') || ' ' || coalesce("metaJson", '-') || ' ' || body FROM "Message" WHERE id NOT LIKE 'own-%'
    UNION ALL SELECT 'chat ' || id || ' ' || "buyerUnread" || ' ' || "sellerUnread" || ' ' || coalesce("lastMessageText", '-') FROM "Conversation"
    UNION ALL SELECT 'bell ' || "recipientId" || ' ' || type || ' ' || title || ' ' || body FROM "Notification" WHERE id NOT LIKE 'own-%'
    UNION ALL SELECT 'report ' || id || ' ' || status || ' ' || coalesce(detail, '-') FROM "Report"
    UNION ALL SELECT 'reaction ' || "messageId" || ' ' || "profileId" || ' ' || emoji FROM "MessageReaction"
    UNION ALL SELECT 'claim ' || key FROM kv_store WHERE key LIKE 'msgid:%'
    UNION ALL SELECT 'live ' || event || ' ' || topic FROM realtime.messages
    ORDER BY 1"#;

const BUYS: &str = "/api/conversations/own-alphamark-buys/messages";
const SELLS: &str = "/api/conversations/own-alphamark-sells/messages";
const DESKS: &str = "/api/conversations/own-alphamark-never-shown/messages";
const ON_TEXT: &str = "/api/messages/own-text-1/reactions";
const ADDS: &str = "/api/reports/own-filed-open/supplement";

fn body(answer: &Answer) -> Value {
    serde_json::from_str(&answer.body).expect("json")
}

fn said(answer: &Answer) -> (u16, &str) {
    (answer.status, &answer.body)
}

fn error(code: &str) -> String {
    json!({ "error": code }).to_string()
}

impl Test {
    async fn count(&mut self, kind: &str) -> usize {
        self.rows_of(kind).await.len()
    }

    async fn put(&mut self, id: &str, thread: &str, from: &str, kind: &str) {
        let offer = if kind == "offer" {
            "'pending', 2500000"
        } else {
            "NULL, NULL"
        };
        self.sql(&format!(
            r#"INSERT INTO "Message" (id, "conversationId", "senderProfileId", body, kind, "offerStatus", "offerAmount")
               VALUES ('{id}', '{thread}', '{from}', '{id} text', '{kind}', {offer})"#
        ))
        .await;
    }

    async fn fresh(&mut self) {
        self.sql("DELETE FROM rl_window; DELETE FROM realtime.messages")
            .await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_is_sent_once() {
    let mut test = Test::new(ROWS).await;
    test.sql(&format!(
        r#"DELETE FROM "MessageReaction"; DELETE FROM "Notification" WHERE id NOT LIKE 'own-%'; DELETE FROM kv_store WHERE key LIKE 'msgid:%';
           DELETE FROM "Report" WHERE id = 'own-filed-open';
           INSERT INTO "Report" (id, "targetProfileId", "reporterProfileId", reason, detail, severity, status) VALUES ('own-filed-open', '{BETA}', '{ALPHA}', 'spam', 'filed', 'minor', 'open')"#
    ))
    .await;
    test.put("own-text-1", "own-alphamark-buys", OTHER, "text")
        .await;
    test.fresh().await;
    let (alpha, other) = (test.stand.sign_in(ALPHA), test.stand.sign_in(OTHER));
    let stranger = test.stand.sign_in(BETA);
    refusals_write_nothing(&mut test, &alpha, &stranger).await;
    support_threads(&mut test, &alpha, &stranger).await;
    texts(&mut test, &alpha, &other).await;
    offers(&mut test, &alpha, &other).await;
    a_teacher_who_has_not_answered(&mut test, &alpha).await;
    leaving(&mut test, &alpha).await;
    reactions(&mut test, &alpha, &other).await;
    additions(&mut test, &alpha).await;
    what_the_login_itself_may_do().await;
    each_right_is_needed(&mut test, &alpha).await;
}

async fn refusals_write_nothing(test: &mut Test, alpha: &str, stranger: &str) {
    let before = test.rows().await;
    let hello = json!({ "body": "hello", "clientId": "refused" });
    let heart = json!({ "emoji": "❤️" });
    let more = json!({ "text": "one more thing" });
    for (path, body) in [(BUYS, &hello), (ON_TEXT, &heart), (ADDS, &more)] {
        let body = body.to_string();
        let foreign = "Origin: https://probe.invalid\r\n";
        let refused = test.ask("POST", path, By::App(alpha), foreign, &body).await;
        assert_eq!(refused.status, 403, "{path}");
        let guest = test.ask("POST", path, By::Nobody, "", &body).await;
        assert_eq!(said(&guest), (401, &*error("auth_required")), "{path}");
        let refused = test.ask("POST", path, By::App(stranger), "", &body).await;
        assert_eq!(said(&refused), (403, &*error("forbidden")), "{path}");
    }
    for (path, body, status, code) in [
        (BUYS, json!({}), 400, "empty"),
        (BUYS, json!({ "body": "  " }), 400, "empty"),
        (BUYS, json!({ "offerAmount": 0.4 }), 400, "empty"),
        (
            "/api/conversations/nowhere/messages",
            hello.clone(),
            404,
            "not_found",
        ),
        (ON_TEXT, json!({ "emoji": "x" }), 400, "bad_request"),
        (
            "/api/messages/nowhere/reactions",
            heart.clone(),
            403,
            "forbidden",
        ),
        (ADDS, json!({ "text": "no" }), 400, "missing_fields"),
        (
            "/api/reports/nowhere/supplement",
            more.clone(),
            404,
            "not_found",
        ),
        (
            "/api/reports/own-alphamark-open/supplement",
            more.clone(),
            403,
            "forbidden",
        ),
    ] {
        let refused = test.post(path, alpha, body.clone()).await;
        assert_eq!(said(&refused), (status, &*error(code)), "{path} {body}");
    }
    // A suspended account, somebody blocked: before anything is written, and the claim on the id is given back.
    let state = |state: &str| {
        format!(r#"UPDATE "Profile" SET "enforcementState" = '{state}' WHERE id = '{ALPHA}'"#)
    };
    test.sql(&state("suspended")).await;
    let refused = test.post(BUYS, alpha, hello.clone()).await;
    assert_eq!(body(&refused)["error"], "account_suspended");
    test.sql(&state("throttled")).await;
    test.sql(&format!(
        r#"INSERT INTO "ForumUserBlock" ("blockerProfileId", "blockedProfileId") VALUES ('{OTHER}', '{ALPHA}')"#
    ))
    .await;
    for (path, body) in [(BUYS, &hello), (ON_TEXT, &heart)] {
        let refused = test.post(path, alpha, body.clone()).await;
        assert_eq!(said(&refused), (403, &*error("blocked")), "{path}");
    }
    test.sql(&format!(
        r#"DELETE FROM "ForumUserBlock" WHERE "blockedProfileId" = '{ALPHA}'"#
    ))
    .await;
    // An offer on something sold, and on a fixed price: Next counts that one, for the buyer alone.
    let offer = json!({ "offerAmount": 1000, "clientId": "refused" });
    let set =
        |what: &str| format!(r#"UPDATE "Listing" SET {what} WHERE id = 'own-alphamark-saved'"#);
    test.sql(&set("status = 'sold'")).await;
    let refused = test.post(BUYS, alpha, offer.clone()).await;
    assert_eq!(said(&refused), (409, &*error("listing_unavailable")));
    assert!(test.handed_over().await.is_empty());
    test.sql(&set("status = 'active', negotiable = false"))
        .await;
    let refused = test.post(BUYS, alpha, offer).await;
    assert_eq!(said(&refused), (409, &*error("not_negotiable")));
    assert_eq!(
        test.handed_over().await,
        [json!({ "fixedPriceOfferBy": ALPHA, "in": "own-alphamark-buys" })]
    );
    test.sql(&set("negotiable = true")).await;
    assert_eq!(test.rows().await, before);
}

/// Staff in a support thread are handed on before anything is counted, whatever they send. The visitor writes here, and nobody else does.
async fn support_threads(test: &mut Test, alpha: &str, stranger: &str) {
    test.sql(&format!(
        r#"INSERT INTO "Seller" (id, name) VALUES ('eno-support-desk', 'eno') ON CONFLICT (id) DO NOTHING;
           INSERT INTO "Conversation" (id, "buyerProfileId", "sellerId") VALUES ('own-support', '{ALPHA}', 'eno-support-desk')"#
    ))
    .await;
    test.fresh().await;
    let path = "/api/conversations/own-support/messages";
    let staff = test.stand.sign_in(STAFF);
    let before = test.rows().await;
    for (by, body) in [
        (
            By::Browser(&staff),
            r#"{"body":"an answer","clientId":"s"}"#,
        ),
        (By::App(&staff), r#"{"offerAmount":5}"#),
        (By::Browser(&staff), "no JSON"),
    ] {
        let answer = test.ask("POST", path, by, "", body).await;
        assert_eq!(said(&answer), (200, ""), "{by:?}");
        assert_eq!(answer.header("x-accel-redirect"), ["@eno_rs_to_next"]);
        for name in ["set-cookie", "cache-control", "content-type"] {
            assert!(answer.header(name).is_empty(), "{name}: {}", answer.head);
        }
    }
    let counted: i64 = sqlx::query_scalar("SELECT count(*) FROM rl_window")
        .fetch_one(&mut test.owner)
        .await
        .expect("counters");
    assert_eq!(counted, 0);
    let elsewhere = test.ask("POST", BUYS, By::Browser(&staff), "", r#"{"body":"x"}"#);
    assert_eq!(said(&elsewhere.await), (403, &*error("forbidden")));
    let refused = test.post(path, stranger, json!({ "body": "x" })).await;
    assert_eq!(said(&refused), (403, &*error("forbidden")));
    assert_eq!(test.rows().await, before);
    let sent = test
        .post(path, alpha, json!({ "body": "my question" }))
        .await;
    assert_eq!(sent.status, 200, "{}", sent.body);
    assert_eq!(test.handed_over().await.len(), 1);
    test.sql(r#"DELETE FROM "Message" WHERE "conversationId" = 'own-support'"#)
        .await;
}

async fn texts(test: &mut Test, alpha: &str, other: &str) {
    test.fresh().await;
    let was: String = sqlx::query_scalar(
        r#"SELECT to_char("lastMessageAt", 'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"') FROM "Conversation" WHERE id = 'own-alphamark-buys'"#,
    )
    .fetch_one(&mut test.owner)
    .await
    .expect("time");
    // Two taps at the same moment and one later, with the id the app gave the message.
    let hello = json!({ "body": " hello ", "clientId": "c1", "replyToId": "own-text-1" });
    let (one, two) = tokio::join!(
        test.post(BUYS, alpha, hello.clone()),
        test.post(BUYS, alpha, hello.clone())
    );
    let later = test.post(BUYS, alpha, hello.clone()).await;
    assert_eq!(later.status, 200);
    let sent = body(&later);
    for answer in [&one, &two] {
        assert!(
            answer.status == 200 && body(answer) == sent
                || said(answer) == (409, &*error("send_in_flight")),
            "{answer:?}"
        );
    }
    assert_eq!(
        (&sent["body"], &sent["mine"], &sent["kind"]),
        (&json!("hello"), &json!(true), &json!("text"))
    );
    let quote =
        json!({ "id": "own-text-1", "body": "own-text-1 text", "mine": false, "deleted": false });
    assert_eq!(sent["replyTo"], quote);
    assert_eq!(
        test.rows_of("sent").await,
        [format!(
            "sent own-alphamark-buys {ALPHA} text - - own-text-1 - hello"
        )]
    );
    assert_eq!(
        test.rows_of("chat own-alphamark-buys").await,
        ["chat own-alphamark-buys 2 6 hello"]
    );
    assert_eq!(
        test.count("live new_message convo:own-alphamark-buys")
            .await,
        1
    );
    // A text rings no bell and sends no push; Next hears of it once, with the time of the message before it.
    assert_eq!(test.count("bell").await, 0);
    assert_eq!(
        test.handed_over().await,
        [json!({ "sent": sent["id"], "before": was })]
    );

    // Next has the claim: it is saving the same message now.
    test.sql(&format!(
        r#"INSERT INTO kv_store (key, value, expires_at) VALUES ('msgid:own-alphamark-buys:{ALPHA}:c2', '"pending"', now() + interval '1 minute')"#
    ))
    .await;
    let waits = test
        .post(BUYS, alpha, json!({ "body": "x", "clientId": "c2" }))
        .await;
    assert_eq!(said(&waits), (409, &*error("send_in_flight")));

    // The other side; a message of another thread is no quote, and one taken back is none either.
    test.sql(r#"UPDATE "Message" SET "deletedAt" = now() WHERE id = 'own-text-1'"#)
        .await;
    for quoted in ["own-alphamark-m", "own-text-1", "nowhere"] {
        let answer = test
            .post(
                SELLS.replace("sells", "buys").as_str(),
                other,
                json!({ "body": "an answer", "replyToId": quoted }),
            )
            .await;
        assert_eq!(
            (answer.status, &body(&answer)["replyTo"]),
            (200, &Value::Null),
            "{quoted}"
        );
    }
    test.sql(r#"UPDATE "Message" SET "deletedAt" = NULL WHERE id = 'own-text-1'"#)
        .await;
    assert_eq!(
        test.rows_of("chat own-alphamark-buys").await,
        ["chat own-alphamark-buys 5 6 an answer"]
    );
    assert_eq!(test.handed_over().await.len(), 3);
    // Letters outside the basic plane, and a text above the limit.
    let long = "😀".repeat(1500);
    let answer = test.post(BUYS, alpha, json!({ "body": long })).await;
    assert_eq!(body(&answer)["body"], "😀".repeat(1000));
    assert_eq!(
        test.rows_of("chat own-alphamark-buys").await,
        [format!("chat own-alphamark-buys 5 7 {}", "😀".repeat(70))]
    );
    test.handed_over().await;
}

async fn offers(test: &mut Test, alpha: &str, other: &str) {
    test.fresh().await;
    test.sql(r#"DELETE FROM "Message" WHERE id NOT LIKE 'own-%'"#)
        .await;
    // Two at the same moment, each side one: the later one counters the earlier, whichever that is.
    let (one, two) = tokio::join!(
        test.post(
            BUYS,
            alpha,
            json!({ "offerAmount": "1500000", "body": "today?" })
        ),
        test.post(BUYS, other, json!({ "offerAmount": 1_700_000.4 }))
    );
    assert_eq!((one.status, two.status), (200, 200), "{one:?} {two:?}");
    let sent = test.rows_of("sent").await;
    for part in [" countered ", " pending "] {
        assert_eq!(
            sent.iter().filter(|row| row.contains(part)).count(),
            1,
            "{sent:?}"
        );
    }
    assert!(
        sent.contains(&format!(
            "sent own-alphamark-buys {ALPHA} offer pending 1500000 - - today?"
        )) || sent.contains(&format!(
            "sent own-alphamark-buys {ALPHA} offer countered 1500000 - - today?"
        )),
        "{sent:?}"
    );
    let mut bells = test.rows_of("bell").await;
    bells.sort_unstable();
    assert_eq!(bells.len(), 2);
    assert!(
        bells.iter().any(
            |bell| bell.starts_with(&format!("bell {OTHER} offer alphamark name "))
                && bell.ends_with("1,500,000 đ — today?")
        ),
        "{bells:?}"
    );
    let told = test.handed_over().await;
    let pushes: Vec<&Value> = told.iter().filter(|told| told["to"].is_string()).collect();
    assert_eq!((told.len(), pushes.len()), (4, 2), "{told:?}");
    assert_eq!(pushes[0]["push"]["url"], "/messages/own-alphamark-buys");
    assert_eq!(test.count("live new_message").await, 2);
}

/// Two messages until the teacher answers, also of two at the same moment.
async fn a_teacher_who_has_not_answered(test: &mut Test, alpha: &str) {
    test.sql(&format!(
        r#"DELETE FROM "Message" WHERE "conversationId" = 'own-alphamark-buys' AND "senderProfileId" = '{OTHER}';
           DELETE FROM "Message" WHERE id NOT LIKE 'own-%';
           UPDATE "Listing" SET "listingType" = 'teacher' WHERE id = 'own-alphamark-saved'"#
    ))
    .await;
    test.fresh().await;
    let texts = ["one", "two", "three", "four"].map(|text| json!({ "body": text }));
    let [a, b, c, d] = texts.map(|text| test.post(BUYS, alpha, text));
    let (a, b, c, d) = tokio::join!(a, b, c, d);
    let mut answers = [a.status, b.status, c.status, d.status];
    answers.sort_unstable();
    assert_eq!(answers, [200, 200, 429, 429]);
    assert_eq!(test.count("sent").await, 2);
    let refused = test.post(BUYS, alpha, json!({ "body": "five" })).await;
    assert_eq!(said(&refused), (429, &*error("teacher_awaiting_reply")));
    test.sql(r#"UPDATE "Listing" SET "listingType" = 'sell' WHERE id = 'own-alphamark-saved'"#)
        .await;
    test.put("own-text-1", "own-alphamark-buys", OTHER, "text")
        .await;
    test.handed_over().await;
}

/// The visitor leaves while the thread's row is held.
async fn leaving(test: &mut Test, alpha: &str) {
    test.fresh().await;
    test.sql(r#"DELETE FROM "Message" WHERE id NOT LIKE 'own-%'"#)
        .await;
    let mut next = common::owner().await;
    let mut tx = next.begin().await.expect("begin");
    tx.execute(r#"SELECT 1 FROM "Conversation" WHERE id = 'own-alphamark-buys' FOR UPDATE"#)
        .await
        .expect("hold");
    let mut line = test.line().await;
    let text = json!({ "body": "on my way", "clientId": "c9" });
    line.send_body("POST", BUYS, By::App(alpha), "", &text.to_string())
        .await;
    tokio::time::sleep(Duration::from_millis(700)).await;
    drop(line);
    tokio::time::sleep(Duration::from_millis(300)).await;
    tx.commit().await.expect("commit");
    assert_eq!(test.handed_over().await.len(), 1);
    assert_eq!(test.count("sent").await, 1);
    // The app asks again, and reads that it was sent.
    let again = test.post(BUYS, alpha, text).await;
    assert_eq!(
        (again.status, &body(&again)["body"]),
        (200, &json!("on my way"))
    );
    assert_eq!(test.count("sent").await, 1);
    assert!(test.handed_over().await.is_empty());
}

async fn reactions(test: &mut Test, alpha: &str, other: &str) {
    test.fresh().await;
    let [heart, thumb] = ["❤️", "👍"].map(|emoji| json!({ "emoji": emoji }));
    let set = test.post(ON_TEXT, alpha, heart.clone()).await;
    assert_eq!(
        said(&set),
        (
            200,
            r#"{"reactions":[{"emoji":"❤️","count":1,"mine":true}]}"#
        )
    );
    let theirs = test.post(ON_TEXT, other, heart.clone()).await;
    assert_eq!(body(&theirs)["reactions"][0]["count"], 2);
    // The rights name each emoji too: all of the list pass.
    let list = include_str!("../../../src/lib/reactions.ts");
    let all: Vec<_> = list
        .lines()
        .filter_map(|line| line.strip_prefix("  { emoji: '")?.split('\'').next())
        .collect();
    assert_eq!(all.len(), 47);
    for emoji in all.iter().skip(1) {
        test.sql("DELETE FROM rl_window").await;
        let set = test.post(ON_TEXT, alpha, json!({ "emoji": emoji })).await;
        assert_eq!(set.status, 200, "{emoji}");
        assert_eq!(test.count(&format!("reaction own-text-1 {ALPHA}")).await, 1);
    }
    let instead = test.post(ON_TEXT, alpha, thumb.clone()).await;
    assert_eq!(
        body(&instead)["reactions"].as_array().map(Vec::len),
        Some(2)
    );
    assert_eq!(test.count(&format!("reaction own-text-1 {ALPHA}")).await, 1);
    // Blocked: one's own may go, a new one may not come.
    let block = format!(
        r#"INSERT INTO "ForumUserBlock" ("blockerProfileId", "blockedProfileId") VALUES ('{OTHER}', '{ALPHA}')"#
    );
    test.sql(&block).await;
    assert_eq!(test.post(ON_TEXT, alpha, heart.clone()).await.status, 403);
    assert_eq!(test.post(ON_TEXT, alpha, thumb.clone()).await.status, 200);
    assert_eq!(test.count(&format!("reaction own-text-1 {ALPHA}")).await, 0);
    test.sql(&format!(
        r#"DELETE FROM "ForumUserBlock" WHERE "blockedProfileId" = '{ALPHA}'"#
    ))
    .await;
    // Next takes the message back at that moment.
    let mut next = common::owner().await;
    let mut tx = next.begin().await.expect("begin");
    tx.execute(r#"UPDATE "Message" SET "deletedAt" = now() WHERE id = 'own-text-1'"#)
        .await
        .expect("take back");
    let theirs = async {
        tokio::time::sleep(Duration::from_millis(700)).await;
        tx.commit().await.expect("commit");
    };
    let (late, ()) = tokio::join!(test.post(ON_TEXT, alpha, heart), theirs);
    assert_eq!(said(&late), (403, &*error("forbidden")));
    assert_eq!(test.count(&format!("reaction own-text-1 {ALPHA}")).await, 0);
    test.sql(r#"UPDATE "Message" SET "deletedAt" = NULL WHERE id = 'own-text-1'"#)
        .await;
    assert!(test.handed_over().await.is_empty());
}

async fn additions(test: &mut Test, alpha: &str) {
    test.fresh().await;
    let more = |text: &str| json!({ "text": text });
    let (one, two) = tokio::join!(
        test.post(ADDS, alpha, more("the first")),
        test.post(ADDS, alpha, more("the second"))
    );
    assert_eq!(
        (said(&one), said(&two)),
        ((200, r#"{"ok":true}"#), (200, r#"{"ok":true}"#))
    );
    let detail = |rows: Vec<String>| rows[0].clone();
    let kept = detail(test.rows_of("report own-filed-open").await);
    assert!(
        kept.starts_with("report own-filed-open open filed\n\n[Update 20"),
        "{kept}"
    );
    assert!(
        kept.contains("]\nthe first") && kept.contains("]\nthe second"),
        "{kept}"
    );
    // Full: 6,000 units, of which an emoji is two.
    for (filed, status) in [(2984, 200), (2985, 413)] {
        test.sql(&format!(
            r#"UPDATE "Report" SET detail = repeat('😀', {filed}) WHERE id = 'own-filed-open'"#
        ))
        .await;
        let added = test.post(ADDS, alpha, more("abc")).await;
        assert_eq!(added.status, status, "{filed}: {}", added.body);
    }
    // Next decides at that moment.
    let mut next = common::owner().await;
    let mut tx = next.begin().await.expect("begin");
    tx.execute(r#"UPDATE "Report" SET status = 'confirmed' WHERE id = 'own-filed-open'"#)
        .await
        .expect("decide");
    let decided = async {
        tokio::time::sleep(Duration::from_millis(700)).await;
        tx.commit().await.expect("commit");
    };
    let (closed, ()) = tokio::join!(test.post(ADDS, alpha, more("too late")), decided);
    assert_eq!(said(&closed), (409, &*error("already_resolved")));
    test.sql(
        r#"UPDATE "Report" SET status = 'open', detail = 'filed' WHERE id = 'own-filed-open'"#,
    )
    .await;
}

async fn what_the_login_itself_may_do() {
    let url = common::url("eno_rust");
    let db = Db::open(&DbConfig::new(&url).expect("url")).expect("open");
    let insert = |columns: &str, values: &str| {
        format!(
            r#"INSERT INTO "Message" (id, "conversationId", "senderProfileId", body, {columns}) VALUES ('own-rule-1', 'own-alphamark-buys', '{ALPHA}', 'x', {values})"#
        )
    };
    let react = |emoji: &str| {
        format!(
            r#"INSERT INTO "MessageReaction" (id, "messageId", "profileId", emoji) VALUES ('own-rule-1', 'own-text-1', '{ALPHA}', '{emoji}')"#
        )
    };
    let say = |who: &str, thread: &str, session: &str, rest: &str| {
        format!(
            "SELECT at FROM public.send_message('own-rule-1', '{thread}', '{who}', {session}, {rest}, NULL)"
        )
    };
    let offer = |amount: &str| {
        let rest = format!("'x', true, {amount}");
        say(ALPHA, "own-alphamark-buys", "gen_random_uuid()", &rest)
    };
    for (sql, why) in [
        (insert("kind", "'text'"), "row-level security"),
        (
            insert(
                r#"kind, "offerAmount", "offerStatus""#,
                "'offer', 5, 'pending'",
            ),
            "permission denied",
        ),
        (
            insert(r#"kind, "replyToId""#, "'text', 'own-text-1'"),
            "permission denied",
        ),
        (
            say(
                ALPHA,
                "own-alphamark-buys",
                "gen_random_uuid()",
                "'x', true, 0",
            ),
            "not a message",
        ),
        (
            say(
                ALPHA,
                "own-alphamark-buys",
                "gen_random_uuid()",
                "'x', false, 5",
            ),
            "not a message",
        ),
        (offer("'NaN'"), "not a message"),
        (offer("'Infinity'"), "not a message"),
        (offer("1e12 + 1"), "not a message"),
        (offer("0.5"), "not a message"),
        (offer("1.5"), "not a message"),
        (offer("NULL"), "not a message"),
        (
            say(
                ALPHA,
                "own-alphamark-buys",
                "gen_random_uuid()",
                "'', false, NULL",
            ),
            "not a message",
        ),
        (
            say(
                ALPHA,
                "own-alphamark-buys",
                "gen_random_uuid()",
                "repeat('x', 2001), false, NULL",
            ),
            "not a message",
        ),
        (
            say(
                ALPHA,
                "own-alphamark-buys",
                "gen_random_uuid()",
                "NULL, false, NULL",
            ),
            "not a message",
        ),
        (insert("kind", "'visa_result'"), "row-level security"),
        (insert("kind", "'partner_welcome'"), "row-level security"),
        (
            insert(r#"kind, "metaJson""#, "'text', '{}'"),
            "permission denied",
        ),
        (react("<b>"), "row-level security"),
        (
            r#"UPDATE "MessageReaction" SET emoji = 'x'"#.to_owned(),
            "permission denied",
        ),
        (
            r#"SELECT body FROM "Message""#.to_owned(),
            "permission denied",
        ),
        (
            r#"SELECT "replyToId" FROM "Message""#.to_owned(),
            "permission denied",
        ),
        (
            r#"SELECT detail FROM "Report""#.to_owned(),
            "permission denied",
        ),
        (
            r#"UPDATE "Report" SET detail = 'x'"#.to_owned(),
            "permission denied",
        ),
        (
            r#"SELECT "visaApplicationId" FROM "Conversation""#.to_owned(),
            "permission denied",
        ),
        (
            format!(
                "SELECT public.supplement_report('own-filed-open', '{ALPHA}', gen_random_uuid(), 'no block')"
            ),
            "not an addition",
        ),
    ] {
        let refused = sqlx::query(AssertSqlSafe(sql.clone()))
            .execute(db.one_write())
            .await;
        let refused = refused.expect_err(&sql).to_string();
        assert!(refused.contains(why), "{sql}: {refused}");
    }
    // Words in a person's name need a session of that person and a thread that person is in.
    let own = |who: &str| format!("(SELECT id FROM auth.sessions WHERE user_id = '{who}' LIMIT 1)");
    let mut owner = common::owner().await;
    for (who, thread, session, why) in [
        (
            ALPHA,
            "own-alphamark-buys",
            "gen_random_uuid()".to_owned(),
            "no_session",
        ),
        (ALPHA, "own-alphamark-buys", "NULL".to_owned(), "no_session"),
        (ALPHA, "own-alphamark-buys", own(BETA), "no_session"),
        (BETA, "own-alphamark-buys", own(BETA), "forbidden"),
        (ALPHA, "nowhere", own(ALPHA), "forbidden"),
        (BETA, "own-support", own(BETA), "forbidden"),
        (STAFF, "own-support", own(STAFF), "forbidden"),
    ] {
        // The owner reads the sessions for the test; the function is the same.
        let sql =
            say(who, thread, &session, "'x', false, NULL").replace("SELECT at", "SELECT refused");
        let refused: String = sqlx::query_scalar(AssertSqlSafe(sql))
            .fetch_one(&mut owner)
            .await
            .expect("asked");
        assert_eq!(refused, why, "{who} {thread} {session}");
    }
    let added = format!(
        "SELECT public.supplement_report('own-filed-open', '{ALPHA}', {}, '[Update 2026-01-01 00:00]' || chr(10) || 'x')",
        own(BETA)
    );
    let added: String = sqlx::query_scalar(AssertSqlSafe(added))
        .fetch_one(&mut owner)
        .await
        .expect("asked");
    assert_eq!(added, "no_session");
    let hold = format!("SELECT public.hold_message('own-text-1', '{BETA}')");
    let held: bool = sqlx::query_scalar(AssertSqlSafe(hold))
        .fetch_one(db.one_write())
        .await
        .expect("asked");
    assert!(!held);
}

/// Without any one of them the route says so and writes nothing.
async fn each_right_is_needed(test: &mut Test, alpha: &str) {
    let function = |name: &str| format!("EXECUTE ON FUNCTION public.{name}");
    let column =
        |right: &str, name: &str, table: &str| format!(r#"{right} ("{name}") ON "{table}""#);
    let text = json!({ "body": "x", "replyToId": "own-text-1" });
    let heart = json!({ "emoji": "🔥" });
    let more = json!({ "text": "more" });
    let mut rights = Vec::new();
    for name in ["id", "conversationId", "deletedAt"] {
        rights.push((column("SELECT", name, "Message"), BUYS, &text));
    }
    for name in ["sellerProfileId", "lastMessageAt"] {
        rights.push((column("SELECT", name, "Conversation"), BUYS, &text));
    }
    for name in [
        "send_message(text, text, uuid, uuid, text, boolean, double precision, text)",
        "blocked_between(uuid, uuid)",
        "has_one_of_the_addresses(uuid, text[])",
    ] {
        rights.push((function(name), BUYS, &text));
    }
    for name in ["id", "messageId", "profileId", "emoji", "createdAt"] {
        rights.push((column("INSERT", name, "MessageReaction"), ON_TEXT, &heart));
    }
    for name in ["messageId", "profileId", "emoji"] {
        rights.push((column("SELECT", name, "MessageReaction"), ON_TEXT, &heart));
    }
    rights.push((r#"DELETE ON "MessageReaction""#.to_owned(), ON_TEXT, &heart));
    rights.push((function("hold_message(text, uuid)"), ON_TEXT, &heart));
    rights.push((
        function("supplement_report(text, text, uuid, text)"),
        ADDS,
        &more,
    ));
    test.sql(r#"DELETE FROM "MessageReaction""#).await;
    test.handed_over().await;
    let before = test.rows().await;
    for (right, path, body) in rights {
        test.sql("DELETE FROM rl_window").await;
        test.sql(&format!("REVOKE {right} FROM eno_rust")).await;
        let refused = test.post(path, alpha, body.clone()).await;
        test.sql(&format!("GRANT {right} TO eno_rust")).await;
        assert_eq!(said(&refused), (500, &*error("internal_error")), "{right}");
        assert_eq!(test.rows().await, before, "{right}");
    }
    assert!(test.handed_over().await.is_empty());
    // The app on an iPhone, and a teacher's thread: asked in these cases only. It ends with a refusal without the right, and is taken with it.
    let (words, iphone) = (
        text.to_string(),
        "User-Agent: EnoNativeApp/2.0 (iPhone)\r\n",
    );
    let sent = async |test: &Test, device: &str| {
        let answer = test.ask("POST", BUYS, By::App(alpha), device, &words);
        answer.await.status
    };
    let right = function("has_visa_case(text)");
    test.sql(&format!("REVOKE {right} FROM eno_rust")).await;
    assert_eq!(sent(test, iphone).await, 500);
    test.sql(&format!("GRANT {right} TO eno_rust")).await;
    let case = async |test: &mut Test, case: &str| {
        test.sql(&format!(
            r#"UPDATE "Conversation" SET "visaApplicationId" = {case} WHERE id = 'own-alphamark-buys'"#
        ))
        .await;
    };
    case(test, "'00000000-0000-4000-8000-00000000ca5e'").await;
    assert_eq!(sent(test, iphone).await, 403);
    assert_eq!(sent(test, "").await, 200);
    case(test, "NULL").await;
    test.fresh().await;
    assert_eq!(sent(test, iphone).await, 200);
    test.fresh().await;
    test.sql(r#"UPDATE "Listing" SET "listingType" = 'teacher' WHERE id = 'own-alphamark-saved'"#)
        .await;
    let right = function("said_last(text, uuid, text)");
    test.sql(&format!("REVOKE {right} FROM eno_rust")).await;
    let refused = test.post(BUYS, alpha, text.clone()).await;
    test.sql(&format!("GRANT {right} TO eno_rust")).await;
    assert_eq!(refused.status, 500);
    test.sql(r#"UPDATE "Listing" SET "listingType" = 'sell' WHERE id = 'own-alphamark-saved'"#)
        .await;
    // A desk's thread that this site does not show is still one the person is in.
    assert_eq!(test.post(DESKS, alpha, text).await.status, 200);
}
