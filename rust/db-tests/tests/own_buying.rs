//! What pages ask for a signed-in person about buying, and the button that leads to a shop: on real tables, with the service's own login and exactly
//! the rights of `scripts/db-gate/grants.toml`, through the whole server on a real connection. The heart is that the login reads of the staff's links
//! none but a paid one of a listing on sale, that only the buyer of a sale is asked about it, and that whoever may be told a staff link goes to Next.

mod common;
mod signed_in;

use serde_json::{Value, json};
use signed_in::*;
use sqlx::{AssertSqlSafe, Connection, Executor, PgConnection};
use tokio::{io::AsyncWriteExt, net::TcpListener};

static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Nothing here writes but the limiter.
const ROWS: &str = r#"SELECT 'limit ' || name || ' ' || key || ' ' || count FROM rl_window WHERE name = 'goplus-link' ORDER BY 1"#;
const NONE: &str = r#"{"url":null,"kind":null}"#;
const STAFF_LINK: &str = "/api/listings/own-alphamark-mine/goplus-link";
const QUESTION: &str = "/api/conversations/own-alphamark-buys/sale-question";
const CONFIG: &str = "/api/concierge/config";

/// A shop that eno runs, as src/lib/eno-run-partners.ts pins it.
const SHOP: &str = "cmwgyb5m10000rjq4xxjkwwaz";
const SHOP_OWNER: &str = "18e1fa7c-0a61-4441-9afa-4ed15ca35d25";
const PHONE: &str = "ownbuy0000000001";
const PAID: &str = "https://go.isclix.com/deep_link/1/2?url=https%3A%2F%2Fx.example.test%2Fp";

async fn seeded() -> Test {
    let mut test = Test::new(ROWS).await;
    test.sql("DELETE FROM rl_window").await;
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    test.address = listener.local_addr().expect("address");
    let app = server_with(&test.stand, &[("ENO_RS_COUNT_BEACONS", "true")]);
    tokio::spawn(async move { axum::serve(listener, app).await });
    test
}

async fn done() {
    run(CLEAR.map(str::to_owned)).await;
}

fn said(answer: &Answer) -> (u16, &str) {
    (answer.status, &answer.body)
}

fn refused(code: &str) -> String {
    json!({ "error": code }).to_string()
}

fn is_next(answer: &Answer) -> bool {
    let to = answer.header("x-accel-redirect");
    answer.body.is_empty() && answer.header("set-cookie").is_empty() && to == ["@eno_rs_to_next"]
}

async fn get(test: &Test, path: &str, by: By<'_>) -> Answer {
    test.ask("GET", path, by, "", "").await
}

async fn login() -> PgConnection {
    let url = common::url("eno_rust");
    PgConnection::connect(&url).await.expect("login")
}

