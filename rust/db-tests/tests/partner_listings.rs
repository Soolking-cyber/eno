//! How an API key takes a listing of its shop off the site, on real tables, with the service's own login and exactly the rights of
//! `scripts/db-gate/grants.toml`, through the whole server. Beside it stands a Next that only counts how often it is asked.

mod common;

use std::sync::{
    Arc,
    atomic::{AtomicU16, AtomicUsize, Ordering::SeqCst},
};

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{HeaderMap, Request, StatusCode},
    routing::post,
};
use eno_base::compliance_legal_basis::LegalBasisKey;
use eno_db::{Db, DbConfig, DbTime};
use eno_trust::compliance_audit::{ActorType, AuditInput, SubjectType, compute_row_hash};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Executor};
use tower::ServiceExt;

const OWNER: &str = "00000000-0000-4000-8000-0000000000d1";
const OTHER: &str = "00000000-0000-4000-8000-0000000000d2";
const HANDED: &str = "handed on";
const WRITES: &str = "listings:read listings:write";

fn key(letter: &str) -> String {
    format!("eno_live_{}", letter.repeat(32))
}

struct Next {
    asked: Arc<AtomicUsize>,
    says: Arc<AtomicU16>,
    at: String,
}

async fn next() -> Next {
    let (asked, says) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicU16::new(200)));
    let (count, status) = (asked.clone(), says.clone());
    let notes = async move |headers: HeaderMap| {
        assert_eq!(headers["x-eno-internal"], "s".repeat(32));
        count.fetch_add(1, SeqCst);
        StatusCode::from_u16(status.load(SeqCst)).expect("status")
    };
    let routes = Router::new().route("/api/internal/listing-notes", post(notes));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("port");
    let at = format!("http://{}", listener.local_addr().expect("address"));
    tokio::spawn(async move { axum::serve(listener, routes).await });
    Next { asked, says, at }
}

fn server(next: Option<String>) -> Router {
    let env = move |name: &str| match name {
        "EDGE_SECRET" => Some("edge".to_owned()),
        "NEXT_PUBLIC_APP_REVIEW_GATES" => Some(String::new()),
        "NEXT_PUBLIC_APP_URL" => Some("https://eno.vn".to_owned()),
        "ENO_RS_FAKE_SERVICES" => Some("http://127.0.0.1:1".to_owned()),
        "ENO_RS_PARTNER_KEYS" => Some("on".to_owned()),
        "ENO_NEXT_URL" => next.clone(),
        "ENO_INTERNAL_SECRET" => next.is_some().then(|| "s".repeat(32)),
        name => std::env::var(name).ok(),
    };
    let guard = eno_guard::Guard::new(eno_server::settings(&env).expect("settings"));
    let db = Db::open(&DbConfig::new(&common::url("eno_rust")).expect("url")).expect("db");
    let pilot = eno_server::pilot(&env).expect("pilot");
    eno_server::app(guard.expect("guard"), pilot, Some(db)).expect("app")
}

/// The status and the body, or [`HANDED`].
async fn send(
    server: &Router,
    method: &str,
    path: &str,
    letter: &str,
    body: &str,
) -> (u16, String) {
    let request = Request::builder().method(method).uri(path);
    let request = request
        .header("host", "eno.vn")
        .header("authorization", format!("Bearer {}", key(letter)));
    let request = request.body(Body::from(body.to_owned())).expect("request");
    let answer = server.clone().oneshot(request).await.expect("answer");
    if answer.headers().contains_key("x-accel-redirect") {
        return (200, HANDED.to_owned());
    }
    let status = answer.status().as_u16();
    let body = to_bytes(answer.into_body(), usize::MAX)
        .await
        .expect("body");
    (status, String::from_utf8(body.to_vec()).expect("text"))
}

async fn say(server: &Router, id: &str, status: &str) -> (u16, String) {
    let body = json!({ "status": status }).to_string();
    send(
        server,
        "POST",
        &format!("/api/v1/listings/{id}/status"),
        "d",
        &body,
    )
    .await
}

