//! Saved searches, the switches for mails, the language and the devices of a signed-in person, on real tables, with the service's own login and
//! exactly the rights of `scripts/db-gate/grants.toml`, through the whole server on a real connection. The heart is that nobody reads or changes
//! what is another person's, and that the address and the keys of a device are never given back.

mod common;
mod signed_in;

use serde_json::{Value, json};
use signed_in::*;
use sqlx::{AssertSqlSafe, Connection, Executor, PgConnection};

const SEARCHES: &str = "/api/saved-searches";
const DIGEST: &str = "/api/profile/digest-prefs";
const REMINDER: &str = "/api/profile/reminder-prefs";
const LOCALE: &str = "/api/profile/locale";
const SUBSCRIBE: &str = "/api/push/subscribe";
const UNSUBSCRIBE: &str = "/api/push/unsubscribe";
const SUBSCRIPTION: &str = "/api/push/subscription";
const APP_ON: &str = "/api/push/native-subscribe";
const APP_OFF: &str = "/api/push/native-unsubscribe";

const PUSH: &str = "https://fcm.googleapis.com/fcm/send/own-";
/// In every key and address of a device.
const SECRET: &str = "own-secret";

/// Every row these routes may touch, as text.
const ROWS: &str = r#"
    SELECT 'search ' || right("profileId"::text, 2) || ' ' || label || ' ' || params || ' ' || notify FROM "SavedSearch"
     WHERE "profileId"::text LIKE '00000000-0000-4000-8000-0000000000b_'
    UNION ALL SELECT 'person ' || right(id::text, 2) || ' ' || "weeklyDigestOptIn" || ' ' || "dailyReminderOptIn" || ' ' || coalesce(locale, '-')
      FROM "Profile" WHERE email LIKE '%@own.example.test'
    UNION ALL SELECT 'browser ' || coalesce(right("profileId"::text, 2), '-') || ' ' || endpoint || ' ' || p256dh || ' ' || auth || ' ' || coalesce("userAgent", '-')
      FROM "PushSubscription" WHERE endpoint LIKE 'https://fcm.googleapis.com/fcm/send/own-%'
    UNION ALL SELECT 'app ' || coalesce(right("profileId"::text, 2), '-') || ' ' || token || ' ' || platform FROM "NativePushToken" WHERE token LIKE 'own-%'
    ORDER BY 1"#;

const DEVICES: [&str; 2] = [
    r#"DELETE FROM "PushSubscription" WHERE endpoint LIKE 'https://fcm.googleapis.com/fcm/send/own-%'"#,
    r#"DELETE FROM "NativePushToken" WHERE token LIKE 'own-%'"#,
];

/// The tests of this file share their rows.
static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Two people, each with a search, a browser and a phone.
async fn seeded() -> Test {
    run(DEVICES.map(str::to_owned)).await;
    let mut test = Test::new(ROWS).await;
    for (who, mark) in [(ALPHA, "alpha"), (BETA, "beta")] {
        for sql in [
            format!(
                r#"INSERT INTO "SavedSearch" (id, "profileId", label, params, "createdAt") VALUES ('own-{mark}', '{who}', '{mark} search', '{{"q":"{mark}"}}', '2026-01-02 03:04:05.006')"#
            ),
            format!(
                r#"INSERT INTO "PushSubscription" (id, "profileId", endpoint, p256dh, auth) VALUES ('own-{mark}', '{who}', '{PUSH}{mark}', '{SECRET}-{mark}', '{SECRET}-{mark}')"#
            ),
            format!(
                r#"INSERT INTO "NativePushToken" (id, "profileId", token, platform) VALUES ('own-{mark}', '{who}', 'own-{mark}', 'ios')"#
            ),
        ] {
            test.sql(&sql).await;
        }
    }
    test
}

async fn done(test: &mut Test) {
    for sql in DEVICES {
        test.sql(sql).await;
    }
    run(CLEAR.map(str::to_owned)).await;
}

fn said(answer: &Answer) -> (u16, &str) {
    (answer.status, &answer.body)
}

fn json_of(answer: &Answer) -> Value {
    serde_json::from_str(&answer.body).expect("json")
}

fn browser(name: &str) -> Value {
    json!({ "endpoint": format!("{PUSH}{name}"), "keys": { "p256dh": format!("{SECRET}-k"), "auth": format!("{SECRET}-a") } })
}

