//! The seven signed-in routes and `dashboardAds` against what the TypeScript answered and left in the tables (`oracle/run.ts`).
//!
//! The ignored ones: `ENO_AREA_ADS_DB="$(fleetdb area-ads-1)"`, which is emptied. `ENO_AREA_ADS_BOARDS`: the full recording of
//! `dashboardAds`, unpacked.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::Mutex,
    time::Duration,
};

use axum::{
    Extension,
    body::Body,
    extract::Request,
    handler::Handler,
    http::{Method, header},
    routing::any_service,
};
use eno_base::edition::EditionConfig;
use eno_bridge::Bridge;
use eno_core::{cx::Error, edition_scope::EditionScope};
use eno_db::{Db, DbConfig, RoleCheck};
use eno_listings::feed_query::Feeds;
use js_compat::json;
use serde_json::{Value, json};
use tokio::{sync::Semaphore, time::timeout};

use super::*;
use crate::{
    bank_config::{bank_config, bank_qr, tests::sha},
    creative_review::{ReviewStatus, ReviewView},
    routes::{id_event, options, orders, orders_id, orders_id_cancel, orders_id_paid, review},
    serve::AdServe,
    stats::{AdEvent, AdEventKind},
};

#[path = "ads_tests_shared.rs"]
mod shared;

const RECORDED: &str = include_str!("../../tests/fixtures/area-ads-1.jsonl");
const DATABASE: &str = "ENO_AREA_ADS_DB";

/// The review of `oracle/mocks.ts`: it says what it was asked.
#[derive(Clone, Default)]
struct Heard {
    asked: Arc<Mutex<Vec<Value>>>,
    /// The judges think as long as it has no permit.
    thinks: Option<Arc<Semaphore>>,
    done: Arc<Mutex<u32>>,
}

impl review::Reviews for Heard {
    async fn review(&self, seller_id: &str, creative: &Value) -> Result<ReviewView, Error> {
        let asked = json!([seller_id, creative]);
        self.asked.lock().unwrap().push(asked);
        if let Some(thinks) = &self.thinks {
            thinks.acquire().await.unwrap().forget();
        }
        *self.done.lock().unwrap() += 1;
        if creative["headline"] == "throw" {
            return Err(Error::Other("x".to_owned()));
        }
        Ok(ReviewView {
            status: ReviewStatus::Unavailable,
            creative_id: None,
            reasons: Vec::new(),
            permit_classes: vec!["x".to_owned()],
            reused: false,
            reviewed_at: None,
        })
    }
}

/// All of them, with the feed's own filter.
fn all(cx: &Cx, heard: &Heard) -> Router<Cx> {
    let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned));
    let edition = EditionScope::new(cx.db.clone(), &edition.unwrap());
    routes(Arc::new(AdStats::new(cx.db.clone())))
        .merge(options::routes(Arc::new(Feeds::new(cx, edition))))
        .merge(orders::routes())
        .merge(orders_id::routes())
        .merge(orders_id_cancel::routes())
        .merge(orders_id_paid::routes())
        .merge(review::routes(Arc::new(heard.clone())))
}

