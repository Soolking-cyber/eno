//! Expected values from `oracle/run.ts`: both TypeScript routes and `removeAdCreative` over Prisma on a throwaway database. The admin check
//! and the storage were mocked there; here one server on this machine stands for both, and it knows each person by the token.
//!
//! The ignored ones, which need `serve.rs`, `review_jev.rs` and `book.rs` of shared-lib_ads-4: `ENO_ADMIN_ADS_DB="$(fleetdb area-admin-ads-1)"`, which is emptied. `ENO_ADMIN_ADS_FULL` names the full recording, unpacked.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use axum::{
    Router,
    body::{Body, to_bytes},
    handler::Handler,
    http::{Method, header},
    routing::any_service,
};
use eno_base::listing_where::ListingWhere;
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig, RoleCheck, sqlx::Connection, sqlx::PgConnection};
use eno_fetch::{Fetch, storage::Storage};
use eno_trust::compliance_audit::{canonical_json, compute_row_hash};
use js_compat::{date, json};
use regress::Regex;

use super::*;
use crate::{
    routes::{admin_ads_bank, admin_ads_remove},
    serve::{AdEventState, AdServe, PickOpts},
};

pub(super) mod stand_in {
    use std::cell::RefCell;

    use super::*;

    thread_local! {
        /// All work of one test runs on its own thread.
        pub(super) static LOG: RefCell<Vec<Value>> = const { RefCell::new(Vec::new()) };
    }

    pub(crate) fn log_error(_: ErrorInfo, context: Map<String, Value>) {
        LOG.with_borrow_mut(|log| log.push(context.into()));
    }
}

const NOWHERE: &str = "postgresql://nobody@127.0.0.1:9/none";

/// The first line of the recording (SQL, hashes), then the cases.
fn recording(text: &str) -> (Value, Vec<Value>) {
    let mut lines = text.lines().map(|line| json::parse(line).unwrap());
    (lines.next().unwrap(), lines.collect())
}

fn kept() -> (Value, Vec<Value>) {
    recording(include_str!("../tests/fixtures/area-admin-ads-1.jsonl"))
}

/// The sign-in and the storage.
struct Neighbours {
    at: String,
    deleted: Arc<Mutex<Vec<String>>>,
    /// The storage refuses.
    fails: Arc<Mutex<bool>>,
}

impl Neighbours {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", listener.local_addr().unwrap());
        let (deleted, fails) = (Arc::default(), Arc::default());
        let own = (Arc::clone(&deleted), Arc::clone(&fails));
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                answer(stream.unwrap(), &own.0, &own.1);
            }
        });
        Self { at, deleted, fails }
    }
}