/// One request to each route, as its page or app sends it.
fn each() -> Vec<(&'static str, String, Value)> {
    vec![
        ("GET", SEARCHES.to_owned(), Value::Null),
        (
            "POST",
            SEARCHES.to_owned(),
            json!({ "params": { "q": "new" } }),
        ),
        (
            "PATCH",
            format!("{SEARCHES}/own-alpha"),
            json!({ "notify": false }),
        ),
        ("DELETE", format!("{SEARCHES}/own-alpha"), Value::Null),
        ("GET", DIGEST.to_owned(), Value::Null),
        (
            "POST",
            DIGEST.to_owned(),
            json!({ "weeklyDigestOptIn": false }),
        ),
        ("GET", REMINDER.to_owned(), Value::Null),
        (
            "POST",
            REMINDER.to_owned(),
            json!({ "dailyReminderOptIn": false }),
        ),
        ("POST", LOCALE.to_owned(), json!({ "locale": "ko" })),
        ("POST", SUBSCRIPTION.to_owned(), browser("alpha")),
        ("POST", SUBSCRIBE.to_owned(), browser("new")),
        ("POST", UNSUBSCRIBE.to_owned(), browser("alpha")),
        (
            "POST",
            APP_ON.to_owned(),
            json!({ "token": "own-new", "platform": "android" }),
        ),
        ("POST", APP_OFF.to_owned(), json!({ "token": "own-alpha" })),
    ]
}

async fn ask(test: &Test, method: &str, path: &str, by: By<'_>, body: &Value) -> Answer {
    let body = if body.is_null() {
        String::new()
    } else {
        body.to_string()
    };
    test.ask(method, path, by, "", &body).await
}

