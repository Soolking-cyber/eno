//! A seller takes a listing of the own shop off the site: hidden, sold elsewhere or to nobody named, deleted. On real tables, with the service's own
//! login and exactly the rights of `scripts/db-gate/grants.toml`, through the whole server on a real connection. The heart is that nobody touches
//! another shop's listing, that each change leaves one note for Next and no more, that nothing here puts a listing back on sale, and that a sale
//! its buyer has confirmed stays as it is.

mod common;
mod signed_in;

use std::sync::atomic::Ordering::Relaxed;

use eno_base::compliance_legal_basis::LegalBasisKey;
use eno_db::DbTime;
use eno_trust::compliance_audit::{ActorType, AuditInput, SubjectType, compute_row_hash};
use serde_json::{Value, json};
use signed_in::*;
use sqlx::{AssertSqlSafe, Connection, Executor};

const MINE: &str = "own-alphamark-mine";
const SOLD: &str = "own-alphamark-sold";
const THEIRS: &str = "own-betamark-mine";

/// Every row these routes may touch, as text.
const ROWS: &str = r#"
    SELECT 'listing ' || id || ' ' || (to_jsonb(x) - 'categoryId')::text FROM "Listing" x WHERE id LIKE 'own-%'
    UNION ALL SELECT 'bell ' || id || ' ' || right("recipientId"::text, 2) FROM "Notification"
     WHERE "recipientId"::text LIKE '00000000-0000-4000-8000-0000000000b_'
    UNION ALL SELECT 'note ' || note::text FROM listing_note
    UNION ALL SELECT 'fell ' || shop || ' ' || listing || ' ' || was || ' ' || became FROM listing_down
    UNION ALL SELECT 'audit ' || "subjectId" || ' ' || action || ' ' || coalesce("actorId", '-') FROM compliance_audit WHERE "subjectId" LIKE 'own-%'
    ORDER BY 1"#;

/// The tests of this file share their rows.
static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

const RESET: [&str; 3] = [
    "DELETE FROM rl_window",
    "DELETE FROM listing_note",
    "DELETE FROM listing_down",
];

async fn seeded() -> Test {
    run(RESET.map(str::to_owned)).await;
    Test::new(ROWS).await
}

async fn done() {
    run(RESET.map(str::to_owned)).await;
    run(CLEAR.map(str::to_owned)).await;
}

fn said(answer: &Answer) -> (u16, &str) {
    (answer.status, &answer.body)
}

async fn status(test: &Test, who: &str, id: &str, status: &str) -> Answer {
    let path = format!("/api/listings/{id}/status");
    test.post(&path, who, json!({ "status": status })).await
}

async fn sold(test: &Test, who: &str, id: &str, body: Value) -> Answer {
    test.post(&format!("/api/listings/{id}/sold"), who, body)
        .await
}

async fn delete(test: &Test, who: &str, id: &str, more: &str) -> Answer {
    let path = format!("/api/listings/{id}");
    test.ask("DELETE", &path, By::App(who), more, "").await
}

