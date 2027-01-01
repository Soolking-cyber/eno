//! The public reads on real tables, with the service's own login and exactly the rights of `scripts/db-gate/grants.toml`: every address
//! answers with the public row, and none with a row that is a draft or belongs to one of eno's desks.
//!
//! `test.sh` sets the edition and the desk's address in the environment, where the routes read them.

mod common;

use std::{
    io::Read,
    sync::{
        Arc,
        atomic::{AtomicU16, Ordering},
    },
    time::{Duration, Instant},
};

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, header},
};
use eno_bridge::Bridge;
use eno_core::cx::{Config, Cx, Error};
use eno_db::{Db, DbConfig};
use eno_fetch::Fetch;
use eno_trust::storage_purge::is_still_referenced;
use sqlx::{AssertSqlSafe, Connection, Executor};
use tower::ServiceExt;

/// Rows of this test alone. The marks stand in titles and descriptions.
const OPEN: &str = "Openrow";
const HIDDEN: [&str; 2] = ["Deskrow", "Draftrow"];
const OF_A_TEACHERS_SHOP: &str = "Tutorshoprow";
const NAME_OF_NOBODY_ELSE: &str = "Privatename";

fn listing(
    id: &str,
    mark: &str,
    seller: &str,
    shelf: (&str, &str, &str),
    verified: bool,
) -> String {
    let (category, sub, kind) = shelf;
    let words = "word ".repeat(60);
    let unit = if kind == "rent" { "VND/month" } else { "VND" };
    format!(
        r#"INSERT INTO "Listing" (id, title, description, price, "priceUnit", currency, condition, location, city, district, images, "categoryId",
             "subcategorySlug", "listingType", "sellerId", verified, status, "brandSlug", "areaM2", "updatedAt", "postedAt",
             "searchText", "rankScore", views)
           VALUES ('l1-{id}', '{mark} {id}', '{mark} {words}', 5000000, '{unit}', '₫', 'used', 'x', 'Hồ Chí Minh', 'Quận 1',
             '["https://db.example.test/storage/v1/object/public/listings/l1/{id}.webp"]', (SELECT id FROM "Category" WHERE slug = '{category}'),
             '{sub}', '{kind}', '{seller}', {verified}, 'active', 'l1-brand', 50, now(), now() + interval '1 day',
             lower('{mark} {id}'), 1000000, 1000000)"#
    )
}

async fn seed() {
    let mut db = common::owner().await;
    let mut run: Vec<String> = [
        r#"DELETE FROM "Listing" WHERE id LIKE 'l1-%'"#,
        r#"DELETE FROM "TeacherProfile" WHERE id LIKE 'l1-%'"#,
        r#"DELETE FROM "School" WHERE slug = 'abc-english'"#,
        r#"DELETE FROM "Seller" WHERE id LIKE 'l1-%'"#,
        r#"DELETE FROM "Profile" WHERE email LIKE '%@l1.example.test'"#,
        r#"DELETE FROM "Brand" WHERE slug = 'l1-brand'"#,
        r#"DELETE FROM "PriceStat" WHERE "brandSlug" = 'l1-brand'"#,
        r#"INSERT INTO "Category" (id, name, "nameVi", slug, icon, color)
           SELECT 'l1-' || s, s, s, s, 'i', 'c' FROM unnest(ARRAY['electronics', 'jobs', 'rentals', 'teachers', 'vehicles']) s
            WHERE NOT EXISTS (SELECT 1 FROM "Category" c WHERE c.slug = s)"#,
        r#"INSERT INTO "Brand" (id, slug, name, normalized) VALUES ('l1-b', 'l1-brand', 'Ellbrand', 'ellbrand')"#,
        r#"INSERT INTO "Profile" (id, email, "unsubscribeToken", "updatedAt") VALUES
             ('00000000-0000-4000-8000-0000000000a1', 'desk@l1.example.test', 'l1-1', now()),
             ('00000000-0000-4000-8000-0000000000a2', 'teacher@l1.example.test', 'l1-2', now()),
             ('00000000-0000-4000-8000-0000000000a3', 'member@l1.example.test', 'l1-3', now())"#,
        r#"UPDATE "Profile" SET "accountType" = 'business' WHERE email LIKE '%@l1.example.test'"#,
        r#"INSERT INTO "Seller" (id, name, "ownerId") VALUES
             ('l1-desk', 'Desk', '00000000-0000-4000-8000-0000000000a1'), ('l1-tutor', 'Tutor', '00000000-0000-4000-8000-0000000000a2'),
             ('l1-member', 'Member', '00000000-0000-4000-8000-0000000000a3')"#,
        r#"INSERT INTO "TeacherProfile" (id, "profileId", "fullName", headline, nationality, "currentCity", "consentPublicAt", "updatedAt")
           VALUES ('l1-tp', '00000000-0000-4000-8000-0000000000a2', 'Privatename', 'h', 'GB', 'hcmc', now(), now())"#,
        // The map shows a logo of rust/contract/school-logos.json, found by the school's slug.
        r#"INSERT INTO "School" (id, slug, name, kind, status, "updatedAt")
           VALUES ('l1-school', 'abc-english', 'Ellschool', 'language_centre', 'active', now())"#,
        r#"INSERT INTO "SchoolAlias" (alias, "schoolId") VALUES ('ellschool', 'l1-school')"#,
        r#"INSERT INTO "PriceStat" ("brandSlug", model, segment, n, p25, median, p75) VALUES ('l1-brand', 'Phone', 'electronics/phones-tablets|used', 12, 1000000, 2000000, 3000000)"#,
    ]
    .map(str::to_owned)
    .into();
    let phone = ("electronics", "phones-tablets", "sell");
    let flat = ("rentals", "apartment-rental", "rent");
    run.extend([
        listing("open", OPEN, "l1-member", phone, true),
        listing("open-2", OPEN, "l1-member", phone, true),
        listing("open-3", OPEN, "l1-member", phone, true),
        listing("open-4", OPEN, "l1-member", phone, true),
        listing("open-flat", OPEN, "l1-member", flat, true),
        listing(
            "open-job",
            OPEN,
            "l1-member",
            ("jobs", "teaching", "job"),
            true,
        ),
        listing("desk", HIDDEN[0], "l1-desk", phone, true),
        listing("desk-flat", HIDDEN[0], "l1-desk", flat, true),
        listing("draft", HIDDEN[1], "l1-member", phone, false),
        listing("draft-flat", HIDDEN[1], "l1-member", flat, false),
        listing("tutor", OF_A_TEACHERS_SHOP, "l1-tutor", phone, true),
        r#"UPDATE "Listing" SET model = title WHERE id IN ('l1-open', 'l1-desk', 'l1-draft')"#
            .to_owned(),
        r#"UPDATE "Listing" SET "affiliateUrl" = 'https://jobs.example.test/1', attributes = '{"employer":"Ellschool"}' WHERE id = 'l1-open-job'"#
            .to_owned(),
    ]);
    for sql in run {
        let done = db.execute(AssertSqlSafe(sql.clone())).await;
        done.unwrap_or_else(|error| panic!("{error}: {sql}"));
    }
}

