//! Opening a chat, which marks it as read, and beginning one: on real tables, with the service's own login and exactly the rights of
//! `scripts/db-gate/grants.toml`, through the whole server. A look marks nothing, a second tap begins nothing twice, what Next answers is handed
//! on before anything is written, and nobody reads or begins in another's name.

mod common;
mod signed_in;

use std::{sync::atomic::Ordering, time::Duration};

use eno_db::{Db, DbConfig};
use serde_json::{Value, json};
use signed_in::*;
use sqlx::{AssertSqlSafe, Connection, Executor};

const ROWS: &str = r#"
    SELECT 'chat ' || id || ' ' || coalesce("listingId", '-') || ' ' || "buyerUnread" || ' ' || "sellerUnread" FROM "Conversation" WHERE id LIKE 'own-%'
    UNION ALL SELECT 'new ' || coalesce("listingId", '-') || ' ' || "buyerProfileId" || ' ' || "sellerId" || ' ' || coalesce("sellerProfileId"::text, '-') || ' '
      || "buyerUnread" || ' ' || "sellerUnread" FROM "Conversation" WHERE id NOT LIKE 'own-%'
    UNION ALL SELECT 'sent ' || "senderProfileId" || ' ' || kind || ' ' || coalesce("offerAmount"::text, '-') || ' ' || body FROM "Message" WHERE id NOT LIKE 'own-%'
    UNION ALL SELECT 'bell ' || id || ' ' || read FROM "Notification" WHERE id LIKE 'own-%'
    UNION ALL SELECT 'rang ' || "recipientId" || ' ' || type FROM "Notification" WHERE id NOT LIKE 'own-%'
    ORDER BY 1"#;

const BUYS: &str = "/api/conversations/own-alphamark-buys";
const SELLS: &str = "/api/conversations/own-alphamark-sells";
const OPEN: &str = "/api/conversations/own-alphamark-buys?opened=1";
const BEGIN: &str = "/api/conversations";

fn body(answer: &Answer) -> Value {
    serde_json::from_str(&answer.body).expect("json")
}

fn said(answer: &Answer) -> (u16, &str) {
    (answer.status, &answer.body)
}

fn error(code: &str) -> String {
    json!({ "error": code }).to_string()
}

fn about(listing: &str, message: &str) -> Value {
    json!({ "listingId": listing, "message": message })
}

impl Test {
    async fn look(&self, path: &str, by: By<'_>) -> Answer {
        self.line().await.get(path, by).await
    }

    async fn counted(&mut self) -> i64 {
        let counted = sqlx::query_scalar("SELECT count(*) FROM rl_window");
        counted.fetch_one(&mut self.owner).await.expect("counters")
    }

    /// Without the threads that a test began.
    async fn fresh(&mut self) {
        self.sql(
            r#"DELETE FROM rl_window; DELETE FROM "Notification" WHERE id NOT LIKE 'own-%'; DELETE FROM "Conversation" WHERE id NOT LIKE 'own-%'"#,
        )
        .await;
        self.handed_over().await;
    }