#[tokio::test(flavor = "multi_thread")]
async fn nobody_without_a_live_session_gets_through() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    let before = test.rows().await;
    let refused = (401, r#"{"error":"auth_required"}"#);
    let alpha = test.stand.sign_in(ALPHA);
    let ended = test.stand.sign_in(ALPHA);
    test.stand.sign_out(&ended);
    for (method, path, body) in each() {
        for by in [By::Nobody, By::App("no token"), By::App(&ended)] {
            // These two read the token alone, as in TypeScript, and then ask the database for the session: below.
            if by == By::App(&ended) && [LOCALE, SUBSCRIPTION].contains(&path.as_str()) {
                continue;
            }
            let answer = ask(&test, method, &path, by, &body).await;
            assert_eq!(said(&answer), refused, "{method} {path} {by:?}");
            assert_eq!(answer.header("cache-control"), ["private, no-store"]);
        }
        // About to end: Next refreshes it, and answers. Nobody is asked here, and nothing else is in the answer.
        let asked = test
            .stand
            .known
            .asked_who
            .load(std::sync::atomic::Ordering::Relaxed);
        let shown = test
            .stand
            .known
            .shown_to_next
            .load(std::sync::atomic::Ordering::Relaxed);
        let answer = ask(&test, method, &path, By::Ended(&alpha), &body).await;
        assert_eq!(said(&answer), (200, ""), "{method} {path}");
        assert_eq!(answer.header("x-accel-redirect"), ["@eno_rs_to_next"]);
        for name in ["set-cookie", "cache-control", "content-type"] {
            assert!(answer.header(name).is_empty(), "{name}: {}", answer.head);
        }
        let known = &test.stand.known;
        assert_eq!(
            known.asked_who.load(std::sync::atomic::Ordering::Relaxed),
            asked
        );
        assert_eq!(
            known
                .shown_to_next
                .load(std::sync::atomic::Ordering::Relaxed),
            shown
        );
    }
    // The auth server says yes, and has no row of the session any more: the database says no.
    test.sql(&format!(
        "DELETE FROM auth.sessions WHERE user_id = '{ALPHA}'"
    ))
    .await;
    for (method, path, body) in each() {
        let answer = ask(&test, method, &path, By::App(&alpha), &body).await;
        assert_eq!(said(&answer), refused, "{method} {path}");
    }
    assert_eq!(test.rows().await, before);
    done(&mut test).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn saved_searches_are_a_persons_own() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    let (alpha, beta) = (test.stand.sign_in(ALPHA), test.stand.sign_in(BETA));
    let theirs = test.rows_of("search b2").await;
    for by in [By::App(&alpha), By::Browser(&alpha), By::Pieces(&alpha)] {
        let list = ask(&test, "GET", SEARCHES, by, &Value::Null).await;
        assert_eq!(
            said(&list),
            (
                200,
                r#"{"searches":[{"id":"own-alpha","label":"alpha search","notify":true,"createdAt":"2026-01-02T03:04:05.006Z","url":"/?q=alpha"}]}"#
            ),
            "{by:?}"
        );
    }
    // Two taps at the same moment: one row, and both hear its id.
    let new = json!({ "label": "  mine ", "params": { "q": "chair" } });
    let (one, two) = tokio::join!(
        test.post(SEARCHES, &alpha, new.clone()),
        test.post(SEARCHES, &alpha, new.clone())
    );
    let mut both = [one.status, two.status];
    both.sort_unstable();
    assert!([[200, 201], [200, 200]].contains(&both), "{both:?}");
    assert_eq!(json_of(&one)["id"], json_of(&two)["id"]);
    assert_eq!(json_of(&one)["label"], "mine");
    assert_eq!(test.rows_of("search b1").await.len(), 2);
    // Somebody else's, and one that nobody has: the same word, and nothing moves.
    for id in ["own-beta", "nobody-has-it", "%00"] {
        let path = format!("{SEARCHES}/{id}");
        let off = json!({ "notify": false });
        for (method, body) in [("PATCH", &off), ("DELETE", &Value::Null)] {
            let answer = ask(&test, method, &path, By::App(&alpha), body).await;
            assert_eq!(said(&answer), (200, r#"{"ok":false}"#), "{method} {id}");
        }
    }
    assert_eq!(test.rows_of("search b2").await, theirs);
    let own = format!("{SEARCHES}/own-alpha");
    let off = ask(
        &test,
        "PATCH",
        &own,
        By::App(&alpha),
        &json!({ "notify": false }),
    )
    .await;
    assert_eq!(said(&off), (200, r#"{"ok":true}"#));
    assert_eq!(
        test.rows_of("search b1 alpha").await,
        [r#"search b1 alpha search {"q":"alpha"} false"#]
    );
    // Twenty are enough, and one that is there already is still found.
    test.sql(&format!(
        r#"INSERT INTO "SavedSearch" (id, "profileId", label, params) SELECT 'own-many-' || n, '{ALPHA}', 'x', 'x' || n FROM generate_series(1, 18) n"#
    ))
    .await;
    let full = test
        .post(SEARCHES, &alpha, json!({ "params": { "q": "one more" } }))
        .await;
    assert_eq!(said(&full), (409, r#"{"error":"limit_reached","max":20}"#));
    assert_eq!(test.post(SEARCHES, &alpha, new.clone()).await.status, 200);
    assert_eq!(test.post(SEARCHES, &beta, new.clone()).await.status, 201);
    let gone = ask(&test, "DELETE", &own, By::App(&alpha), &Value::Null).await;
    assert_eq!(said(&gone), (200, r#"{"ok":true}"#));
    // What is refused before the database is asked.
    let long = json!({ "label": "x".repeat(70_000), "params": {} });
    for (body, status, error) in [
        (long, 413, "payload_too_large"),
        (
            json!({ "params": { "category": "teachers" } }),
            422,
            "not_offered",
        ),
        (
            json!({ "label": "a\u{0}b", "params": { "q": "nul" } }),
            400,
            "invalid_body",
        ),
    ] {
        let refused = test.post(SEARCHES, &beta, body).await;
        assert_eq!(refused.status, status, "{}", refused.body);
        assert_eq!(json_of(&refused)["error"], error);
    }
    assert!(test.handed_over().await.is_empty());
    done(&mut test).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_switches_and_the_language_change_one_column_of_one_person() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    let alpha = test.stand.sign_in(ALPHA);
    let others = test.rows_of("person b2").await;
    let rest = r#"SELECT md5((to_jsonb(p) - 'weeklyDigestOptIn' - 'dailyReminderOptIn' - 'locale' - 'updatedAt')::text) FROM "Profile" p WHERE id = '00000000-0000-4000-8000-0000000000b1'"#;
    let whole: String = sqlx::query_scalar(rest)
        .fetch_one(&mut test.owner)
        .await
        .expect("rest");
    let was = |on: bool| if on { "true" } else { "false" };
    for (path, key) in [
        (DIGEST, "weeklyDigestOptIn"),
        (REMINDER, "dailyReminderOptIn"),
    ] {
        for on in [false, true, false] {
            let set = test.post(path, &alpha, json!({ key: on })).await;
            assert_eq!(
                said(&set),
                (200, &*format!(r#"{{"ok":true,"{key}":{}}}"#, was(on)))
            );
            let read = ask(&test, "GET", path, By::Browser(&alpha), &Value::Null).await;
            assert_eq!(said(&read), (200, &*format!(r#"{{"{key}":{}}}"#, was(on))));
        }
        for body in [json!({ key: "yes" }), json!({}), json!([])] {
            let refused = test.post(path, &alpha, body).await;
            assert_eq!(said(&refused), (400, r#"{"error":"invalid"}"#), "{path}");
        }
        let long = format!(r#"{{"{key}":true}}{}"#, " ".repeat(70_000));
        for body in ["", "null", "{", &long] {
            let refused = test.ask("POST", path, By::App(&alpha), "", body).await;
            assert_eq!(
                said(&refused),
                (400, r#"{"error":"Invalid body"}"#),
                "{path}"
            );
        }
        // The other switch keeps still.
        let row = &test.rows_of("person b1").await[0];
        let expected = if path == DIGEST {
            "person b1 false true"
        } else {
            "person b1 false false"
        };
        assert!(row.starts_with(expected), "{row}");
    }
    for locale in ["ko", " zh-Hans ", "zh-Hans"] {
        let set = test.post(LOCALE, &alpha, json!({ "locale": locale })).await;
        assert_eq!(said(&set), (200, r#"{"ok":true}"#), "{locale}");
    }
    let refused = test.post(LOCALE, &alpha, json!({ "locale": "xx" })).await;
    assert_eq!(said(&refused), (400, r#"{"error":"invalid_locale"}"#));
    assert_eq!(
        test.rows_of("person b1").await,
        ["person b1 false false zh-Hans"]
    );
    assert_eq!(test.rows_of("person b2").await, others);
    let now: String = sqlx::query_scalar(rest)
        .fetch_one(&mut test.owner)
        .await
        .expect("rest");
    assert_eq!(now, whole, "another column of the profile has changed");
    assert!(test.handed_over().await.is_empty());
    done(&mut test).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_belongs_to_the_account_that_registered_it_last() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    let (alpha, beta) = (test.stand.sign_in(ALPHA), test.stand.sign_in(BETA));
    let asks = async |test: &Test, token: &str, name: &str| {
        let answer = test.post(SUBSCRIPTION, token, browser(name)).await;
        assert!(
            !answer.body.contains(SECRET) && !answer.body.contains("fcm"),
            "{}",
            answer.body
        );
        let said = json_of(&answer);
        (
            said["me"].as_str().expect("me").to_owned(),
            said["mine"].clone(),
            said["known"].clone(),
        )
    };
    let (yes, no) = (json!(true), json!(false));
    assert_eq!(
        asks(&test, &alpha, "alpha").await,
        (ALPHA.to_owned(), yes.clone(), yes.clone())
    );
    // ⛔ Not whose it is.
    assert_eq!(
        asks(&test, &alpha, "beta").await,
        (ALPHA.to_owned(), no.clone(), yes.clone())
    );
    assert_eq!(
        asks(&test, &alpha, "nobody").await,
        (ALPHA.to_owned(), no.clone(), no)
    );

    // Only the own one goes. An address that is somebody else's is `ok` as well, and stays.
    let before = test.rows().await;
    let app = |name: &str| json!({ "token": format!("own-{name}"), "platform": "ios" });
    for (path, body) in [
        (UNSUBSCRIBE, browser("beta")),
        (APP_OFF, app("beta")),
        (UNSUBSCRIBE, json!({})),
        (APP_OFF, json!({})),
    ] {
        assert_eq!(
            said(&test.post(path, &alpha, body).await),
            (200, r#"{"ok":true}"#),
            "{path}"
        );
    }
    assert_eq!(test.rows().await, before);

    // The tap was another account's.
    let body = browser("alpha").to_string();
    let more = format!("X-Eno-Acting-Account: {ALPHA}\r\n");
    let refused = test
        .ask("POST", SUBSCRIBE, By::App(&beta), &more, &body)
        .await;
    assert_eq!(said(&refused), (409, r#"{"error":"account_changed"}"#));
    assert_eq!(test.rows().await, before);

    // Beta signs in on Alpha's devices and registers them: they are Beta's now, once each, with the keys of this time.
    let more = format!("X-Eno-Acting-Account: {BETA}\r\nUser-Agent: agent\r\n");
    let taken = test
        .ask("POST", SUBSCRIBE, By::App(&beta), &more, &body)
        .await;
    assert_eq!(said(&taken), (200, r#"{"ok":true}"#));
    let taken = test
        .post(
            APP_ON,
            &beta,
            json!({ "token": " own-alpha ", "platform": "android" }),
        )
        .await;
    assert_eq!(said(&taken), (200, r#"{"ok":true}"#));
    assert_eq!(
        test.rows_of("browser").await,
        [
            format!("browser b2 {PUSH}alpha {SECRET}-k {SECRET}-a agent"),
            format!("browser b2 {PUSH}beta {SECRET}-beta {SECRET}-beta -"),
        ]
    );
    assert_eq!(
        test.rows_of("app").await,
        ["app b2 own-alpha android", "app b2 own-beta ios"]
    );
    assert_eq!(asks(&test, &alpha, "alpha").await.1, json!(false));
    // Alpha signs out afterwards: the devices are not Alpha's to take away any more. They are Beta's.
    for (who, left) in [(&alpha, [2, 2]), (&beta, [1, 1])] {
        for (path, body) in [(UNSUBSCRIBE, browser("alpha")), (APP_OFF, app("alpha"))] {
            assert_eq!(
                said(&test.post(path, who, body).await),
                (200, r#"{"ok":true}"#),
                "{path}"
            );
        }
        let now = [
            test.rows_of("browser").await.len(),
            test.rows_of("app").await.len(),
        ];
        assert_eq!(now, left);
    }
    let inside =
        json!({ "endpoint": "https://127.0.0.1/x", "keys": { "p256dh": "k", "auth": "a" } });
    for (path, body, error) in [
        (SUBSCRIBE, inside.clone(), "invalid_subscription"),
        (SUBSCRIPTION, inside, "Invalid body"),
        (
            APP_ON,
            json!({ "token": "own-x", "platform": "tv" }),
            "invalid_token",
        ),
        (
            SUBSCRIBE,
            json!({ "endpoint": "x".repeat(70_000) }),
            "Invalid body",
        ),
    ] {
        let refused = test.post(path, &beta, body).await;
        assert_eq!(
            (refused.status, json_of(&refused)["error"].clone()),
            (400, json!(error)),
            "{path}"
        );
    }
    // Nothing is sent to a device by any of these.
    assert!(test.handed_over().await.is_empty());
    done(&mut test).await;
}

/// Each function, with who asks, their session, and what else it wants.
const FUNCTIONS: [(&str, &str); 12] = [
    ("own_searches(uuid, uuid)", ""),
    (
        "own_search_save(uuid, uuid, text, text, text)",
        ", 'c123456789012345678901234', 'l', '{}'",
    ),
    (
        "own_search_notify(uuid, uuid, text, boolean)",
        ", 'own-alpha', false",
    ),
    ("own_search_drop(uuid, uuid, text)", ", 'own-alpha'"),
    ("own_mail_switches(uuid, uuid)", ""),
    (
        "own_mail_switch_set(uuid, uuid, text, boolean)",
        ", 'weekly', false",
    ),
    ("own_language_set(uuid, uuid, text)", ", 'ko'"),
    (
        "own_browser(uuid, uuid, text)",
        ", 'https://fcm.googleapis.com/fcm/send/own-alpha'",
    ),
    (
        "own_browser_save(uuid, uuid, text, text, text, text, text)",
        ", 'c123456789012345678901234', 'https://fcm.googleapis.com/fcm/send/own-alpha', 'k', 'a', NULL",
    ),
    (
        "own_browser_drop(uuid, uuid, text)",
        ", 'https://fcm.googleapis.com/fcm/send/own-alpha'",
    ),
    (
        "own_device_save(uuid, uuid, text, text, text)",
        ", 'c123456789012345678901234', 'own-alpha', 'ios'",
    ),
    ("own_device_drop(uuid, uuid, text)", ", 'own-alpha'"),
];

/// Past the service, with its own login: no table, and no function without a session of that very person.
#[tokio::test(flavor = "multi_thread")]
async fn the_login_itself_opens_nothing() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    let before = test.rows().await;
    let mut db = PgConnection::connect(&common::url("eno_rust"))
        .await
        .expect("login");
    for closed in [
        r#"SELECT count(*) FROM "SavedSearch""#,
        r#"SELECT count(endpoint) FROM "PushSubscription""#,
        r#"SELECT count("profileId") FROM "PushSubscription""#,
        r#"SELECT count(token) FROM "NativePushToken""#,
        r#"SELECT count(locale) FROM "Profile""#,
        r#"SELECT count("weeklyDigestOptIn") FROM "Profile""#,
        r#"UPDATE "Profile" SET locale = 'ko'"#,
        r#"DELETE FROM "PushSubscription""#,
        r#"DELETE FROM "NativePushToken""#,
        r#"DELETE FROM "SavedSearch""#,
    ] {
        let refused = db.execute(closed).await.expect_err(closed);
        let code = refused.as_database_error().and_then(|e| e.code());
        assert_eq!(code.as_deref(), Some("42501"), "{closed}");
    }
    let theirs = format!("'{}'", session_id(BETA, 1));
    for (function, more) in FUNCTIONS {
        let name = function.split('(').next().expect("name");
        for session in [theirs.as_str(), "NULL", "gen_random_uuid()"] {
            let sql = format!("SELECT * FROM public.{name}('{ALPHA}', {session}{more})");
            let answer = db.fetch_all(AssertSqlSafe(sql)).await;
            match answer {
                Err(error) => {
                    let code = error.as_database_error().and_then(|e| e.code());
                    assert_eq!(code.as_deref(), Some("42501"), "{name} {session}");
                }
                Ok(rows) if name == "own_language_set" => {
                    let wrote: bool = sqlx::Row::get(&rows[0], 0);
                    assert!(!wrote, "{name} {session}");
                }
                Ok(rows) => assert!(rows.is_empty(), "{name} {session}"),
            }
        }
    }
    // Called by this login and by nobody else but the owner: not by PUBLIC, and by none of the roles of the data API.
    for (function, _) in FUNCTIONS {
        let who = r#"SELECT coalesce(string_agg(coalesce(r.rolname, 'PUBLIC'), ' ' ORDER BY r.rolname), '')
              FROM pg_proc p CROSS JOIN aclexplode(coalesce(p.proacl, acldefault('f', p.proowner))) a LEFT JOIN pg_roles r ON r.oid = a.grantee
             WHERE p.oid = to_regprocedure('public.' || $1) AND a.grantee <> p.proowner"#;
        let who: String = sqlx::query_scalar(who)
            .bind(function)
            .fetch_one(&mut test.owner)
            .await
            .expect("who");
        assert_eq!(who, "eno_rust", "{function}");
        for role in ["anon", "authenticated", "service_role"] {
            let may = "SELECT has_function_privilege($1, 'public.' || $2, 'EXECUTE')";
            let may: bool = sqlx::query_scalar(may)
                .bind(role)
                .bind(function)
                .fetch_one(&mut test.owner)
                .await
                .expect("may");
            assert!(!may, "{role} {function}");
        }
    }
    assert_eq!(test.rows().await, before);
    done(&mut test).await;
}

/// Each right alone taken away: its route fails, and the others go on.
#[tokio::test(flavor = "multi_thread")]
async fn each_right_is_needed() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    let alpha = test.stand.sign_in(ALPHA);
    let needs = [
        "own_searches",
        "own_search_save",
        "own_search_notify",
        "own_search_drop",
        "own_mail_switches",
        "own_mail_switch_set",
        "own_mail_switches",
        "own_mail_switch_set",
        "own_language_set",
        "own_browser",
        "own_browser_save",
        "own_browser_drop",
        "own_device_save",
        "own_device_drop",
    ];
    assert_eq!(needs.len(), each().len());
    for (function, _) in FUNCTIONS {
        test.sql(&format!(
            "REVOKE EXECUTE ON FUNCTION public.{function} FROM eno_rust"
        ))
        .await;
        let name = function.split('(').next().expect("name");
        for ((method, path, body), need) in each().into_iter().zip(needs) {
            let answer = ask(&test, method, &path, By::App(&alpha), &body).await;
            let lost = need == name;
            assert_eq!(
                answer.status >= 500,
                lost,
                "{method} {path} without {name}: {}",
                answer.body
            );
            if lost {
                assert_eq!(answer.body, r#"{"error":"internal_error"}"#);
            }
        }
        test.sql(&format!(
            "GRANT EXECUTE ON FUNCTION public.{function} TO eno_rust"
        ))
        .await;
    }
    done(&mut test).await;
}