/// The whole server, as main.rs builds it.
fn server() -> (Router, Db) {
    let env = |name: &str| match name {
        "EDGE_SECRET" => Some("edge".to_owned()),
        "NEXT_PUBLIC_APP_REVIEW_GATES" => Some(String::new()),
        "NEXT_PUBLIC_APP_URL" => Some("https://eno.vn".to_owned()),
        "NEXT_PUBLIC_SUPABASE_URL" => Some("https://db.example.test".to_owned()),
        "ENO_RS_FAKE_SERVICES" => Some("http://127.0.0.1:1".to_owned()),
        // The catalogues for Google and Meta ask for these.
        "FEED_USER" => Some("reader".to_owned()),
        "FEED_PASSWORD" => Some("l1-pass".to_owned()),
        "ADS_CREATIVE_OPEN" => Some("1".to_owned()),
        // The counters, of which the views of a listing are one.
        "ENO_RS_COUNT_BEACONS" => Some("true".to_owned()),
        "ENO_NEXT_URL" => Some("http://127.0.0.1:1".to_owned()),
        "ENO_INTERNAL_SECRET" => Some("i".repeat(64)),
        "ADMIN_EMAILS" => Some("staff@l1.example.test".to_owned()),
        "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY" => Some("key".to_owned()),
        name => std::env::var(name).ok(),
    };
    let guard = eno_guard::Guard::new(eno_server::settings(env).expect("settings")).expect("guard");
    // Not `Db::connect` with a laxer check: the service refuses to start with more rights than it should have.
    let db = Db::open(&DbConfig::new(&common::url("eno_rust")).expect("url")).expect("db");
    let pilot = eno_server::pilot(env).expect("pilot");
    let app = eno_server::app(guard, pilot, Some(db.clone())).expect("app");
    (app, db)
}

/// Another address for each question: some of the routes count a visitor's.
fn visitor() -> String {
    static ASKED: AtomicU16 = AtomicU16::new(0);
    let [high, low] = ASKED.fetch_add(1, Ordering::Relaxed).to_be_bytes();
    format!("2001:db8:{high:x}:{low:x}::1")
}

async fn ask(app: &Router, target: &str, password: bool) -> (u16, String) {
    let mut request = Request::get(target)
        .header("host", "eno.vn")
        .header("x-eno-edge", "edge")
        .header("cf-connecting-ip", visitor());
    if password {
        // reader:l1-pass
        request = request.header(header::AUTHORIZATION, "Basic cmVhZGVyOmwxLXBhc3M=");
    }
    let answer = app
        .clone()
        .oneshot(request.body(Body::empty()).expect("request"))
        .await
        .expect("answer");
    let status = answer.status().as_u16();
    let body = to_bytes(answer.into_body(), usize::MAX)
        .await
        .expect("body");
    if !target.ends_with(".gz") || status != 200 {
        return (status, String::from_utf8(body.to_vec()).expect("text"));
    }
    let mut text = String::new();
    flate2::read::GzDecoder::new(&body[..])
        .read_to_string(&mut text)
        .expect("gzip");
    (status, text)
}