#[tokio::test]
async fn first_refusals_as_in_typescript() {
    let heard = Heard::default();
    let played = shared::refusals_as_recorded(RECORDED, |cx| all(cx, &heard)).await;
    assert!(played > 70, "{played}");
    assert!(heard.asked.lock().unwrap().is_empty());
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_as_in_typescript() {
    let heard = Heard::default();
    let routes = |cx: &Cx| all(cx, &heard);
    let played = shared::answers_as_recorded(DATABASE, RECORDED, routes, &heard.asked).await;
    assert!(played > 170, "{played}");
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn boards_as_in_typescript() {
    let kept = include_str!("../../tests/fixtures/area-ads-1-boards.jsonl");
    let full = std::env::var("ENO_AREA_ADS_BOARDS").ok();
    let full = full.map(|path| std::fs::read_to_string(path).unwrap());
    let (_guard, url, mut admin) = shared::database(DATABASE).await;
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let db = Db::open(&config).unwrap();
    let stats = AdStats::new(db.clone());
    // `T0` in `oracle/scenarios.ts`: 2026-11-25T08:00:00Z.
    let at = |ms: i64| DbTime::from_millis(1_795_593_600_000 + ms).unwrap();
    let (head, scenarios) = shared::lines(full.as_deref().unwrap_or(kept));
    shared::run_all(&mut admin, &head["seed"]).await;
    for scenario in &scenarios {
        shared::run_all(&mut admin, &head["reset"]).await;
        for step in scenario["steps"].as_array().unwrap() {
            shared::run_all(&mut admin, &step["sql"]).await;
            for event in step["events"].as_array().into_iter().flatten() {
                stats.record(AdEvent {
                    ad_id: event[0].as_str().unwrap(),
                    kind: if event[1] == "c" {
                        AdEventKind::Click
                    } else {
                        AdEventKind::Impression
                    },
                    sid: event[2].as_str(),
                    ip: "1.2.3.4",
                    givt: event[4] == true,
                    running: true,
                    now: at(event[3].as_i64().unwrap()),
                });
            }
            let who = ["s1", "s2", "no"]
                .iter()
                .position(|shop| step["dash"] == *shop);
            let person = shared::person(who.unwrap());
            let owner = |session| Owner { person, session };
            let board = dashboard_ads(&db, &stats, owner(Some(person)), at(0)).await;
            let mut got = board.map_or("throws".to_owned(), |ads| json::stringify(&ads).unwrap());
            if scenario["short"] == true || full.is_some() {
                got = format!("{} {}", js_compat::text::utf16_len(&got), &sha(&got)[..12]);
            }
            assert_eq!(step["out"], got, "{}", scenario["name"]);
            // Somebody else's session, one that is over, and none.
            for session in [Some(shared::person(2)), Some(Uuid::nil()), None] {
                if session != Some(person) {
                    let none = dashboard_ads(&db, &stats, owner(session), at(0)).await;
                    assert_eq!(none.unwrap(), []);
                }
            }
        }
    }
    shared::run_all(&mut admin, &head["reset"]).await;
}

#[tokio::test]
async fn only_the_exported_methods() {
    let scenario = json!({ "env": { "NEXT_PUBLIC_ENO_EDITION": "marketplace" } });
    let cx = shared::cx(shared::NOWHERE, scenario["env"].as_object().unwrap());
    let routes = all(&cx, &Heard::default());
    for (path, allowed) in [
        ("mine", "GET, HEAD, OPTIONS"),
        ("options", "GET, HEAD, OPTIONS"),
        ("orders", "OPTIONS, POST"),
        ("orders/a1", "GET, HEAD, OPTIONS"),
        // The word stands where an id would: `/api/ads/[id]/event` has no GET.
        ("orders/event", "GET, HEAD, OPTIONS"),
        ("orders/a1/cancel", "OPTIONS, POST"),
        ("orders/a1/paid", "OPTIONS, POST"),
        ("review", "OPTIONS, POST"),
    ] {
        for method in [
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
            Method::OPTIONS,
        ] {
            let request = Request::builder().uri(format!("/api/ads/{path}"));
            let request = request.method(method.clone());
            let request = request.body(axum::body::Body::empty()).unwrap();
            let (status, head, body) = shared::ask(&routes, &cx, request).await;
            if method == Method::OPTIONS {
                assert_eq!((status, body.as_str()), (204, ""), "{path}");
                assert_eq!(head[header::ALLOW], allowed, "{path}");
            } else if allowed.split(", ").any(|name| name == method.as_str()) {
                // No sign-in service: nobody is signed in.
                let refused = r#"{"error":"auth_required"}"#;
                assert_eq!((status, body.as_str()), (401, refused), "{method} {path}");
            } else {
                assert_eq!((status, body.as_str()), (405, ""), "{method} {path}");
            }
        }
    }
}

/// Two judges are paid: what they say is stored also for a visitor who has gone.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_review_goes_on_without_its_visitor() {
    let (_guard, url, mut admin) = shared::database(DATABASE).await;
    let (head, scenarios) = shared::lines(RECORDED);
    let of = |scenario: &&Value| scenario["name"] == "the limit of a review";
    let scenario = scenarios.iter().find(of).unwrap();
    shared::run_all(&mut admin, &head["seed"]).await;
    shared::run_all(&mut admin, &head["reset"]).await;
    let mut env = shared::settings(&head, scenario);
    shared::sign_in(&mut env, &shared::auth_server());
    let cx = shared::cx(&url, &env);
    let thinks = Arc::new(Semaphore::new(0));
    let heard = Heard {
        thinks: Some(thinks.clone()),
        ..Heard::default()
    };
    let service = any_service(all(&cx, &heard).with_state(cx.clone()));
    let request = shared::request(&scenario["steps"][0], "").unwrap();
    let mut answer = Box::pin(Handler::call(service, request, ()));
    while heard.asked.lock().unwrap().is_empty() {
        let waits = timeout(Duration::from_millis(5), &mut answer).await;
        assert!(waits.is_err(), "answered before the review");
    }
    drop(answer);
    thinks.add_permits(1);
    assert!(cx.db.shutdown(Duration::from_secs(10)).await);
    assert_eq!(*heard.done.lock().unwrap(), 1);
    shared::run_all(&mut admin, &head["reset"]).await;
}

/// Next refreshes a session that has ended; its cookies go on the answer, whatever that is (here the 500 of a database that is away).
#[tokio::test]
async fn cookies_of_a_refreshed_session_go_on_the_answer() {
    let session = |left: i64| {
        let ends = DbTime::now().millis() / 1000 + left;
        let token = shared::token("00000000-0000-4000-8000-000000000001");
        let session = json!({ "access_token": token, "refresh_token": "r", "expires_at": ends });
        format!("sb-127-auth-token={session}")
    };
    let set = format!("{}; Path=/; Secure", session(3600));
    let fresh = set.clone();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let next = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let _ = stream.read(&mut [0; 65536]);
            // Next names the person by the one, the auth server by the other.
            let body = r#"{"userId":"00000000-0000-4000-8000-000000000001","id":"00000000-0000-4000-8000-000000000001"}"#;
            let answer = format!(
                "HTTP/1.1 200 X\r\nContent-Type: application/json\r\nConnection: close\r\nSet-Cookie: {fresh}\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(answer.as_bytes());
        }
    });
    let mut env = serde_json::Map::new();
    env.insert("NEXT_PUBLIC_ENO_EDITION".to_owned(), "marketplace".into());
    shared::sign_in(&mut env, &next);
    let mut cx = shared::cx(shared::NOWHERE, &env);
    cx.bridge = Bridge::new(&next, &"s".repeat(64)).unwrap();
    let routes = all(&cx, &Heard::default());
    let ask = |cookie: String| {
        let request = Request::builder().uri("/api/ads/mine");
        let request = request.header(header::COOKIE, cookie);
        request.body(Body::empty()).unwrap()
    };
    let (status, head, _) = shared::ask(&routes, &cx, ask(session(-5))).await;
    assert_eq!(
        (status, &head[header::SET_COOKIE]),
        (500, &set.parse().unwrap())
    );
    let (_, head, _) = shared::ask(&routes, &cx, ask(session(3600))).await;
    assert!(!head.contains_key(header::SET_COOKIE));
}