    async fn unread(&mut self) {
        self.sql(&format!(
            r#"UPDATE "Conversation" SET "buyerUnread" = 2 WHERE id = 'own-alphamark-buys';
               DELETE FROM "Notification" WHERE id LIKE 'own-t-%';
               INSERT INTO "Notification" (id, "recipientId", type, title, body, "conversationId") VALUES
                 ('own-t-mine', '{ALPHA}', 'message', 't', 'b', 'own-alphamark-buys'), ('own-t-theirs', '{OTHER}', 'message', 't', 'b', 'own-alphamark-buys'),
                 ('own-t-else', '{ALPHA}', 'message', 't', 'b', 'own-alphamark-sells')"#
        ))
        .await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_chat_is_opened_and_begun() {
    let mut test = Test::new(ROWS).await;
    let (alpha, beta) = (test.stand.sign_in(ALPHA), test.stand.sign_in(BETA));
    test.fresh().await;
    reading(&mut test, &alpha, &beta).await;
    one_lands_while_reading(&mut test, &alpha).await;
    for_next(&mut test, &alpha).await;
    beginning(&mut test, &alpha).await;
    refusals_write_nothing(&mut test, &alpha).await;
    moving(&mut test, &alpha).await;
    at_once_and_leaving(&mut test, &alpha).await;
    the_functions_want_the_person(&mut test).await;
    each_right_is_needed(&mut test, &alpha).await;
}

async fn reading(test: &mut Test, alpha: &str, beta: &str) {
    test.unread().await;
    test.sql(&format!(
        r#"INSERT INTO "Message" (id, "conversationId", "senderProfileId", body, "deletedAt", "createdAt") VALUES
             ('own-t-1', 'own-alphamark-buys', '{OTHER}', 'good morning', NULL, now() - interval '2 minutes'),
             ('own-t-2', 'own-alphamark-buys', '{OTHER}', 'taken back words', now(), now() - interval '1 minute');
           INSERT INTO "Message" (id, "conversationId", "senderProfileId", body, "replyToId") VALUES
             ('own-t-3', 'own-alphamark-buys', '{ALPHA}', 'hi', 'own-t-2');
           INSERT INTO "MessageReaction" (id, "messageId", "profileId", emoji) VALUES ('own-t-1', 'own-t-1', '{ALPHA}', '👍');
           UPDATE "Listing" SET "soldToProfileId" = '{BETA}', "saleBuyerHistory" = '[{{"id":"{BETA}"}}]' WHERE id = 'own-alphamark-saved'"#
    ))
    .await;
    let before = test.rows().await;
    // None of these marks anything.
    let peek = format!("{OPEN}&peek=1");
    for (path, by, status) in [
        (OPEN, By::Nobody, 401),
        (OPEN, By::App(beta), 403),
        ("/api/conversations/nowhere?opened=1", By::App(alpha), 404),
        (&*peek, By::App(alpha), 200),
        (BUYS, By::Browser(alpha), 200),
    ] {
        let answer = test.look(path, by).await;
        assert_eq!(answer.status, status, "{path}: {}", answer.body);
        assert_eq!(answer.header("cache-control"), ["private, no-store"]);
        if path != BUYS {
            assert_eq!(test.rows().await, before, "{path}");
        }
    }
    test.unread().await;
    test.handed_over().await;
    let read = test.look(OPEN, By::App(alpha)).await;
    assert_eq!(read.status, 200, "{}", read.body);
    for hidden in ["example.test", "-phone", "secret", "taken back", BETA] {
        assert!(!read.body.contains(hidden), "{hidden}: {}", read.body);
    }
    let thread = body(&read);
    assert_eq!(thread["counterpart"]["name"], "Other shop");
    assert_eq!(thread["notificationsCleared"], 1);
    let texts = thread["messages"].as_array().expect("messages");
    let texts: Vec<_> = texts.iter().map(|m| (&m["body"], &m["mine"])).collect();
    let (hers, mine) = (json!(false), json!(true));
    assert_eq!(
        texts,
        [
            (&json!("good morning"), &hers),
            (&json!(""), &hers),
            (&json!("hi"), &mine)
        ]
    );
    assert_eq!(thread["messages"][0]["reactions"][0]["emoji"], "👍");
    assert_eq!(
        test.rows_of("bell own-t").await,
        [
            "bell own-t-else false",
            "bell own-t-mine true",
            "bell own-t-theirs false"
        ]
    );
    let chat = test.rows_of("chat own-alphamark-buys").await;
    assert_eq!(chat, ["chat own-alphamark-buys own-alphamark-saved 0 5"]);
    assert_eq!(test.handed_over().await, [json!({ "to": ALPHA })]);
    // The next poll has nothing to do.
    assert_eq!(test.look(OPEN, By::App(alpha)).await.status, 200);
    assert!(test.handed_over().await.is_empty());
    let sells = test.look(SELLS, By::App(alpha)).await;
    assert_eq!(
        body(&sells)["counterpart"]["name"],
        "Other person",
        "{}",
        sells.body
    );
    // The auth server has forgotten the session, and this service has not heard of it.
    let ended = test.stand.sign_in(ALPHA);
    assert_eq!(test.look(BUYS, By::App(&ended)).await.status, 200);
    test.sql(&format!(
        "DELETE FROM auth.sessions WHERE user_id = '{ALPHA}'"
    ))
    .await;
    test.unread().await;
    let before = test.rows().await;
    let refused = test.look(OPEN, By::App(&ended)).await;
    assert_eq!(said(&refused), (401, &*error("auth_required")));
    let refused = test
        .post(BEGIN, &ended, about("own-betamark-mine", "x"))
        .await;
    assert_eq!(said(&refused), (401, &*error("auth_required")));
    assert_eq!(test.rows().await, before);
    test.sql(&format!(
        "INSERT INTO auth.sessions (id, user_id)
         SELECT ('00000000-0000-4000-90b1-' || lpad(n::text, 12, '0'))::uuid, '{ALPHA}' FROM generate_series(1, 200) n"
    ))
    .await;
}

/// Nothing is written and nothing counted, and the answer is empty but for the way.
async fn for_next(test: &mut Test, alpha: &str) {
    test.sql(&format!(
        r#"INSERT INTO "Seller" (id, name) VALUES ('eno-support-desk', 'eno'), ('eno-jobs-desk', 'eno') ON CONFLICT (id) DO NOTHING;
           INSERT INTO "Conversation" (id, "buyerProfileId", "sellerId", "buyerUnread", "sellerUnread") VALUES
             ('own-t-support', '{ALPHA}', 'eno-support-desk', 1, 1), ('own-t-jobs', '{ALPHA}', 'eno-jobs-desk', 1, 1),
             ('own-t-visa', '{ALPHA}', 'own-other', 1, 1);
           UPDATE "Conversation" SET "visaApplicationId" = '00000000-0000-4000-8000-00000000ca5e' WHERE id = 'own-t-visa'"#
    ))
    .await;
    test.fresh().await;
    let staff = test.stand.sign_in(STAFF);
    let handed_on = |answer: &Answer, what: &str| {
        assert_eq!(said(answer), (200, ""), "{what}");
        assert_eq!(
            answer.header("x-accel-redirect"),
            ["@eno_rs_to_next"],
            "{what}"
        );
        for name in ["set-cookie", "cache-control", "content-type"] {
            assert!(answer.header(name).is_empty(), "{name}: {}", answer.head);
        }
    };
    let before = test.rows().await;
    for (thread, by) in [
        ("own-t-support", By::Browser(&staff)),
        ("own-t-jobs", By::App(alpha)),
        ("own-t-visa", By::App(alpha)),
    ] {
        let path = format!("/api/conversations/{thread}?opened=1");
        handed_on(&test.look(&path, by).await, thread);
    }
    assert_eq!(test.look(OPEN, By::Browser(&staff)).await.status, 403);
    let mine = "/api/conversations/own-t-support";
    let peek = format!("{mine}?peek=1");
    assert_eq!(test.look(&peek, By::App(alpha)).await.status, 200);
    let set = |what: &str| format!(r#"UPDATE "Listing" SET {what} WHERE id = 'own-betamark-mine'"#);
    let offer = json!({ "listingId": "own-betamark-mine", "offerAmount": 3, "message": "x" });
    test.sql(&set("negotiable = false")).await;
    handed_on(&test.post(BEGIN, alpha, offer).await, "a fixed price");
    test.sql(&set(r#"negotiable = true, "listingType" = 'teacher'"#))
        .await;
    let hello = about("own-betamark-mine", "hello");
    handed_on(&test.post(BEGIN, alpha, hello).await, "a teacher");
    // A session that has ended goes on as it came: Next refreshes it, and nobody has done so before.
    let ended = test.stand.sign_in(ALPHA);
    let seen = test.stand.known.shown_to_next.load(Ordering::Relaxed);
    let hello = about("own-betamark-mine", "hello").to_string();
    let words = json!({ "body": "x" }).to_string();
    let send = format!("{BUYS}/messages");
    for (who, method, path, body) in [
        (&ended, "GET", OPEN, ""),
        (&ended, "GET", "/api/conversations/own-t-visa?opened=1", ""),
        (&staff, "GET", mine, ""),
        (&ended, "POST", BEGIN, &*hello),
        (&ended, "POST", &*send, &*words),
        (
            &staff,
            "POST",
            "/api/conversations/own-t-support/messages",
            &*words,
        ),
    ] {
        let answer = test.ask(method, path, By::Ended(who), "", body).await;
        handed_on(&answer, path);
    }
    assert_eq!(test.stand.known.shown_to_next.load(Ordering::Relaxed), seen);
    test.sql(&set(r#""listingType" = 'sell'"#)).await;
    assert_eq!(test.rows().await, before);
    assert_eq!(test.counted().await, 0);
    assert!(test.handed_over().await.is_empty());
}

async fn beginning(test: &mut Test, alpha: &str) {
    test.fresh().await;
    let begun = test
        .post(BEGIN, alpha, about("own-betamark-mine", " hello "))
        .await;
    assert_eq!(begun.status, 200, "{}", begun.body);
    let begun = body(&begun);
    assert_eq!(
        (&begun["created"], &begun["message"]["body"]),
        (&json!(true), &json!("hello"))
    );
    let thread = format!("new own-betamark-mine {ALPHA} own-betamark {BETA} 0 1");
    assert_eq!(test.rows_of("new").await, [thread]);
    // Next hears of the message and of the thread, each once; what it does then is its own.
    let told = test.handed_over().await;
    let named = |key: &str| {
        told.iter()
            .filter(|told| told.get(key).is_some())
            .collect::<Vec<_>>()
    };
    assert_eq!(told.len(), 2, "{told:?}");
    assert_eq!(named("began"), [&json!({ "began": begun["id"] })]);
    assert_eq!(named("sent")[0]["sent"], begun["message"]["id"]);
    assert!(test.rows_of("rang").await.is_empty());
    // The same tap again: the same thread, and nobody hears of a first buyer twice.
    let again = test
        .post(BEGIN, alpha, about("own-betamark-mine", ""))
        .await;
    assert_eq!(
        body(&again),
        json!({ "id": begun["id"], "created": false, "message": null })
    );
    assert_eq!(test.rows_of("new").await.len(), 1);
    assert_eq!(test.rows_of("sent").await.len(), 1);
    assert!(test.handed_over().await.is_empty());
    let offer = json!({ "listingId": "own-betamark-mine", "offerAmount": 3, "message": "today" });
    let offered = test.post(BEGIN, alpha, offer).await;
    assert_eq!(
        body(&offered)["message"]["offerAmount"],
        3,
        "{}",
        offered.body
    );
    assert_eq!(
        test.rows_of("sent").await,
        [
            format!("sent {ALPHA} offer 3 "),
            format!("sent {ALPHA} text - hello"),
            format!("sent {ALPHA} text - today")
        ]
    );
    assert_eq!(test.rows_of("rang").await, [format!("rang {BETA} offer")]);
}

async fn refusals_write_nothing(test: &mut Test, alpha: &str) {
    test.fresh().await;
    let before = test.rows().await;
    let hello = |listing: &str| about(listing, "hello");
    let offer = json!({ "listingId": "own-betamark-sold", "offerAmount": 3 });
    for (wish, status, code) in [
        (json!({}), 400, "missing_listing"),
        (hello("nowhere"), 404, "not_found"),
        (hello("own-never-shown"), 404, "not_found"),
        (hello("own-alphamark-mine"), 400, "own_listing"),
        (offer, 409, "listing_unavailable"),
        (
            json!({ "listingId": "own-betamark-mine", "offerAmount": 0.4 }),
            400,
            "empty",
        ),
        (about("own-betamark-mine", "x\0y"), 400, "bad_request"),
    ] {
        let refused = test.post(BEGIN, alpha, wish.clone()).await;
        assert_eq!(said(&refused), (status, &*error(code)), "{wish}");
    }
    let words = hello("own-betamark-mine").to_string();
    let guest = test.ask("POST", BEGIN, By::Nobody, "", &words).await;
    assert_eq!(said(&guest), (401, &*error("auth_required")));
    let foreign = "Origin: https://probe.invalid\r\n";
    let foreign = test.ask("POST", BEGIN, By::App(alpha), foreign, &words);
    assert_eq!(foreign.await.status, 403);
    let blocked = test.stand.sign_in(BLOCKED);
    let refused = test.post(BEGIN, &blocked, hello("own-betamark-mine")).await;
    assert_eq!(said(&refused), (403, &*error("blocked")));
    test.sql(&format!(
        r#"UPDATE "Profile" SET "enforcementState" = 'suspended' WHERE id = '{ALPHA}'"#
    ))
    .await;
    let refused = test.post(BEGIN, alpha, hello("own-betamark-mine")).await;
    assert_eq!(said(&refused), (403, &*error("account_suspended")));
    test.sql(&format!(
        r#"UPDATE "Profile" SET "enforcementState" = 'throttled' WHERE id = '{ALPHA}'"#
    ))
    .await;
    assert_eq!(test.rows().await, before);
    assert!(test.handed_over().await.is_empty());
}

/// One thread for a shop, which follows the listing asked about; but one with an open offer stays, and the new listing gets its own.
async fn moving(test: &mut Test, alpha: &str) {
    test.fresh().await;
    let first = test
        .post(BEGIN, alpha, about("own-betamark-mine", "a"))
        .await;
    let moved = test
        .post(BEGIN, alpha, about("own-betamark-sold", "b"))
        .await;
    let (first, moved) = (body(&first), body(&moved));
    assert_eq!(
        (&moved["id"], &moved["created"]),
        (&first["id"], &json!(false))
    );
    let sold = format!("new own-betamark-sold {ALPHA} own-betamark {BETA} 0 2");
    assert_eq!(test.rows_of("new").await, [sold]);
    let offer = json!({ "listingId": "own-betamark-mine", "offerAmount": 3 });
    assert_eq!(test.post(BEGIN, alpha, offer).await.status, 200);
    let other = test
        .post(BEGIN, alpha, about("own-betamark-sold", "c"))
        .await;
    assert_ne!(body(&other)["id"], first["id"], "{}", other.body);
    assert_eq!(
        test.rows_of("new").await,
        [
            format!("new own-betamark-mine {ALPHA} own-betamark {BETA} 0 3"),
            format!("new own-betamark-sold {ALPHA} own-betamark {BETA} 0 1")
        ]
    );
}

/// A message that lands while the chat is being read is shown, or stays unread.
async fn one_lands_while_reading(test: &mut Test, alpha: &str) {
    test.unread().await;
    let mut next = common::owner().await;
    let mut tx = next.begin().await.expect("begin");
    // The unread count is read together with this table, the messages are not.
    tx.execute(r#"LOCK TABLE "PartnerPurchaseLink" IN ACCESS EXCLUSIVE MODE"#)
        .await
        .expect("hold");
    let mut line = test.line().await;
    line.send("GET", OPEN, By::App(alpha)).await;
    tokio::time::sleep(Duration::from_millis(700)).await;
    let lands = format!(
        r#"INSERT INTO "Message" (id, "conversationId", "senderProfileId", body) VALUES ('own-t-lands', 'own-alphamark-buys', '{OTHER}', 'just now');
           UPDATE "Conversation" SET "buyerUnread" = "buyerUnread" + 1 WHERE id = 'own-alphamark-buys'"#
    );
    tx.execute(AssertSqlSafe(lands)).await.expect("lands");
    tx.commit().await.expect("commit");
    let read = line.answer(true).await;
    assert_eq!(read.status, 200, "{}", read.body);
    let unread = test.rows_of("chat own-alphamark-buys").await;
    assert!(
        read.body.contains("just now") || !unread[0].ends_with(" 0 5"),
        "{unread:?} {}",
        read.body
    );
}

async fn at_once_and_leaving(test: &mut Test, alpha: &str) {
    test.fresh().await;
    let hello = || about("own-betamark-mine", "hello");
    let (one, two) = tokio::join!(
        test.post(BEGIN, alpha, hello()),
        test.post(BEGIN, alpha, hello())
    );
    assert_eq!((one.status, two.status), (200, 200));
    assert_eq!(body(&one)["id"], body(&two)["id"]);
    assert_eq!(test.rows_of("new").await.len(), 1);
    let told = test.handed_over().await;
    let began = told.iter().filter(|told| told.get("began").is_some());
    assert_eq!(began.count(), 1, "{told:?}");
    // The visitor leaves while the thread waits: it is not left without its message.
    test.fresh().await;
    let mut next = common::owner().await;
    let mut tx = next.begin().await.expect("begin");
    tx.execute(r#"LOCK TABLE "Conversation" IN SHARE MODE"#)
        .await
        .expect("hold");
    let mut line = test.line().await;
    line.send_body("POST", BEGIN, By::App(alpha), "", &hello().to_string())
        .await;
    tokio::time::sleep(Duration::from_millis(700)).await;
    drop(line);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(test.rows_of("new").await.is_empty());
    tx.commit().await.expect("commit");
    assert_eq!(test.handed_over().await.len(), 2);
    assert_eq!(
        test.rows_of("sent").await,
        [format!("sent {ALPHA} text - hello")]
    );
}

/// With the login's password alone nobody reads a thread or begins one: each function wants a live session of one of its two people.
async fn the_functions_want_the_person(test: &mut Test) {
    test.fresh().await;
    let url = common::url("eno_rust");
    let db = Db::open(&DbConfig::new(&url).expect("url")).expect("open");
    let session = |person: &str| format!("'{}'", session_id(person, 1));
    let before = test.rows().await;
    for (who, by) in [
        (ALPHA, "NULL".to_owned()),
        (ALPHA, session(BETA)),
        (BETA, session(BETA)),
    ] {
        let person = format!("'own-alphamark-buys', '{who}', {by}");
        for sql in [
            format!("SELECT count(*) FROM public.own_thread({person}, '{{}}')"),
            format!("SELECT count(*) FROM public.own_messages({person}, 50)"),
            format!("SELECT count(*) FROM public.own_deal({person})"),
            format!("SELECT count(*) FROM public.own_talk({person})"),
            format!("SELECT public.own_thread_reviewed({person})::int::bigint"),
            format!("SELECT public.read_thread_notices({person}, '2100-01-01')"),
        ] {
            let found: i64 = sqlx::query_scalar(AssertSqlSafe(sql.clone()))
                .fetch_one(db.one_write())
                .await
                .expect("asked");
            assert_eq!(found, 0, "{sql}");
        }
    }
    let begin = |who: &str, by: &str, listing: &str| {
        format!(
            "SELECT public.begin_thread('ownthreadsnewthread000001', '{who}', {by}, '{listing}')"
        )
    };
    let shift = |who: &str, by: &str, thread: &str, listing: &str| {
        format!("SELECT public.move_thread('{thread}', '{who}', {by}, '{listing}')")
    };
    let (alpha, beta, buys) = (session(ALPHA), session(BETA), "own-alphamark-buys");
    for (sql, answer) in [
        (begin(ALPHA, &beta, "own-betamark-mine"), "no_session"),
        (begin(ALPHA, "NULL", "own-betamark-mine"), "no_session"),
        (begin(ALPHA, &alpha, "own-alphamark-mine"), "not_found"),
        (begin(ALPHA, &alpha, "nowhere"), "not_found"),
        (
            shift(ALPHA, &beta, buys, "own-betamark-saved"),
            "no_session",
        ),
        (shift(BETA, &beta, buys, "own-betamark-saved"), "not_found"),
        // Of another shop.
        (shift(ALPHA, &alpha, buys, "own-betamark-mine"), "not_found"),
        (
            shift(ALPHA, &alpha, "own-t-visa", "own-alphamark-saved"),
            "stays",
        ),
    ] {
        let said: String = sqlx::query_scalar(AssertSqlSafe(sql.clone()))
            .fetch_one(db.one_write())
            .await
            .expect("asked");
        assert_eq!(said, answer, "{sql}");
    }
    let id = begin(ALPHA, &alpha, "own-betamark-mine").replace("ownthreadsnewthread000001", "x y");
    let refused = sqlx::query(AssertSqlSafe(id)).execute(db.one_write()).await;
    assert!(refused.unwrap_err().to_string().contains("not an id"));
    // Not one after the other without end, whoever asks.
    test.sql(&format!(
        "DELETE FROM rl_window; SELECT public.rl_check('thread-begin', '{ALPHA}', 30, 3600) FROM generate_series(1, 30)"
    ))
    .await;
    let said: String = sqlx::query_scalar(AssertSqlSafe(begin(ALPHA, &alpha, "own-betamark-mine")))
        .fetch_one(db.one_write())
        .await
        .expect("asked");
    assert_eq!(said, "too_many");
    let refused = test
        .post(
            BEGIN,
            &test.stand.sign_in(ALPHA),
            about("own-betamark-mine", "x"),
        )
        .await;
    assert_eq!(refused.status, 429, "{}", refused.body);
    let helper = "SELECT public.in_thread('own-alphamark-buys', gen_random_uuid(), NULL)";
    let refused = sqlx::query(helper).execute(db.one_write()).await;
    assert!(refused.is_err());
    assert_eq!(test.rows().await, before);
}

/// Without any one of them the route says so and writes nothing.
async fn each_right_is_needed(test: &mut Test, alpha: &str) {
    test.fresh().await;
    let thread = "text, uuid, uuid";
    let notices = format!("read_thread_notices({thread}, timestamp)");
    for (name, status) in [
        (format!("own_thread({thread}, text[])"), 500),
        (format!("own_messages({thread}, integer)"), 500),
        ("has_visa_case(text)".to_owned(), 500),
        ("blocked_between(uuid, uuid)".to_owned(), 500),
        // Without these the page misses a button, a card or the bell, and a line in the log says so.
        (notices.clone(), 200),
        (format!("own_thread_reviewed({thread})"), 200),
        (format!("own_deal({thread})"), 200),
        (format!("own_talk({thread})"), 200),
    ] {
        test.unread().await;
        let right = format!("EXECUTE ON FUNCTION public.{name}");
        test.sql(&format!("REVOKE {right} FROM eno_rust")).await;
        let answer = test.look(OPEN, By::App(alpha)).await;
        test.sql(&format!("GRANT {right} TO eno_rust")).await;
        assert_eq!(answer.status, status, "{name}: {}", answer.body);
        if name == notices {
            assert_eq!(body(&answer)["notificationsCleared"], 0);
        }
    }
    let before = test.rows().await;
    for right in [
        format!("EXECUTE ON FUNCTION public.begin_thread({thread}, text)"),
        r#"SELECT ("createdAt") ON "Conversation""#.to_owned(),
    ] {
        test.sql("DELETE FROM rl_window").await;
        test.sql(&format!("REVOKE {right} FROM eno_rust")).await;
        let refused = test
            .post(BEGIN, alpha, about("own-betamark-mine", "x"))
            .await;
        test.sql(&format!("GRANT {right} TO eno_rust")).await;
        assert_eq!(said(&refused), (500, &*error("internal_error")), "{right}");
        assert_eq!(test.rows().await, before, "{right}");
    }
    test.fresh().await;
    let begun = test.post(BEGIN, alpha, about("own-betamark-mine", "x"));
    assert_eq!(begun.await.status, 200);
    let right = format!("EXECUTE ON FUNCTION public.move_thread({thread}, text)");
    test.sql(&format!("REVOKE {right} FROM eno_rust")).await;
    let before = test.rows().await;
    let refused = test.post(BEGIN, alpha, about("own-betamark-sold", "x"));
    assert_eq!(refused.await.status, 500);
    assert_eq!(test.rows().await, before);
    test.sql(&format!("GRANT {right} TO eno_rust")).await;
    test.fresh().await;
}
