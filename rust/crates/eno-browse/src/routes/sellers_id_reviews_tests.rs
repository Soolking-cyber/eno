//! Both routes of this unit against what TypeScript answered on equal rows (`oracle/route.ts`: the two real route files, with only the
//! caller and `after` mocked). The body's coercions are compared without a database.
#![allow(clippy::unwrap_used)]

use std::net::Ipv4Addr;

use axum::{
    body::{Body, to_bytes},
    http::{Method, header},
};
use eno_base::business_verification::{
    SellerIdentity, VerificationFacts, is_business_verified, seller_identity_hash,
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use js_compat::base64;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

use tower::ServiceExt as _;

use super::*;

const BODIES: &str = include_str!("../../tests/fixtures/sellers-bodies.jsonl");
const WORLD: &str = include_str!("../../tests/fixtures/sellers-world.sql");
const ROUTES: [&str; 10] = [
    include_str!("../../tests/fixtures/sellers-routes-1.jsonl"),
    include_str!("../../tests/fixtures/sellers-routes-2.jsonl"),
    include_str!("../../tests/fixtures/sellers-routes-3.jsonl"),
    include_str!("../../tests/fixtures/sellers-routes-4.jsonl"),
    include_str!("../../tests/fixtures/sellers-routes-5.jsonl"),
    include_str!("../../tests/fixtures/sellers-routes-6.jsonl"),
    include_str!("../../tests/fixtures/sellers-routes-7.jsonl"),
    include_str!("../../tests/fixtures/sellers-routes-8.jsonl"),
    include_str!("../../tests/fixtures/sellers-routes-9.jsonl"),
    include_str!("../../tests/fixtures/sellers-routes-10.jsonl"),
];

#[test]
fn a_body_is_read_as_typescript_reads_it() {
    let mut seen = 0;
    for line in BODIES.lines() {
        let line = js_compat::json::parse(line).unwrap();
        let (raw, expected): (String, Value) = serde_json::from_value(line).unwrap();
        let got = match js_compat::json::parse_bytes(raw.as_bytes()) {
            Err(_) => json!("bad"),
            Ok(body) => match read_body(&body) {
                Err(BodyRefusal::Bad) => json!("bad"),
                Err(BodyRefusal::Thrown) => json!("thrown"),
                Ok(asked) => json!([asked.conversation_id, asked.rating, asked.text]),
            },
        };
        assert_eq!(got, expected, "{raw}");
        seen += 1;
    }
    assert!(seen > 400, "{seen}");
}

#[test]
fn a_lost_lock_names_what_stands_now() {
    use ServiceDealDenyReason::{DealDeclined, DealWithdrawn, ReviewNotOpen, ReviewWindowClosed};
    let now = DbTime::from_millis(1_800_000_000_000).unwrap();
    let ago = |ms: i64| DbTime::from_millis(now.millis() - ms);
    let day = 86_400_000;
    let row = |confirmed: Option<DbTime>, revoked, declined| DealRow {
        listing_id: "l".into(),
        seller_id: "s".into(),
        seller_profile_id: "p".into(),
        buyer_profile_id: "b".into(),
        kind: "rental".into(),
        confirmed_at: confirmed,
        revoked_at: revoked,
        declined_at: declined,
        confirm_count: 1,
        review_id: None,
        updated_at: None,
    };
    let reason = |row: DealRow| lost_lock_reason(Some(&row), now);
    assert_eq!(lost_lock_reason(None, now), DealWithdrawn);
    assert_eq!(reason(row(ago(day), ago(1), ago(1))), DealWithdrawn);
    assert_eq!(reason(row(None, None, ago(1))), DealWithdrawn);
    assert_eq!(reason(row(ago(day), None, ago(1))), DealDeclined);
    assert_eq!(reason(row(ago(599_999), None, None)), ReviewNotOpen);
    assert_eq!(reason(row(ago(600_000), None, None)), DealWithdrawn);
    assert_eq!(reason(row(ago(30 * day), None, None)), DealWithdrawn);
    assert_eq!(
        reason(row(ago(30 * day + 1), None, None)),
        ReviewWindowClosed
    );
}

#[derive(Deserialize)]
struct Case {
    name: String,
    gates: String,
    sql: Vec<String>,
    /// Takes something away once the rows stand; `after` puts it back.
    before: Option<String>,
    after: Option<String>,
    steps: Vec<Step>,
    /// Status, `Cache-Control`, whether there is `Retry-After`, the body.
    answers: Vec<(u16, Option<String>, bool, String)>,
    state: Value,
}

#[derive(Deserialize)]
struct Step {
    get: Option<String>,
    lang: Option<String>,
    cookie: Option<String>,
    post: Option<String>,
    /// Left out: the buyer. `null`: nobody.
    #[serde(default, deserialize_with = "present")]
    who: Option<Option<String>>,
    body: Option<String>,
    race: Option<Race>,
}

/// Another writer holds a row while the request comes: it writes once the request waits for that lock, then commits.
#[derive(Deserialize)]
struct Race {
    hold: String,
    then: Vec<String>,
}

fn present<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Option<Option<String>>, D::Error> {
    Option::deserialize(from).map(Some)
}

const BUYER: &str = "00000000-0000-4000-8000-00000000aaaa";
const AT: &str = "2026-10-01T02:03:04.005";
const EMPTY: &str = r#"SET session_replication_role = replica; TRUNCATE "Profile","Seller","Category","Listing","Handle","Conversation","Message","DealConfirmation","DealConfirmationEvent","Review","ForumModerationAction","TrustEvent","Translation","Notification",rl_window CASCADE; SET session_replication_role = origin"#;

/// An auth server on this machine: the user of a token is its `sub`.
async fn auth_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut got = Vec::new();
            while !got.ends_with(b"\r\n\r\n") {
                got.push(stream.read_u8().await.unwrap());
            }
            let head = String::from_utf8_lossy(&got).into_owned();
            let claims = head
                .split_once("earer ")
                .and_then(|(_, rest)| rest.split('.').nth(1))
                .map(base64::decode_lenient)
                .unwrap();
            let claims: Value = serde_json::from_slice(&claims).unwrap();
            let user = json!({ "id": claims["sub"], "email": "a@example.test" }).to_string();
            let answer = format!(
                "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{user}",
                user.len()
            );
            stream.write_all(answer.as_bytes()).await.unwrap();
        }
    });
    base
}