async fn listing_row(test: &mut Test, id: &str) -> Value {
    let row = sqlx::query_scalar(r#"SELECT to_jsonb(x) FROM "Listing" x WHERE id = $1"#);
    row.bind(id).fetch_one(&mut test.owner).await.expect("row")
}

/// The own listing with everything on it that a delete takes off or must leave.
async fn rich(test: &mut Test, status: &str) -> Value {
    test.sql(&format!(
        r#"UPDATE "Listing" SET status = '{status}', verified = true, featured = true, "identityHold" = true, "externalId" = 'their "7" ü',
             "brandSlug" = 'acme', images = '["https://x.example.test/1.webp","https://x.example.test/2.webp"]', "soldAt" = NULL,
             "updatedAt" = '2026-01-02' WHERE id = '{MINE}'"#
    ))
    .await;
    listing_row(test, MINE).await
}

/// The seeded person has open reports and a state of their own, which keep a listing from being deleted.
async fn unheld(test: &mut Test) {
    test.sql(&format!(
        r#"DELETE FROM "Report" WHERE "targetProfileId" = '{ALPHA}' OR "targetSellerId" = 'own-alphamark' OR "listingId" LIKE 'own-alphamark%';
           UPDATE "Profile" SET "enforcementState" = 'good_standing' WHERE id = '{ALPHA}'"#
    ))
    .await;
}

/// The row is what it was but for these columns, and its new time, which is answered.
async fn changed(test: &mut Test, mut before: Value, to: Value) -> Value {
    let after = listing_row(test, MINE).await;
    let at = after["updatedAt"].clone();
    assert!(at.as_str() > before["updatedAt"].as_str(), "{at}");
    before["updatedAt"] = at.clone();
    for (column, value) in to.as_object().expect("columns") {
        assert!(before.get(column).is_some(), "{column}");
        let value = if value == "now" { &at } else { value };
        assert_ne!(&before[column], value, "{column}");
        before[column] = value.clone();
    }
    assert_eq!(after, before);
    at
}

/// Taken out, as Next does.
async fn notes(test: &mut Test) -> Value {
    let taken = "WITH gone AS (DELETE FROM listing_note RETURNING note, id)
                 SELECT coalesce(jsonb_agg(note ORDER BY id), '[]') FROM gone";
    let notes = sqlx::query_scalar(taken).fetch_one(&mut test.owner).await;
    notes.expect("notes")
}

fn down(id: &str, status: &str, active: bool) -> Value {
    json!({ "kind": "down", "id": id, "status": status, "wasActive": active })
}

fn asked(test: &Test) -> usize {
    test.stand.known.noted.swap(0, Relaxed)
}

/// Next gets the whole request, and nothing was written for it.
async fn is_next(test: &mut Test, before: &[String], answer: Answer, what: &str) {
    let to = answer.header("x-accel-redirect");
    assert_eq!(to, ["@eno_rs_to_next"], "{what} {answer:?}");
    assert!(answer.body.is_empty() && answer.header("set-cookie").is_empty());
    assert_eq!(test.rows().await, before, "{what}");
    assert_eq!(asked(test), 0, "{what}");
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_owner_of_the_shop_and_only_with_a_live_session() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    let (alpha, beta, shopless) = (
        test.stand.sign_in(ALPHA),
        test.stand.sign_in(BETA),
        test.stand.sign_in(STAFF),
    );
    let before = test.rows().await;
    for (who, id, code, error) in [
        (&beta, MINE, 403, "forbidden"),
        (&alpha, THEIRS, 403, "forbidden"),
        (&shopless, MINE, 403, "no_storefront"),
        (&alpha, "own-nothing", 404, "not_found"),
    ] {
        let error = format!(r#"{{"error":"{error}"}}"#);
        for answer in [
            status(&test, who, id, "hidden").await,
            sold(&test, who, id, json!({ "channel": "external" })).await,
            delete(&test, who, id, "").await,
        ] {
            assert_eq!(said(&answer), (code, &*error), "{id}");
        }
    }
    for (method, path) in [("POST", "/status"), ("POST", "/sold"), ("DELETE", "")] {
        let path = format!("/api/listings/{MINE}{path}");
        let answer = test
            .ask(method, &path, By::Nobody, "", r#"{"status":"hidden"}"#)
            .await;
        assert_eq!(said(&answer), (401, r#"{"error":"auth_required"}"#));
    }

    // The page was another person's when the button was pressed.
    let other = format!("x-eno-acting-account: {BETA}\r\n");
    let answer = delete(&test, &alpha, MINE, &other).await;
    assert_eq!(said(&answer), (409, r#"{"error":"account_changed"}"#));

    // A token that is still good, of a session that has ended: the functions look at the session themselves.
    test.sql(&format!(
        "DELETE FROM auth.sessions WHERE user_id = '{ALPHA}'"
    ))
    .await;
    for answer in [
        status(&test, &alpha, MINE, "hidden").await,
        sold(&test, &alpha, MINE, json!({})).await,
        delete(&test, &alpha, MINE, "").await,
    ] {
        assert_eq!(answer.status, 401, "{answer:?}");
    }
    assert_eq!((test.rows().await, asked(&test)), (before, 0));
    done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn what_next_answers_is_handed_on_whole() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    let who = test.stand.sign_in(ALPHA);
    test.sql(&format!(
        r#"UPDATE "Listing" SET "listingType" = 'teacher' WHERE id = '{SOLD}'"#
    ))
    .await;
    let before = test.rows().await;

    for wanted in ["active", "removed", "gone", ""] {
        let answer = status(&test, &who, MINE, wanted).await;
        is_next(&mut test, &before, answer, wanted).await;
    }
    let named = json!({ "buyerProfileId": BETA, "channel": "eno" });
    let answer = sold(&test, &who, MINE, named).await;
    is_next(&mut test, &before, answer, "a buyer").await;
    // A teacher's profile.
    let answer = status(&test, &who, SOLD, "hidden").await;
    is_next(&mut test, &before, answer, "teacher hidden").await;
    let answer = sold(&test, &who, SOLD, json!({})).await;
    is_next(&mut test, &before, answer, "teacher sold").await;
    let answer = delete(&test, &who, SOLD, "").await;
    is_next(&mut test, &before, answer, "teacher deleted").await;
    // A session about to end is Next's to renew.
    let path = format!("/api/listings/{MINE}");
    let answer = test.ask("DELETE", &path, By::Ended(&who), "", "").await;
    is_next(&mut test, &before, answer, "ended").await;

    // An hour's worth of the shop.
    test.sql(
        "INSERT INTO listing_down (shop, listing, was, became, at)
         SELECT 'own-alphamark', 'x', 'active', 'hidden', now() - interval '59 minutes' FROM generate_series(1, 2000)",
    )
    .await;
    let before = test.rows().await;
    let answer = status(&test, &who, MINE, "hidden").await;
    is_next(&mut test, &before, answer, "many hidden").await;
    let answer = sold(&test, &who, MINE, json!({})).await;
    is_next(&mut test, &before, answer, "many sold").await;
    let answer = delete(&test, &who, MINE, "").await;
    is_next(&mut test, &before, answer, "many deleted").await;

    // An hour's worth of deletes: the shop may still hide.
    run(RESET.map(str::to_owned)).await;
    test.sql(
        "INSERT INTO listing_down (shop, listing, was, became, at)
         SELECT 'own-alphamark', 'x', 'active', 'removed', now() - interval '59 minutes' FROM generate_series(1, 200)
         UNION ALL SELECT 'own-betamark', 'x', 'active', 'removed', now() FROM generate_series(1, 200)",
    )
    .await;
    let before = test.rows().await;
    let answer = delete(&test, &who, MINE, "").await;
    is_next(&mut test, &before, answer, "200 deleted").await;
    let answer = status(&test, &who, MINE, "hidden").await;
    assert_eq!(answer.status, 200, "{answer:?}");
    asked(&test);
    // The one before: it is still deleted here.
    unheld(&mut test).await;
    test.sql("DELETE FROM listing_down WHERE id = (SELECT min(id) FROM listing_down WHERE shop = 'own-alphamark')").await;
    let answer = delete(&test, &who, MINE, "").await;
    assert_eq!(said(&answer), (200, r#"{"ok":true}"#));
    asked(&test);
    test.sql(&format!(
        r#"UPDATE "Listing" SET status = 'active' WHERE id = '{MINE}'"#
    ))
    .await;
    let before = test.rows().await;

    // Unreadable is refused here, as in Next, and nothing is written.
    let path = format!("/api/listings/{MINE}/status");
    let answer = test.ask("POST", &path, By::App(&who), "", "{").await;
    assert_eq!(said(&answer), (400, r#"{"error":"Invalid body"}"#));
    assert_eq!(test.rows().await, before);
    done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn hidden_and_sold_leave_one_note_each() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    let who = test.stand.sign_in(ALPHA);
    let theirs = listing_row(&mut test, THEIRS).await;

    let answer = status(&test, &who, MINE, "sold").await;
    assert_eq!(said(&answer), (200, r#"{"ok":true,"status":"sold"}"#));
    let first = listing_row(&mut test, MINE).await;
    assert_eq!(
        (&first["status"], &first["soldAt"]),
        (&json!("sold"), &first["updatedAt"])
    );
    assert_eq!(notes(&mut test).await, json!([down(MINE, "sold", true)]));
    assert_eq!(asked(&test), 1);

    let answer = status(&test, &who, MINE, "hidden").await;
    assert_eq!(said(&answer), (200, r#"{"ok":true,"status":"hidden"}"#));
    let hidden = listing_row(&mut test, MINE).await;
    assert_eq!(
        (&hidden["status"], &hidden["soldAt"]),
        (&json!("hidden"), &first["soldAt"])
    );
    assert_eq!(notes(&mut test).await, json!([down(MINE, "hidden", false)]));

    // Elsewhere, with what the seller said. A figure that nobody can mean is left out.
    let sale = json!({ "channel": "external", "platform": " Chợ Tốt ", "salePrice": 5 });
    let answer = sold(&test, &who, MINE, sale).await;
    assert_eq!(said(&answer), (200, r#"{"ok":true,"asked":false}"#));
    let row = listing_row(&mut test, MINE).await;
    let kept = json!([
        row["status"],
        row["soldChannel"],
        row["soldPlatform"],
        row["salePrice"],
        row["soldAt"]
    ]);
    let expected = json!(["sold", "external", "Chợ Tốt", 5, first["soldAt"]]);
    assert_eq!(kept, expected);
    let answer = sold(&test, &who, MINE, json!({ "salePrice": "much" })).await;
    assert_eq!(answer.status, 200);
    let row = listing_row(&mut test, MINE).await;
    let kept = json!([row["soldChannel"], row["soldPlatform"], row["salePrice"]]);
    assert_eq!(kept, json!([null, null, null]));
    assert_eq!(
        notes(&mut test).await,
        json!([down(MINE, "sold", false), down(MINE, "sold", false)])
    );
    assert_eq!(asked(&test), 3);
    assert_eq!(listing_row(&mut test, THEIRS).await, theirs);
    done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_whole_row_after_a_hide_a_sale_and_a_delete() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    let who = test.stand.sign_in(ALPHA);
    let theirs = listing_row(&mut test, THEIRS).await;

    let before = rich(&mut test, "active").await;
    assert_eq!(status(&test, &who, MINE, "hidden").await.status, 200);
    changed(&mut test, before, json!({ "status": "hidden" })).await;
    assert_eq!(notes(&mut test).await, json!([down(MINE, "hidden", true)]));

    let before = rich(&mut test, "active").await;
    assert_eq!(status(&test, &who, MINE, "sold").await.status, 200);
    let sale = json!({ "status": "sold", "soldAt": "now" });
    changed(&mut test, before, sale).await;
    assert_eq!(notes(&mut test).await, json!([down(MINE, "sold", true)]));

    let before = rich(&mut test, "hidden").await;
    let body = json!({ "channel": "external", "platform": "Zalo", "salePrice": 5 });
    assert_eq!(sold(&test, &who, MINE, body).await.status, 200);
    let sale = json!({ "status": "sold", "soldAt": "now", "soldChannel": "external", "soldPlatform": "Zalo", "salePrice": 5 });
    changed(&mut test, before, sale).await;
    assert_eq!(notes(&mut test).await, json!([down(MINE, "sold", false)]));

    // The record stays, with its photos and its brand.
    let before = rich(&mut test, "active").await;
    unheld(&mut test).await;
    let answer = delete(&test, &who, MINE, "").await;
    assert_eq!(said(&answer), (200, r#"{"ok":true}"#));
    let gone = json!({ "status": "removed", "verified": false, "featured": false, "identityHold": false, "externalId": null });
    changed(&mut test, before, gone).await;
    let note =
        json!({ "kind": "deleted", "id": MINE, "sellerId": "own-alphamark", "brandSlug": "acme" });
    assert_eq!(notes(&mut test).await, json!([note]));
    let detail = json!({ "by": "seller", "externalId": "their \"7\" ü", "reason": "seller_deleted", "priorStatus": "active", "priorVerified": true,
        "sellerId": "own-alphamark" });
    audited(&mut test, detail).await;
    assert_eq!(listing_row(&mut test, THEIRS).await, theirs);
    done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_confirmed_sale_stays_and_an_open_question_goes() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    let who = test.stand.sign_in(ALPHA);
    let named = |confirmed: &str, declined: &str| {
        format!(
            r#"UPDATE "Listing" SET status = 'sold', "soldAt" = '2026-01-02', "soldChannel" = 'eno', "soldToProfileId" = '{BETA}',
                 "saleConfirmedAt" = {confirmed}, "saleDeclinedAt" = {declined} WHERE id = '{SOLD}'"#
        )
    };
    test.sql(&named("now()", "NULL")).await;
    let before = test.rows().await;
    for body in [json!({}), json!({ "channel": "external" })] {
        let answer = sold(&test, &who, SOLD, body).await;
        assert_eq!(said(&answer), (409, r#"{"error":"already_confirmed"}"#));
    }
    assert_eq!((test.rows().await, asked(&test)), (before, 0));

    // Not confirmed, or taken back: another sale. Only the question about this listing goes, and only from that buyer.
    for (confirmed, declined) in [("NULL", "NULL"), ("now()", "now()")] {
        test.sql(&named(confirmed, declined)).await;
        test.sql(&format!(
            r#"DELETE FROM "Notification" WHERE id LIKE 'own-q%'; INSERT INTO "Notification" (id, "recipientId", type, title, body, url, "listingId") VALUES
               ('own-q1', '{BETA}', 'sale_confirm', 'x', 'x', '/x', '{SOLD}'), ('own-q2', '{BETA}', 'sale_confirm', 'x', 'x', '/x', '{MINE}'),
               ('own-q3', '{BETA}', 'system', 'x', 'x', '/x', '{SOLD}'), ('own-q4', '{OTHER}', 'sale_confirm', 'x', 'x', '/x', '{SOLD}')"#
        ))
        .await;
        let answer = sold(&test, &who, SOLD, json!({ "channel": "external" })).await;
        assert_eq!(answer.status, 200, "{answer:?}");
        let row = listing_row(&mut test, SOLD).await;
        let kept = json!([
            row["soldChannel"],
            row["soldToProfileId"],
            row["saleConfirmedAt"],
            row["saleDeclinedAt"],
            row["soldAt"]
        ]);
        let expected = json!(["external", null, null, null, "2026-01-02T00:00:00"]);
        assert_eq!(kept, expected);
        let left = test.rows_of("bell own-q").await;
        let left: Vec<_> = left.iter().map(|row| &row[5..11]).collect();
        assert_eq!(left, ["own-q2", "own-q3", "own-q4"]);
    }

    // Taken down by the law: neither sold nor asked about.
    test.sql(&format!(
        r#"UPDATE "Listing" SET "complianceStatus" = 'taken_down' WHERE id = '{MINE}'"#
    ))
    .await;
    let before = test.rows().await;
    let answer = sold(&test, &who, MINE, json!({})).await;
    assert_eq!(said(&answer), (409, r#"{"error":"listing_unavailable"}"#));
    assert_eq!(test.rows().await, before);
    done().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn deleted_once_or_hidden_under_a_report() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    let who = test.stand.sign_in(ALPHA);
    // The seeded person has open reports and a state of their own.
    test.sql(&format!(
        r#"DELETE FROM "Report" WHERE "targetProfileId" = '{ALPHA}' OR "targetSellerId" = 'own-alphamark' OR "listingId" LIKE 'own-alphamark%';
           UPDATE "Profile" SET "enforcementState" = 'held' WHERE id = '{ALPHA}'"#
    ))
    .await;
    let answer = delete(&test, &who, MINE, "").await;
    let body: Value = serde_json::from_str(&answer.body).expect("json");
    let kept = json!([body["ok"], body["deleted"], body["hidden"], body["reason"]]);
    assert_eq!(kept, json!([true, false, true, "account_held"]));
    assert!(body["message"]["vi"].is_string());
    assert_eq!(listing_row(&mut test, MINE).await["status"], "hidden");
    assert_eq!(notes(&mut test).await, json!([down(MINE, "hidden", true)]));

    test.sql(&format!(
        r#"UPDATE "Profile" SET "enforcementState" = 'good_standing' WHERE id = '{ALPHA}'"#
    ))
    .await;
    // Each kind of open report holds it too, and keeps what it is about.
    for (about, id) in [
        ("listingId", MINE),
        ("targetSellerId", "own-alphamark"),
        ("targetProfileId", ALPHA),
    ] {
        test.sql(&format!(
            r#"UPDATE "Listing" SET status = 'active' WHERE id = '{MINE}';
               INSERT INTO "Report" (id, "{about}", reason, "reporterProfileId") VALUES ('own-r', '{id}', 'x', '{BETA}')"#
        ))
        .await;
        let answer = delete(&test, &who, MINE, "").await;
        assert!(answer.body.contains(r#""reason":"open_report""#), "{about}");
        assert_eq!(listing_row(&mut test, MINE).await["status"], "hidden");
        assert_eq!(notes(&mut test).await, json!([down(MINE, "hidden", true)]));
        test.sql(r#"DELETE FROM "Report" WHERE id = 'own-r'"#).await;
    }
    asked(&test);
    let same = format!("x-eno-acting-account: {ALPHA}\r\n");
    // Pressed twice at once: one delete, one line in the audit, one note.
    let (one, two) = tokio::join!(
        delete(&test, &who, MINE, &same),
        delete(&test, &who, MINE, "")
    );
    for answer in [one, two] {
        assert!([200, 404].contains(&answer.status), "{answer:?}");
    }
    assert_eq!(listing_row(&mut test, MINE).await["status"], "removed");
    let kinds = notes(&mut test).await;
    assert_eq!(kinds.as_array().map(Vec::len), Some(1), "{kinds}");
    assert_eq!(kinds[0]["kind"], "deleted");
    let audit = test.rows_of(&format!("audit {MINE}")).await;
    assert!(audit.last().expect("audit").ends_with(ALPHA), "{audit:?}");
    assert_eq!(asked(&test), 1);
    let detail = json!({ "by": "seller", "reason": "seller_deleted", "priorStatus": "hidden", "priorVerified": true, "sellerId": "own-alphamark" });
    audited(&mut test, detail).await;

    // Gone is gone.
    let before = test.rows().await;
    for answer in [
        status(&test, &who, MINE, "hidden").await,
        sold(&test, &who, MINE, json!({})).await,
        delete(&test, &who, MINE, "").await,
    ] {
        assert!([200, 404].contains(&answer.status), "{answer:?}");
    }
    assert_eq!(test.rows().await, before);
    done().await;
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Line {
    occurred_at: DbTime,
    actor_id: Option<String>,
    detail: Value,
    prev_hash: Option<String>,
    row_hash: String,
}

/// The last line of the audit is that of the delete, with the hash the service and Next give it, and the chain holds.
async fn audited(test: &mut Test, detail: Value) {
    let line = sqlx::query_as(
        r#"SELECT * FROM compliance_audit WHERE "subjectId" = $1 AND action = 'listing.removed' ORDER BY id DESC LIMIT 1"#,
    );
    let line: Line = line
        .bind(MINE)
        .fetch_one(&mut test.owner)
        .await
        .expect("line");
    assert_eq!(line.detail, detail);
    let input = AuditInput {
        actor_type: ActorType::User,
        actor_id: line.actor_id.as_deref(),
        actor_ip: None,
        action: "listing.removed",
        subject_type: SubjectType::Listing,
        subject_id: MINE,
        detail: &line.detail,
        legal_basis: Some(LegalBasisKey::EcommerceLaw),
    };
    let hash = compute_row_hash(line.prev_hash.as_deref(), &input, line.occurred_at);
    assert_eq!(line.row_hash, hash);
    let broken = sqlx::query("SELECT * FROM compliance_audit_verify_chain()")
        .fetch_all(&mut test.owner)
        .await;
    assert_eq!(broken.expect("chain").len(), 0);
}

/// The functions themselves, past the service.
#[tokio::test(flavor = "multi_thread")]
async fn the_login_itself_may_do_no_more() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    let url = common::url("eno_rust");
    let mut login = sqlx::PgConnection::connect(&url).await.expect("login");
    let (live, other) = (session_id(ALPHA, 1), session_id(BETA, 1));
    let before = test.rows().await;
    for (call, code) in [
        (
            "listing_take_down('own-alphamark', 'own-alphamark-mine', 'sold')".to_owned(),
            "42501",
        ),
        (
            "listing_remove('own-alphamark', 'own-alphamark-mine')".to_owned(),
            "42501",
        ),
        (
            "listing_may_fall('own-alphamark', 'own-alphamark-mine', 'active', 'sold')".to_owned(),
            "42501",
        ),
        (format!("own_shop_of('{ALPHA}', '{live}')"), "42501"),
        (
            format!("own_listing_down('{ALPHA}', '{live}', '{MINE}', 'active')"),
            "22023",
        ),
        (
            format!("own_listing_down('{ALPHA}', '{live}', '{MINE}', 'removed')"),
            "22023",
        ),
        (
            format!("own_listing_down('{ALPHA}', '{live}', '{MINE}', NULL)"),
            "22023",
        ),
        (
            format!("own_listing_sold('{ALPHA}', '{live}', '{MINE}', NULL, NULL, NULL)"),
            "22023",
        ),
        (
            format!("own_listing_sold('{ALPHA}', '{live}', '{MINE}', false, 'x', NULL)"),
            "22023",
        ),
        (
            format!("own_listing_sold('{ALPHA}', '{live}', '{MINE}', true, repeat('x', 61), NULL)"),
            "22023",
        ),
        (
            format!("own_listing_sold('{ALPHA}', '{live}', '{MINE}', true, NULL, 0)"),
            "22023",
        ),
        (
            format!("own_listing_sold('{ALPHA}', '{live}', '{MINE}', true, NULL, 1.5)"),
            "22023",
        ),
        (
            format!("own_listing_sold('{ALPHA}', '{live}', '{MINE}', true, NULL, 'NaN')"),
            "22023",
        ),
    ] {
        let sql = AssertSqlSafe(format!("SELECT public.{call}"));
        let error = login.execute(sql).await.expect_err(&call);
        let found = error.as_database_error().and_then(|error| error.code());
        assert_eq!(found.as_deref(), Some(code), "{call}");
    }
    for (call, said) in [
        // Another person's session, and another shop's listing.
        (
            format!("own_listing_down('{ALPHA}', '{other}', '{MINE}', 'hidden')"),
            None,
        ),
        (
            format!("own_listing_sold('{ALPHA}', '{other}', '{MINE}', false, NULL, NULL)"),
            None,
        ),
        (
            format!("own_listing_remove('{ALPHA}', '{other}', '{MINE}')"),
            None,
        ),
        (
            format!("own_listing_down('{ALPHA}', '{live}', '{THEIRS}', 'hidden')"),
            Some("gone"),
        ),
        (
            format!("own_listing_sold('{ALPHA}', '{live}', '{THEIRS}', false, NULL, NULL)"),
            Some("gone"),
        ),
        (
            format!("own_listing_remove('{ALPHA}', '{live}', '{THEIRS}')"),
            Some("gone"),
        ),
    ] {
        let sql = AssertSqlSafe(format!("SELECT public.{call}"));
        let answer: Option<String> = sqlx::query_scalar(sql)
            .fetch_one(&mut login)
            .await
            .expect(&call);
        assert_eq!(answer.as_deref(), said, "{call}");
    }
    assert_eq!(test.rows().await, before);

    // The time of a change is not after its line in listing_down, or the undo of the README would call it changed since.
    for call in [
        format!("own_listing_sold('{ALPHA}', '{live}', '{MINE}', false, NULL, NULL)"),
        format!("own_listing_down('{ALPHA}', '{live}', '{MINE}', 'hidden')"),
    ] {
        test.sql(&format!(
            r#"DO $$ BEGIN FOR n IN 1..400 LOOP
                 UPDATE "Listing" SET status = 'active' WHERE id = '{MINE}'; DELETE FROM listing_down;
                 PERFORM public.{call};
                 ASSERT (SELECT l."updatedAt" <= d.at AT TIME ZONE 'UTC' FROM "Listing" l, listing_down d WHERE l.id = '{MINE}'), 'later than its line';
               END LOOP; END $$"#
        ))
        .await;
    }
    done().await;
}

/// Each function waits for a change of the same listing that is under way, and then sees it.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_under_way_is_seen() {
    let _turn = TURN.lock().await;
    let mut test = seeded().await;
    let url = common::url("eno_rust");
    let live = session_id(ALPHA, 1);
    let confirmed = format!(
        r#"status = 'sold', "soldChannel" = 'eno', "soldToProfileId" = '{BETA}', "saleConfirmedAt" = now()"#
    );
    let removed = "status = 'removed'".to_owned();
    for (change, call, said) in [
        (
            &confirmed,
            "own_listing_sold($1, $2, $3, true, NULL, NULL)",
            "already_confirmed",
        ),
        (
            &removed,
            "own_listing_sold($1, $2, $3, true, NULL, NULL)",
            "gone",
        ),
        (&removed, "own_listing_down($1, $2, $3, 'hidden')", "gone"),
        (&removed, "own_listing_remove($1, $2, $3)", "gone"),
    ] {
        test.sql(&format!(
            r#"UPDATE "Listing" SET status = 'active', "soldChannel" = NULL, "soldToProfileId" = NULL, "saleConfirmedAt" = NULL WHERE id = '{MINE}'"#
        ))
        .await;
        test.sql(&format!(
            r#"BEGIN; UPDATE "Listing" SET {change} WHERE id = '{MINE}'"#
        ))
        .await;
        let (url, live) = (url.clone(), live.clone());
        let waiting = tokio::spawn(async move {
            let mut login = sqlx::PgConnection::connect(&url).await.expect("login");
            let call = AssertSqlSafe(format!("SELECT public.{call}"));
            let asked = sqlx::query_scalar::<_, Option<String>>(call)
                .bind(uuid::Uuid::parse_str(ALPHA).expect("id"))
                .bind(uuid::Uuid::parse_str(&live).expect("id"))
                .bind(MINE);
            asked.fetch_one(&mut login).await.expect("answer")
        });
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
        assert!(!waiting.is_finished(), "{call} did not wait");
        test.sql("COMMIT").await;
        assert_eq!(
            waiting.await.expect("task").as_deref(),
            Some(said),
            "{call}"
        );
    }
    assert_eq!(notes(&mut test).await, json!([]));
    done().await;
}
