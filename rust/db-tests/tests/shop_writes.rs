//! What a person changes about the API keys and webhooks of their shop in the dashboard, on real tables, with the service's own login and exactly
//! the rights of `scripts/db-gate/grants.toml`, through the whole server on a real connection. What a key changes stands in `partner_reads.rs`.

mod common;
mod signed_in;

use serde_json::{Value, json};
use signed_in::*;
use sqlx::{AssertSqlSafe, Connection, Executor, PgConnection};

const HOOKS: &str = "/api/webhooks";
const KEYS: &str = "/api/keys";
/// No name to look up.
const PUBLIC: &str = "https://8.8.8.8/hook";

/// Every row these routes may touch, as text.
const ROWS: &str = r#"
    SELECT 'hook ' || "sellerId" || ' ' || id || ' ' || url || ' ' || events || ' ' || enabled || ' ' || "failureCount" || ' ' || coalesce("lastError", '-')
      FROM "WebhookEndpoint"
    UNION ALL SELECT 'key ' || coalesce("sellerId", '-') || ' ' || id || ' ' || "profileId" || ' ' || name || ' ' || scopes || ' '
      || coalesce("revokedAt"::text, 'good') FROM "ApiKey"
    ORDER BY 1"#;

fn said(answer: &Answer) -> (u16, &str) {
    (answer.status, &answer.body)
}

