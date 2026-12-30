//! The own name and picture, the public words and pictures of the own shop, and the address of either, on real tables, with the service's own login
//! and exactly the rights of `scripts/db-gate/grants.toml`, through the whole server on a real connection. The heart is that nobody changes what is
//! another person's, that a number, the legal identity, an approval and the trust score are left to Next with nothing done here, and that an address
//! has one owner.

mod common;
mod signed_in;

use serde_json::{Value, json};
use signed_in::*;
use sqlx::{AssertSqlSafe, Connection, Executor, PgConnection};

const PROFILE: &str = "/api/profile";
const SHOP: &str = "/api/seller";
const HANDLE: &str = "/api/handle";
const PHONE: &str = "+84900770001";
const OK: (u16, &str) = (200, r#"{"ok":true}"#);

/// Every row these routes may touch, as text; the last of each row is what they must never touch.
const ROWS: &str = r#"
    SELECT 'person ' || right(id::text, 2) || ' ' || coalesce("displayName", '-') || ' ' || coalesce("avatarUrl", '-') || ' ' || coalesce(phone, '-') || ' '
             || coalesce("accountType", '-') || ' ' || "trustScore" FROM "Profile" WHERE email LIKE '%@own.example.test'
    UNION ALL SELECT 'shop ' || id || ' ' || name || '|' || coalesce(bio, '-') || '|' || coalesce(location, '-') || '|' || coalesce("avatarUrl", '-') || '|'
             || coalesce("bannerUrl", '-') || '|' || coalesce("bannerMobileUrl", '-') || '|' || coalesce(phone, '-') || '|' || coalesce("legalName", '-') || '|'
             || coalesce("idNumber", '-') || '|' || coalesce("verifiedIdentityHash", '-') || '|' || coalesce("identityUpdatedAt"::text, '-')
      FROM "Seller" WHERE id LIKE 'own-%'
    UNION ALL SELECT 'handle ' || handle || ' ' || coalesce("sellerId", right("profileId"::text, 2)) FROM "Handle"
     WHERE "sellerId" LIKE 'own-%' OR "profileId"::text LIKE '00000000-0000-4000-8000-0000000000b_'
    UNION ALL SELECT 'trust ' || right("subjectProfileId"::text, 2) || ' ' || coalesce(reason, '-') FROM "TrustEvent"
     WHERE "subjectProfileId"::text LIKE '00000000-0000-4000-8000-0000000000b_'
    ORDER BY 1"#;

/// The tests of this file share their rows.
static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

const RESET: [&str; 2] = [
    "DELETE FROM rl_window",
    r#"DELETE FROM "Handle" WHERE "sellerId" LIKE 'own-%' OR "profileId"::text LIKE '00000000-0000-4000-8000-0000000000b_'"#,
];

async fn seeded() -> Test {
    run(RESET.map(str::to_owned)).await;
    let mut test = Test::new(ROWS).await;
    // The functions know the storage of the site by its address; here it is a stand-in.
    test.sql(&format!(
        "DO $$ BEGIN EXECUTE regexp_replace(pg_get_functiondef('public.is_our_picture(text)'::regprocedure), '''https?://[^/]+/', '''{}/', 'g'); END $$",
        test.stand.base
    ))
    .await;
    test.sql(&format!(
        r#"UPDATE "Profile" SET phone = '{PHONE}', "accountType" = 'individual' WHERE id = '{ALPHA}'"#
    ))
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

async fn patch(test: &Test, path: &str, who: &str, body: &Value) -> Answer {
    let body = body.to_string();
    test.ask("PATCH", path, By::App(who), "", &body).await
}

/// A picture that lies in the site's own storage.
fn picture(test: &Test, name: &str) -> String {
    format!(
        "{}/storage/v1/object/public/listings/{name}.webp",
        test.stand.base
    )
}

/// The pages Next was asked to refresh since the last time.
fn refreshed(test: &Test) -> Vec<Value> {
    let known = &test.stand.known;
    let asked = std::mem::take(&mut *known.refreshed.lock().expect("lock"));
    asked
        .into_iter()
        .map(|body| body["paths"].clone())
        .collect()
}

async fn counted(test: &mut Test) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM rl_window")
        .fetch_one(&mut test.owner)
        .await
        .expect("count")
}

/// Next gets the whole request, and nothing was written or counted for it.
async fn is_next(test: &mut Test, path: &str, who: &str, body: &Value) {
    let (before, limits) = (test.rows().await, counted(test).await);
    let answer = patch(test, path, who, body).await;
    assert_eq!(
        answer.header("x-accel-redirect"),
        ["@eno_rs_to_next"],
        "{body} {answer:?}"
    );
    assert!(answer.body.is_empty() && answer.header("set-cookie").is_empty());
    assert_eq!(test.rows().await, before, "{body}");
    assert_eq!(counted(test).await, limits, "{body}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_person_changes_the_own_name_and_picture_and_never_the_number() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    let [alpha, beta] = [ALPHA, BETA].map(|who| test.stand.sign_in(who));
    let others = |rows: Vec<String>| -> Vec<String> {
        let not_alpha = |row: &String| !row.starts_with("person b1");
        rows.into_iter().filter(not_alpha).collect()
    };
    let before = others(test.rows().await);

    // The form sends the number with every save, as it is stored or as a person writes it.
    let face = picture(&test, "face");
    for (number, name) in [(PHONE, "Lan"), ("0900 770 001", "Lan Anh")] {
        let body =
            json!({ "displayName": format!(" {name} "), "phone": number, "avatarUrl": face });
        assert_eq!(said(&patch(&test, PROFILE, &alpha, &body).await), OK);
        assert_eq!(
            test.rows_of("person b1").await,
            [format!("person b1 {name} {face} {PHONE} individual 100")]
        );
    }
    // Once, for the one live listing: the second time it was the same picture.
    assert_eq!(refreshed(&test), [json!(["/listings/own-alphamark-mine"])]);
    let body = json!({ "avatarUrl": null });
    assert_eq!(said(&patch(&test, PROFILE, &alpha, &body).await), OK);
    assert_eq!(
        test.rows_of("person b1").await,
        [format!("person b1 Lan Anh - {PHONE} individual 100")]
    );
    assert_eq!(refreshed(&test).len(), 1);

    // ⛔ A shop with a picture of its own, and a business, never show the face of a person: no page changes.
    let logo = picture(&test, "logo");
    for sql in [
        format!(r#"UPDATE "Seller" SET "avatarUrl" = '{logo}' WHERE id = 'own-alphamark'"#),
        format!(r#"UPDATE "Seller" SET "avatarUrl" = NULL WHERE id = 'own-alphamark'"#),
    ] {
        test.sql(&sql).await;
        let body = json!({ "avatarUrl": face });
        assert_eq!(said(&patch(&test, PROFILE, &alpha, &body).await), OK);
        assert!(refreshed(&test).is_empty(), "{sql}");
        // For the second turn: a business, and no picture yet.
        test.sql(&format!(
            r#"UPDATE "Profile" SET "accountType" = 'business', "avatarUrl" = NULL WHERE id = '{ALPHA}'"#
        ))
        .await;
    }
    test.sql(r#"UPDATE "Seller" SET "avatarUrl" = NULL WHERE id = 'own-alphamark'"#)
        .await;
    assert_eq!(others(test.rows().await), before);

    // What a name may not hold, and a picture from elsewhere.
    let kept = test.rows().await;
    for (body, code) in [
        (json!({ "displayName": "x" }), "name_too_short"),
        (
            json!({ "displayName": "Lan 0901234567" }),
            "no_phone_in_name",
        ),
        (
            json!({ "displayName": "lan@example.com" }),
            "no_contact_in_name",
        ),
        (
            json!({ "avatarUrl": "https://x.test/a.webp" }),
            "bad_avatar",
        ),
        (json!(null), "Invalid body"),
    ] {
        let answer = patch(&test, PROFILE, &alpha, &body).await;
        let expected = json!({ "error": code }).to_string();
        assert_eq!(said(&answer), (400, &*expected), "{body}");
    }
    assert_eq!(test.rows().await, kept);

    // Another number, none, half of one, and the own one when somebody else's shop has it.
    for number in [json!("0900770002"), json!(""), json!(null), json!("090")] {
        let body = json!({ "displayName": "New", "phone": number });
        is_next(&mut test, PROFILE, &alpha, &body).await;
    }
    test.sql(&format!(
        r#"UPDATE "Seller" SET phone = '{PHONE}' WHERE id = 'own-betamark'"#
    ))
    .await;
    is_next(&mut test, PROFILE, &alpha, &json!({ "phone": PHONE })).await;
    // Beta asks with Alpha's number: not told whose it is.
    is_next(&mut test, PROFILE, &beta, &json!({ "phone": PHONE })).await;

    // Twenty saves an hour.
    test.sql("DELETE FROM rl_window").await;
    let body = json!({ "displayName": "Lan" });
    for _ in 0..20 {
        assert_eq!(said(&patch(&test, PROFILE, &alpha, &body).await), OK);
    }
    let answer = patch(&test, PROFILE, &alpha, &body).await;
    assert_eq!(said(&answer), (429, r#"{"error":"rate_limited"}"#));
    done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_owner_dresses_the_own_shop_and_the_rest_is_next_s() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    let [alpha, staff] = [ALPHA, STAFF].map(|who| test.stand.sign_in(who));
    let others = |rows: Vec<String>| -> Vec<String> {
        let not_mine = |row: &String| !row.starts_with("shop own-alphamark ");
        rows.into_iter().filter(not_mine).collect()
    };
    let before = others(test.rows().await);
    let rest = "alphamark-shop-phone|alphamark legal|alphamark-secret-number|-|-";
    let (wide, small) = (picture(&test, "wide"), picture(&test, "small"));

    let body = json!({ "bannerUrl": wide, "bannerMobileUrl": small });
    assert_eq!(said(&patch(&test, SHOP, &alpha, &body).await), OK);
    let row = format!("shop own-alphamark alphamark shop|alphamark bio|-|-|{wide}|{small}|{rest}");
    assert_eq!(test.rows_of("shop own-alphamark ").await, [row]);
    // As the banner editor sends it; and the words. An id and an owner in the body are nothing.
    let body = json!({ "bannerUrl": wide, "bannerMobileUrl": null, "name": " Lan Shop ", "bio": null, "location": "Hà Nội",
        "id": "own-betamark", "ownerId": BETA, "verifiedSeller": true, "trustScore": 100, "idNumber": "" });
    assert_eq!(said(&patch(&test, SHOP, &alpha, &body).await), OK);
    let row = format!("shop own-alphamark Lan Shop|-|Hà Nội|-|{wide}|-|{rest}");
    assert_eq!(test.rows_of("shop own-alphamark ").await, [row]);
    assert_eq!(others(test.rows().await), before);

    let kept = test.rows().await;
    for (body, code) in [
        (json!({ "name": "x" }), "name_too_short"),
        (json!({ "name": "Shop 0901234567" }), "no_phone_in_profile"),
        (json!({ "bio": "call 090.123.4567" }), "no_phone_in_profile"),
        (json!({ "name": "zalo: lanshop" }), "no_contact_in_name"),
        (
            json!({ "avatarUrl": "https://x.test/a.webp" }),
            "bad_avatar",
        ),
        (
            json!({ "bannerUrl": "https://x.test/a.webp" }),
            "bad_banner",
        ),
        (json!({ "bannerMobileUrl": "//x.test/a" }), "bad_banner"),
        (json!({ "bio": "a\0b" }), "Invalid body"),
    ] {
        let answer = patch(&test, SHOP, &alpha, &body).await;
        let expected = json!({ "error": code }).to_string();
        assert_eq!(said(&answer), (400, &*expected), "{body}");
    }
    assert_eq!(test.rows().await, kept);
    let answer = patch(&test, SHOP, &staff, &json!({ "name": "New" })).await;
    assert_eq!(said(&answer), (403, r#"{"error":"no_storefront"}"#));

    // ⛔ A number and the legal identity, even as they are.
    for (key, value) in [
        ("phone", "alphamark-shop-phone"),
        ("legalName", "alphamark legal"),
        ("legalAddress", ""),
        ("idNumber", "012345678901"),
        ("taxCode", ""),
    ] {
        is_next(
            &mut test,
            SHOP,
            &alpha,
            &json!({ "bio": "new", key: value }),
        )
        .await;
    }
    // ⛔ A new name of an approved shop. Its banner is no part of the approval.
    test.sql(
        r#"UPDATE "Seller" SET "verifiedIdentityHash" = 'approved' WHERE id = 'own-alphamark'"#,
    )
    .await;
    is_next(&mut test, SHOP, &alpha, &json!({ "name": "Another" })).await;
    let banner = json!({ "bannerUrl": null, "bannerMobileUrl": null });
    assert_eq!(said(&patch(&test, SHOP, &alpha, &banner).await), OK);
    // ⛔ An approval that lands during a rename: the rename waits for it, sees it, and is Next's.
    test.sql(r#"UPDATE "Seller" SET "verifiedIdentityHash" = NULL WHERE id = 'own-alphamark'"#)
        .await;
    let mut admin = PgConnection::connect(&common::url("postgres"))
        .await
        .expect("connect");
    for sql in [
        "BEGIN",
        r#"UPDATE "Seller" SET "verifiedIdentityHash" = 'approved' WHERE id = 'own-alphamark'"#,
    ] {
        admin.execute(sql).await.expect(sql);
    }
    let named = test.rows_of("shop own-alphamark ").await;
    let body = json!({ "name": "Another" });
    let renames = patch(&test, SHOP, &alpha, &body);
    let ends = async {
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
        admin.execute("COMMIT").await.expect("commit");
    };
    let (answer, ()) = tokio::join!(renames, ends);
    assert_eq!(answer.header("x-accel-redirect"), ["@eno_rs_to_next"]);
    let kept = named[0].replace("number|-|-", "number|approved|-");
    assert_eq!(test.rows_of("shop own-alphamark ").await, [kept]);
    // ⛔ The save that fills the shop out is the trust score's, until its one event is there; so is every later one of a shop without it.
    let fills = json!({ "bio": "words", "location": "Huế", "avatarUrl": picture(&test, "logo") });
    is_next(&mut test, SHOP, &alpha, &fills).await;
    test.sql(&format!(r#"INSERT INTO "TrustEvent" (id, "subjectProfileId", type, delta, reason) VALUES ('own-full', '{ALPHA}', 'engagement', 0, 'profile_complete')"#))
        .await;
    assert_eq!(said(&patch(&test, SHOP, &alpha, &fills).await), OK);
    assert_eq!(test.rows_of("trust b1").await.len(), 2);
    assert!(refreshed(&test).is_empty());
    done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_address_has_one_owner_and_its_old_one_is_free() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    let [alpha, beta, staff] = [ALPHA, BETA, STAFF].map(|who| test.stand.sign_in(who));
    let claim = |handle: &str, target: &str| json!({ "handle": handle, "target": target });
    let taken = (409, r#"{"error":"taken"}"#);

    let answer = test
        .post(HANDLE, &alpha, claim(" @Own_Lan ", "seller"))
        .await;
    assert_eq!(
        said(&answer),
        (200, r#"{"handle":"own_lan","url":"https://ownlan.eno.vn"}"#)
    );
    let answer = test
        .post(HANDLE, &alpha, claim("own-lan-me", "profile"))
        .await;
    assert_eq!(said(&answer), (200, r#"{"handle":"own-lan-me"}"#));
    let mine = ["handle own-lan-me b1", "handle own_lan own-alphamark"];
    let handles = |rows: Vec<String>, of: &str| -> Vec<String> {
        rows.into_iter().filter(|row| row.ends_with(of)).collect()
    };
    let rows = test.rows_of("handle").await;
    assert_eq!(
        [handles(rows.clone(), "b1"), handles(rows, "own-alphamark")].concat(),
        mine
    );

    // Taken by its name, and by another spelling of the same host; the shop that asked keeps what it had.
    let before = test.rows().await;
    for name in ["own_lan", "ownlan", "own_l_an", "own-lan-me"] {
        let answer = test.post(HANDLE, &beta, claim(name, "seller")).await;
        assert_eq!(said(&answer), taken, "{name}");
    }
    test.sql("DELETE FROM rl_window").await;
    // The own address of the person is in the way of the own shop too.
    let answer = test
        .post(HANDLE, &alpha, claim("own-lan-me", "seller"))
        .await;
    assert_eq!(said(&answer), taken);
    for (name, status, code) in [
        ("admin", 400, "reserved"),
        ("ad_min", 400, "reserved"),
        ("a", 400, "invalid"),
        ("own lan", 400, "invalid"),
    ] {
        let answer = test.post(HANDLE, &beta, claim(name, "seller")).await;
        let expected = json!({ "error": code }).to_string();
        assert_eq!(said(&answer), (status, &*expected), "{name}");
    }
    let answer = test
        .post(HANDLE, &staff, claim("own-staff", "seller"))
        .await;
    assert_eq!(said(&answer), (400, r#"{"error":"no_shop"}"#));
    assert_eq!(test.rows().await, before);

    // What the editor is told while it is typed.
    for (who, name, target, says) in [
        (
            &beta,
            "own_lan",
            "seller",
            r#""available":false,"reason":"taken""#,
        ),
        (
            &beta,
            "ownlan",
            "seller",
            r#""available":false,"reason":"taken""#,
        ),
        (&alpha, "ownlan", "seller", r#""available":true"#),
        (
            &alpha,
            "ownlan",
            "profile",
            r#""available":false,"reason":"taken""#,
        ),
        (&beta, "own-free", "seller", r#""available":true"#),
        (
            &beta,
            "admin",
            "seller",
            r#""valid":false,"available":false,"reason":"reserved""#,
        ),
    ] {
        let path = format!("{HANDLE}/check?h={name}&target={target}");
        let answer = test.line().await.get(&path, By::App(who)).await;
        assert!(
            answer.status == 200 && answer.body.contains(says),
            "{path} {answer:?}"
        );
    }

    // The same host for the own shop in another spelling, and the old name goes to whoever asks next.
    let answer = test.post(HANDLE, &alpha, claim("ownlan", "seller")).await;
    assert_eq!(answer.status, 200, "{answer:?}");
    let answer = test
        .post(HANDLE, &alpha, claim("own-other-name", "seller"))
        .await;
    assert_eq!(answer.status, 200, "{answer:?}");
    let answer = test.post(HANDLE, &beta, claim("own_lan", "seller")).await;
    assert_eq!(answer.status, 200, "{answer:?}");

    // Two people at once, eight times: one has it, and the other keeps the old one.
    test.sql("DELETE FROM rl_window").await;
    let sends = (0..8).map(|n| {
        let who = if n % 2 == 0 { &alpha } else { &beta };
        test.post(HANDLE, who, claim("own-race", "profile"))
    });
    let got = futures_util::future::join_all(sends).await;
    assert!(
        got.iter().all(|answer| [200, 409].contains(&answer.status)),
        "{got:?}"
    );
    let rows = test.rows_of("handle").await;
    let of = |who: &str| rows.iter().filter(|row| row.ends_with(who)).count();
    assert_eq!([of("b1"), of("b2")], [1, 1], "{rows:?}");
    assert_eq!(
        rows.iter().filter(|row| row.contains("own-race")).count(),
        1
    );

    // And two spellings of one host, which the key of the table does not see: ten rounds of six.
    for round in 0..10 {
        test.sql("DELETE FROM rl_window").await;
        let names = [format!("own_twin{round}"), format!("owntwin{round}")];
        let sends = (0..6).map(|n| {
            let who = if n % 2 == 0 { &alpha } else { &beta };
            test.post(HANDLE, who, claim(&names[n % 2], "profile"))
        });
        let got = futures_util::future::join_all(sends).await;
        assert!(
            got.iter().all(|answer| [200, 409].contains(&answer.status)),
            "{got:?}"
        );
        let rows = test.rows_of("handle").await;
        let on_it = |row: &&String| names.iter().any(|name| row.contains(&format!("{name} ")));
        assert_eq!(rows.iter().filter(on_it).count(), 1, "{rows:?}");
    }

    // Next holds its lock, and has claimed the other spelling, but not to the end: the claim here waits, then reads it.
    test.sql("DELETE FROM rl_window").await;
    let handles = include_str!("../../../src/lib/handle.ts");
    let lock = handles.split("await tx.$executeRaw`").nth(1).expect("lock");
    let lock = lock.split('`').next().expect("lock");
    let mut next = PgConnection::connect(&common::url("postgres"))
        .await
        .expect("connect");
    for sql in [
        "BEGIN",
        lock,
        "INSERT INTO \"Handle\" (handle, \"sellerId\") VALUES ('own_across', 'own-other')",
    ] {
        next.execute(AssertSqlSafe(sql.to_owned()))
            .await
            .expect(sql);
    }
    let claims = test.post(HANDLE, &alpha, claim("ownacross", "seller"));
    let ends = async {
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
        next.execute("COMMIT").await.expect("commit");
    };
    let (answer, ()) = tokio::join!(claims, ends);
    assert_eq!(said(&answer), taken);
    let across = test.rows_of("handle").await;
    let across = across.iter().filter(|row| row.contains("across"));
    assert_eq!(across.collect::<Vec<_>>(), ["handle own_across own-other"]);

    // Six an hour, right or wrong.
    test.sql("DELETE FROM rl_window").await;
    for _ in 0..6 {
        assert_eq!(test.post(HANDLE, &alpha, json!({})).await.status, 400);
    }
    let answer = test.post(HANDLE, &alpha, claim("own-late", "seller")).await;
    assert_eq!(answer.status, 429);
    done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_session_that_ends_is_handed_on_and_one_that_has_ended_is_refused() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    let token = test.stand.sign_in(ALPHA);
    let before = test.rows().await;
    let asks = [
        ("PATCH", PROFILE, r#"{"displayName":"New"}"#),
        ("PATCH", SHOP, r#"{"bio":"new"}"#),
        ("POST", HANDLE, r#"{"handle":"own-new"}"#),
        ("GET", "/api/handle/check?h=own-new", ""),
    ];
    for (method, path, body) in asks {
        let answer = test.ask(method, path, By::Ended(&token), "", body).await;
        assert_eq!(
            answer.header("x-accel-redirect"),
            ["@eno_rs_to_next"],
            "{path}"
        );
        assert!(answer.body.is_empty(), "{path}");
        let guest = test.ask(method, path, By::Nobody, "", body).await;
        assert_eq!(
            said(&guest),
            (401, r#"{"error":"auth_required"}"#),
            "{path}"
        );
    }
    test.sql(&format!(
        "DELETE FROM auth.sessions WHERE user_id = '{ALPHA}'"
    ))
    .await;
    for (method, path, body) in &asks[..3] {
        let answer = test.ask(method, path, By::App(&token), "", body).await;
        assert_eq!(
            said(&answer),
            (401, r#"{"error":"auth_required"}"#),
            "{path}"
        );
    }
    assert_eq!(test.rows().await, before);
    assert_eq!(counted(&mut test).await, 0);
    done().await;
}

/// The login itself: no write of these tables, and each function only for a live session of the person it names, and only for what is theirs.
#[tokio::test(flavor = "multi_thread")]
async fn the_login_changes_nothing_without_the_persons_session() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    let mut service = PgConnection::connect(&common::url("eno_rust"))
        .await
        .expect("connect");
    for table in [
        r#"SELECT phone FROM "Profile""#,
        r#"SELECT phone FROM "Seller""#,
        r#"SELECT "verifiedIdentityHash" FROM "Seller""#,
        r#"UPDATE "Profile" SET "displayName" = 'x'"#,
        r#"UPDATE "Seller" SET name = 'x'"#,
        r#"DELETE FROM "Handle""#,
        r#"INSERT INTO "Handle" (handle, "sellerId") VALUES ('own-x', 'own-other')"#,
    ] {
        let refused = service.execute(table).await.expect_err(table);
        assert!(
            refused.to_string().contains("permission denied"),
            "{table}: {refused}"
        );
    }
    let (own, other) = (session_id(ALPHA, 1), session_id(BETA, 1));
    let before = test.rows().await;
    let calls = |session: &str| {
        [
            format!(
                "SELECT count(*) FROM public.own_profile_save('{ALPHA}', {session}, 'New', true, NULL)"
            ),
            format!(
                "SELECT count(public.own_shop_save('{ALPHA}', {session}, '{{\"bio\": \"new\"}}'))"
            ),
            format!("SELECT count(public.own_handle_claim('{ALPHA}', {session}, true, 'own-new'))"),
            format!("SELECT public.own_phone_stands('{ALPHA}', {session}, '{PHONE}')::int::bigint"),
        ]
    };
    // Somebody else's session, one that is over, and none.
    for session in [
        format!("'{other}'"),
        "'00000000-0000-4000-9000-000000000000'".to_owned(),
        "NULL".to_owned(),
    ] {
        for call in calls(&session) {
            assert_eq!(one::<i64>(&mut service, &call).await, 0, "{call}");
        }
    }
    assert_eq!(test.rows().await, before);
    // ⛔ The functions look themselves: a number, an approval, a trust event and a handle that is taken.
    for (sent, stands) in [(PHONE, true), ("+84900770002", false), ("", false)] {
        let ask = format!("SELECT public.own_phone_stands('{ALPHA}', '{own}', '{sent}')");
        assert_eq!(one::<bool>(&mut service, &ask).await, stands, "{sent}");
    }
    for body in [
        r#"{"phone": "1"}"#,
        r#"{"bio": "x", "verifiedSeller": true}"#,
        r#"{"trustScore": 100}"#,
        r#"{"name": null}"#,
        r#"{"bio": 1}"#,
        "{}",
        "[]",
    ] {
        let sql = format!("SELECT public.own_shop_save('{ALPHA}', '{own}', '{body}')");
        let refused = service.execute(AssertSqlSafe(sql)).await.expect_err(body);
        assert!(
            refused.to_string().contains("not a shop"),
            "{body}: {refused}"
        );
    }
    // ⛔ A picture from elsewhere, or a second spelling of one of ours.
    let ours = format!("{}/storage/v1/object/public/listings/", test.stand.base);
    for (url, good) in [
        (format!("{ours}a/b-1_c.webp"), true),
        (format!("{ours}A.JPeG"), true),
        ("https://x.test/a.webp".to_owned(), false),
        (format!("https://x.test/?{ours}a.webp"), false),
        (
            ours.replace("/listings/", "/listing-videos/") + "a.webp",
            false,
        ),
        (
            ours.replace("/object/public/", "/object/sign/") + "a.webp",
            false,
        ),
        (format!("{ours}a.webp?x"), false),
        (format!("{ours}a.webp#x"), false),
        (format!("{ours}a/../b.webp"), false),
        (format!("{ours}a//b.webp"), false),
        (format!("{ours}a%2Fb.webp"), false),
        (format!("{ours}a.webp\n"), false),
        (format!("{ours}a.svg"), false),
        (format!("{ours}.webp"), false),
    ] {
        let mut tx = service.begin().await.expect("begin");
        let mut calls = vec![format!(
            "SELECT count(*) FROM public.own_profile_save('{ALPHA}', '{own}', NULL, true, '{url}')"
        )];
        for key in ["avatarUrl", "bannerUrl", "bannerMobileUrl"] {
            let body = json!({ key: url });
            calls.push(format!(
                "SELECT count(public.own_shop_save('{ALPHA}', '{own}', '{body}'))"
            ));
        }
        for sql in calls {
            let mut point = tx.begin().await.expect("savepoint");
            let done = point.execute(AssertSqlSafe(sql.clone())).await;
            assert_eq!(done.is_ok(), good, "{sql}");
            point.rollback().await.expect("rollback");
        }
        tx.rollback().await.expect("rollback");
    }
    for name in ["Own-new", "a", "own new", "own_"] {
        let sql = format!("SELECT public.own_handle_claim('{ALPHA}', '{own}', true, '{name}')");
        let refused = service.execute(AssertSqlSafe(sql)).await.expect_err(name);
        assert!(
            refused.to_string().contains("not a handle"),
            "{name}: {refused}"
        );
    }
    for name in ["own-betamark-shop", "own-betamark-me", "own-alphamark-me"] {
        let ask = format!("SELECT public.own_handle_claim('{ALPHA}', '{own}', true, '{name}')");
        assert_eq!(one::<String>(&mut service, &ask).await, "taken", "{name}");
    }
    assert_eq!(test.rows().await, before);
    for call in calls(&format!("'{own}'")) {
        assert_eq!(one::<i64>(&mut service, &call).await, 1, "{call}");
    }
    done().await;
}

async fn one<T>(service: &mut PgConnection, sql: &str) -> T
where
    T: Send + Unpin,
    (T,): for<'r> sqlx::FromRow<'r, sqlx::postgres::PgRow>,
{
    sqlx::query_as::<_, (T,)>(AssertSqlSafe(sql.to_owned()))
        .fetch_one(service)
        .await
        .unwrap_or_else(|error| panic!("{sql}: {error}"))
        .0
}