/// While nobody can read a listing: the fourth request of an address gets no answer from here, whatever it asks for; nginx then asks Next.
async fn one_visitor_has_three_at_once(app: &Router) {
    let from = |ip: &str, target: &str| {
        let request = Request::get(target)
            .header("host", "eno.vn")
            .header("x-eno-edge", "edge")
            .header("accept-encoding", "gzip")
            .header("cf-connecting-ip", ip);
        app.clone()
            .oneshot(request.body(Body::empty()).expect("request"))
    };
    let mut owner = common::owner().await;
    let mut held = owner.begin().await.expect("begin");
    held.execute(r#"LOCK TABLE "Listing" IN ACCESS EXCLUSIVE MODE"#)
        .await
        .expect("lock");
    let mut waiting = Vec::new();
    for target in [
        "/api/listings/map?q=one",
        "/api/listings?q=one",
        "/api/category-rails",
    ] {
        waiting.push(tokio::spawn(from("203.0.113.9", target)));
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    let more = [
        "/api/listings",
        "/api/listings/buildings?category=rentals",
        "/api/brands?category=all",
        "/api/listings/map",
        "/api/category-rails",
        "/api/brands/l1-brand/models",
        "/api/search/suggest?q=openrow",
        "/api/recommendations?cats=electronics",
        "/api/home/cards?rail=businesses&ids=l1-member",
    ]
    .map(|target| tokio::spawn(from("203.0.113.9", target)));
    // Two at once of those beyond their turns are left to Next.
    let mut left = 0;
    for one in more {
        let answer = one.await.expect("task").expect("answer");
        let busy = answer.status() == 503 && answer.headers()["cache-control"] == "no-store";
        let nothing = to_bytes(answer.into_body(), usize::MAX).await.is_err();
        assert!(busy != nothing);
        left += usize::from(nothing);
    }
    assert_eq!(left, 2);
    // Somebody else waits only for the table.
    waiting.push(tokio::spawn(from("203.0.113.10", "/api/listings/map")));
    held.rollback().await.expect("unlock");
    for one in waiting {
        assert_eq!(one.await.expect("task").expect("answer").status(), 200);
    }
}

/// Nobody can read a listing or a shop, and people and an assistant ask for all that they may of it: the feed, the map, suggestions and
/// searches.
///
/// The rest of the pool still serves whoever is signed in, three reads and a write at a time. No question lasts longer than its limit. One
/// that reached Postgres is answered with 503; one that got no place is left to Next, unless it was counted.
async fn dear_reads_leave_room_and_end(app: &Router, db: &Db) {
    let mut owner = common::owner().await;
    let mut held = owner.begin().await.expect("begin");
    held.execute(r#"LOCK TABLE "Listing", "Seller" IN ACCESS EXCLUSIVE MODE"#)
        .await
        .expect("lock");
    let send = |ip: &str, request: axum::http::request::Builder, body: Body| {
        let request = request
            .header("host", "eno.vn")
            .header("x-eno-edge", "edge")
            .header("cf-connecting-ip", ip)
            .body(body)
            .expect("request");
        let app = app.clone();
        tokio::spawn(async move {
            let answer = app.oneshot(request).await.expect("answer");
            let status = answer.status().as_u16();
            let whole = to_bytes(answer.into_body(), usize::MAX).await.is_ok();
            whole.then_some(status)
        })
    };
    let began = Instant::now();
    let mut searches = Vec::new();
    for n in 0..2 {
        let arguments = serde_json::json!({ "q": format!("dear{n}") });
        let params = serde_json::json!({ "name": "search_listings", "arguments": arguments });
        let body = serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": params });
        let request = Request::post("/api/mcp/search").header("content-type", "application/json");
        searches.push(send("203.0.113.20", request, Body::from(body.to_string())));
    }
    let question = send("203.0.113.31", Request::get("/ask?q=dear"), Body::empty());
    let details = serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": { "name": "get_listing_details", "arguments": { "id": "l1-open" } } });
    let details = Request::post("/api/mcp/search")
        .header("host", "eno.vn")
        .header("x-eno-edge", "edge")
        .header("cf-connecting-ip", "203.0.113.32")
        .header("content-type", "application/json")
        .body(Body::from(details.to_string()))
        .expect("request");
    let details = tokio::spawn(app.clone().oneshot(details));
    let counted = send(
        "203.0.113.30",
        Request::get("/api/search/suggest?q=dear"),
        Body::empty(),
    );
    let mut maps = Vec::new();
    for n in 0..12 {
        let of = if n % 2 == 0 { "/map" } else { "" };
        let target = format!("/api/listings{of}?q=dear{n}");
        let ip = format!("203.0.113.{}", 20 + n / 2);
        maps.push(send(&ip, Request::get(target), Body::empty()));
    }
    tokio::time::sleep(Duration::from_millis(500)).await;

    let other = Instant::now();
    let read = || {
        sqlx::query_scalar::<_, i64>(r#"SELECT count(*) FROM "Brand", pg_sleep(0.5)"#).fetch_one(db)
    };
    let write = sqlx::query(
        "INSERT INTO page_visits (page, n, first_day, last_day) VALUES ($1, 1, now()::date, now()::date)",
    )
    .bind(format!("starve-{}", eno_db::cuid()))
    .execute(db.one_write());
    let (a, b, c) = tokio::join!(read(), read(), read());
    a.and(b).and(c).expect("three reads");
    write.await.expect("a write");
    let took = other.elapsed();
    assert!(took < Duration::from_millis(1_500), "{took:?}");

    let mut ends = Vec::new();
    for map in maps {
        ends.push(map.await.expect("task"));
    }
    assert!(
        ends.iter().all(|end| matches!(end, None | Some(503))),
        "{ends:?}"
    );
    assert!(
        ends.contains(&None) && ends.contains(&Some(503)),
        "{ends:?}"
    );
    assert!(ends.iter().filter(|end| end.is_none()).count() <= 4);
    let counted = counted.await.expect("task");
    assert!(matches!(counted, Some(200 | 503)), "{counted:?}");
    for search in searches {
        assert_eq!(search.await.expect("task"), Some(200));
    }
    assert_eq!(question.await.expect("task"), Some(429));
    let details = details.await.expect("task").expect("answer").into_body();
    let details = to_bytes(details, usize::MAX).await.expect("body");
    assert!(String::from_utf8_lossy(&details).contains("rate_limited"));
    let took = began.elapsed();
    assert!(took < Duration::from_secs(12), "{took:?}");
    held.rollback().await.expect("unlock");
}

#[tokio::test]
async fn every_address_answers_with_the_rights_of_the_file() {
    seed().await;
    let (app, db) = server();
    for (target, password) in [
        ("/feed.xml", false),
        ("/schema-feed.jsonl", false),
        ("/api/native/widget", false),
        ("/api/feeds/chatgpt", false),
        ("/api/feeds/chatgpt.jsonl.gz", false),
        ("/feeds/facebook-catalog.csv", true),
        ("/feeds/facebook-rentals.csv", true),
        ("/feeds/google-shopping.xml", true),
    ] {
        let (status, body) = ask(&app, target, password).await;
        assert_eq!(status, 200, "{target}: {body}");
        assert!(
            body.contains(OPEN),
            "{target} lacks the public row: {}",
            &body[..body.len().min(600)]
        );
        for mark in HIDDEN {
            assert!(!body.contains(mark), "{target} shows {mark}");
        }
        assert!(
            !body.contains(NAME_OF_NOBODY_ELSE) && !body.contains("@l1.example.test"),
            "{target}"
        );
        // The documents of all listings leave a teacher's shop out; a catalogue of goods does not ask.
        let whole = ["/feed.xml", "/schema-feed.jsonl", "/api/native/widget"].contains(&target);
        assert!(
            !whole || !body.contains(OF_A_TEACHERS_SHOP),
            "{target} shows a teacher's shop"
        );
        if password {
            let (status, body) = ask(&app, target, false).await;
            assert_eq!(status, 401, "{target} without a password: {body}");
        }
    }

    let (status, llms) = ask(&app, "/llms.txt", false).await;
    assert_eq!(status, 200);
    // Without the counts the document is still a 200, so a missing right would only show here.
    let read = format!("of {} live listings", eno_db_counts().await);
    assert!(llms.contains(&read), "/llms.txt has no count {read}");

    for (target, part) in [
        (
            "/.well-known/oauth-authorization-server",
            "authorization_endpoint",
        ),
        (
            "/.well-known/oauth-protected-resource/api/mcp",
            "/api/mcp\"",
        ),
        ("/.well-known/mcp/server-card.json", "\"name\""),
        ("/.well-known/api-catalog", "linkset"),
        ("/.well-known/http-message-signatures-directory", "\"keys\""),
    ] {
        let (status, body) = ask(&app, target, false).await;
        assert_eq!(
            (status, body.contains(part)),
            (200, true),
            "{target}: {body}"
        );
    }

    let (status, table) = ask(&app, "/hcmc-teacher-cost-pay-index.csv", false).await;
    assert_eq!((status, table.lines().count() > 10), (200, true));

    let (status, band) = ask(&app, "/api/price-guidance?category=electronics&subcategory=phones-tablets&brand=Ellbrand&model=phone&condition=used", false).await;
    assert_eq!((status, band.contains(r#""n":12"#)), (200, true), "{band}");

    shelves(&app).await;
    feed(&app).await;
    each_right_is_needed(&app).await;
    one_visitor_has_three_at_once(&app).await;
    dear_reads_leave_room_and_end(&app, &db).await;
    each_right_of_the_feed_is_needed().await;
    places_and_listing_files(&app).await;

    a_view_is_counted_once(&app).await;
}

async fn views_of(id: &str) -> (i32, bool) {
    let mut owner = common::owner().await;
    let sql =
        r#"SELECT views, "updatedAt" > now() - interval '1 hour' FROM "Listing" WHERE id = $1"#;
    let row: (i32, bool) = sqlx::query_as(sql)
        .bind(id)
        .fetch_one(&mut owner)
        .await
        .expect("views");
    row
}

/// One view for a visitor and a listing, however many come at once, whichever server counts it; none for a crawler, a listing that is not
/// shown, or one that is not there.
async fn a_view_is_counted_once(app: &Router) {
    let mut owner = common::owner().await;
    let old =
        r#"UPDATE "Listing" SET "updatedAt" = '2026-01-01' WHERE id IN ('l1-open', 'l1-draft')"#;
    owner.execute(old).await.expect("an old edit");
    let view = async |id: &str, visitor: &str, agent: &str| {
        let request = Request::post(format!("/api/listings/{id}/view"))
            .header("host", "eno.vn")
            .header("origin", "https://eno.vn")
            .header("x-eno-edge", "edge")
            .header("cf-connecting-ip", visitor)
            .header(header::USER_AGENT, agent);
        let request = request.body(Body::empty()).expect("request");
        let answer = app.clone().oneshot(request).await.expect("answer");
        let status = answer.status().as_u16();
        let body = to_bytes(answer.into_body(), 4096).await.expect("body");
        (status, String::from_utf8(body.to_vec()).expect("text"))
    };
    const PHONE: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) Safari/604.1";
    let counted = |yes: bool| (200, format!(r#"{{"ok":true,"counted":{yes}}}"#));
    let (before, _) = views_of("l1-open").await;
    let one = visitor();
    let many = futures_util::future::join_all((0..8).map(|_| view("l1-open", &one, PHONE))).await;
    let new = many
        .iter()
        .filter(|answer| **answer == counted(true))
        .count();
    let old = many
        .iter()
        .filter(|answer| **answer == counted(false))
        .count();
    assert_eq!((new, old), (1, 7), "{many:?}");
    assert_eq!(view("l1-open", &visitor(), PHONE).await, counted(true));
    assert_eq!(
        view("l1-open", &visitor(), "Googlebot/2.1").await,
        counted(false)
    );
    owner
        .execute(r#"DELETE FROM rl_window WHERE key LIKE '198.51.100.7:%'"#)
        .await
        .expect("no mark of a run before");
    // Next was asked first: its mark is a row of the same limiter.
    let seen = "198.51.100.7".to_owned();
    sqlx::query("SELECT * FROM public.rl_check($1, $2, 1, 21600)")
        .bind("listing-view")
        .bind(format!("{seen}:l1-open"))
        .fetch_all(&mut owner)
        .await
        .expect("a mark");
    assert_eq!(view("l1-open", &seen, PHONE).await, counted(false));
    // Not an edit: when the listing was last changed stays.
    assert_eq!(views_of("l1-open").await, (before + 2, false));
    let (draft, _) = views_of("l1-draft").await;
    for hidden in ["l1-draft", "l1-nobody"] {
        assert_eq!(view(hidden, &visitor(), PHONE).await, counted(false));
    }
    assert_eq!(views_of("l1-draft").await, (draft, false));
}

/// The rails of the home page and the typeahead, with every way a listing can be asked for.
const SHELVES: [&str; 6] = [
    "/api/category-rails?lang=ko",
    "/api/home/cards?rail=businesses&ids=l1-open,l1-desk,l1-draft,l1-tutor",
    "/api/recommendations?cats=electronics&brands=l1-brand&terms=openrow,deskrow,draftrow,tutorshoprow",
    "/api/search/suggest?q=openrow",
    "/api/search/suggest?q=ellbrand",
    "/api/search/suggest?q=electron",
];

async fn shelves(app: &Router) {
    for target in SHELVES {
        let (status, body) = ask(app, target, false).await;
        assert_eq!(status, 200, "{target}: {body}");
        assert_eq!(
            body.contains(OPEN),
            !target.ends_with("=ellbrand") && !target.ends_with("=electron"),
            "{target}: {body}"
        );
        for mark in HIDDEN {
            assert!(!body.contains(mark), "{target} shows {mark}");
        }
        assert!(
            !body.contains(NAME_OF_NOBODY_ELSE) && !body.contains("@l1.example.test"),
            "{target}"
        );
    }
    let (_, brand) = ask(app, SHELVES[4], false).await;
    assert!(brand.contains(r#""slug":"l1-brand""#), "{brand}");
    let (_, aisle) = ask(app, SHELVES[5], false).await;
    assert!(aisle.contains(r#""slug":"electronics""#), "{aisle}");
    for mark in HIDDEN {
        let (status, body) = ask(app, &format!("/api/search/suggest?q={mark}"), false).await;
        assert_eq!((status, body.contains("l1-")), (200, false), "{body}");
    }

    // The shelves by name, as the lists of the site have them; their ids stand in the other order.
    let (_, shelves) = ask(app, "/api/search/suggest?q=ea", false).await;
    let order = ["beauty", "real-estate"].map(|s| shelves.find(&format!(r#""slug":"{s}""#)));
    assert!(
        order[0].is_some() && order.is_sorted(),
        "{order:?}: {shelves}"
    );

    // These two say nothing about a listing.
    for target in ["/api/v1/status", "/api/v1"] {
        let (status, body) = ask(app, target, false).await;
        assert_eq!(
            (status, body.contains(r#""status":"ok""#)),
            (200, true),
            "{body}"
        );
    }
}

/// The feed with every filter that reads a column of its own, the buildings and the brands.
const FEED: [&str; 12] = [
    "/api/listings?brand=l1-brand&limit=12",
    "/api/listings?q=openrow",
    "/api/listings?q=openrow&spell=1&sort=price-low",
    "/api/listings?category=electronics&histogram=1",
    "/api/listings?category=rentals&attr_bedrooms=2&range_areaM2=20-60",
    "/api/listings?category=vehicles&range_year=2015-2020&range_mileageKm=0-90000",
    "/api/listings?category=jobs&pay=stated",
    "/api/listings?lat=10.7769&lng=106.7009&radiusKm=5&mapArea=8&brand=l1-brand",
    "/api/listings?ids=l1-open,l1-desk,l1-draft",
    "/api/listings/buildings?category=rentals",
    "/api/brands?category=all",
    "/api/brands?category=electronics&seller=l1-member",
];

async fn feed(app: &Router) {
    for target in FEED {
        let (status, body) = ask(app, target, false).await;
        assert_eq!(status, 200, "{target}: {body}");
        for mark in HIDDEN {
            assert!(!body.contains(mark), "{target} shows {mark}");
        }
        assert!(
            !body.contains(NAME_OF_NOBODY_ELSE) && !body.contains("@l1.example.test"),
            "{target}"
        );
        let shows = ["brand=", "q=", "ids=", "pay="]
            .iter()
            .any(|with| target.contains(with));
        assert_eq!(body.contains(OPEN), shows, "{target}: {body}");
    }
    for mark in HIDDEN {
        let (status, body) = ask(app, &format!("/api/listings?q={mark}"), false).await;
        assert_eq!((status, body.contains("l1-")), (200, false), "{body}");
    }
}

/// Without any one of the columns that only the shelves read, an answer is another one: none was granted for nothing.
async fn each_right_is_needed(app: &Router) {
    let mut owner = common::owner().await;
    let answers = async || {
        let mut all = Vec::new();
        for target in SHELVES {
            all.push(ask(app, target, false).await);
        }
        all
    };
    let whole = answers().await;
    assert_eq!(whole, answers().await, "the answers do not hold still");
    for (table, columns) in [
        (
            "Listing",
            "negotiable previousPrice priceDropAt urgentUntil affiliateDiscountCode affiliateDiscountPercent lat lng video buildingKey marketPosition availabilityConfirmedAt engineL featured views savedCount contactCount sellerTrustScore rankScore searchText",
        ),
        ("Category", "nameVi icon color"),
        (
            "Seller",
            "avatarColor avatarUrl rating reviewCount verifiedSeller affiliateDiscountCode affiliateDiscountPercent trustTier trustScore responseRate responseTime memberSince",
        ),
        ("Brand", "id status"),
    ] {
        for column in columns.split(' ') {
            let right = format!(r#"SELECT ("{column}") ON "{table}""#);
            let taken = format!("REVOKE {right} FROM eno_rust");
            owner.execute(AssertSqlSafe(taken)).await.expect("revoke");
            let without = answers().await;
            let back = format!("GRANT {right} TO eno_rust");
            owner.execute(AssertSqlSafe(back)).await.expect("grant");
            assert_ne!(whole, without, "{table}.{column} is not needed");
        }
    }
    assert_eq!(whole, answers().await, "the rights did not come back");
}

/// What reads the columns that only the feed and the brands need: two ads, one of them of no listing, two ranges, the catalogue.
const WITH_ADS: [(&str, &str); 5] = [
    ("/api/listings?brand=l1-brand&limit=12", r#""adId":"l1-ad""#),
    (
        "/api/listings?category=rentals&adc=1&limit=12",
        "l1-headline",
    ),
    (
        "/api/listings?category=jobs&range_salaryM=1-900",
        "\"total\":0",
    ),
    (
        "/api/listings?category=vehicles&range_engineCc=100-200",
        "\"total\":0",
    ),
    ("/api/brands", r#""slug":"l1-brand""#),
];

/// What was refused or has ended is out of reach. So the login cannot tell whether nobody uses a picture any more, and says so.
async fn only_shown_ads_are_seen() {
    let db = Db::open(&DbConfig::new(&common::url("eno_rust")).expect("url")).expect("db");
    let seen: (Vec<String>, Vec<String>) = sqlx::query_as(
        r#"SELECT ARRAY(SELECT id FROM "AdCreative" WHERE id LIKE 'l1-%'),
                  ARRAY(SELECT id FROM "ListingAd" WHERE id LIKE 'l1-ad-e%' OR id = 'l1-ad')"#,
    )
    .fetch_one(&db)
    .await
    .expect("ads");
    assert_eq!(
        seen,
        (vec!["l1-creative".to_owned()], vec!["l1-ad".to_owned()])
    );
    let cx = Cx {
        db,
        fetch: Fetch::public().expect("fetch"),
        bridge: Bridge::new("http://127.0.0.1:1", &"s".repeat(32)).expect("bridge"),
        storage: None,
        config: Arc::new(Config::new([])),
    };
    let picture = "https://db.example.test/storage/v1/object/public/listings/ads/refused.webp";
    let answer = is_still_referenced(&cx, picture).await;
    assert!(matches!(answer, Err(Error::Other(_))), "{answer:?}");
}

async fn each_right_of_the_feed_is_needed() {
    let mut owner = common::owner().await;
    for sql in [
        r#"DELETE FROM "ListingAd" WHERE id LIKE 'l1-%'"#,
        r#"DELETE FROM "AdCreative" WHERE id LIKE 'l1-%'"#,
        r#"UPDATE "Brand" SET "listingCount" = 9 WHERE slug = 'l1-brand'"#,
        r#"INSERT INTO "AdCreative" (id, "sellerId", "legalName", "taxCode", "advertiserName", headline, body, "sourceLang", "imageUrl", "clickUrl",
             "landingHost", "contentHash", status, reasons, scores, "reviewModel", "reviewedAt", "updatedAt")
           VALUES ('l1-creative', 'l1-member', 'x', 'x', 'l1-advertiser', 'l1-headline', 'l1-body', 'en', 'https://db.example.test/ad.webp',
             'https://ad.example.test/', 'ad.example.test', 'h', 'approved', '[]', '{}', 'm', now(), now())"#,
        r#"INSERT INTO "ListingAd" (id, "listingId", "creativeId", "sellerId", "bookedByKeyId", via, status, "startsAt", "endsAt", amount, asset,
             network, "payTo", "paymentId", "authFrom", "authNonce", "authValidBefore", signature, "payloadJson", "updatedAt")
           SELECT id, listing, creative, 'l1-member', 'k', 'v', 'active', now() - interval '1 day', now() + interval '1 day', '1', 'a',
             'n', 'p', id, 'f', id, '1', 's', '{}', now()
             FROM (VALUES ('l1-ad', 'l1-open-2', NULL), ('l1-ad-2', NULL, 'l1-creative'), ('l1-ad-desk', 'l1-desk', NULL),
               ('l1-ad-draft', 'l1-draft', NULL)) v (id, listing, creative)"#,
        r#"INSERT INTO "AdCreative" SELECT r.* FROM "AdCreative" c,
             jsonb_populate_record(c, '{"id":"l1-refused","status":"rejected","imageUrl":"https://db.example.test/listings/ads/refused.webp"}') r
            WHERE c.id = 'l1-creative'"#,
        r#"INSERT INTO "ListingAd" SELECT r.* FROM "ListingAd" a,
             jsonb_populate_record(a, '{"id":"l1-ad-ended","status":"ended","paymentId":"l1-ended","authNonce":"l1-ended"}') r
            WHERE a.id = 'l1-ad-2'"#,
    ] {
        owner
            .execute(sql)
            .await
            .unwrap_or_else(|error| panic!("{error}: {sql}"));
    }
    only_shown_ads_are_seen().await;
    // A new server each time: one that has asked remembers its ads.
    let answers = async || {
        let (app, _) = server();
        let mut all = Vec::new();
        for (target, _) in WITH_ADS {
            all.push(ask(&app, target, false).await);
        }
        all
    };
    let whole = answers().await;
    for ((target, part), (status, body)) in WITH_ADS.iter().zip(&whole) {
        assert_eq!(
            (*status, body.contains(part)),
            (200, true),
            "{target}: {body}"
        );
    }
    // Paid ads for a listing of a hidden desk and for a draft are there too, and are not drawn.
    for (_, body) in &whole {
        assert!(HIDDEN.iter().all(|mark| !body.contains(mark)), "{body}");
        assert!(!body.contains("l1-ad-d"), "{body}");
    }
    assert_eq!(whole, answers().await, "the answers do not hold still");
    for (table, columns) in [
        ("Listing", "identityMarkNotice salaryM engineCc"),
        ("Brand", "iconSlug logoPath listingCount"),
        (
            "ListingAd",
            "id listingId creativeId status startsAt endsAt",
        ),
        (
            "AdCreative",
            "id status advertiserName headline body imageUrl clickUrl reviewModel",
        ),
    ] {
        for column in columns.split(' ') {
            let right = format!(r#"SELECT ("{column}") ON "{table}""#);
            let taken = format!("REVOKE {right} FROM eno_rust");
            owner.execute(AssertSqlSafe(taken)).await.expect("revoke");
            let without = answers().await;
            let back = format!("GRANT {right} TO eno_rust");
            owner.execute(AssertSqlSafe(back)).await.expect("grant");
            assert_ne!(whole, without, "{table}.{column} is not needed");
        }
    }
    assert_eq!(whole, answers().await, "the rights did not come back");
    for table in ["ListingAd", "AdCreative"] {
        let sql = format!(r#"DELETE FROM "{table}" WHERE id LIKE 'l1-%'"#);
        owner
            .execute(AssertSqlSafe(sql))
            .await
            .expect("no ad for the others");
    }
}

/// The cards of a place on the browse map, and the models of a brand.
const PLACES: [&str; 2] = [
    "/api/listings/map?at=~10.7769,106.7009",
    "/api/brands/l1-brand/models",
];

/// The schools are dated through a function of the database. A sitemap that may not call it leaves them out and still answers 200.
async fn the_schools_of_the_sitemap_need_their_right() {
    const SCHOOL: &str = "/schools/abc-english<";
    const FILE: &str = "/sitemaps/pages.xml";
    let (status, whole) = ask(&server().0, FILE, false).await;
    assert_eq!((status, whole.contains(SCHOOL)), (200, true));
    let mut owner = common::owner().await;
    let right = "EXECUTE ON FUNCTION school_review_facts()";
    let taken = format!("REVOKE {right} FROM eno_rust");
    owner.execute(AssertSqlSafe(taken)).await.expect("revoke");
    // A server of its own, which has no copy yet.
    let (status, without) = ask(&server().0, FILE, false).await;
    let back = format!("GRANT {right} TO eno_rust");
    owner.execute(AssertSqlSafe(back)).await.expect("grant");
    assert_eq!((status, without.contains(SCHOOL)), (200, false));
}

async fn places_and_listing_files(app: &Router) {
    let (status, map) = ask(app, "/api/listings/map?brand=l1-brand", false).await;
    assert_eq!(status, 200, "{map}");
    assert!(map.contains(r#""at":"~10.7769,106.7009""#), "{map}");
    for target in PLACES {
        let (status, body) = ask(app, target, false).await;
        assert_eq!(status, 200, "{target}: {body}");
        assert!(body.contains(OPEN), "{target}: {body}");
        for mark in HIDDEN {
            assert!(!body.contains(mark), "{target} shows {mark}");
        }
    }
    // The files hold the listings by their ids, so the rows of this test can be in any of them.
    let mut submitted = String::new();
    for k in 0..200 {
        let (status, file) = ask(app, &format!("/sitemaps/listings-{k}.xml"), false).await;
        assert_eq!(status, 200, "listings-{k}.xml: {file}");
        if !file.contains("<url>") {
            break;
        }
        submitted.push_str(&file);
    }
    assert!(submitted.contains("/listings/l1-open<"));
    for id in ["l1-desk", "l1-desk-flat", "l1-draft"] {
        assert!(!submitted.contains(&format!("/listings/{id}<")), "{id}");
    }
    // The files that name guides and landing pages, and the root.
    for file in ["pages", "vi", "ko", "bing-folders"] {
        let (status, xml) = ask(app, &format!("/sitemaps/{file}.xml"), false).await;
        assert_eq!((status, xml.contains("<urlset")), (200, true), "{file}");
    }
    let (status, root) = ask(app, "/sitemap.xml", false).await;
    assert_eq!(status, 200, "{root}");
    assert!(root.contains("<loc>https://"), "{root}");
    for id in ["l1-desk", "l1-desk-flat", "l1-draft"] {
        assert!(!root.contains(&format!("/listings/{id}<")), "{id}");
    }
    the_schools_of_the_sitemap_need_their_right().await;
    let mut owner = common::owner().await;
    // Both are kept once they are made, so each question goes to a server of its own.
    let answers = async || {
        let mut all = Vec::new();
        for target in [
            "/api/listings/map?brand=l1-brand&category=jobs",
            "/sitemaps/listings-0.xml",
        ] {
            all.push(ask(&server().0, target, false).await);
        }
        all
    };
    let whole = answers().await;
    assert!(whole.iter().all(|(status, _)| *status == 200), "{whole:?}");
    assert!(whole[0].1.contains("abc-english.webp?v="), "{}", whole[0].1);
    assert_eq!(whole, answers().await, "the answers do not hold still");
    for (table, columns) in [
        ("Listing", "updatedAt"),
        ("School", "id slug status"),
        ("SchoolAlias", "alias schoolId"),
    ] {
        for column in columns.split(' ') {
            let right = format!(r#"SELECT ("{column}") ON "{table}""#);
            let taken = format!("REVOKE {right} FROM eno_rust");
            owner.execute(AssertSqlSafe(taken)).await.expect("revoke");
            let without = answers().await;
            let back = format!("GRANT {right} TO eno_rust");
            owner.execute(AssertSqlSafe(back)).await.expect("grant");
            assert_ne!(whole, without, "{table}.{column} is not needed");
        }
    }
    assert_eq!(whole, answers().await, "the rights did not come back");
}

/// How many listings the site has, as the document writes a number.
async fn eno_db_counts() -> String {
    let mut owner = common::owner().await;
    let live: i64 = sqlx::query_scalar(r#"SELECT count(*) FROM "Listing" WHERE verified AND status = 'active' AND "sellerId" <> 'l1-desk'
        AND "categoryId" NOT IN (SELECT id FROM "Category" WHERE slug = 'teachers')"#)
        .fetch_one(&mut owner)
        .await
        .expect("count");
    let digits = live.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(digit);
    }
    out
}
