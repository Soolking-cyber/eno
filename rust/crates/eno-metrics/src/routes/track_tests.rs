//! The three beacons against what `oracle/route.ts` recorded from the three TypeScript routes over the same rows.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{body::Body, http::Method};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::Fetch;
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};
use tower::ServiceExt;

use super::*;
use crate::routes::{track_rental_journey, track_view};

const RECORDED: &str = include_str!("../../tests/fixtures/area-track-1-routes.jsonl");

/// The stand-in for `lib/admin.ts`, as the oracle mocks it: headers say who is asking.
#[derive(Clone)]
struct Headers {
    cookie: Option<&'static str>,
}

impl Headers {
    fn told<T>(&self, value: T) -> Told<T> {
        let cookies = self.cookie.map(HeaderValue::from_static);
        Told {
            value,
            cookies: cookies.into_iter().collect(),
        }
    }
}

impl Who for Headers {
    async fn profile_id(&self, _: &Cx, headers: &HeaderMap) -> Told<Option<Uuid>> {
        let id = headers.get("x-test-me").and_then(|v| v.to_str().ok());
        self.told(id.and_then(|id| id.parse().ok()))
    }

    async fn admin_by_claims(&self, _: &Cx, headers: &HeaderMap) -> Told<bool> {
        self.told(headers.get("x-test-staff").is_some_and(|v| v == "1"))
    }
}

const NOBODY: Headers = Headers { cookie: None };

fn bot(headers: &HeaderMap) -> bool {
    headers.get("x-test-bot").is_some_and(|v| v == "1")
}

static SENT: Mutex<Vec<Value>> = Mutex::new(Vec::new());

/// The shape TypeScript hands to `sendMetaCapiEvent`.
fn keep(_: Cx, seen: track_view::Sighting) -> std::pin::Pin<Box<dyn Future<Output = ()> + Send>> {
    let (name, event_id, source_url, user, custom) = seen.arguments();
    let user = user.unwrap().clone();
    let mut data = json!({ "adConsent": user.ad_consent });
    for (field, value) in [
        ("clientIp", user.client_ip),
        ("userAgent", user.user_agent),
        ("fbp", user.fbp),
        ("fbc", user.fbc),
    ] {
        if let Some(value) = value {
            data[field] = value.into();
        }
    }
    let mut event = json!({ "eventId": event_id, "userData": data, "customData": custom });
    if let Some(url) = source_url {
        event["eventSourceUrl"] = url.into();
    }
    let text = js_compat::json::stringify(&json!([name, event])).unwrap();
    SENT.lock()
        .unwrap()
        .push(js_compat::json::parse(&text).unwrap());
    Box::pin(async {})
}

fn cx(database: &str, values: &BTreeMap<String, String>) -> Cx {
    Cx {
        db: Db::open(&DbConfig::new(database).unwrap().role_check(RoleCheck::Off)).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(values.clone())),
    }
}