/// A token only the auth server can judge, made here so that no key-shaped text is kept in a file.
fn bearer(sub: &str) -> String {
    let part = |value: Value| base64::encode_url(value.to_string().as_bytes());
    let claims = json!({ "sub": sub, "exp": 4_102_444_800_u64 });
    format!(
        "Bearer {}.{}.c2ln",
        part(json!({ "alg": "HS256" })),
        part(claims)
    )
}

fn server(url: &str, auth: &str, gates: &str) -> (Router, Db) {
    let settings = [
        ("NEXT_PUBLIC_SUPABASE_URL", auth),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("HIDDEN_DESK_OWNER_EMAILS", "desk@example.test"),
        ("VISA_SHOP_OWNER_EMAIL", "desk@example.test"),
        ("TRIP_DESK_OWNER_EMAIL", "desk@example.test"),
        ("NEXT_PUBLIC_APP_REVIEW_GATES", gates),
    ];
    let config = DbConfig::new(url).unwrap().role_check(RoleCheck::Off);
    let db = Db::open(&config).unwrap();
    let cx = Cx {
        db: db.clone(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"s".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(
            settings.map(|(name, value)| (name.to_owned(), value.to_owned())),
        )),
    };
    let routes = crate::routes::sellers_id::routes().merge(routes());
    (routes.with_state(cx), db)
}

/// Times that are set from the clock of the recording, and ids made at random, are not compared.
fn comparable(body: &str) -> String {
    let mut body = body.to_owned();
    for key in [
        r#""priceDropAt":""#,
        r#""dropExpiresAt":""#,
        r#""urgentUntil":""#,
    ] {
        let mut from = 0;
        while let Some(at) = body[from..].find(key) {
            let start = from + at + key.len();
            let end = start + body[start..].find('"').unwrap();
            body.replace_range(start..end, "T");
            from = start;
        }
    }
    if let Some(start) = body.find(r#""retryAfterSeconds":"#) {
        let start = start + r#""retryAfterSeconds":"#.len();
        let end = start + body[start..].find('}').unwrap();
        body.replace_range(start..end, "N");
    }
    // A review written by the case: its id and its time.
    let mut from = 0;
    while let Some(at) = body[from..].find(r#""id":""#) {
        let start = from + at + r#""id":""#.len();
        let end = start + body[start..].find('"').unwrap();
        let id = &body[start..end];
        if id == "ID" || (id.len() == 25 && id.starts_with('c')) {
            body.replace_range(start..end, "ID");
            let key = r#""createdAt":""#;
            if let Some(at) = body[start..].find(key) {
                let start = start + at + key.len();
                let end = start + body[start..].find('"').unwrap();
                body.replace_range(start..end, "T");
            }
        }
        from = start;
    }
    body
}