/// The route of the events with the set of ads and the counters of the service, as `oracle/live.ts` recorded it.
/// `ENO_AREA_ADS_DB` as above. It needs the bodies of `serve.rs` (shared:lib/ads#4).
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn events_of_the_ads_that_run() {
    let live = include_str!("../../tests/fixtures/area-ads-1-live.json");
    let live = json::parse(live).unwrap();
    let (_guard, url, mut admin) = shared::database(DATABASE).await;
    let (head, _) = shared::lines(RECORDED);
    for sql in [&head["seed"], &head["reset"], &live["sql"]] {
        shared::run_all(&mut admin, sql).await;
    }
    let cx = shared::cx(&url, head["env"].as_object().unwrap());
    let stats = Arc::new(AdStats::new(cx.db.clone()));
    let routes = id_event::routes(Arc::new(AdServe::new(&cx)), stats.clone());
    let routes = routes.layer(Extension(eno_guard::ClientIp("1.2.3.4".into())));
    for event in live["events"].as_array().unwrap() {
        let [id, body, agent] = [0, 1, 2].map(|i| event[i].as_str().unwrap().to_owned());
        let request = Request::builder().uri(format!("/api/ads/{id}/event"));
        let request = request.method(Method::POST);
        let request = request.header(header::USER_AGENT, agent);
        let request = request.body(Body::from(body)).unwrap();
        assert_eq!(shared::ask(&routes, &cx, request).await.0, 204);
    }
    let owner = Owner {
        person: shared::person(0),
        session: Some(shared::person(0)),
    };
    let board = dashboard_ads(&cx.db, &stats, owner, DbTime::now()).await;
    let board = json::parse(&json::stringify(&board.unwrap()).unwrap()).unwrap();
    let figures = board.as_array().unwrap().iter().map(|ad| {
        let all = &ad["totals"];
        json!([
            ad["ad_id"],
            all["impressions"],
            all["clicks"],
            all["invalid"],
            all["reach"]
        ])
    });
    let figures: Vec<Value> = figures.collect();
    assert_eq!(
        json::stringify(&figures).unwrap(),
        json::stringify(&live["figures"]).unwrap()
    );
    assert!(cx.db.shutdown(Duration::from_secs(10)).await);
    shared::run_all(&mut admin, &head["reset"]).await;
}
