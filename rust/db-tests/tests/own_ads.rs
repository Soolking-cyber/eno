//! The ads of a signed-in person's shop, on real tables, with the service's own login and exactly the rights of `scripts/db-gate/grants.toml`,
//! through the whole server. Every string of a person carries that person's mark.

mod common;
mod signed_in;

use serde_json::{Value, json};
use signed_in::*;
use sqlx::{Connection, PgConnection};

const PATH: &str = "/api/ads/mine";
/// In every column of an ad that the page does not show.
const NEVER: &str = "never-shown";
const FUNCTIONS: [&str; 3] = [
    "own_ads(uuid, uuid)",
    "own_ad_hours(uuid, uuid, text[], timestamp)",
    "own_ad_orders(uuid, uuid, timestamp)",
];

/// An ad that runs, one of the shop's own making, an order that waits, one that lapsed, and one that was cancelled.
fn ads_of(mark: &str) -> Vec<String> {
    let ad = |id: &str, status: &str, target: &str, days: i32| {
        format!(
            r#"INSERT INTO "ListingAd" (id, "listingId", "creativeId", "sellerId", "bookedByKeyId", via, status, "startsAt", "endsAt", "durationSec", amount,
                 asset, network, "payTo", "paymentId", "authFrom", "authNonce", "authValidBefore", signature, "payloadJson", impressions, clicks,
                 "createdAt", "updatedAt")
               VALUES ('own-{mark}-{id}', {target}, 'own-{mark}', '{NEVER}', 'bank', '{status}', now(), now() + interval '7 days', 604800, '99000',
                 'VND', '{NEVER}', '{NEVER}', '{NEVER}-{mark}-{id}', '{NEVER}', 'ENOAD {mark}-{id}', '1', '{NEVER}',
                 '{{"period": "month", "createdBy": "{NEVER}", "payerPaidAt": "2026-12-01T02:03:04.000Z"}}', 8, 2,
                 now() - make_interval(days => {days}), now())"#
        )
    };
    let listing = format!("'own-{mark}-mine', NULL");
    let creative = format!("NULL, 'own-{mark}-creative'");
    vec![
        format!(
            r#"INSERT INTO "AdCreative" (id, "sellerId", "legalName", "taxCode", "advertiserName", headline, "sourceLang", "imageUrl", "clickUrl",
                 "landingHost", "contentHash", status, reasons, scores, "reviewModel", "reviewedAt", "updatedAt")
               VALUES ('own-{mark}-creative', 'own-{mark}', '{NEVER}', '{NEVER}', '{mark} firm', '{mark} headline', 'en', 'https://x/{mark}.webp',
                 '{NEVER}', '{NEVER}', '{NEVER}-{mark}', 'approved', '[]', '{{}}', '{NEVER}', now(), now())"#
        ),
        ad("ad", "active", &listing, 1),
        ad("made", "review", &creative, 2),
        ad("waits", "awaiting_transfer", &listing, 1),
        ad("lapsed", "awaiting_transfer", &listing, 30),
        ad("off", "cancelled", &listing, 1),
        format!(
            r#"INSERT INTO "AdStat" ("adId", bucket, impressions, clicks, invalid, "reachNew") VALUES
                 ('own-{mark}-ad', date_trunc('hour', now() AT TIME ZONE 'utc'), 5, 1, 3, 4),
                 ('own-{mark}-ad', date_trunc('hour', now() AT TIME ZONE 'utc') - interval '20 days', 3, 1, 100, 100)"#
        ),
    ]
}

fn cleared() -> [String; 3] {
    [
        r#"DELETE FROM "AdStat" WHERE "adId" LIKE 'own-%'"#.to_owned(),
        r#"DELETE FROM "ListingAd" WHERE id LIKE 'own-%'"#.to_owned(),
        r#"DELETE FROM "AdCreative" WHERE id LIKE 'own-%'"#.to_owned(),
    ]
}