async fn rows(db: &mut PgConnection, columns: &str, from: &str, order: &str) -> Value {
    let sql = format!(
        "SELECT coalesce(json_agg(json_build_array({columns}) ORDER BY {order}), '[]')::text FROM {from}"
    );
    let text: String = sqlx::query_scalar(AssertSqlSafe(sql))
        .fetch_one(db)
        .await
        .unwrap();
    serde_json::from_str(&text).unwrap()
}

async fn state(db: &mut PgConnection) -> Value {
    let reviews = rows(
        db,
        r#""sellerId", author, rating, text, "authorProfileId", "listingId", "conversationId", basis"#,
        r#""Review""#,
        r#""conversationId" COLLATE "C", text COLLATE "C", id"#,
    )
    .await;
    let deals = rows(
        db,
        &format!(r#""conversationId", "reviewId" IS NOT NULL, "updatedAt" <> '{AT}'"#),
        r#""DealConfirmation""#,
        r#""conversationId""#,
    )
    .await;
    let events = rows(
        db,
        r#""conversationId", "listingId", "sellerId", "actorProfileId", "buyerProfileId", action"#,
        r#""DealConfirmationEvent""#,
        r#""conversationId", "listingId""#,
    )
    .await;
    let sellers = rows(
        db,
        r#"id, rating, "reviewCount""#,
        r#""Seller""#,
        r#"id COLLATE "C""#,
    )
    .await;
    let trust = rows(
        db,
        r#""subjectProfileId", type, reason"#,
        r#""TrustEvent""#,
        r#""subjectProfileId", type"#,
    )
    .await;
    let positive = rows(db, r#"id, "positiveInteractions""#, r#""Profile""#, "id").await;
    json!({ "reviews": reviews, "deals": deals, "events": events, "sellers": sellers, "trust": trust, "positive": positive })
}

async fn run(db: &mut PgConnection, sql: String) {
    sqlx::raw_sql(AssertSqlSafe(sql)).execute(db).await.unwrap();
}

async fn wait_for_a_waiter(db: &mut PgConnection) {
    let mut waiting = 0_i64;
    for _ in 0..1000 {
        waiting = sqlx::query_scalar(
            "SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() AND wait_event_type = 'Lock'",
        )
            .fetch_one(&mut *db)
            .await
            .unwrap();
        if waiting > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(waiting > 0, "nobody waits for the lock");
}

/// Numbers by their value: Postgres writes `5` where a driver may read `5.0`.
fn by_value(value: &Value) -> Value {
    match value {
        Value::Number(n) => json!(n.as_f64()),
        Value::Array(items) => items.iter().map(by_value).collect(),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, value)| (key.clone(), by_value(value)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// `AREA_SELLERS_1_DB` is `W/bin/fleetdb area-sellers-1`. `AREA_SELLERS_1_LOGIN` may name the same database with the login of
/// `oracle/grants.ts`: the routes then have the rights of `oracle/grants.toml` and of the units they call, and no others.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_and_rows_as_typescript() {
    let url = std::env::var("AREA_SELLERS_1_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    let login = std::env::var("AREA_SELLERS_1_LOGIN").unwrap_or_else(|_| url.clone());
    assert_eq!(
        login.split_once('@').unwrap().1,
        url.split_once('@').unwrap().1
    );
    let auth = auth_server().await;
    let mut owner = PgConnection::connect(&url).await.unwrap();
    let functions = include_str!("../../../../../scripts/rust-login-small-reads.sql");
    run(&mut owner, functions.to_owned()).await;
    let mut failed = Vec::new();
    let mut cases = 0;
    for line in ROUTES.iter().flat_map(|part| part.lines()) {
        let case: Case = serde_json::from_str(line).unwrap();
        cases += 1;
        let setup = format!("{EMPTY};{WORLD}{}", case.sql.join(";"));
        sqlx::raw_sql(AssertSqlSafe(setup))
            .execute(&mut owner)
            .await
            .unwrap();
        if let Some(sql) = &case.before {
            run(&mut owner, sql.clone()).await;
        }
        assert_eq!(case.steps.len(), case.answers.len());
        for (at, (step, expected)) in case.steps.iter().zip(&case.answers).enumerate() {
            // A server of its own for each step: shutting it down waits for the work after the answer.
            let (routes, db) = server(&login, &auth, &case.gates);
            let encode = |id: &str| js_compat::url::encode_component(id);
            let mut request = match (&step.get, &step.post) {
                (Some(id), _) => Request::builder()
                    .method(Method::GET)
                    .uri(format!("/api/sellers/{}", encode(id))),
                (None, Some(id)) => Request::builder()
                    .method(Method::POST)
                    .uri(format!("/api/sellers/{}/reviews", encode(id))),
                (None, None) => unreachable!("a step is a GET or a POST"),
            };
            if let Some(lang) = &step.lang {
                request = request.header(header::COOKIE, format!("lang={lang}"));
            }
            if let Some(cookie) = &step.cookie {
                request = request.header(header::COOKIE, cookie);
            }
            let who = step.who.clone().unwrap_or_else(|| Some(BUYER.to_owned()));
            if let (Some(_), Some(who)) = (&step.post, who) {
                request = request.header(header::AUTHORIZATION, bearer(&who));
            }
            let mut request = request
                .body(Body::from(step.body.clone().unwrap_or_default()))
                .unwrap();
            let visitor = ClientIp(Ipv4Addr::LOCALHOST.to_string().into());
            request.extensions_mut().insert(visitor);
            let answer = match &step.race {
                None => routes.oneshot(request).await.unwrap(),
                Some(race) => {
                    let mut other = PgConnection::connect(&url).await.unwrap();
                    let hold = format!("BEGIN;{}", race.hold);
                    run(&mut other, hold).await;
                    let answering = tokio::spawn(routes.oneshot(request));
                    wait_for_a_waiter(&mut owner).await;
                    run(&mut other, format!("{};COMMIT", race.then.join(";"))).await;
                    answering.await.unwrap().unwrap()
                }
            };
            let status = answer.status().as_u16();
            let cache = answer
                .headers()
                .get(header::CACHE_CONTROL)
                .map(|v| v.to_str().unwrap().to_owned());
            let retry = answer.headers().contains_key(header::RETRY_AFTER);
            let body = to_bytes(answer.into_body(), 1 << 22).await.unwrap();
            let body = String::from_utf8(body.to_vec()).unwrap();
            assert!(db.shutdown(Duration::from_secs(20)).await);
            let got = (status, cache, retry, comparable(&body));
            let expected = (
                expected.0,
                expected.1.clone(),
                expected.2,
                comparable(&expected.3),
            );
            if got != expected {
                failed.push(format!("{} step {at}: {got:?} != {expected:?}", case.name));
            }
        }
        if let Some(sql) = &case.after {
            run(&mut owner, sql.clone()).await;
        }
        let got = state(&mut owner).await;
        if by_value(&got) != by_value(&case.state) {
            failed.push(format!("{} rows: {got} != {}", case.name, case.state));
        }
    }
    assert_eq!(cases, 210);
    assert!(
        failed.is_empty(),
        "{} differences\n{}",
        failed.len(),
        failed[..failed.len().min(8)].join("\n")
    );
}

/// `shop_is_verified()` of `scripts/rust-login-small-reads.sql` says what `isBusinessVerified()` said in the recording of eno-base, with every time moved
/// from the clock of the recording to this one.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_database_gives_the_badge_as_typescript() {
    let url = std::env::var("AREA_SELLERS_1_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    let mut owner = PgConnection::connect(&url).await.unwrap();
    let functions = include_str!("../../../../../scripts/rust-login-small-reads.sql");
    run(&mut owner, functions.to_owned()).await;
    let mut lines =
        include_str!("../../../eno-base/tests/fixtures/shared-lib-7-badge.jsonl").lines();
    let then: i64 = lines.next().unwrap().parse().unwrap();
    // Rolled back at the end.
    run(&mut owner, "BEGIN".to_owned()).await;
    let (mut yes, mut no, mut near) = (0, 0, 0);
    for line in lines {
        let case: Value = js_compat::json::parse(line).unwrap();
        let facts = &case[0];
        let now = DbTime::now().millis();
        let text = |name: &str| facts[name].as_str().map(str::to_owned);
        let time = |name: &str| {
            let at = js_compat::date::parse(facts[name].as_str()?).unwrap() as i64;
            Some(at - then)
        };
        let (checked, until) = (time("taxCheckedAt"), time("verifiedUntil"));
        // Too near an edge for two clocks.
        if checked.is_some_and(|at| (at + 180 * 86_400_000).abs() < 60_000)
            || until.is_some_and(|at| at.abs() < 60_000)
        {
            near += 1;
            continue;
        }
        let moved = |at: Option<i64>| at.and_then(|at| DbTime::from_millis(now + at));
        let id: String = sqlx::query_scalar(
            r#"INSERT INTO "Seller"(id, name, "legalName", "legalAddress", "idNumber", "taxCode", "taxCheckedAt", "taxRegisteredName", "taxActive",
                 "verifiedIdentityHash", "verifiedUntil") VALUES (gen_random_uuid()::text, $1, $2, $3, $4, $5, $6, $7, $8, $9, $10) RETURNING id"#,
        )
        .bind(text("name").unwrap())
        .bind(text("legalName"))
        .bind(text("legalAddress"))
        .bind(text("idNumber"))
        .bind(text("taxCode"))
        .bind(moved(checked))
        .bind(text("taxRegisteredName"))
        .bind(facts["taxActive"].as_bool())
        .bind(text("verifiedIdentityHash"))
        .bind(moved(until))
        .fetch_one(&mut owner)
        .await
        .unwrap();
        let got: bool = sqlx::query_scalar("SELECT public.shop_is_verified($1)")
            .bind(id)
            .fetch_one(&mut owner)
            .await
            .unwrap();
        let want = case[3].as_bool().unwrap();
        assert_eq!(got, want, "{line}");
        *(if want { &mut yes } else { &mut no }) += 1;
    }
    println!("{yes} with the badge, {no} without, {near} on an edge");
    assert!(yes >= 8 && no > 80 && near < 40, "{yes} {no} {near}");

    // Names of every kind against each other, as eno-base judges them.
    let names = [
        "Công ty TNHH Đông Á",
        "CONG TY TNHH DONG A",
        " công\u{a0}ty\u{3000}tnhh\tđông  á ",
        "ĐÔNG Á",
        "dong a",
        "ΑΣ ΑΣΣ Εταιρεία",
        "ας ασς εταιρεια",
        "İSTANBUL Ticaret",
        "istanbul ticaret",
        "🏠🏠🏠🏠",
        "🏠🏠🏠🏠 Nhà",
        "🏠🏠🏠",
        "🏠🏠🏠 x",
        "1234567",
        "1234567 8",
        "12345678",
        "12345678 9",
        "e\u{301}te\u{301} Straße",
        "\u{feff}",
        "\u{301}",
        "ﬁrma Ǆ Ⅷ Ａｂ",
        "firma dž viii ab",
    ];
    let now = DbTime::now();
    let day = |days: i64| DbTime::from_millis(now.millis() + days * 86_400_000);
    let mut badges = 0;
    run(
        &mut owner,
        r#"INSERT INTO "Seller"(id, name) VALUES ('s-names', 'x')"#.to_owned(),
    )
    .await;
    for name in names {
        for registered in names {
            for legal in [None, Some(""), Some(registered)] {
                let mut facts = VerificationFacts {
                    identity: SellerIdentity {
                        name: name.to_owned(),
                        legal_name: legal.map(str::to_owned),
                        legal_address: Some(registered.to_owned()),
                        id_number: Some("079 ٣ 123".to_owned()),
                        tax_code: Some("0300588569-001 x".to_owned()),
                    },
                    tax_checked_at: day(-1),
                    tax_registered_name: Some(registered.to_owned()),
                    tax_active: Some(true),
                    verified_identity_hash: None,
                    verified_until: day(1),
                };
                let hash = seller_identity_hash(&facts.identity);
                facts.verified_identity_hash = Some(hash.clone());
                let who = &facts.identity;
                sqlx::query(
                    r#"UPDATE "Seller" SET name = $1, "legalName" = $2, "legalAddress" = $3, "idNumber" = $4, "taxCode" = $5, "taxCheckedAt" = $6,
                         "taxRegisteredName" = $7, "taxActive" = true, "verifiedIdentityHash" = $8, "verifiedUntil" = $9 WHERE id = 's-names'"#,
                )
                .bind(&who.name)
                .bind(&who.legal_name)
                .bind(&who.legal_address)
                .bind(&who.id_number)
                .bind(&who.tax_code)
                .bind(facts.tax_checked_at)
                .bind(&facts.tax_registered_name)
                .bind(&hash)
                .bind(facts.verified_until)
                .execute(&mut owner)
                .await
                .unwrap();
                let got: bool = sqlx::query_scalar("SELECT public.shop_is_verified('s-names')")
                    .fetch_one(&mut owner)
                    .await
                    .unwrap();
                let want = is_business_verified(&facts, now);
                assert_eq!(got, want, "{name:?} {legal:?} {registered:?}");
                badges += u32::from(want);
            }
        }
    }
    run(&mut owner, "ROLLBACK".to_owned()).await;
    println!("{badges} badges of {}", names.len().pow(2) * 3);
    assert!(badges > 300, "{badges}");
}
