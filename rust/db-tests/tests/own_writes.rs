//! What a signed-in person writes, on real tables, with the service's own login and exactly the rights of `scripts/db-gate/grants.toml`, through
//! the whole server on a real connection: a refusal writes nothing, a repeat saves nothing twice, Next beside it is waited for, and what follows
//! a save is handed over once.

mod common;
mod signed_in;

use std::time::Duration;

use eno_db::{Db, DbConfig};
use serde_json::{Value, json};
use signed_in::*;
use sqlx::{AssertSqlSafe, Connection, Executor, Row};

const SAVED: &str = "/api/saved-listings";
const ALERTS: &str = "/api/saved-listings/price-alerts";
const BELL: &str = "/api/notifications";
const READ: &str = "/api/notifications/read";
const FEEDBACK: &str = "/api/feedback";
const CONSENT: &str = "/api/consent";
const NOTICE: &str = "2026-11-18";

/// Every row these routes may touch, as text.
const ROWS: &str = r#"
    SELECT 'saved ' || "profileId" || ' ' || "listingId" FROM "SavedListing"
    UNION ALL SELECT 'notice ' || id || ' ' || read FROM "Notification"
    UNION ALL SELECT 'word ' || kind || ' ' || message || ' ' || coalesce("profileId"::text, 'guest') FROM "Feedback"
    UNION ALL SELECT 'log ' || lpad(id::text, 9, '0') || ' ' || action || ' ' || coalesce("actorId", 'guest') || ' ' || "subjectId" || ' ' || detail FROM compliance_audit
    ORDER BY 1"#;

fn saving(who: &str, add: &[&str], remove: &[&str]) -> Value {
    json!({ "uid": who, "add": add, "remove": remove })
}

fn said(answer: &Answer) -> (u16, &str) {
    (answer.status, &answer.body)
}