fn json_of(answer: &Answer) -> Value {
    serde_json::from_str(&answer.body).expect("json")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_person_changes_their_own_shop_and_no_other() {
    let mut test = Test::new(ROWS).await;
    let (alpha, beta) = (test.stand.sign_in(ALPHA), test.stand.sign_in(BETA));
    refusals_write_nothing(&mut test, &alpha).await;
    an_address_as_the_service_reads_it(&mut test, &alpha).await;
    webhooks(&mut test, &alpha, &beta).await;
    keys(&mut test, &alpha, &beta).await;
    ten_and_no_more(&mut test, &alpha).await;
    an_account_that_is_held_makes_no_key(&mut test, &alpha).await;
    what_the_login_itself_may_do(&alpha).await;
    each_right_is_needed(&mut test, &alpha).await;
    run(CLEAR.map(str::to_owned)).await;
}

async fn refusals_write_nothing(test: &mut Test, alpha: &str) {
    test.sql(
        r#"INSERT INTO "WebhookEndpoint" (id, "sellerId", url, secret) VALUES ('own-hook', 'own-alphamark', 'https://x/', 'never-shown');
           INSERT INTO "ApiKey" (id, "sellerId", "profileId", name, prefix, "hashedKey") VALUES
             ('own-key', 'own-alphamark', '00000000-0000-4000-8000-0000000000b1', 'alphamark key', 'own-prefix', 'never-shown'),
             ('own-waits', 'own-alphamark', '00000000-0000-4000-8000-0000000000b1', 'waits', 'own-waits', 'never-shown-2');
           UPDATE "ApiKey" SET "revokedAt" = 'epoch' WHERE id = 'own-waits'"#,
    )
    .await;
    let before = test.rows().await;
    let hook = json!({ "url": PUBLIC }).to_string();
    let business = r#"{"error":"business_only"}"#;
    let missing = r#"{"error":"not_found"}"#;
    let writes = [
        ("POST", HOOKS, hook.as_str(), (403, business)),
        (
            "PATCH",
            "/api/webhooks/own-hook",
            r#"{"enabled":false}"#,
            (404, missing),
        ),
        ("DELETE", "/api/webhooks/own-hook", "", (404, missing)),
        ("POST", KEYS, "{}", (403, business)),
        ("DELETE", "/api/keys/own-key", "", (403, business)),
    ];
    // Has a shop, and no business account.
    let personal = test.stand.sign_in(OTHER);
    let ended = test.stand.signed(&new_key(), ALPHA, 3600);
    for (method, path, body, refused) in writes {
        let foreign = "Origin: https://probe.invalid\r\n";
        let answer = test.ask(method, path, By::App(alpha), foreign, body).await;
        assert_eq!(answer.status, 403, "{method} {path}");
        for by in [By::Nobody, By::App(&personal), By::App(&ended)] {
            let answer = test.ask(method, path, by, "", body).await;
            assert_eq!(said(&answer), refused, "{method} {path}");
            assert_eq!(answer.header("cache-control"), ["private, no-store"]);
        }
    }
    for (path, body, refused) in [
        (HOOKS, json!({}), "url_required"),
        (HOOKS, json!({ "url": "http://8.8.8.8/" }), "unsafe_url"),
        (HOOKS, json!({ "url": "https://127.0.0.1/" }), "unsafe_url"),
        (HOOKS, json!({ "url": "https://[::1]/" }), "unsafe_url"),
        (
            HOOKS,
            json!({ "url": PUBLIC, "events": ["x"] }),
            "invalid_events",
        ),
        (
            HOOKS,
            json!({ "url": PUBLIC, "pad": "x".repeat(70_000) }),
            "url_required",
        ),
        (KEYS, json!({ "scopes": ["admin"] }), "invalid_scopes"),
        (KEYS, json!({ "name": "x".repeat(70_000) }), "bad_request"),
    ] {
        let answer = test.post(path, alpha, body).await;
        let refused = format!(r#"{{"error":"{refused}"}}"#);
        assert_eq!(said(&answer), (400, &*refused), "{path}");
    }
    assert_eq!(test.rows().await, before);
}

/// A URL is one with a tab in it, too.
async fn an_address_as_the_service_reads_it(test: &mut Test, alpha: &str) {
    let before = test.rows().await;
    let odd = "ht\ttps://8.8.8.8/";
    let made = test.post(HOOKS, alpha, json!({ "url": odd })).await;
    assert_eq!(made.status, 201, "{}", made.body);
    let made = &json_of(&made)["webhook"];
    assert_eq!(made["url"], odd);
    let path = format!("{HOOKS}/{}", made["id"].as_str().expect("id"));
    let end = test.ask("DELETE", &path, By::App(alpha), "", "").await;
    assert_eq!(end.status, 200);
    assert_eq!(test.rows().await, before);
}

async fn webhooks(test: &mut Test, alpha: &str, beta: &str) {
    let others = test.rows_of("key ").await;
    let events = json!(["listing.deleted", "listing.created"]);
    let made = test
        .post(HOOKS, alpha, json!({ "url": PUBLIC, "events": events }))
        .await;
    assert_eq!(made.status, 201, "{}", made.body);
    let made = &json_of(&made)["webhook"];
    let id = made["id"].as_str().expect("id").to_owned();
    assert_eq!((&made["enabled"], &made["events"]), (&json!(true), &events));
    let secret = made["secret"].as_str().expect("secret").to_owned();
    let row = |rest: &str| {
        format!("hook own-alphamark {id} {PUBLIC} listing.deleted listing.created {rest}")
    };
    let one = format!("hook own-alphamark {id}");
    assert_eq!(test.rows_of(&one).await, [row("true 0 -")]);
    // What signs an event is what its maker was shown.
    let kept: String = sqlx::query_scalar(r#"SELECT secret FROM "WebhookEndpoint" WHERE id = $1"#)
        .bind(&id)
        .fetch_one(&mut test.owner)
        .await
        .expect("secret");
    assert_eq!(kept, secret);
    let list = test.ask("GET", HOOKS, By::Browser(alpha), "", "").await;
    assert_eq!(list.status, 200);
    let hooks = json_of(&list)["webhooks"].as_array().map(Vec::len);
    assert_eq!(hooks, Some(2), "{}", list.body);
    assert!(!list.body.contains(&secret) && !list.body.contains("never-shown"));
    let list = test.ask("GET", HOOKS, By::App(beta), "", "").await;
    assert_eq!(said(&list), (200, r#"{"webhooks":[]}"#));

    let path = format!("{HOOKS}/{id}");
    let missing = r#"{"error":"not_found"}"#;
    for (method, body) in [
        ("PATCH", r#"{"enabled":false}"#),
        ("PATCH", "{"),
        ("DELETE", ""),
    ] {
        let answer = test.ask(method, &path, By::App(beta), "", body).await;
        assert_eq!(said(&answer), (404, missing), "{method}");
    }
    let unreadable = test.ask("PATCH", &path, By::App(alpha), "", "{").await;
    assert_eq!(said(&unreadable), (400, r#"{"error":"invalid_input"}"#));
    test.sql(r#"UPDATE "WebhookEndpoint" SET "failureCount" = 15, "lastError" = 'HTTP 500'"#)
        .await;
    for (body, left) in [
        (r#"{"enabled":false}"#, "false 15 HTTP 500"),
        (r#"{"enabled":true}"#, "true 0 -"),
    ] {
        let answer = test.ask("PATCH", &path, By::App(alpha), "", body).await;
        assert_eq!(answer.status, 200, "{}", answer.body);
        assert_eq!(test.rows_of(&one).await, [row(left)]);
    }
    // The other webhook of the shop kept its failures.
    let other = test.rows_of("hook own-alphamark own-hook").await;
    assert!(other[0].ends_with("true 15 HTTP 500"), "{other:?}");
    let end = test.ask("DELETE", &path, By::App(alpha), "", "").await;
    assert_eq!(said(&end), (200, r#"{"ok":true}"#));
    let again = test.ask("DELETE", &path, By::App(alpha), "", "").await;
    assert_eq!(said(&again), (404, missing));
    assert_eq!(test.rows_of("hook ").await, other);
    assert_eq!(test.rows_of("key ").await, others);
}

async fn keys(test: &mut Test, alpha: &str, beta: &str) {
    let hooks = test.rows_of("hook ").await;
    let wanted = json!({ "name": " my key ", "scopes": ["listings:write", "admin", "ads:write"] });
    let made = test.post(KEYS, alpha, wanted).await;
    assert_eq!(made.status, 201, "{}", made.body);
    let key = &json_of(&made)["key"];
    let id = key["id"].as_str().expect("id").to_owned();
    let secret = key["secret"].as_str().expect("secret");
    let one = format!("key own-alphamark {id}");
    let good = format!("{one} {ALPHA} my key listings:write ads:write good");
    assert_eq!(test.rows_of(&one).await, [good]);
    let opens = r#"SELECT "hashedKey" = encode(sha256($1::text::bytea), 'hex') AND prefix = left($1::text, 16) FROM "ApiKey" WHERE id = $2"#;
    let opens: bool = sqlx::query_scalar(opens)
        .bind(secret)
        .bind(&id)
        .fetch_one(&mut test.owner)
        .await
        .expect("hash");
    assert!(opens);
    let list = test.ask("GET", KEYS, By::App(alpha), "", "").await;
    assert!(
        list.body.contains(&id) && list.body.contains("own-key"),
        "{}",
        list.body
    );
    for never in [secret, "never-shown", "own-waits"] {
        assert!(!list.body.contains(never), "{}", list.body);
    }
    let list = test.ask("GET", KEYS, By::App(beta), "", "").await;
    assert_eq!(said(&list), (200, r#"{"keys":[]}"#));

    let path = format!("{KEYS}/{id}");
    let missing = r#"{"error":"not_found"}"#;
    let other = test.ask("DELETE", &path, By::App(beta), "", "").await;
    assert_eq!(said(&other), (404, missing));
    let end = test.ask("DELETE", &path, By::App(alpha), "", "").await;
    assert_eq!(said(&end), (200, r#"{"ok":true}"#));
    let ended = test.rows_of(&one).await;
    assert!(!ended[0].ends_with("good"), "{ended:?}");
    // The same again keeps the date, and one that waits stays as it is.
    for path in [&*path, "/api/keys/own-waits"] {
        let again = test.ask("DELETE", path, By::App(alpha), "", "").await;
        assert_eq!(said(&again), (200, r#"{"ok":true}"#), "{path}");
    }
    assert_eq!(test.rows_of(&one).await, ended);
    let waits = test.rows_of("key own-alphamark own-waits").await;
    assert!(waits[0].ends_with("1970-01-01 00:00:00"), "{waits:?}");
    assert_eq!(test.rows_of("hook ").await, hooks);
}

/// Twelve at the same moment, with one there already: nine find room. For webhooks the lock is the one of Next, which has none for keys.
async fn ten_and_no_more(test: &mut Test, alpha: &str) {
    for (path, kind, body, full) in [
        (
            HOOKS,
            "hook ",
            json!({ "url": PUBLIC }),
            r#"{"error":"too_many_webhooks","max":10}"#,
        ),
        (
            KEYS,
            "key ",
            json!({}),
            r#"{"error":"too_many_keys","max":10}"#,
        ),
    ] {
        let many = (0..12).map(|_| test.post(path, alpha, body.clone()));
        let mut found = 0;
        for answer in futures_of(many).await {
            match answer.status {
                201 => found += 1,
                _ => assert_eq!(said(&answer), (400, full), "{path}"),
            }
        }
        assert_eq!(found, 9, "{path}");
        let rows = test.rows_of(kind).await;
        let good = rows
            .iter()
            .filter(|row| kind == "hook " || row.ends_with("good"));
        assert_eq!(good.count(), 10, "{path}");
    }
    test.sql(r#"DELETE FROM "ApiKey" WHERE id NOT LIKE 'own-%'; DELETE FROM "WebhookEndpoint" WHERE id NOT LIKE 'own-%'"#)
        .await;
}

async fn futures_of<F: Future<Output = Answer>>(many: impl Iterator<Item = F>) -> Vec<Answer> {
    let mut many: Vec<_> = many.map(Box::pin).collect();
    let mut done = Vec::new();
    std::future::poll_fn(|cx| {
        many.retain_mut(|one| match one.as_mut().poll(cx) {
            std::task::Poll::Ready(answer) => {
                done.push(answer);
                false
            }
            std::task::Poll::Pending => true,
        });
        if many.is_empty() {
            std::task::Poll::Ready(())
        } else {
            std::task::Poll::Pending
        }
    })
    .await;
    done
}

async fn an_account_that_is_held_makes_no_key(test: &mut Test, alpha: &str) {
    let before = test.rows().await;
    for state in ["held", "suspended"] {
        let set =
            format!(r#"UPDATE "Profile" SET "enforcementState" = '{state}' WHERE id = '{ALPHA}'"#);
        test.sql(&set).await;
        let answer = test.post(KEYS, alpha, json!({})).await;
        assert_eq!(said(&answer), (403, r#"{"error":"restricted"}"#));
    }
    let set =
        format!(r#"UPDATE "Profile" SET "enforcementState" = 'throttled' WHERE id = '{ALPHA}'"#);
    test.sql(&set).await;
    assert_eq!(test.rows().await, before);
}

/// The functions and tables asked past the service, with its own login.
async fn what_the_login_itself_may_do(alpha: &str) {
    let login = PgConnection::connect(&common::url("eno_rust"));
    let mut db = login.await.expect("login");
    let hash = "a".repeat(64);
    let new = |scopes: &str, session: &str| {
        format!(
            "SELECT public.own_api_key_add('{ALPHA}', {session}, 'c{}', 'x', 'eno_live_aaaaaaa', '{hash}', '{scopes}')",
            "0".repeat(24)
        )
    };
    let session = format!("'{}'", session_of(alpha));
    let beta = format!("'{}'", session_id(BETA, 1));
    let closed = "42501";
    let bad = "22023";
    let hook = |url: &str, events: &str, secret: &str| {
        format!(
            "SELECT public.own_webhook_add('{ALPHA}', {session}, 'c{}', '{url}', '{events}', '{secret}')",
            "0".repeat(24)
        )
    };
    let secret = format!("whsec_{}", "a".repeat(32));
    for (sql, code) in [
        (
            r#"SELECT count(secret) FROM "WebhookEndpoint""#.to_owned(),
            closed,
        ),
        (
            r#"SELECT count("hashedKey") FROM "ApiKey""#.to_owned(),
            closed,
        ),
        (
            r#"UPDATE "WebhookEndpoint" SET enabled = false"#.to_owned(),
            closed,
        ),
        (r#"DELETE FROM "ApiKey""#.to_owned(), closed),
        (
            format!(
                "SELECT public.webhook_insert('own-alphamark', 'c{}', '{PUBLIC}', '*', '{secret}')",
                "0".repeat(24)
            ),
            closed,
        ),
        (
            format!("SELECT public.shop_of_session('{ALPHA}', {session})"),
            closed,
        ),
        (
            "SELECT public.shop_of_writing_key('own-key')".to_owned(),
            closed,
        ),
        // Without a session of that person.
        (new("listings:read", "NULL"), closed),
        (new("listings:read", &beta), closed),
        (new("listings:read admin", &session), bad),
        (new("", &session), bad),
        (hook("http://8.8.8.8/", "*", &secret), bad),
        (hook(PUBLIC, "listing.created x", &secret), bad),
        (hook(PUBLIC, "", &secret), bad),
        (hook(PUBLIC, "*", "mine"), bad),
    ] {
        let refused = sqlx::raw_sql(AssertSqlSafe(sql.clone()))
            .execute(&mut db)
            .await;
        let refused = refused.expect_err(&sql);
        let got = refused.as_database_error().and_then(|error| error.code());
        assert_eq!(got.as_deref(), Some(code), "{sql}");
    }
    for (function, session, rows) in [
        ("own_webhooks", &session, 1_i64),
        ("own_webhooks", &beta, 0),
        ("own_api_keys", &session, 1),
        ("own_api_keys", &beta, 0),
    ] {
        let sql = format!("SELECT count(*) FROM public.{function}('{ALPHA}', {session})");
        let found: i64 = sqlx::query_scalar(AssertSqlSafe(sql))
            .fetch_one(&mut db)
            .await
            .expect(function);
        assert_eq!(found, rows, "{function}");
    }
    for call in [
        format!("own_webhook_end('{ALPHA}', {beta}, 'own-hook')"),
        format!("own_webhook_switch('{ALPHA}', {beta}, 'own-hook', false)"),
        format!("own_api_key_end('{ALPHA}', {beta}, 'own-key')"),
        "webhook_end_by_key('own-key', 'own-hook')".to_owned(),
    ] {
        let sql = AssertSqlSafe(format!("SELECT public.{call}"));
        let done: bool = sqlx::query_scalar(sql)
            .fetch_one(&mut db)
            .await
            .expect("call");
        assert!(!done, "{call}");
    }
}

/// The session that a token names.
fn session_of(token: &str) -> String {
    let claims = token.split('.').nth(1).expect("claims");
    let claims = js_compat::base64::decode_lenient(claims);
    let claims: Value = serde_json::from_slice(&claims).expect("claims");
    claims["session_id"].as_str().expect("session").to_owned()
}

/// Without any one right that only these routes need, one of them fails.
async fn each_right_is_needed(test: &mut Test, alpha: &str) {
    let gone = r#"{"enabled":true}"#;
    for (right, method, path, body) in [
        ("own_webhooks(uuid, uuid)", "GET", HOOKS, ""),
        (
            "own_webhook_add(uuid, uuid, text, text, text, text)",
            "POST",
            HOOKS,
            r#"{"url":"https://8.8.8.8/"}"#,
        ),
        (
            "own_webhook_switch(uuid, uuid, text, boolean)",
            "PATCH",
            "/api/webhooks/own-hook",
            gone,
        ),
        (
            "own_webhook_end(uuid, uuid, text)",
            "DELETE",
            "/api/webhooks/own-hook",
            "",
        ),
        ("own_api_keys(uuid, uuid)", "GET", KEYS, ""),
        (
            "own_api_key_add(uuid, uuid, text, text, text, text, text)",
            "POST",
            KEYS,
            "{}",
        ),
        (
            "own_api_key_end(uuid, uuid, text)",
            "DELETE",
            "/api/keys/own-key",
            "",
        ),
    ] {
        for (what, to, status) in [("REVOKE", "FROM", 500), ("GRANT", "TO", 200)] {
            let sql = format!("{what} EXECUTE ON FUNCTION public.{right} {to} eno_rust");
            test.owner.execute(AssertSqlSafe(sql)).await.expect(what);
            let answer = test.ask(method, path, By::App(alpha), "", body).await;
            let status = if method == "POST" && status == 200 {
                201
            } else {
                status
            };
            assert_eq!(answer.status, status, "{what} {right}: {}", answer.body);
        }
    }
}