/// The two lists of an answer.
fn lists(answer: &Answer) -> (Vec<Value>, Vec<Value>) {
    assert_eq!(answer.status, 200, "{}", answer.body);
    assert_eq!(answer.header("cache-control"), ["private, no-store"]);
    let said: Value = serde_json::from_str(&answer.body).expect("json");
    let list = |name: &str| said[name].as_array().expect(name).clone();
    (list("ads"), list("orders"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_person_reads_the_ads_of_their_own_shop() {
    run(cleared()).await;
    let mut test =
        Test::new("SELECT id FROM \"ListingAd\" WHERE id LIKE 'own-%' ORDER BY id").await;
    run(ads_of("alphamark")).await;
    run(ads_of("betamark")).await;
    let mut line = test.line().await;
    let (alpha, beta) = (test.stand.sign_in(ALPHA), test.stand.sign_in(BETA));

    for (by, mine, other) in [
        (By::App(&alpha), "alphamark", "betamark"),
        (By::Browser(&beta), "betamark", "alphamark"),
        (By::Browser(&alpha), "alphamark", "betamark"),
    ] {
        let answer = line.get(PATH, by).await;
        assert!(!answer.body.contains(other), "{}", answer.body);
        assert!(!answer.body.contains(NEVER), "{}", answer.body);
        let (ads, orders) = lists(&answer);
        let seen: Vec<&Value> = ads.iter().map(|ad| &ad["ad_id"]).collect();
        assert_eq!(
            json!(seen),
            json!([format!("own-{mine}-ad"), format!("own-{mine}-made")])
        );
        // The whole run, and of the last two weeks the rest.
        let totals = &ads[0]["totals"];
        let figures = ["impressions", "clicks", "invalid", "reach"].map(|name| &totals[name]);
        assert_eq!(json!(figures), json!([8, 2, 3, 4]));
        assert_eq!(ads[0]["hours"], 168);
        assert_eq!(
            ads[0]["target"],
            json!({ "kind": "listing", "title": format!("{mine} thing") })
        );
        assert_eq!(
            ads[1]["target"],
            json!({ "kind": "creative", "headline": format!("{mine} headline"), "advertiserName": format!("{mine} firm"),
                "imageUrl": format!("https://x/{mine}.webp"), "status": "approved" })
        );
        assert_eq!(orders.len(), 1, "{orders:?}");
        let mut order = orders[0].as_object().expect("an order").clone();
        for time in ["created_at", "expires_at"] {
            assert!(order.remove(time).is_some_and(|time| time.is_string()));
        }
        assert_eq!(
            Value::Object(order),
            json!({ "id": format!("own-{mine}-waits"), "reference": format!("ENOAD {mine}-waits"), "status": "awaiting_transfer",
                "kind": "listing", "period": "month", "amount_vnd": 99_000, "payer_paid_at": "2026-12-01T02:03:04.000Z",
                "target": format!("{mine} thing") })
        );
    }

    // Nobody, a forged session, somebody without a shop, and somebody who has signed out.
    let nobody = line.get(PATH, By::Nobody).await;
    let refused = (401, r#"{"error":"auth_required"}"#);
    assert_eq!((nobody.status, nobody.body.as_str()), refused);
    let forged = test.stand.signed(&new_key(), ALPHA, 3600);
    assert_eq!(line.get(PATH, By::App(&forged)).await.status, 401);
    let staff = test.stand.sign_in(STAFF);
    let none = lists(&line.get(PATH, By::App(&staff)).await);
    assert_eq!(none, (Vec::new(), Vec::new()));
    let gone = test.stand.sign_in(ALPHA);
    test.stand.sign_out(&gone);
    assert_eq!(line.get(PATH, By::App(&gone)).await.status, 401);
    // Still known to this process, and no more to the auth server.
    let ended = test.stand.sign_in(ALPHA);
    assert_eq!(lists(&line.get(PATH, By::App(&ended)).await).0.len(), 2);
    test.sql(&format!(
        "DELETE FROM auth.sessions WHERE user_id = '{ALPHA}'"
    ))
    .await;
    let over = line.get(PATH, By::App(&ended)).await;
    assert_eq!((over.status, over.body.as_str()), refused);

    for function in FUNCTIONS {
        for (word, link, status) in [("REVOKE", "FROM", 500), ("GRANT", "TO", 200)] {
            test.sql(&format!(
                "{word} EXECUTE ON FUNCTION public.{function} {link} eno_rust"
            ))
            .await;
            let answer = line.get(PATH, By::App(&beta)).await;
            assert_eq!(answer.status, status, "{word} {function}: {}", answer.body);
        }
    }
    what_the_login_itself_may_ask().await;
    run(cleared()).await;
    run(CLEAR.map(str::to_owned)).await;
}

/// What the feed shows of an ad (`scripts/db-gate/grants.toml`).
const OPEN: [(&str, &str); 2] = [
    (
        "ListingAd",
        "id listingId creativeId status startsAt endsAt",
    ),
    (
        "AdCreative",
        "id status advertiserName headline body imageUrl clickUrl reviewModel",
    ),
];

fn code_of(error: sqlx::Error) -> String {
    let code = error.as_database_error().and_then(|e| e.code());
    code.expect("a refusal of the database").into_owned()
}

/// Past the service, with its own login.
async fn what_the_login_itself_may_ask() {
    let login = PgConnection::connect(&common::url("eno_rust"));
    let mut db = login.await.expect("login");
    // The feed shows the ads that run: of the two tables these columns, and nothing else of any.
    for (table, open) in OPEN {
        let columns: Vec<String> = sqlx::query_scalar(
            "SELECT attname::text FROM pg_attribute WHERE attrelid = $1::regclass AND attnum > 0 AND NOT attisdropped",
        )
        .bind(format!("\"{table}\""))
        .fetch_all(&mut db)
        .await
        .expect("columns");
        let open: Vec<&str> = open.split_whitespace().collect();
        assert!(open.iter().all(|name| columns.iter().any(|c| c == name)));
        for column in &columns {
            let sql = format!(r#"SELECT count("{column}") FROM "{table}""#);
            let read = sqlx::query(sqlx::AssertSqlSafe(sql)).execute(&mut db).await;
            let code = read.err().map(code_of);
            let want = (!open.contains(&column.as_str())).then(|| "42501".to_owned());
            assert_eq!(code, want, "{table}.{column}");
        }
    }
    for closed in [
        r#"SELECT count(*) FROM "AdStat""#,
        r#"SELECT count("adId") FROM "AdStat""#,
        r#"UPDATE "ListingAd" SET status = 'active'"#,
        r#"UPDATE "AdCreative" SET status = 'approved'"#,
    ] {
        let refused = sqlx::query(closed).execute(&mut db).await;
        assert_eq!(code_of(refused.expect_err(closed)), "42501", "{closed}");
    }
    // Neither the others nor how many there are.
    let copy = |table: &str, of: &str, id: &str, change: &str| {
        format!(
            r#"INSERT INTO "{table}" SELECT r.* FROM "{table}" t, jsonb_populate_record(t, '{{"id": "own-{id}", {change}}}') r WHERE t.id = '{of}'"#
        )
    };
    let mut hidden: Vec<String> = ["pending", "unknown", "review", "ended", "paused", "removed"]
        .map(|status| {
            let change = format!(
                r#""status": "{status}", "paymentId": "own-{status}", "authNonce": "own-{status}""#
            );
            copy("ListingAd", "own-alphamark-ad", status, &change)
        })
        .into();
    let past =
        r#""endsAt": "2026-01-01T00:00:00", "paymentId": "own-past", "authNonce": "own-past""#;
    hidden.push(copy("ListingAd", "own-alphamark-ad", "past", past));
    // A renewal is active before it starts.
    let later = r#""startsAt": "2099-01-01T00:00:00", "endsAt": "2099-02-01T00:00:00", "paymentId": "own-later", "authNonce": "own-later""#;
    hidden.push(copy("ListingAd", "own-alphamark-ad", "later", later));
    // Its picture is approved, and so is one that no ad has.
    let picture = r#""contentHash": "own-next""#;
    hidden.push(copy(
        "AdCreative",
        "own-alphamark-creative",
        "next",
        picture,
    ));
    let next = r#""listingId": null, "creativeId": "own-next", "startsAt": "2099-01-01T00:00:00", "endsAt": "2099-02-01T00:00:00", "paymentId": "own-soon", "authNonce": "own-soon""#;
    hidden.push(copy("ListingAd", "own-alphamark-ad", "soon", next));
    let unused = r#""contentHash": "own-unused""#;
    hidden.push(copy(
        "AdCreative",
        "own-alphamark-creative",
        "unused",
        unused,
    ));
    // These two run, each with a picture; only one picture is approved.
    for (id, of) in [
        ("runs", "own-alphamark-creative"),
        ("refused", "own-rejected"),
    ] {
        let change = format!(
            r#""listingId": null, "creativeId": "{of}", "paymentId": "own-{id}", "authNonce": "own-{id}""#
        );
        hidden.push(copy("ListingAd", "own-alphamark-ad", id, &change));
    }
    for status in ["rejected", "removed", "pending"] {
        let change = format!(r#""status": "{status}", "contentHash": "own-{status}""#);
        hidden.push(copy(
            "AdCreative",
            "own-alphamark-creative",
            status,
            &change,
        ));
    }
    run(hidden).await;
    for (table, seen) in [
        (
            "ListingAd",
            vec![
                "own-alphamark-ad",
                "own-betamark-ad",
                "own-refused",
                "own-runs",
            ],
        ),
        ("AdCreative", vec!["own-alphamark-creative"]),
    ] {
        let sql = format!(r#"SELECT id FROM "{table}" WHERE id LIKE 'own-%' ORDER BY id"#);
        let ids: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .fetch_all(&mut db)
            .await
            .expect("ids");
        assert_eq!(ids, seen, "{table}");
        let sql = format!(r#"SELECT count(*) FROM "{table}" WHERE id LIKE 'own-%'"#);
        let count: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .fetch_one(&mut db)
            .await
            .expect("count");
        assert_eq!(count, seen.len() as i64, "{table}");
    }
    // Somebody else's session opens nothing, nor does none.
    let theirs = format!("'{}'", session_id(BETA, 1));
    for (session, ads) in [(theirs.as_str(), 2_i64), ("NULL", 0)] {
        for (person, ads) in [(BETA, ads), (OTHER, 0)] {
            let sql = format!("SELECT count(*) FROM public.own_ads('{person}', {session})");
            let found: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
                .fetch_one(&mut db)
                .await
                .expect("own_ads");
            assert_eq!(found, ads, "{person} {session}");
        }
    }
}