async fn delete(server: &Router, id: &str) -> (u16, String) {
    send(server, "DELETE", &format!("/api/v1/listings/{id}"), "d", "").await
}

async fn run(sql: &str) {
    let mut db = common::owner().await;
    let done = db.execute(AssertSqlSafe(sql)).await;
    done.unwrap_or_else(|error| panic!("{error}: {sql}"));
}

async fn value(sql: &str) -> Value {
    let sql = AssertSqlSafe(format!("SELECT to_jsonb(x) FROM ({sql}) AS x"));
    let mut db = common::owner().await;
    let row: Option<Value> = sqlx::query_scalar(sql)
        .fetch_optional(&mut db)
        .await
        .expect("row");
    row.unwrap_or_default()
}

async fn row(id: &str) -> Value {
    value(&format!(
        r#"SELECT status, "soldAt", "updatedAt", verified, featured, "identityHold", "externalId", "identityMarkNotice" FROM "Listing" WHERE id = '{id}'"#
    ))
    .await
}

/// Taken out, as Next does.
async fn notes() -> Value {
    let taken = "WITH gone AS (DELETE FROM listing_note RETURNING note, id)
                 SELECT coalesce(jsonb_agg(note ORDER BY id), '[]') FROM gone";
    let mut db = common::owner().await;
    sqlx::query_scalar(taken)
        .fetch_one(&mut db)
        .await
        .expect("notes")
}

const CLEAR: &str = r#"DELETE FROM listing_note; DELETE FROM listing_down; DELETE FROM "Report" WHERE id LIKE 'down-%';
    DELETE FROM "Listing" WHERE id LIKE 'down-%'; DELETE FROM "Seller" WHERE id LIKE 'down-%';
    DELETE FROM "Profile" WHERE email LIKE '%@down.example.test'"#;