/// What happens while the login may not call a function: the same error as where the file has not run.
async fn without(test: &mut Test, function: &str, then: impl AsyncFnOnce(&Test)) {
    test.sql(&format!(
        "REVOKE EXECUTE ON FUNCTION public.{function} FROM eno_rust"
    ))
    .await;
    then(test).await;
    test.sql(&format!(
        "GRANT EXECUTE ON FUNCTION public.{function} TO eno_rust"
    ))
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_staff_link_is_never_told_here() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    let (alpha, staff) = (test.stand.sign_in(ALPHA), test.stand.sign_in(STAFF));
    let guest = get(&test, STAFF_LINK, By::Nobody).await;
    assert_eq!(said(&guest), (401, &*refused("auth_required")));

    // The own listing, another's and none: the same, each counted.
    for id in ["own-alphamark-mine", "own-betamark-mine", "own-nothing"] {
        let path = format!("/api/listings/{id}/goplus-link");
        let answer = get(&test, &path, By::App(&alpha)).await;
        assert_eq!(said(&answer), (200, NONE), "{id}");
        assert_eq!(answer.header("cache-control"), ["private, no-store"]);
    }
    let counted = test.rows().await;
    assert_eq!(counted.len(), 1, "{counted:?}");

    // An admin by the token, a partner whatever the listing, and a session to refresh: Next's, and Next counts them.
    assert!(is_next(&get(&test, STAFF_LINK, By::App(&staff)).await));
    assert!(is_next(&get(&test, STAFF_LINK, By::Ended(&alpha)).await));
    let partner = |yes: bool| {
        format!(r#"UPDATE "Seller" SET "officialPartner" = {yes} WHERE id = 'own-alphamark'"#)
    };
    test.sql(&partner(true)).await;
    assert!(is_next(&get(&test, STAFF_LINK, By::Browser(&alpha)).await));
    assert_eq!(test.rows().await, counted);
    test.sql(&partner(false)).await;

    for _ in 0..57 {
        assert_eq!(get(&test, STAFF_LINK, By::App(&alpha)).await.status, 200);
    }
    let many = get(&test, STAFF_LINK, By::App(&alpha)).await;
    assert_eq!(many.status, 429, "{many:?}");
    assert!(many.body.starts_with(r#"{"error":"rate_limited""#));
    done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_buyer_of_a_sale_is_asked_about_it() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    let (alpha, beta, other) = (
        test.stand.sign_in(ALPHA),
        test.stand.sign_in(BETA),
        test.stand.sign_in(OTHER),
    );
    let sale = |set: &str| {
        format!(
            r#"UPDATE "Listing" SET status = 'sold', "soldChannel" = 'eno', "soldToProfileId" = '{ALPHA}', "soldAt" = date_trunc('second', now() AT TIME ZONE 'UTC'),
                 "salePrice" = 7, "saleConfirmedAt" = NULL, "saleDeclinedAt" = NULL, "saleBuyerHistory" = NULL, "complianceStatus" = 'clear' WHERE id = 'own-alphamark-saved';
               UPDATE "Listing" SET {set} WHERE id = 'own-alphamark-saved'"#
        )
    };
    let nothing = r#"{"questions":[]}"#;
    assert_eq!(
        said(&get(&test, QUESTION, By::App(&alpha)).await),
        (200, nothing)
    );

    test.sql(&sale("views = 0")).await;
    let at: i64 = sqlx::query_scalar(
        r#"SELECT (extract(epoch FROM "soldAt") * 1000)::bigint FROM "Listing" WHERE id = 'own-alphamark-saved'"#,
    )
    .fetch_one(&mut test.owner)
    .await
    .expect("time");
    let expected = json!({ "questions": [{ "saleId": format!("own-alphamark-saved:{at}"), "listingId": "own-alphamark-saved",
        "title": "alphamark thing", "price": 7, "currency": "₫" }] });
    for by in [By::App(&alpha), By::Browser(&alpha)] {
        let answer = get(&test, QUESTION, by).await;
        let body: Value = serde_json::from_str(&answer.body).expect("json");
        assert_eq!((answer.status, body), (200, expected.clone()));
    }
    // Of the earlier buyers the login hears only where the person is one of them.
    let history = |who: &str| format!(r#""saleBuyerHistory" = '[{{"i":"{who}","a":{at},"p":9}}]'"#);
    let mut db = login().await;
    for (who, price, told) in [(ALPHA, 9, true), (BETA, 7, false)] {
        test.sql(&sale(&history(who))).await;
        let answer = get(&test, QUESTION, By::App(&alpha)).await;
        let price = format!(r#""price":{price},"#);
        assert!(answer.body.contains(&price), "{who} {answer:?}");
        let call =
            "SELECT history IS NOT NULL FROM own_sale_questions($1::uuid, $2::uuid, 'own-other')";
        let known: bool = sqlx::query_scalar(call)
            .bind(ALPHA)
            .bind(session_id(ALPHA, 1))
            .fetch_one(&mut db)
            .await
            .expect("question");
        assert_eq!(known, told, "{who}");
    }

    for (by, id, code, error) in [
        (By::Nobody, "own-alphamark-buys", 401, "auth_required"),
        (By::App(&beta), "own-alphamark-buys", 403, "forbidden"),
        (By::App(&other), "own-alphamark-buys", 403, "forbidden"),
        (By::App(&alpha), "own-nothing", 404, "not_found"),
        (
            By::App(&alpha),
            "own-alphamark-never-shown",
            404,
            "not_found",
        ),
    ] {
        let path = format!("/api/conversations/{id}/sale-question");
        assert_eq!(said(&get(&test, &path, by).await), (code, &*refused(error)));
    }
    for set in [
        r#""saleConfirmedAt" = now()"#,
        r#""saleDeclinedAt" = now()"#,
        r#""complianceStatus" = 'taken_down'"#,
        r#""soldChannel" = 'external'"#,
        r#"status = 'hidden'"#,
        r#""soldAt" = now() - interval '400 days'"#,
        &format!(r#""soldToProfileId" = '{BETA}'"#),
    ] {
        test.sql(&sale(set)).await;
        assert_eq!(
            said(&get(&test, QUESTION, By::App(&alpha)).await),
            (200, nothing),
            "{set}"
        );
    }
    // Across a block nothing is asked.
    test.sql(&sale("views = 0")).await;
    test.sql(&format!(r#"INSERT INTO "ForumUserBlock" ("blockerProfileId", "blockedProfileId") VALUES ('{OTHER}', '{ALPHA}')"#)).await;
    assert_eq!(
        said(&get(&test, QUESTION, By::App(&alpha)).await),
        (200, nothing)
    );
    test.sql(&format!(
        r#"DELETE FROM "ForumUserBlock" WHERE "blockerProfileId" = '{OTHER}'"#
    ))
    .await;

    // A session to refresh, and a function that is not there or refused: Next's.
    test.sql(&sale("views = 0")).await;
    assert!(is_next(&get(&test, QUESTION, By::Ended(&alpha)).await));
    let function = "own_sale_questions(uuid, uuid, text)";
    without(&mut test, function, async |test| {
        assert!(is_next(&get(test, QUESTION, By::App(&alpha)).await));
        let path = "/api/conversations/own-nothing/sale-question";
        assert_eq!(get(test, path, By::App(&alpha)).await.status, 404);
    })
    .await;
    assert_eq!(get(&test, QUESTION, By::App(&alpha)).await.status, 200);

    // Another's session, and one that has ended.
    for (who, session) in [(ALPHA, session_id(BETA, 1)), (BETA, session_id(BETA, 1))] {
        let call = "SELECT count(*) FROM own_sale_questions($1::uuid, $2::uuid, 'own-other')";
        let found: i64 = sqlx::query_scalar(call)
            .bind(who)
            .bind(session)
            .fetch_one(&mut db)
            .await
            .expect("questions");
        assert_eq!(found, 0, "{who}");
    }
    test.sql(&format!(
        "DELETE FROM auth.sessions WHERE user_id = '{ALPHA}'"
    ))
    .await;
    assert_eq!(
        said(&get(&test, QUESTION, By::App(&alpha)).await),
        (200, nothing)
    );
    done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_guide_is_open_to_whom_the_switch_says() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    let (alpha, staff) = (test.stand.sign_in(ALPHA), test.stand.sign_in(STAFF));
    // The switch is kept for half a minute, so this is the only test here that asks for it.
    test.sql(r#"SELECT kv_set('concierge:mode', '"staff"'::jsonb, NULL, false)"#)
        .await;
    let shut = r#"{"open":false,"face":null}"#;
    let guest = get(&test, CONFIG, By::Nobody).await;
    assert_eq!(said(&guest), (401, &*refused("auth_required")));
    let answer = get(&test, CONFIG, By::App(&alpha)).await;
    assert_eq!(said(&answer), (200, shut));
    assert_eq!(answer.header("cache-control"), ["private, no-store"]);
    assert!(is_next(&get(&test, CONFIG, By::Ended(&staff)).await));

    // Next makes the opening of each language: the first question goes on to it, the next ones are answered here.
    for path in [CONFIG, "/api/concierge/config?lang=vi"] {
        assert!(is_next(&get(&test, path, By::App(&staff)).await), "{path}");
        let answer = get(&test, path, By::App(&staff)).await;
        assert_eq!(answer.status, 200);
        let body: Value = serde_json::from_str(&answer.body).expect("json");
        assert_eq!(body["open"], true);
        let face = body["face"].as_object().expect("face");
        assert_eq!(face.keys().collect::<Vec<_>>(), ["model", "portrait"]);
    }
    // An app from before the guide is shut whatever the switch says; one that has it is a question of its own to Next, once.
    let old = "User-Agent: Mozilla/5.0 (iPhone) EnoNativeApp/1\r\n";
    let answer = test.ask("GET", CONFIG, By::App(&staff), old, "").await;
    assert_eq!(said(&answer), (200, shut));
    let new = "User-Agent: Mozilla/5.0 (iPhone) EnoNativeApp/1 EnoVoice/1\r\n";
    let answer = test.ask("GET", CONFIG, By::App(&staff), new, "").await;
    assert!(is_next(&answer), "{answer:?}");
    let answer = test.ask("GET", CONFIG, By::App(&staff), new, "").await;
    assert!(answer.body.starts_with(r#"{"open":true"#), "{answer:?}");
    test.sql("SELECT kv_del('concierge:mode')").await;
    done().await;
}

/// The phone on sale in a shop that eno runs, with its paid link.
async fn phone_on_sale(test: &mut Test) {
    gone(test).await;
    test.sql(&format!(
        r#"INSERT INTO "Profile" (id, email, "updatedAt") VALUES ('{SHOP_OWNER}', 'shop@own.example.test', now());
           INSERT INTO "Seller" (id, name, "ownerId", "officialPartner") VALUES ('{SHOP}', 'x', '{SHOP_OWNER}', true)"#
    ))
    .await;
    test.sql(&listing("buy", "x", SHOP, "active")).await;
    test.sql(&format!(
        r#"UPDATE "Listing" SET id = '{PHONE}' WHERE id = 'own-buy'; INSERT INTO "PartnerPurchaseLink" ("listingId", url, "updatedAt") VALUES ('{PHONE}', '{PAID}', now())"#
    ))
    .await;
}

async fn gone(test: &mut Test) {
    test.sql(&format!(
        r#"DELETE FROM "PartnerPurchaseLink" WHERE "listingId" = '{PHONE}'; DELETE FROM "Listing" WHERE id = '{PHONE}'; DELETE FROM "Seller" WHERE id = '{SHOP}';
           DELETE FROM "Profile" WHERE id = '{SHOP_OWNER}'"#
    ))
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_button_leads_to_the_shop_only_while_the_listing_is_on_sale() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    phone_on_sale(&mut test).await;
    let button = format!("/api/buy/{PHONE}?from=guide");
    let page = format!("/listings/{PHONE}");
    let paid = format!("{PAID}&sub1={PHONE}&sub2=guide");
    let to = async |test: &Test| {
        let answer = get(test, &button, By::Nobody).await;
        if is_next(&answer) {
            return "Next".to_owned();
        }
        assert_eq!(answer.status, 302);
        assert_eq!(answer.header("cache-control"), ["private, no-store"]);
        answer.header("location").concat()
    };
    assert_eq!(to(&test).await, paid);

    let mut db = login().await;
    let link = async |db: &mut PgConnection| -> Option<String> {
        let link = sqlx::query_scalar("SELECT shop_buy_link($1)").bind(PHONE);
        link.fetch_one(db).await.expect("link")
    };
    assert_eq!(link(&mut db).await.as_deref(), Some(PAID));
    // Not on sale, or not a partner's: the listing's own page. A partner's without a link for this login: Next says what it is.
    let (listing, seller) = (format!("id = '{PHONE}'"), format!("id = '{SHOP}'"));
    let owner = format!(r#""ownerId" = '{SHOP_OWNER}'"#);
    for (table, change, back, which, leads) in [
        (
            "Listing",
            "status = 'hidden'",
            "status = 'active'",
            &listing,
            &*page,
        ),
        (
            "Listing",
            "verified = false",
            "verified = true",
            &listing,
            &*page,
        ),
        (
            "Seller",
            r#""officialPartner" = false"#,
            r#""officialPartner" = true"#,
            &seller,
            &*page,
        ),
        ("Seller", r#""ownerId" = NULL"#, &*owner, &seller, "Next"),
    ] {
        test.sql(&format!(r#"UPDATE "{table}" SET {change} WHERE {which}"#))
            .await;
        assert_eq!(
            (&*to(&test).await, link(&mut db).await),
            (leads, None),
            "{change}"
        );
        test.sql(&format!(r#"UPDATE "{table}" SET {back} WHERE {which}"#))
            .await;
        assert_eq!(to(&test).await, paid, "{back}");
    }
    for url in [
        "https://partner.example.test/p?go.isclix.com/",
        "https://go.isclix.com.example.test/",
        "http://go.isclix.com/x",
    ] {
        test.sql(&format!(
            r#"UPDATE "PartnerPurchaseLink" SET url = '{url}' WHERE "listingId" = '{PHONE}'"#
        ))
        .await;
        assert_eq!(
            (&*to(&test).await, link(&mut db).await),
            ("Next", None),
            "{url}"
        );
    }
    test.sql(&format!(
        r#"UPDATE "PartnerPurchaseLink" SET url = '{PAID}' WHERE "listingId" = '{PHONE}'"#
    ))
    .await;
    without(&mut test, "shop_buy_link(text)", async |test| {
        assert_eq!(to(test).await, "Next");
    })
    .await;
    assert_eq!(to(&test).await, paid);
    for sql in [
        r#"SELECT url FROM "PartnerPurchaseLink""#,
        r#"SELECT "soldToProfileId" FROM "Listing""#,
    ] {
        let error = db.execute(AssertSqlSafe(sql)).await.expect_err(sql);
        let code = error.as_database_error().and_then(|error| error.code());
        assert_eq!(code.as_deref(), Some("42501"), "{sql}");
    }
    // A fixed ticket, and what is no listing.
    let answer = get(&test, "/api/buy/klook-cu-chi", By::Nobody).await;
    let ticket = answer.header("location").concat();
    assert!(
        ticket.starts_with("https://go.isclix.com/deep_link/"),
        "{ticket}"
    );
    let answer = get(&test, "/api/buy/probe", By::Nobody).await;
    assert_eq!(answer.header("location"), ["/"]);
    gone(&mut test).await;
    done().await;
}

/// One press of the button, as a browser sends it, and where it leads.
async fn press(test: &Test, how: &str, from: &str, host: &str, ip: &str, more: &str) -> Answer {
    let stream = tokio::net::TcpStream::connect(test.address)
        .await
        .expect("connect");
    let mut line = Line(stream);
    let head = format!(
        "{how} /api/buy/{PHONE}?from={from} HTTP/1.1\r\nHost: {host}\r\nX-Eno-Edge: edge\r\nCF-Connecting-IP: {ip}\r\n{more}\r\n"
    );
    line.0.write_all(head.as_bytes()).await.expect("send");
    line.answer(how != "HEAD").await
}

/// The number is what the shop's money is compared with: only a person's press on eno.vn counts, at most 30 a minute from one address.
#[tokio::test(flavor = "multi_thread")]
async fn only_a_press_of_a_person_is_counted() {
    const PERSON: &str = "User-Agent: Mozilla/5.0 (iPhone) Safari/605\r\n";
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    phone_on_sale(&mut test).await;
    test.sql("DELETE FROM rum_daily WHERE family = 'buy'").await;
    let (alpha, staff) = (test.stand.sign_in(ALPHA), test.stand.sign_in(STAFF));
    let with = |by| format!("{PERSON}{}", session_header(by));
    let (buyer, admin) = (with(By::Browser(&alpha)), with(By::Browser(&staff)));
    let prefetch = format!("{PERSON}Sec-Purpose: prefetch;prerender\r\n");
    let bot = "User-Agent: Mozilla/5.0 (compatible; Googlebot/2.1)\r\n";
    let pressed = [
        ("GET", "eno.vn", "203.0.113.20", PERSON),
        ("GET", "eno.vn", "203.0.113.20", &*buyer),
        // None of these counts.
        ("GET", "eno.vn", "203.0.113.20", &*admin),
        ("GET", "eno.vn", "203.0.113.20", &*prefetch),
        ("GET", "eno.vn", "203.0.113.20", bot),
        ("GET", "eno.vn", "203.0.113.20", ""),
        ("GET", "preview.example.test", "203.0.113.20", PERSON),
        ("HEAD", "eno.vn", "203.0.113.20", PERSON),
    ];
    let shop = format!("{PAID}&sub1={PHONE}&sub2=");
    for (how, host, ip, more) in pressed {
        let answer = press(&test, how, "guide", host, ip, more).await;
        let to = answer.header("location").concat();
        assert_eq!((answer.status, to), (302, format!("{shop}guide")), "{more}");
    }
    // One address in a hurry: each press leads to the shop, 30 of them count.
    while now() % 60 > 45 {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
    for _ in 0..34 {
        let answer = press(&test, "GET", "price", "eno.vn", "203.0.113.21", PERSON).await;
        assert_eq!(answer.header("location"), [format!("{shop}price")]);
    }
    // What Next has to answer is not counted here.
    without(&mut test, "shop_buy_link(text)", async |test| {
        let answer = press(test, "GET", "card", "eno.vn", "203.0.113.22", PERSON).await;
        assert!(is_next(&answer), "{answer:?}");
    })
    .await;

    // The server writes what it has every 30 seconds, so perhaps in two parts.
    let expected = [
        "marketplace|guide|Hoàng Hà Mobile|0|2",
        "marketplace|price|Hoàng Hà Mobile|0|30",
    ];
    let mut rows: Vec<String> = Vec::new();
    for _ in 0..80 {
        let sql = "SELECT concat_ws('|', edition, dims, bucket, n) FROM rum_daily WHERE family = 'buy' ORDER BY 1";
        rows = sqlx::query_scalar(sql)
            .fetch_all(&mut test.owner)
            .await
            .expect("counts");
        if rows == expected {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    assert_eq!(rows, expected);
    test.sql("DELETE FROM rum_daily WHERE family = 'buy'").await;
    gone(&mut test).await;
    done().await;
}