/// A choice in the cookie card: the cookie that goes along, and the body.
fn choice(cid: &str) -> (String, String) {
    let ts = now();
    let body = json!({ "cid": cid, "p": true, "a": false, "d": false, "v": 2, "copy": "2026-12-13", "surface": "banner", "action": "save", "locale": "en", "ts": ts });
    let cookie = format!("Cookie: eno-consent-v2=v2.100.{ts}.{cid}\r\n");
    (cookie, body.to_string())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_person_writes_their_own_rows_and_once() {
    let mut test = Test::new(ROWS).await;
    test.sql(
        r#"DELETE FROM rl_window; DELETE FROM "Feedback"; ALTER TABLE compliance_audit DISABLE RULE compliance_audit_no_delete;
           DELETE FROM compliance_audit; ALTER TABLE compliance_audit ENABLE RULE compliance_audit_no_delete"#,
    )
    .await;
    let (alpha, beta) = (test.stand.sign_in(ALPHA), test.stand.sign_in(BETA));
    refusals_write_nothing(&mut test, &alpha).await;
    hearts(&mut test, &alpha, &beta).await;
    beside_next(&mut test, &alpha, &beta).await;
    the_bell(&mut test, &alpha).await;
    the_log(&mut test, &alpha).await;
    a_word_to_eno(&mut test, &alpha).await;
    someone_who_leaves(&mut test, &alpha).await;
    what_the_login_itself_may_do().await;
    each_right_is_needed(&mut test, &alpha).await;
}

async fn refusals_write_nothing(test: &mut Test, alpha: &str) {
    let before = test.rows().await;
    let (cookie, consent) = choice("aaaaaaaa-0000-4000-8000-000000000001");
    let writes = [
        (
            "POST",
            SAVED,
            saving(ALPHA, &["own-alphamark-sold"], &[]).to_string(),
        ),
        (
            "POST",
            ALERTS,
            json!({ "on": true, "notice": NOTICE }).to_string(),
        ),
        ("POST", READ, String::new()),
        ("DELETE", BELL, String::new()),
        ("DELETE", "/api/notifications/own-alphamark", String::new()),
        ("POST", FEEDBACK, json!({ "message": "never" }).to_string()),
        ("POST", CONSENT, consent.clone()),
    ];
    for (method, path, body) in &writes {
        let foreign = format!("Origin: https://probe.invalid\r\n{cookie}");
        let answer = test.ask(method, path, By::App(alpha), &foreign, body).await;
        assert_eq!(answer.status, 403, "{method} {path}");
        if *path != FEEDBACK && *path != CONSENT {
            let guest = test.ask(method, path, By::Nobody, "", body).await;
            let expected = r#"{"error":"auth_required"}"#;
            assert_eq!(said(&guest), (401, expected), "{method} {path}");
            let ended = test.stand.signed(&new_key(), ALPHA, 3600);
            let ended = test.ask(method, path, By::App(&ended), "", body).await;
            assert_eq!(said(&ended), (401, expected), "{method} {path}");
        }
    }
    let changed = (409, r#"{"error":"account_changed"}"#);
    let other = format!("X-Eno-Acting-Account: {BETA}\r\n");
    for (method, path, body) in &writes[1..5] {
        let answer = test.ask(method, path, By::App(alpha), &other, body).await;
        assert_eq!(said(&answer), changed, "{method} {path}");
    }
    for (path, body, status) in [
        // The body names the account the heart was tapped under.
        (SAVED, saving(BETA, &["own-alphamark-sold"], &[]), 409),
        (SAVED, saving(ALPHA, &[], &[]), 400),
        (SAVED, saving(ALPHA, &["a b"], &[]), 400),
        (ALERTS, json!({ "on": true, "notice": "2026-01-01" }), 409),
        (ALERTS, json!({ "on": "yes" }), 400),
        (READ, json!({ "ids": ["own-alphamark", 1] }), 500),
        (FEEDBACK, json!({ "message": "x" }), 400),
    ] {
        let answer = test.post(path, alpha, body.clone()).await;
        assert_eq!(answer.status, status, "{path} {body}: {}", answer.body);
    }
    // A choice without its cookie, and one the cookie contradicts.
    for more in ["", "Cookie: eno-consent-v2=v2.111.1.x\r\n"] {
        let answer = test.ask("POST", CONSENT, By::Nobody, more, &consent).await;
        assert_eq!(said(&answer), (204, ""));
    }
    assert_eq!(test.rows().await, before);
    assert_eq!(test.handed_over().await, Vec::<Value>::new());
}

async fn hearts(test: &mut Test, alpha: &str, beta: &str) {
    let ours = format!("saved {ALPHA}");
    let before = test.rows_of(&ours).await;
    let others = test.rows_of(&format!("saved {BETA}")).await;
    let add = saving(
        ALPHA,
        &["own-alphamark-sold", "own-never-shown", "own-nowhere"],
        &[],
    );
    let expected = r#"{"ok":true,"notStored":["own-never-shown","own-nowhere"]}"#;
    // The same again, as a browser sends it that got no answer, and two tabs at once.
    let first = test.post(SAVED, alpha, add.clone()).await;
    assert_eq!(said(&first), (200, expected));
    let (one, two) = tokio::join!(
        test.post(SAVED, alpha, add.clone()),
        test.post(SAVED, alpha, add)
    );
    assert_eq!((said(&one), said(&two)), ((200, expected), (200, expected)));
    let mut with = before.clone();
    with.push(format!("saved {ALPHA} own-alphamark-sold"));
    with.sort();
    assert_eq!(test.rows_of(&ours).await, with);
    // Somebody else's list has the same listing, and keeps it.
    let theirs = saving(BETA, &["own-alphamark-sold"], &[]);
    assert_eq!(test.post(SAVED, beta, theirs).await.status, 200);
    let away = saving(ALPHA, &[], &["own-alphamark-sold"]);
    for _ in 0..2 {
        let answer = test.post(SAVED, alpha, away.clone()).await;
        assert_eq!(said(&answer), (200, r#"{"ok":true,"notStored":[]}"#));
    }
    assert_eq!(test.rows_of(&ours).await, before);
    let theirs = test.rows_of(&format!("saved {BETA}")).await;
    assert_eq!(theirs.len(), others.len() + 1);
}

/// What TypeScript does while a request of ours is on its way, with its statements.
async fn beside_next(test: &mut Test, alpha: &str, beta: &str) {
    // At the limit but one, Next saves the last heart and ours comes too late.
    test.sql(&format!(
        r#"INSERT INTO "Listing" (id, title, description, price, "priceUnit", currency, condition, location, city, images, "categoryId", "subcategorySlug",
             "listingType", "sellerId", verified, status, "updatedAt")
           SELECT 'own-many-' || n, 'x', 'x', 5, 'VND', '₫', 'used', 'x', 'Hồ Chí Minh', '[]', (SELECT id FROM "Category" WHERE slug = 'electronics'),
             'phones-tablets', 'sell', 'own-other', true, 'active', now() FROM generate_series(1, 5000) n;
           INSERT INTO "SavedListing" ("profileId", "listingId")
           SELECT '{BETA}', 'own-many-' || n FROM generate_series(1, 4999 - (SELECT count(*)::int FROM "SavedListing" WHERE "profileId" = '{BETA}')) n"#
    ))
    .await;
    let mut next = common::owner().await;
    let mut tx = next.begin().await.expect("begin");
    let lock = format!("SELECT pg_advisory_xact_lock(hashtext('saved-listings:{BETA}'))");
    tx.execute(AssertSqlSafe(lock)).await.expect("lock");
    let last = format!(
        r#"INSERT INTO "SavedListing" ("profileId", "listingId") VALUES ('{BETA}', 'own-many-4999')"#
    );
    tx.execute(AssertSqlSafe(last)).await.expect("save");
    let ours = test.post(SAVED, beta, saving(BETA, &["own-many-5000"], &[]));
    let theirs = async {
        tokio::time::sleep(Duration::from_millis(700)).await;
        tx.commit().await.expect("commit");
    };
    let (ours, ()) = tokio::join!(ours, theirs);
    assert_eq!(said(&ours), (409, r#"{"error":"limit_reached"}"#));
    let saved = test.rows_of(&format!("saved {BETA}")).await;
    assert_eq!(saved.len(), 5000);
    test.sql(r#"DELETE FROM "Listing" WHERE id LIKE 'own-many-%'"#)
        .await;
    // The limits are counted together: Next has used up this person's switches.
    let window = "SELECT count(*) FROM rl_window WHERE name = 'saved-price-alerts'";
    for _ in 0..20 {
        test.sql(&format!(
            "SELECT * FROM rl_check('saved-price-alerts', '{ALPHA}', 20, 3600)"
        ))
        .await;
    }
    let counted: i64 = sqlx::query_scalar(window)
        .fetch_one(&mut test.owner)
        .await
        .expect("window");
    assert_eq!(counted, 1);
    let on = json!({ "on": true, "notice": NOTICE });
    let limited = test.post(ALERTS, alpha, on).await;
    assert_eq!(said(&limited), (429, r#"{"error":"rate_limited"}"#));
    // An OFF is never counted.
    let off = test.post(ALERTS, alpha, json!({ "on": false })).await;
    assert_eq!(said(&off), (200, r#"{"on":false}"#));
    test.sql("DELETE FROM rl_window").await;
    assert_eq!(test.rows_of("log").await, Vec::<String>::new());
}

async fn the_bell(test: &mut Test, alpha: &str) {
    test.sql(&format!(
        r#"INSERT INTO "Notification" (id, "recipientId", type, title) VALUES
             ('own-a1', '{ALPHA}', 'system', 'x'), ('own-a2', '{ALPHA}', 'offer', 'x'), ('own-a3', '{ALPHA}', 'visa_result', 'x'),
             ('own-a4', '{ALPHA}', 'trustpilot_invited', 'x'), ('own-a5', '{ALPHA}', 'job_apply_by_noticed', 'x'), ('own-b1', '{BETA}', 'system', 'x')"#
    ))
    .await;
    test.handed_over().await;
    let read = async |test: &mut Test| {
        let rows = test.rows_of("notice").await;
        let read = rows.iter().filter_map(|row| row.strip_suffix(" true"));
        read.map(|row| row.replace("notice own-", ""))
            .collect::<Vec<_>>()
    };
    let ok = (200, r#"{"ok":true}"#);
    // One of somebody else is left alone, and nobody learns that it is there.
    let some = json!({ "ids": ["own-a1", "own-b1", "nowhere"], "recipientId": BETA });
    for _ in 0..2 {
        assert_eq!(said(&test.post(READ, alpha, some.clone()).await), ok);
    }
    assert_eq!(read(test).await, ["a1"]);
    let badge = json!({ "to": ALPHA });
    assert_eq!(test.handed_over().await, [badge.clone(), badge.clone()]);
    // The bell sends no body: all.
    let all = test.ask("POST", READ, By::App(alpha), "", "").await;
    assert_eq!(said(&all), ok);
    assert_eq!(
        read(test).await,
        ["a1", "a2", "a3", "a4", "a5", "alphamark"]
    );
    assert_eq!(test.handed_over().await, [badge]);

    for id in ["own-b1", "own-a4", "own-a2", "own-a2", "nowhere"] {
        let path = format!("{BELL}/{id}");
        let gone = test.ask("DELETE", &path, By::App(alpha), "", "").await;
        assert_eq!(said(&gone), (204, ""), "{id}");
    }
    let left = async |test: &mut Test| {
        let rows = test.rows_of("notice").await;
        rows.iter()
            .map(|row| row[11..].split(' ').next().expect("id").to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        left(test).await,
        ["a1", "a3", "a4", "a5", "alphamark", "b1", "betamark"]
    );
    let all = test.ask("DELETE", BELL, By::App(alpha), "", "").await;
    assert_eq!(said(&all), (204, ""));
    // What says that a person was already asked stays.
    assert_eq!(left(test).await, ["a4", "a5", "b1", "betamark"]);
    // As in Next: no number is sent after a delete.
    assert_eq!(test.handed_over().await, Vec::<Value>::new());
}

async fn chain_is_whole(test: &mut Test) {
    let broken = sqlx::query("SELECT * FROM compliance_audit_verify_chain()")
        .fetch_all(&mut test.owner)
        .await
        .expect("chain");
    assert_eq!(broken.len(), 0);
}

/// Two choices for the log and Next beside them.
async fn the_log(test: &mut Test, alpha: &str) {
    let on = json!({ "on": true, "notice": NOTICE });
    let (one, two) = tokio::join!(
        test.post(ALERTS, alpha, on.clone()),
        test.post(ALERTS, alpha, on.clone())
    );
    let is_on = (200, r#"{"on":true}"#);
    assert_eq!((said(&one), said(&two)), (is_on, is_on));
    assert_eq!(
        said(&test.ask("GET", ALERTS, By::App(alpha), "", "").await),
        is_on
    );
    assert_eq!(test.rows_of("log").await.len(), 1);
    let (cookie, body) = choice("aaaaaaaa-0000-4000-8000-000000000002");
    for by in [By::App(alpha), By::Nobody] {
        let answer = test.ask("POST", CONSENT, by, &cookie, &body).await;
        assert_eq!(said(&answer), (204, ""));
    }
    for _ in 0..2 {
        let off = test.post(ALERTS, alpha, json!({ "on": false })).await;
        assert_eq!(said(&off), (200, r#"{"on":false}"#));
    }
    let log = test.rows_of("log").await;
    let actors: Vec<_> = log.iter().map(|row| row.contains("guest")).collect();
    assert_eq!(actors, [false, false, true, false], "{log:?}");
    chain_is_whole(test).await;

    // Next holds the log for longer than a visitor's choice may wait, and writes a line. The choice is given up and the switch waits.
    let mut next = common::owner().await;
    let mut tx = next.begin().await.expect("begin");
    let lock = "SELECT pg_advisory_xact_lock(hashtext('compliance_audit'))";
    tx.execute(lock).await.expect("lock");
    tx.execute(
        r#"INSERT INTO compliance_audit ("actorType", action, "subjectType", "subjectId", detail, "prevHash", "rowHash")
           SELECT 'admin', 'x', 'listing', 'next', '{}', a."rowHash", repeat('b', 64) FROM compliance_audit a ORDER BY id DESC LIMIT 1"#,
    )
    .await
    .expect("line");
    let theirs = async {
        tokio::time::sleep(Duration::from_millis(1800)).await;
        tx.commit().await.expect("commit");
    };
    let (switch, given_up, ()) = tokio::join!(
        test.post(ALERTS, alpha, on),
        test.ask("POST", CONSENT, By::Nobody, &cookie, &body),
        theirs
    );
    assert_eq!((said(&switch), said(&given_up)), (is_on, (204, "")));
    let log = test.rows_of("log").await;
    assert_eq!(log.len(), 6, "{log:?}");
    assert!(log[4].contains(" next ") && log[5].contains("alerts.on"));
    chain_is_whole(test).await;
}

async fn a_word_to_eno(test: &mut Test, alpha: &str) {
    let word = json!({ "kind": "technical", "message": " it broke ", "email": "x@example.test" });
    // Next has counted seven of this person's eight.
    for _ in 0..7 {
        test.sql(&format!(
            "SELECT * FROM rl_check('feedback', '{ALPHA}', 8, 3600)"
        ))
        .await;
    }
    let sent = test.post(FEEDBACK, alpha, word.clone()).await;
    assert_eq!(said(&sent), (201, r#"{"ok":true}"#));
    let limited = test.post(FEEDBACK, alpha, word.clone()).await;
    assert_eq!(said(&limited), (429, r#"{"error":"rate_limited"}"#));
    let body = word.to_string();
    let guest = test.ask("POST", FEEDBACK, By::Nobody, "", &body).await;
    assert_eq!(guest.status, 201);
    let rows = test.rows_of("word").await;
    let expected = [
        format!("word technical it broke {ALPHA}"),
        "word technical it broke guest".to_owned(),
    ];
    assert_eq!(rows, expected);
    test.sql("DELETE FROM rl_window").await;
}

/// The connection ends as soon as the request is sent, while the write waits for a lock: it is done whole, and what follows it too.
async fn someone_who_leaves(test: &mut Test, alpha: &str) {
    test.sql(&format!(
        r#"INSERT INTO "Notification" (id, "recipientId", type, title) VALUES ('own-a9', '{ALPHA}', 'system', 'x')"#
    ))
    .await;
    test.handed_over().await;
    let mut next = common::owner().await;
    let mut tx = next.begin().await.expect("begin");
    let held = format!(
        r#"SELECT pg_advisory_xact_lock(hashtext('saved-listings:{ALPHA}')); SELECT 1 FROM "Notification" WHERE id = 'own-a9' FOR UPDATE"#
    );
    tx.execute(AssertSqlSafe(held)).await.expect("hold");
    let body = saving(ALPHA, &["own-alphamark-sold"], &["own-alphamark-saved"]);
    for (path, body) in [(SAVED, body.to_string()), (READ, String::new())] {
        let mut line = test.line().await;
        line.send_body("POST", path, By::App(alpha), "", &body)
            .await;
        // Long enough for the request to reach its write.
        tokio::time::sleep(Duration::from_millis(500)).await;
        drop(line);
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    tx.commit().await.expect("commit");
    assert_eq!(test.handed_over().await, [json!({ "to": ALPHA })]);
    let saved = test.rows_of(&format!("saved {ALPHA}")).await;
    assert!(saved.iter().any(|row| row.ends_with("own-alphamark-sold")));
    assert!(!saved.iter().any(|row| row.ends_with("own-alphamark-saved")));
    let read = test.rows_of("notice own-a9").await;
    assert_eq!(read, ["notice own-a9 true"]);
}

/// With the login's password alone.
async fn what_the_login_itself_may_do() {
    let db = Db::open(&DbConfig::new(&common::url("eno_rust")).expect("url")).expect("db");
    let line = |ago: &str,
                act: &str,
                about: &str,
                actor: &str,
                subject: &str,
                said: &str,
                prev: &str| {
        format!(
            "SELECT public.audit_append_choice((now() AT TIME ZONE 'UTC') - interval '{ago}', '{actor}', '{act}', '{about}', '{subject}', {said}, {prev}, repeat('a', 64))"
        )
    };
    let append = |act: &str, about: &str, actor: &str, subject: &str, prev: &str| {
        line("0", act, about, actor, subject, "'{}'", prev)
    };
    let head = "public.audit_chain_head()";
    let denied = [
        "SELECT count(detail) FROM compliance_audit".to_owned(),
        r#"INSERT INTO compliance_audit ("actorType", action, "subjectType", "subjectId", detail, "rowHash") VALUES ('user', 'x', 'x', 'x', '{}', 'x')"#.to_owned(),
        r#"SELECT count(message) FROM "Feedback""#.to_owned(),
        r#"UPDATE "Feedback" SET status = 'resolved'"#.to_owned(),
        r#"SELECT count(body) FROM "Notification""#.to_owned(),
        r#"UPDATE "Notification" SET title = 'x'"#.to_owned(),
        r#"UPDATE "SavedListing" SET "listingId" = 'x'"#.to_owned(),
        append("identity.verified", "profile", ALPHA, ALPHA, head),
        append("saved.price_alerts.on", "profile", ALPHA, BETA, head),
        append("saved.price_alerts.on", "consent", ALPHA, ALPHA, head),
        append("consent.recorded", "profile", ALPHA, ALPHA, head),
    ];
    let code = async |sql: String| {
        let refused = sqlx::query(AssertSqlSafe(sql.clone()))
            .execute(db.one_write())
            .await;
        let refused = refused.expect_err(&sql);
        refused
            .as_database_error()
            .and_then(|e| e.code().map(String::from))
    };
    for sql in denied {
        assert_eq!(code(sql.clone()).await.as_deref(), Some("42501"), "{sql}");
    }
    // Another day's, a long one, and one about nobody.
    let (on, long) = (
        "saved.price_alerts.on",
        "jsonb_build_object('x', repeat('x', 2048))",
    );
    for sql in [
        line("6 minutes", on, "profile", ALPHA, ALPHA, "'{}'", head),
        line("-6 minutes", on, "profile", ALPHA, ALPHA, "'{}'", head),
        line("0", on, "profile", ALPHA, ALPHA, long, head),
        append(on, "profile", "x", "x", head),
        append(
            "consent.recorded",
            "consent",
            &"x".repeat(65),
            "aaaaaaaa",
            head,
        ),
        append("consent.recorded", "consent", ALPHA, "a line of text", head),
    ] {
        assert_eq!(code(sql.clone()).await.as_deref(), Some("22023"), "{sql}");
    }
    // A line that does not follow the newest.
    for prev in ["NULL", "repeat('c', 64)"] {
        let sql = append("consent.recorded", "consent", ALPHA, "consent-1", prev);
        assert_eq!(code(sql).await.as_deref(), Some("40001"), "{prev}");
    }
}

/// Without any one of them a write says so and leaves nothing half done.
async fn each_right_is_needed(test: &mut Test, alpha: &str) {
    let (cookie, consent) = choice("aaaaaaaa-0000-4000-8000-000000000003");
    let saved = saving(ALPHA, &["own-alphamark-mine"], &["own-alphamark-sold"]).to_string();
    let on = json!({ "on": false }).to_string();
    let word = json!({ "message": "again" }).to_string();
    let nothing = String::new();
    let mut rights: Vec<(String, &str, &str, &str)> = Vec::new();
    for (list, table, method, path, body) in [
        (
            r#"SELECT ("profileId"),SELECT ("listingId"),INSERT ("profileId"),INSERT ("listingId"),INSERT ("createdAt"),DELETE"#,
            "SavedListing",
            "POST",
            SAVED,
            &saved,
        ),
        (
            r#"SELECT ("recipientId"),SELECT ("read"),UPDATE ("read")"#,
            "Notification",
            "POST",
            READ,
            &nothing,
        ),
        (
            r#"SELECT ("id"),SELECT ("recipientId"),SELECT ("type"),DELETE"#,
            "Notification",
            "DELETE",
            "/api/notifications/own-a9",
            &nothing,
        ),
        (
            r#"INSERT ("id"),INSERT ("kind"),INSERT ("message"),INSERT ("email"),INSERT ("profileId"),INSERT ("url"),INSERT ("userAgent"),INSERT ("status"),INSERT ("createdAt")"#,
            "Feedback",
            "POST",
            FEEDBACK,
            &word,
        ),
    ] {
        for right in list.split(',') {
            rights.push((format!(r#"{right} ON "{table}""#), method, path, body));
        }
    }
    let function = |name: &str| format!("EXECUTE ON FUNCTION public.{name}");
    rights.push((function("own_price_alerts(text)"), "POST", ALERTS, &on));
    for name in [
        "audit_chain_head()",
        "audit_append_choice(timestamp, text, text, text, text, jsonb, text, text)",
    ] {
        // On after off, or there is nothing to write.
        rights.push((function(name), "POST", ALERTS, &on));
        rights.push((function(name), "POST", CONSENT, &consent));
    }
    for (right, method, path, body) in rights {
        test.sql("DELETE FROM rl_window").await;
        let before = test.rows().await;
        test.sql(&format!("REVOKE {right} FROM eno_rust")).await;
        let more = if path == CONSENT { &*cookie } else { "" };
        let answer = test.ask(method, path, By::App(alpha), more, body).await;
        test.sql(&format!("GRANT {right} TO eno_rust")).await;
        let expected = match path {
            CONSENT => 204,
            FEEDBACK => 503,
            _ => 500,
        };
        assert_eq!(answer.status, expected, "{right} is not needed for {path}");
        assert_eq!(test.rows().await, before, "{right}: {method} {path}");
    }
    // With all of them back each is done.
    for (method, path, body, more) in [
        ("POST", SAVED, &saved, ""),
        ("POST", ALERTS, &on, ""),
        ("POST", CONSENT, &consent, &*cookie),
        ("POST", FEEDBACK, &word, ""),
        ("DELETE", "/api/notifications/own-a9", &nothing, ""),
    ] {
        let before = test.rows().await;
        let done = test.ask(method, path, By::App(alpha), more, body).await;
        assert!(done.status < 300, "{path}: {}", done.body);
        assert_ne!(test.rows().await, before, "{method} {path}");
    }
    chain_is_whole(test).await;
    let last = sqlx::query(
        r#"SELECT "actorIp", "legalBasis", "actorType" FROM compliance_audit ORDER BY id DESC LIMIT 1"#,
    );
    let last = last.fetch_one(&mut test.owner).await.expect("line");
    assert_eq!(last.get::<Option<String>, _>(0), None);
    assert_eq!(last.get::<Option<String>, _>(1), None);
    assert_eq!(last.get::<String, _>(2), "user");
}