fn settings(values: &[(&str, &str)]) -> BTreeMap<String, String> {
    values
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

async fn call(
    router: Router<Cx>,
    cx: &Cx,
    path: &str,
    headers: &[(&str, &str)],
    body: impl Into<Body>,
) -> Response {
    let mut request = Request::builder().method(Method::POST).uri(path);
    let mut ip = "anon".to_owned();
    for (name, value) in headers {
        request = request.header(*name, *value);
        if *name == "x-real-ip" {
            ip = (*value).to_owned();
        }
    }
    router
        .layer(Extension(ClientIp(ip.into())))
        .with_state(cx.clone())
        .oneshot(request.body(body.into()).unwrap())
        .await
        .unwrap()
}

/// With Meta not configured a view costs nothing; with the flags off the two other beacons look at nothing. The database is nowhere.
#[tokio::test]
async fn what_is_switched_off_asks_nothing() {
    let nowhere = "postgresql://postgres@127.0.0.1:9/none";
    let off = cx(nowhere, &settings(&[("OUTCOME_SESSIONS", "1")]));
    for body in ["null", "{", r#"{"id":"a","eventId":"e"}"#] {
        let got = call(track_view::router(keep), &off, "/api/track/view", &[], body).await;
        assert_eq!(got.status(), StatusCode::NO_CONTENT);
        assert!(!got.headers().contains_key(header::SET_COOKIE));
    }
    let journey = track_rental_journey::router(NOBODY, bot);
    let got = call(journey, &off, "/api/track/rental-journey", &[], "{}").await;
    assert_eq!(got.status(), StatusCode::NO_CONTENT);
    let off = cx(nowhere, &BTreeMap::new());
    let outcome = super::router(NOBODY, bot);
    let got = call(
        outcome,
        &off,
        "/api/track/outcome",
        &[],
        r#"{"op":"landing"}"#,
    )
    .await;
    assert_eq!(got.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn a_view_without_both_fields_stops_before_the_limiter_and_null_is_a_500() {
    let on = settings(&[("META_PIXEL_ID", "1"), ("META_CAPI_TOKEN", "t")]);
    let on = cx("postgresql://postgres@127.0.0.1:9/none", &on);
    let deep = format!("{}{}", "[".repeat(200), "]".repeat(200));
    for (body, status) in [
        ("null", 500),
        ("7", 204),
        (r#"{"id":"a"}"#, 204),
        (deep.as_str(), 400),
    ] {
        let router = track_view::router(keep);
        let got = call(router, &on, "/api/track/view", &[], body.to_owned()).await;
        assert_eq!(got.status().as_u16(), status, "{body}");
    }
}

async fn dump(sql: &mut PgConnection) -> BTreeMap<&'static str, Vec<String>> {
    let mut all = BTreeMap::new();
    for (name, query) in [
        (
            "s",
            r#"SELECT concat_ws('|', id, channel, family, lang, market) FROM outcome_session ORDER BY id COLLATE "C""#,
        ),
        (
            "a",
            "SELECT concat_ws('|', session_id, kind, listing_id, coalesce(conversation_id, '-'), coalesce(seller_id, '-')) FROM outcome_action",
        ),
        (
            "j",
            "SELECT concat_ws('|', session_id, kind, district, band) FROM rental_journey_event",
        ),
        (
            "l",
            "SELECT concat_ws('|', name, key, sum(count)) FROM rl_window GROUP BY name, key",
        ),
    ] {
        let rows = sqlx::query(query).fetch_all(&mut *sql).await.unwrap();
        let mut rows: Vec<String> = rows.iter().map(|row| row.get(0)).collect();
        rows.sort();
        all.insert(name, rows);
    }
    all
}

fn throwaway() -> String {
    let url = std::env::var("TRACK_DB").unwrap();
    assert!(url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"));
    url
}

async fn seed(sql: &mut PgConnection) {
    let head: Value = serde_json::from_str(RECORDED.lines().next().unwrap()).unwrap();
    for statement in head["seed"].as_array().unwrap() {
        let statement = statement.as_str().unwrap().to_owned();
        sqlx::raw_sql(AssertSqlSafe(statement))
            .execute(&mut *sql)
            .await
            .unwrap();
    }
}

/// `$FILL{ *65536}` is that many of the character.
fn filled(text: &str) -> String {
    let mut out = text.to_owned();
    while let Some(at) = out.find("$FILL{") {
        let end = at + out[at..].find('}').unwrap();
        let (one, count) = out[at + 6..end].split_once('*').unwrap();
        let run = one.repeat(count.parse().unwrap());
        out.replace_range(at..=end, &run);
    }
    out
}

async fn replay(url: &str) {
    let mut sql = PgConnection::connect(url).await.unwrap();
    seed(&mut sql).await;
    let now = now_ms() / 1000;
    let consent = |bits| format!("eno-consent-v2=v2.{bits}.{now}.abcdefghijklmnop");
    let mut values = settings(&[("META_PIXEL_ID", "123"), ("META_CAPI_TOKEN", "tok")]);
    let mut app = cx(url, &values);
    let mut rows: BTreeMap<&str, Vec<String>> = dump(&mut sql).await;
    // The seeded sessions are there before the first request.
    rows.values_mut().for_each(Vec::clear);
    let mut steps = 0;
    for line in RECORDED.lines().skip(1) {
        // Half an emoji, which TypeScript's cut leaves in an event id, is U+FFFD on both sides.
        let step = js_compat::json::parse(line).unwrap();
        if let Some(env) = step["env"].as_array() {
            let (name, value) = (env[0].as_str().unwrap(), env[1].as_str().unwrap());
            values.insert(name.to_owned(), value.to_owned());
            app.config = Arc::new(Config::new(values.clone()));
            continue;
        }
        let headers: Vec<(String, String)> = step["h"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(name, value)| {
                let value = value.as_str().unwrap();
                let value = value
                    .replace("$YES", &consent("111"))
                    .replace("$NO", &consent("100"));
                (name.clone(), value)
            })
            .collect();
        let headers: Vec<(&str, &str)> = headers
            .iter()
            .map(|(n, v)| (n.as_str(), v.as_str()))
            .collect();
        let body = filled(step["b"].as_str().unwrap());
        let route = step["r"].as_str().unwrap();
        let path = format!("/api/track/{route}");
        let mut status = 0;
        for _ in 0..step["many"].as_u64().unwrap_or(1) {
            let router = match route {
                "outcome" => super::router(NOBODY, bot),
                "rental-journey" => track_rental_journey::router(NOBODY, bot),
                _ => track_view::router(keep),
            };
            SENT.lock().unwrap().clear();
            let got = call(router, &app, &path, &headers, body.clone()).await;
            status = got.status().as_u16();
        }
        assert_eq!(json!(status), step["st"], "{line}");
        let expected = step["sent"].as_array().unwrap();
        if route == "view" {
            // The send runs after the answer.
            for _ in 0..200 {
                if !expected.is_empty() && !SENT.lock().unwrap().is_empty() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(if expected.is_empty() {
                    1
                } else {
                    10
                }))
                .await;
                if expected.is_empty() {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    break;
                }
            }
        }
        assert_eq!(&*SENT.lock().unwrap(), expected, "{line}");
        SENT.lock().unwrap().clear();
        for (name, change) in step["rows"].as_object().unwrap() {
            let held = rows.get_mut(name.as_str()).unwrap();
            let gone = change[0].as_array().unwrap();
            held.retain(|row| !gone.iter().any(|one| one == row));
            let came = change[1].as_array().unwrap();
            held.extend(came.iter().map(|one| one.as_str().unwrap().to_owned()));
            held.sort();
        }
        assert_eq!(dump(&mut sql).await, rows, "{line}");
        steps += 1;
    }
    assert!(steps > 130, "{steps}");
}

/// Both ends of the two windows, to the millisecond, as TypeScript cuts the microseconds off.
async fn windows(url: &str) {
    let mut sql = PgConnection::connect(url).await.unwrap();
    seed(&mut sql).await;
    let db = cx(url, &BTreeMap::new()).db;
    sqlx::query(
        "INSERT INTO outcome_session (id, started_at, channel, family, lang, market) VALUES ('fixed-session-0000', '2026-01-01 00:00:00.000999+00', 'unknown', 'home', 'en', 'national')",
    )
    .execute(&mut sql)
    .await
    .unwrap();
    let start = 1_767_225_600_000;
    let gate = Gate {
        consent: true,
        bot: false,
        staff: false,
    };
    use crate::outcome_capture::BeaconStatus::{Recorded, Skipped};
    let action =
        json!({ "op": "action", "sid": "fixed-session-0000", "kind": "listing", "listingId": "x" });
    let event = |kind: &str| json!({ "sid": "fixed-session-0000", "kind": kind });
    let day = 86_400_000;
    for (after, expected) in [
        (-1, Skipped),
        (0, Recorded),
        (day, Recorded),
        (day + 1, Skipped),
    ] {
        let owns = |_, _| async {
            Ok(Some(Owned {
                seller_id: Some("s".into()),
                conversation_id: None,
            }))
        };
        let got = handle_beacon(&db, &action, gate, owns, start + after, None)
            .await
            .unwrap();
        assert_eq!(got, expected, "{after}");
    }
    for (after, kind, expected) in [
        (-1, "empty_result", Skipped),
        (0, "empty_result", Recorded),
        (7 * day, "alternative_opened", Recorded),
        (7 * day + 1, "requirement_saved", Skipped),
    ] {
        let got = eno_listings::rental_journey_capture::handle_journey_beacon(
            &db,
            &event(kind),
            gate,
            start + after,
        )
        .await
        .unwrap();
        assert_eq!(got, expected, "{after}");
    }
}

/// The cookies of the identity go out with the 204; a missing table and a broken limiter change nothing in the answer.
async fn failures(url: &str) {
    let mut sql = PgConnection::connect(url).await.unwrap();
    seed(&mut sql).await;
    let app = cx(
        url,
        &settings(&[("OUTCOME_SESSIONS", "1"), ("RENTAL_JOURNEY_EVENTS", "1")]),
    );
    let who = Headers {
        cookie: Some("a=1"),
    };
    let revoke = r#"{"op":"revoke","sid":"aged-23h-session-0000"}"#;
    let router = super::router(who.clone(), bot);
    let got = call(router, &app, "/api/track/outcome", &[], revoke).await;
    assert_eq!(got.headers()[header::SET_COOKIE], "a=1");
    let router = track_rental_journey::router(who, bot);
    let got = call(router, &app, "/api/track/rental-journey", &[], "{}").await;
    assert_eq!(got.headers()[header::SET_COOKIE], "a=1");
    for rename in [
        "ALTER TABLE rl_window RENAME TO rl_window_away",
        "ALTER TABLE outcome_session RENAME TO outcome_session_away",
    ] {
        sqlx::query(rename).execute(&mut sql).await.unwrap();
        let router = super::router(NOBODY, bot);
        let got = call(router, &app, "/api/track/outcome", &[], revoke).await;
        assert_eq!(got.status(), StatusCode::NO_CONTENT, "{rename}");
    }
    for restore in [
        "ALTER TABLE rl_window_away RENAME TO rl_window",
        "ALTER TABLE outcome_session_away RENAME TO outcome_session",
    ] {
        sqlx::query(restore).execute(&mut sql).await.unwrap();
    }
}

/// One test, so that the three share their rows in turn.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_answers_and_the_rows_are_the_ones_of_typescript() {
    let url = throwaway();
    replay(&url).await;
    windows(&url).await;
    failures(&url).await;
}