async fn seed() {
    run(CLEAR).await;
    run(r#"INSERT INTO "Category" (id, name, "nameVi", slug, icon, color)
           SELECT 'down-c', 'x', 'x', 'electronics', 'i', 'c' WHERE NOT EXISTS (SELECT 1 FROM "Category" WHERE slug = 'electronics')"#)
    .await;
    for (shop, person, letter) in [("down-shop", OWNER, "d"), ("down-other", OTHER, "e")] {
        let hash = |letter: &str| format!("encode(sha256('{}'), 'hex')", key(letter));
        run(&format!(
            r#"INSERT INTO "Profile" (id, email, "displayName", "updatedAt") VALUES ('{person}', '{letter}@down.example.test', 'x', now());
               INSERT INTO "Seller" (id, name, "ownerId") VALUES ('{shop}', 'x', '{person}');
               INSERT INTO "ApiKey" (id, "sellerId", "profileId", name, prefix, "hashedKey", scopes, "revokedAt") VALUES
                 ('{shop}-key', '{shop}', '{person}', 'x', '{shop}-1', {}, '{WRITES}', NULL),
                 ('{shop}-old', '{shop}', '{person}', 'x', '{shop}-2', {}, '{WRITES}', now())"#,
            hash(letter),
            hash(&letter.to_uppercase()),
        ))
        .await;
    }
    for (id, shop, kind, status) in [
        ("down-a", "down-shop", "sell", "active"),
        ("down-b", "down-shop", "sell", "sold"),
        ("down-c", "down-shop", "sell", "active"),
        ("down-t", "down-shop", "teacher", "active"),
        ("down-o", "down-other", "sell", "active"),
    ] {
        run(&format!(
            r#"INSERT INTO "Listing" (id, title, description, price, "priceUnit", currency, condition, location, city, district, images,
                 "categoryId", "subcategorySlug", "listingType", "sellerId", verified, featured, "identityHold", status, "updatedAt", "searchText",
                 "externalId", "brandSlug", "identityMarkNotice")
               VALUES ('{id}', 'x', 'x', 1, 'VND', '₫', 'used', 'x', 'x', 'x', '[]', (SELECT id FROM "Category" WHERE slug = 'electronics'),
                 'phones-tablets', '{kind}', '{shop}', true, true, false, '{status}', '2026-01-02 03:04:05.678', 'x',
                 E'sku "{id}"\té', 'acme', 'x')"#
        ))
        .await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_key_takes_a_listing_of_its_shop_off_the_site() {
    seed().await;
    let next = next().await;
    let on = server(Some(next.at.clone()));
    let asked = || next.asked.load(SeqCst);

    who_may_not(&on).await;
    what_is_next_s(&on).await;
    assert_eq!((notes().await, asked()), (json!([]), 0));

    sold_and_hidden(&on).await;
    assert_eq!(asked(), 5);
    removed(&on).await;
    held_back(&on).await;
    next_is_away(&on, &next).await;
    not_too_many(&on).await;
    each_right_is_needed(&on).await;
    what_the_login_itself_may_do().await;

    // Without a way to Next only the reads are there.
    let reads = server(None);
    assert_eq!(delete(&reads, "down-c").await.0, 405);
    assert_eq!(say(&reads, "down-c", "sold").await.0, 404);
    run(CLEAR).await;
}

async fn who_may_not(on: &Router) {
    let hide = r#"{"status":"hidden"}"#;
    let before = row("down-a").await;
    // Another shop, a revoked key, and one that nobody has.
    for (letter, status) in [("e", 404), ("D", 401), ("z", 401)] {
        let hidden = send(on, "POST", "/api/v1/listings/down-a/status", letter, hide).await;
        assert_eq!(hidden.0, status, "{letter}: {}", hidden.1);
        let deleted = send(on, "DELETE", "/api/v1/listings/down-a", letter, "").await;
        assert_eq!(deleted.0, status, "{letter}: {}", deleted.1);
    }
    run(r#"UPDATE "ApiKey" SET scopes = 'listings:read' WHERE id = 'down-shop-key'"#).await;
    assert_eq!(say(on, "down-a", "hidden").await.0, 403);
    assert_eq!(delete(on, "down-a").await.0, 403);
    run(&format!(r#"UPDATE "ApiKey" SET scopes = '{WRITES}'"#)).await;
    assert_eq!(row("down-a").await, before);
}

/// Handed on before the key is counted.
async fn what_is_next_s(on: &Router) {
    let counted = "SELECT coalesce(sum(count), 0) AS n FROM rl_window WHERE key = 'down-shop-key'";
    let (before, teacher) = (value(counted).await, row("down-t").await);
    let handed = (200, HANDED.to_owned());
    for (id, status) in [
        ("down-a", "active"),
        ("down-a", "gone"),
        ("down-t", "hidden"),
        ("down-t", "sold"),
    ] {
        assert_eq!(say(on, id, status).await, handed, "{id} {status}");
    }
    assert_eq!(delete(on, "down-t").await, handed);
    let status = "/api/v1/listings/down-a/status";
    assert_eq!(send(on, "POST", status, "d", "{").await, handed);
    let long = format!(r#"{{"status":"hidden","x":"{}"}}"#, "x".repeat(70_000));
    assert_eq!(send(on, "POST", status, "d", &long).await, handed);
    assert_eq!(
        (value(counted).await, row("down-t").await),
        (before, teacher)
    );
}

async fn sold_and_hidden(on: &Router) {
    let done = |status: &str| (200, format!(r#"{{"ok":true,"status":"{status}"}}"#));
    let down = |id: &str, status: &str, active: bool| json!({ "kind": "down", "id": id, "status": status, "wasActive": active });

    assert_eq!(say(on, "down-a", "sold").await, done("sold"));
    let sold = row("down-a").await;
    assert_eq!(
        (&sold["status"], &sold["soldAt"]),
        (&json!("sold"), &sold["updatedAt"])
    );
    // Said again: no new sale. Page and search are mended.
    assert_eq!(say(on, "down-a", "sold").await, done("sold"));
    assert_eq!(row("down-a").await, sold);
    assert_eq!(
        notes().await,
        json!([down("down-a", "sold", true), { "kind": "again", "id": "down-a" }])
    );

    // The time of the sale stays when it is hidden, and sold again.
    assert_eq!(say(on, "down-a", "hidden").await, done("hidden"));
    let hidden = row("down-a").await;
    assert_eq!(
        (&hidden["status"], &hidden["soldAt"]),
        (&json!("hidden"), &sold["soldAt"])
    );
    assert_ne!(hidden["updatedAt"], sold["updatedAt"]);
    assert_eq!(say(on, "down-a", "sold").await, done("sold"));
    assert_eq!(row("down-a").await["soldAt"], sold["soldAt"]);
    // One sold before there was a time gets the one it was last changed.
    assert_eq!(say(on, "down-b", "hidden").await, done("hidden"));
    assert_eq!(row("down-b").await["soldAt"], "2026-01-02T03:04:05.678");
    let left = json!([
        down("down-a", "hidden", false),
        down("down-a", "sold", false),
        down("down-b", "hidden", false)
    ]);
    assert_eq!(notes().await, left);
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Line {
    occurred_at: DbTime,
    actor_id: Option<String>,
    actor_type: String,
    action: String,
    subject_type: String,
    subject_id: String,
    detail: Value,
    legal_basis: Option<String>,
    prev_hash: Option<String>,
    row_hash: String,
}

async fn removed(on: &Router) {
    let fine = (200, r#"{"ok":true}"#.to_owned());
    assert_eq!(delete(on, "down-a").await, fine);
    let gone = row("down-a").await;
    let kept = json!(["removed", false, false, false, null]);
    let left = json!([
        gone["status"],
        gone["verified"],
        gone["featured"],
        gone["identityHold"],
        gone["externalId"]
    ]);
    assert_eq!(left, kept);
    let note = json!([{ "kind": "deleted", "id": "down-a", "sellerId": "down-shop", "brandSlug": "acme" }]);
    assert_eq!(notes().await, note);

    let mut db = common::owner().await;
    let line = sqlx::query_as("SELECT * FROM compliance_audit ORDER BY id DESC LIMIT 1");
    let line: Line = line.fetch_one(&mut db).await.expect("line");
    let detail = json!({ "by": "seller", "reason": "seller_deleted", "priorStatus": "sold", "priorVerified": true, "sellerId": "down-shop",
        "externalId": "sku \"down-a\"\té" });
    assert_eq!(line.detail, detail);
    assert_eq!(
        (&*line.actor_type, &*line.action, &*line.subject_type),
        ("user", "listing.removed", "listing")
    );
    assert_eq!(
        (&*line.subject_id, line.actor_id.as_deref()),
        ("down-a", Some(OWNER))
    );
    let input = AuditInput {
        actor_type: ActorType::User,
        actor_id: line.actor_id.as_deref(),
        actor_ip: None,
        action: &line.action,
        subject_type: SubjectType::Listing,
        subject_id: &line.subject_id,
        detail: &line.detail,
        legal_basis: Some(LegalBasisKey::EcommerceLaw),
    };
    assert_eq!(line.legal_basis.as_deref(), Some("ecommerceLaw"));
    assert_eq!(
        line.row_hash,
        compute_row_hash(line.prev_hash.as_deref(), &input, line.occurred_at)
    );
    let broken = sqlx::query("SELECT * FROM compliance_audit_verify_chain()")
        .fetch_all(&mut db)
        .await;
    assert_eq!(broken.expect("chain").len(), 0);

    // Gone is gone, for the owner of the shop as well, and nothing is written.
    for (status, answer) in [
        delete(on, "down-a").await,
        say(on, "down-a", "hidden").await,
    ] {
        assert!(status == 404 && answer.contains("not_found"), "{answer}");
    }
    assert_eq!((row("down-a").await, notes().await), (gone, json!([])));
}

/// Under investigation a delete only hides, and every report keeps its listing.
async fn held_back(on: &Router) {
    let audit = "SELECT count(*) AS n FROM compliance_audit";
    let lines = value(audit).await;
    let report =
        |about: &str| format!(r#"INSERT INTO "Report" (id, {about}, reason) VALUES ('down-r', "#);
    let state = |state: &str| {
        format!(r#"UPDATE "Profile" SET "enforcementState" = '{state}' WHERE id = '{OWNER}'"#)
    };
    for (first, reason) in [
        (report(r#""listingId""#) + "'down-c', 'x')", "open_report"),
        (
            report(r#""targetSellerId""#) + "'down-shop', 'x')",
            "open_report",
        ),
        (
            report(r#""targetProfileId""#) + &format!("'{OWNER}', 'x')"),
            "open_report",
        ),
        (state("held"), "account_held"),
        (state("suspended"), "account_suspended"),
    ] {
        run(r#"UPDATE "Listing" SET status = 'active', "identityMarkNotice" = 'x' WHERE id = 'down-c'"#).await;
        run(&first).await;
        let (status, body) = delete(on, "down-c").await;
        let body: Value = serde_json::from_str(&body).expect("json");
        assert_eq!((status, &body["reason"]), (200, &json!(reason)), "{body}");
        assert_eq!(
            (&body["deleted"], &body["hidden"]),
            (&json!(false), &json!(true))
        );
        let hidden = row("down-c").await;
        let left = json!([
            hidden["status"],
            hidden["verified"],
            hidden["identityMarkNotice"]
        ]);
        assert_eq!(left, json!(["hidden", true, null]), "{reason}");
        let note =
            json!([{ "kind": "down", "id": "down-c", "status": "hidden", "wasActive": true }]);
        assert_eq!(notes().await, note);
        // Hidden already: nothing more is said.
        assert_eq!(delete(on, "down-c").await.0, 200);
        assert_eq!(notes().await, json!([]));
        run(r#"DELETE FROM "Report" WHERE id = 'down-r'"#).await;
        run(&state("good_standing")).await;
    }
    assert_eq!(value(audit).await, lines);
}

/// The partner's answer does not wait for it, the note stays, and Next is asked again.
async fn next_is_away(on: &Router, next: &Next) {
    run(r#"UPDATE "Listing" SET status = 'active' WHERE id = 'down-c'"#).await;
    let before = next.asked.load(SeqCst);
    next.says.store(503, SeqCst);
    assert_eq!(say(on, "down-c", "hidden").await.0, 200);
    assert_eq!(next.asked.load(SeqCst), before + 1);
    next.says.store(200, SeqCst);
    for _ in 0..50 {
        if next.asked.load(SeqCst) > before + 1 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert_eq!(next.asked.load(SeqCst), before + 2);
    let note = json!([{ "kind": "down", "id": "down-c", "status": "hidden", "wasActive": true }]);
    assert_eq!(notes().await, note);
}

/// An hour's worth for each shop, whatever its keys, and a record of what each listing was.
async fn not_too_many(on: &Router) {
    let fell = |id: &str| {
        format!(
            "SELECT jsonb_agg(jsonb_build_array(shop, was, became) ORDER BY id) AS fell FROM listing_down WHERE listing = '{id}'"
        )
    };
    let each = json!([
        ["down-shop", "active", "sold"],
        ["down-shop", "sold", "hidden"],
        ["down-shop", "hidden", "sold"],
        ["down-shop", "sold", "removed"]
    ]);
    assert_eq!(value(&fell("down-a")).await["fell"], each);

    run(r#"DELETE FROM listing_down; UPDATE "Listing" SET status = 'active' WHERE id = 'down-c';
           INSERT INTO listing_down (shop, listing, was, became, at)
           SELECT CASE WHEN n <= 1999 THEN 'down-shop' ELSE 'down-other' END, 'x', 'active', 'hidden', now() - interval '59 minutes'
             FROM generate_series(1, 5000) AS n;
           INSERT INTO listing_down (shop, listing, was, became, at) VALUES ('down-shop', 'x', 'active', 'hidden', now() - interval '61 minutes')"#)
    .await;
    assert_eq!(say(on, "down-c", "sold").await.0, 200);
    notes().await;
    let before = row("down-c").await;
    let report =
        r#"INSERT INTO "Report" (id, "listingId", reason) VALUES ('down-r', 'down-c', 'x')"#;
    for (status, body) in [
        say(on, "down-c", "hidden").await,
        delete(on, "down-c").await,
        {
            run(report).await;
            delete(on, "down-c").await
        },
    ] {
        assert!(status == 429 && body.contains("rate_limited"), "{body}");
    }
    run(r#"DELETE FROM "Report" WHERE id = 'down-r'"#).await;
    assert_eq!((row("down-c").await, notes().await), (before, json!([])));
    // The same again is no change.
    assert_eq!(say(on, "down-c", "sold").await.0, 200);
    run(r#"UPDATE "Listing" SET status = 'hidden' WHERE id = 'down-c'"#).await;
    assert_eq!(say(on, "down-c", "hidden").await.0, 200);
    notes().await;
    run("DELETE FROM listing_down").await;
}

async fn each_right_is_needed(on: &Router) {
    let before = row("down-c").await;
    for (right, removal, answer) in [
        ("listing_is_profile(text)", true, 200),
        ("listing_remove_by_key(text, text)", true, 500),
        ("listing_down_by_key(text, text, text)", false, 500),
    ] {
        run(&format!(
            "REVOKE EXECUTE ON FUNCTION public.{right} FROM eno_rust"
        ))
        .await;
        let without = if removal {
            delete(on, "down-c").await
        } else {
            say(on, "down-c", "sold").await
        };
        run(&format!(
            "GRANT EXECUTE ON FUNCTION public.{right} TO eno_rust"
        ))
        .await;
        assert_eq!(without.0, answer, "{right}: {}", without.1);
        // Next is asked where the database does not say whose it is.
        assert_eq!(without.1 == HANDED, answer == 200, "{right}");
    }
    assert_eq!((row("down-c").await, notes().await), (before, json!([])));
}

/// The functions themselves, past the service.
async fn what_the_login_itself_may_do() {
    // The bench login of the other tests has other rights.
    let config = DbConfig::new(&common::url("eno_rust")).expect("url");
    let db = Db::open(&config).expect("db");
    let before = (
        row("down-c").await,
        row("down-t").await,
        row("down-o").await,
    );
    let refused = async |call: &str| {
        let sql = AssertSqlSafe(format!("SELECT {call}"));
        let done = sqlx::query(sql)
            .execute(db.one_write())
            .await
            .expect_err(call);
        let code = done
            .as_database_error()
            .and_then(|error| error.code())
            .map(|code| code.into_owned());
        code.unwrap_or_else(|| panic!("{call}"))
    };
    run(r#"UPDATE "ApiKey" SET scopes = 'listings:read' WHERE id = 'down-other-key'"#).await;
    for key in ["down-shop-old", "down-other-key", "nobody"] {
        for call in [
            format!("public.listing_down_by_key('{key}', 'down-o', 'hidden')"),
            format!("public.listing_remove_by_key('{key}', 'down-o')"),
        ] {
            assert_eq!(refused(&call).await, "42501", "{call}");
        }
    }
    for call in [
        "public.listing_take_down('down-shop', 'down-c', 'sold')",
        "public.listing_remove('down-shop', 'down-c')",
        "public.listing_may_fall('down-shop', 'down-c', 'active', 'sold')",
    ] {
        assert_eq!(refused(call).await, "42501", "{call}");
    }
    for status in ["'active'", "'removed'", "NULL"] {
        let call = format!("public.listing_down_by_key('down-shop-key', 'down-c', {status})");
        assert_eq!(refused(&call).await, "22023", "{call}");
    }
    for (call, said) in [
        (
            "listing_down_by_key('down-shop-key', 'down-o', 'hidden')",
            "gone",
        ),
        ("listing_remove_by_key('down-shop-key', 'down-o')", "gone"),
        (
            "listing_down_by_key('down-shop-key', 'down-t', 'hidden')",
            "teacher",
        ),
        (
            "listing_remove_by_key('down-shop-key', 'down-t')",
            "teacher",
        ),
    ] {
        let sql = AssertSqlSafe(format!("SELECT public.{call}"));
        let answer: String = sqlx::query_scalar(sql)
            .fetch_one(db.one_write())
            .await
            .expect(call);
        assert_eq!(answer, said, "{call}");
    }
    assert_eq!(
        (
            row("down-c").await,
            row("down-t").await,
            row("down-o").await
        ),
        before
    );
    assert_eq!(notes().await, json!([]));
}