fn answer(mut stream: TcpStream, deleted: &Mutex<Vec<String>>, fails: &Mutex<bool>) {
    let mut got = Vec::new();
    while !got.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        stream.read_exact(&mut byte).unwrap();
        got.push(byte[0]);
    }
    let head = String::from_utf8(got).unwrap().to_lowercase();
    let after = |name: &str| head.lines().find_map(|line| line.strip_prefix(name));
    let size = after("content-length: ").map_or(0, |size| size.parse().unwrap());
    let mut body = vec![0; size];
    stream.read_exact(&mut body).unwrap();
    let (status, said) = if head.starts_with("get /auth/v1/user") {
        let who = after("authorization: bearer ").unwrap();
        let id = "00000000-0000-4000-8000-000000000001";
        (200, format!(r#"{{"id":"{id}","email":"{who}@ENO.vn"}}"#))
    } else {
        assert!(
            head.starts_with("delete /storage/v1/object/listings "),
            "{head}"
        );
        let names: Value = serde_json::from_slice(&body).unwrap();
        let names = names["prefixes"].as_array().unwrap().iter();
        let names = names.map(|name| format!("listings/{}", name.as_str().unwrap()));
        deleted.lock().unwrap().extend(names);
        (
            if *fails.lock().unwrap() { 500 } else { 200 },
            "[]".to_owned(),
        )
    };
    let size = said.len();
    let reply = format!(
        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {size}\r\n\r\n{said}"
    );
    stream.write_all(reply.as_bytes()).unwrap();
}

fn context(db: Db, at: &str, storage: bool) -> Cx {
    let set = [
        ("ADMIN_EMAILS", "other@eno.vn, Boss@eno.vn"),
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("HIDDEN_DESK_OWNER_EMAILS", "desk@example.com"),
        ("NEXT_PUBLIC_SUPABASE_URL", at),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
    ];
    let set = set.map(|(name, value)| (name.to_owned(), value.to_owned()));
    Cx {
        db,
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: storage.then(|| Storage::new(at, Some(at), "a-login-for-files").unwrap()),
        config: Arc::new(Config::new(set)),
    }
}

fn open(url: &str) -> Db {
    Db::open(&DbConfig::new(url).unwrap().role_check(RoleCheck::Off)).unwrap()
}

/// Both routes, and how often the ads that the server remembers were cleared.
fn routes() -> (Router<Cx>, Arc<AtomicUsize>) {
    let cleared = Arc::<AtomicUsize>::default();
    let count = cleared.clone();
    let hook = move || {
        count.fetch_add(1, Ordering::Relaxed);
    };
    let routes = admin_ads_bank::routes_for(hook.clone()).merge(admin_ads_remove::routes_for(hook));
    (routes, cleared)
}

fn signed_in(mut request: Request, who: Option<&str>) -> Request {
    if let Some(who) = who {
        let at = DbTime::now().millis() / 1000 + 3600;
        let session =
            format!(r#"{{"access_token":"{who}","refresh_token":"r","expires_at":{at}}}"#);
        let cookie = format!("sb-127-auth-token={session}").parse().unwrap();
        request.headers_mut().insert(header::COOKIE, cookie);
    }
    request
}

fn request(method: Method, path: &str, body: impl Into<Body>) -> Request {
    let request = Request::builder().method(method).uri(path);
    request.body(body.into()).unwrap()
}

async fn send(cx: &Cx, routes: &Router<Cx>, request: Request) -> Response {
    any_service(routes.clone().with_state(cx.clone()))
        .call(request, ())
        .await
}

async fn read(answer: Response) -> (u16, String) {
    let status = answer.status().as_u16();
    let body = to_bytes(answer.into_body(), 1 << 20).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

fn millis(time: &str) -> i64 {
    date::parse(time).unwrap() as i64
}

fn time(text: &Value) -> Option<DbTime> {
    text.as_str()
        .map(|text| DbTime::from_millis(millis(text)).unwrap())
}

/// Times as whole hours from now, as `near` in `oracle/run.ts`.
fn near(text: &str) -> String {
    let now = DbTime::now().millis();
    let times = Regex::new(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z").unwrap();
    let (mut out, mut end) = (String::new(), 0);
    for found in times.find_iter(text) {
        out.push_str(&text[end..found.start()]);
        let hours = ((millis(&text[found.range()]) - now) as f64 / 3.6e6).round() as i64;
        out.push_str(&format!("{{{hours}h}}"));
        end = found.end();
    }
    out + &text[end..]
}

/// The database's order of ids is not that of JavaScript.
fn by_id(text: &str) -> String {
    let mut answer = json::parse(text).unwrap();
    if let Some(refunds) = answer.get_mut("refunds").and_then(Value::as_array_mut) {
        refunds.sort_by(|a, b| a["adId"].as_str().cmp(&b["adId"].as_str()));
    }
    let sorted = json::stringify(&answer).unwrap();
    assert_eq!(sorted.len(), text.len());
    sorted
}

async fn act(cx: Cx, routes: Router<Cx>, cleared: Arc<AtomicUsize>, call: Value) -> Value {
    if let Some(of) = call["fn"].as_array() {
        let word = |i: usize| of[i].as_str().unwrap();
        let clear = move || {
            cleared.fetch_add(1, Ordering::Relaxed);
        };
        let now = time(&of[3]).unwrap();
        return match remove_ad_creative(&cx, word(0), word(1), word(2), now, clear).await {
            Ok(None) => "null".into(),
            Ok(Some(removed)) => {
                let answer = RemoveAnswer {
                    ok: true,
                    already_removed: removed.already_removed,
                    refunds: removed.refunds,
                };
                let answer = by_id(&serde_json::to_string(&answer).unwrap());
                answer.replacen(r#""ok":true,"#, "", 1).into()
            }
            Err(_) => "throws".into(),
        };
    }
    let (path, body) = match call.get("bank") {
        Some(body) => (admin_ads_bank::PATH, body),
        None => (admin_ads_remove::PATH, &call["remove"]),
    };
    // One character for each byte.
    let body = body.as_str().unwrap_or_default().chars();
    let mut body: Vec<u8> = body.map(|c| u8::try_from(u32::from(c)).unwrap()).collect();
    body.resize(
        body.len() + call["pad"].as_u64().unwrap_or(0) as usize,
        b' ',
    );
    let who = call.get("who").map_or(Some("boss"), Value::as_str);
    let request = signed_in(request(Method::POST, path, body), who);
    let (status, said) = read(send(&cx, &routes, request).await).await;
    let said = if said.contains(r#""refunds""#) {
        by_id(&said)
    } else {
        said
    };
    json!([status, near(&said)])
}

async fn run(admin: &mut PgConnection, sql: &str) {
    let sql = sqlx::AssertSqlSafe(sql.to_owned());
    sqlx::raw_sql(sql).execute(admin).await.unwrap();
}

/// The throwaway database, for one test at a time: the lock goes with the connection.
async fn database(head: &Value) -> (String, PgConnection) {
    let url = std::env::var("ENO_ADMIN_ADS_DB").expect("ENO_ADMIN_ADS_DB");
    assert!(
        url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let mut admin = PgConnection::connect(&url).await.unwrap();
    run(&mut admin, "SELECT pg_advisory_lock(1)").await;
    for sql in head["setup"].as_array().unwrap() {
        run(&mut admin, sql.as_str().unwrap()).await;
    }
    (url, admin)
}

async fn seed(admin: &mut PgConnection, case: &Value, at: &str) {
    let rows = |name: &str| {
        let rows = case.get(name).cloned().unwrap_or(json!([]));
        rows.to_string().replace("{at}", at)
    };
    sqlx::query("SELECT t_seed($1::text::jsonb, $2::text::jsonb, $3::text::jsonb)")
        .bind(rows("creatives"))
        .bind(rows("ads"))
        .bind(rows("listings"))
        .execute(admin)
        .await
        .unwrap();
}

async fn left(admin: &mut PgConnection) -> String {
    let left = sqlx::query_scalar("SELECT t_left()");
    left.fetch_one(admin).await.unwrap()
}

/// Each audit row holds the hash of the one before, and its own.
async fn chained(admin: &mut PgConnection) {
    type Row = (DbTime, String, String, Value, Option<String>, String);
    let rows: Vec<Row> = sqlx::query_as(
        r#"SELECT "occurredAt", "actorId", "subjectId", detail, "prevHash", "rowHash" FROM compliance_audit ORDER BY id"#,
    )
    .fetch_all(admin)
    .await
    .unwrap();
    let mut last: Option<String> = None;
    for (at, by, shop, detail, prev, hash) in rows {
        assert_eq!(prev, last);
        assert_eq!(
            hash,
            compute_row_hash(prev.as_deref(), &audited(&by, &shop, &detail), at)
        );
        last = Some(hash);
    }
}

fn audited<'a>(by: &'a str, shop: &'a str, detail: &'a Value) -> AuditInput<'a> {
    AuditInput {
        actor_type: ActorType::Admin,
        actor_id: Some(by),
        actor_ip: None,
        action: "ad.creative.removed",
        subject_type: SubjectType::Seller,
        subject_id: shop,
        detail,
        legal_basis: Some(LegalBasisKey::EcommerceLaw),
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn as_typescript_on_the_same_rows() {
    let (head, cases) = match std::env::var("ENO_ADMIN_ADS_FULL") {
        Ok(path) => recording(&std::fs::read_to_string(path).unwrap()),
        Err(_) => kept(),
    };
    let (url, mut admin) = database(&head).await;
    let near_by = Neighbours::start();
    let mut wrong = Vec::new();
    for case in &cases {
        seed(&mut admin, case, &near_by.at).await;
        near_by.deleted.lock().unwrap().clear();
        *near_by.fails.lock().unwrap() = case["store"] == "fails";
        let cx = context(open(&url), &near_by.at, case["store"] != "none");
        let (routes, cleared) = routes();
        let mut held = None;
        if let Some(sql) = case["during"].as_str() {
            let mut other = PgConnection::connect(&url).await.unwrap();
            run(&mut other, &format!("BEGIN; {sql}")).await;
            held = Some(other);
        }
        let commit = async {
            if let Some(other) = &mut held {
                tokio::time::sleep(Duration::from_millis(600)).await;
                run(other, "COMMIT").await;
            }
        };
        let work = async {
            let mut out = Vec::new();
            let start = |call: &Value| {
                let (cx, routes) = (cx.clone(), routes.clone());
                tokio::spawn(act(cx, routes, cleared.clone(), call.clone()))
            };
            let calls = case["calls"].as_array().unwrap();
            if case["together"] == true {
                let calls: Vec<_> = calls.iter().map(start).collect();
                for call in calls {
                    out.push(call.await.unwrap());
                }
                out.sort_by_key(Value::to_string);
            } else {
                for call in calls {
                    out.push(start(call).await.unwrap());
                }
            }
            Value::from(out)
        };
        let (out, ()) = tokio::join!(work, commit);
        // Its end waits for all work after the answers.
        assert!(cx.db.shutdown(Duration::from_secs(20)).await);
        let mut rows = left(&mut admin).await.replace(&near_by.at, "{at}");
        if case["calls"][0].get("fn").is_none() {
            rows = near(&rows);
        }
        chained(&mut admin).await;
        let mut deleted = near_by.deleted.lock().unwrap().clone();
        deleted.sort();
        let rows = json::parse(&rows).unwrap();
        let logs = stand_in::LOG.take();
        if case["rust"] == "half" {
            // TypeScript answers 500 here and removes nothing.
            assert_eq!(case["out"][0][0], 500);
            assert_eq!(out[0][0], 200, "{out}");
            let reason = format!("{}\u{fffd}", "x".repeat(299));
            assert_eq!([&rows[0][0][1], &rows[0][0][3]], ["removed", &reason]);
            continue;
        }
        let got = json!([out, rows, deleted, cleared.load(Ordering::Relaxed), logs]);
        let logs = case.get("logs").cloned().unwrap_or(json!([]));
        let want = json!([
            case["out"],
            case["left"],
            case["deleted"],
            case["cleared"],
            logs
        ]);
        if got != want {
            wrong.push(format!("{}\n  got  {got}\n  want {want}", case["calls"]));
        }
    }
    let first: Vec<_> = wrong.iter().take(8).cloned().collect();
    assert!(
        wrong.is_empty(),
        "{} of {}\n{}",
        wrong.len(),
        cases.len(),
        first.join("\n")
    );
    assert!(cases.len() > 55, "{}", cases.len());
}

/// Both routes over the ads that the feed really serves: a set that is read already forgets a removed ad and shows a paid one at once.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_ads_that_are_served_follow_at_once() {
    let (head, _) = kept();
    let (url, mut admin) = database(&head).await;
    let near_by = Neighbours::start();
    let case = |model: &str| {
        let own = json!({ "id": "cr1", "imageUrl": "{at}/storage/v1/object/public/listings/ads/cr1.webp", "reviewModel": model });
        json!({
            "creatives": [own],
            "ads": [
                { "id": "run", "creativeId": "cr1", "startsAt": -1, "endsAt": 5 },
                { "id": "order", "creativeId": "cr1", "status": "awaiting_transfer", "asset": "VND", "via": "bank", "amount": "99000" },
                { "id": "for-l1", "listingId": "l1", "status": "awaiting_transfer", "asset": "VND", "via": "bank", "amount": "99000" },
            ],
            "listings": [{ "id": "l1" }],
        })
    };
    let all = ListingWhere::And(Vec::new());
    let cards = PickOpts {
        creatives: true,
        preview: true,
    };
    // A provisional review does not count on this server, so its ad is known but not shown.
    for (model, counts) in [("jev+g@2026-11-25:t", true), ("jev+g@provisional:t", false)] {
        seed(&mut admin, &case(model), &near_by.at).await;
        let cx = context(open(&url), &near_by.at, true);
        let serve = Arc::new(AdServe::new(&cx));
        let routes =
            admin_ads_bank::routes(serve.clone()).merge(admin_ads_remove::routes(serve.clone()));
        let press = async |path: &str, body: Value| {
            let request = request(Method::POST, path, body.to_string());
            let answer = send(&cx, &routes, signed_in(request, Some("boss"))).await;
            let (status, said) = read(answer).await;
            assert_eq!(status, 200, "{said}");
            json::parse(&said).unwrap()
        };
        let paid = |id: &str| json!({ "adId": id, "action": "paid" });
        let state = async |id: &str| serve.ad_event_state(id, DbTime::now()).await;
        let shown = if counts {
            AdEventState::Running
        } else {
            AdEventState::Known
        };
        assert_eq!(
            [state("run").await, state("for-l1").await],
            [shown, AdEventState::Unknown]
        );
        let picked = serve
            .pick_ad(&all, None, DbTime::now(), cards)
            .await
            .creative;
        assert_eq!(
            picked.map(|card| card["adId"].clone()),
            counts.then(|| "run".into())
        );

        assert_eq!(
            press(admin_ads_bank::PATH, paid("for-l1")).await["status"],
            "active"
        );
        assert_eq!(state("for-l1").await, AdEventState::Running);
        // It waits behind the run under way; a review that does not count leaves the money to a person.
        let order = press(admin_ads_bank::PATH, paid("order")).await;
        let (status, known) = if counts {
            ("active", AdEventState::Known)
        } else {
            ("review", AdEventState::Unknown)
        };
        assert_eq!(order["status"], status, "{order}");
        assert_eq!(state("order").await, known);

        let body = json!({ "creativeId": "cr1", "reason": "x" });
        let removed = press(admin_ads_remove::PATH, body).await;
        assert_eq!(removed["refunds"].as_array().unwrap().len(), 2, "{removed}");
        assert_eq!(
            [state("run").await, state("for-l1").await],
            [AdEventState::Known, AdEventState::Running]
        );
        let left = serve.pick_ad(&all, None, DbTime::now(), cards).await;
        assert!(left.creative.is_none());
        assert_eq!(left.listing.unwrap()["adId"], "for-l1");
        assert!(cx.db.shutdown(Duration::from_secs(20)).await);
    }
}

/// The admin closes the page while the removal waits: it is done all the same, with all that follows it.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn an_admin_who_leaves_stops_nothing() {
    let (head, cases) = kept();
    let (url, mut admin) = database(&head).await;
    let near_by = Neighbours::start();
    seed(&mut admin, &cases[0], &near_by.at).await;
    let cx = context(open(&url), &near_by.at, true);
    let (routes, cleared) = routes();
    let mut other = PgConnection::connect(&url).await.unwrap();
    run(
        &mut other,
        "BEGIN; SELECT pg_advisory_xact_lock(hashtext('creative-ad:cr1'))",
    )
    .await;
    let body = r#"{"creativeId":"cr1","reason":"x"}"#;
    let request = request(Method::POST, admin_ads_remove::PATH, body);
    let click = send(&cx, &routes, signed_in(request, Some("boss")));
    let limit = Duration::from_millis(900);
    assert!(tokio::time::timeout(limit, click).await.is_err());
    assert_eq!(cleared.load(Ordering::Relaxed), 0);
    run(&mut other, "COMMIT").await;
    assert!(cx.db.shutdown(Duration::from_secs(20)).await);
    let rows = json::parse(&left(&mut admin).await).unwrap();
    assert_eq!(rows[0][0][1], "removed");
    assert_eq!(cleared.load(Ordering::Relaxed), 1);
    assert_eq!(*near_by.deleted.lock().unwrap(), ["listings/ads/cr1.webp"]);
}

/// The figures alone, for the removals of the recording that found an approved creative.
#[test]
fn refunds_as_typescript() {
    let (_, cases) = kept();
    let mut played = 0;
    for case in &cases {
        let call = &case["calls"][0]["fn"];
        let Some(ads) = case["ads"].as_array().filter(|_| call[0] == "cr1") else {
            continue;
        };
        if case.get("during").is_some() || case["creatives"][0].get("sellerId").is_some() {
            continue;
        }
        let word = |ad: &Value, name: &str, or: &str| ad[name].as_str().unwrap_or(or).to_owned();
        let now = millis(call[3].as_str().unwrap());
        let said = match case["out"][0].as_str().unwrap() {
            "throws" => None,
            text => Some(json::parse(text).unwrap()["refunds"].clone()),
        };
        for ad in ads {
            let run = Run {
                id: word(ad, "id", ""),
                amount: word(ad, "amount", "537143"),
                asset: word(ad, "asset", "USDC"),
                starts_at: time(&ad["startsAt"]),
                ends_at: time(&ad["endsAt"]),
                status: word(ad, "status", "active"),
            };
            let Some(said) = &said else {
                if run.amount != "99000" && !call[2].as_str().unwrap().contains('\0') {
                    assert!(refund_of(&run, now).is_err(), "{run:?}");
                }
                continue;
            };
            let mut said = said.as_array().unwrap().iter();
            // One that is not reported had nothing to give back.
            if let Some(said) = said.find(|said| said["adId"] == run.id) {
                let own = serde_json::to_string(&refund_of(&run, now).unwrap()).unwrap();
                assert_eq!(own, said.to_string());
                played += 1;
            }
        }
    }
    assert!(played > 25, "{played}");
}

#[test]
fn the_audit_row_has_the_hash_of_typescript() {
    let (head, cases) = kept();
    for (case, said) in cases.iter().zip(head["hashes"].as_array().unwrap()) {
        let row = &case["left"][2][0];
        let word = |i: usize| row[i].as_str().unwrap();
        assert_eq!(canonical_json(&row[6]), said[0]);
        let at = time(&case["calls"][0]["fn"][3]).unwrap();
        let hash = compute_row_hash(None, &audited(word(1), word(5), &row[6]), at);
        assert_eq!(hash, said[1]);
    }
    assert_eq!(head["hashes"].as_array().unwrap().len(), 2);
}

/// Every refusal of the recording that comes before the first look into the database.
#[tokio::test]
async fn refusals_as_typescript() {
    let near_by = Neighbours::start();
    let cx = context(open(NOWHERE), &near_by.at, false);
    let (routes, cleared) = routes();
    let mut played = 0;
    for case in &kept().1 {
        let calls = case["calls"].as_array().unwrap().iter();
        for (call, said) in calls.zip(case["out"].as_array().unwrap()) {
            if [400, 403, 413].iter().any(|status| said[0] == *status) {
                let out = act(cx.clone(), routes.clone(), cleared.clone(), call.clone()).await;
                assert_eq!(out, *said, "{call}");
                played += 1;
            }
        }
    }
    assert!(played > 45, "{played}");
    assert_eq!(cleared.load(Ordering::Relaxed), 0);
}

#[tokio::test]
async fn only_a_post_of_an_admin_does_anything() {
    let near_by = Neighbours::start();
    let cx = context(open(NOWHERE), &near_by.at, false);
    let (routes, _) = routes();
    let work = [
        (admin_ads_bank::PATH, r#"{"adId":"a","action":"cancel"}"#),
        (admin_ads_remove::PATH, r#"{"creativeId":"a","reason":"x"}"#),
    ];
    for (path, body) in work {
        for method in [
            Method::GET,
            Method::HEAD,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
        ] {
            let request = signed_in(request(method, path, body), Some("boss"));
            assert_eq!(send(&cx, &routes, request).await.status(), 405);
        }
        let options = send(&cx, &routes, request(Method::OPTIONS, path, "")).await;
        assert_eq!(options.status(), 204);
        assert_eq!(options.headers()[header::ALLOW], "OPTIONS, POST");
        // A token in a header opens no admin action.
        let mut with_token = request(Method::POST, path, body);
        let token = "Bearer boss".parse().unwrap();
        with_token
            .headers_mut()
            .insert(header::AUTHORIZATION, token);
        let (status, said) = read(send(&cx, &routes, with_token).await).await;
        assert_eq!((status, &*said), (403, r#"{"error":"Forbidden"}"#));
        // The database is not there.
        let request = signed_in(request(Method::POST, path, body), Some("boss"));
        let (status, said) = read(send(&cx, &routes, request).await).await;
        assert_eq!((status, &*said), (500, r#"{"error":"internal_error"}"#));
    }
}
