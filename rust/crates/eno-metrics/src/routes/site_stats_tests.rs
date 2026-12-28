#![allow(clippy::unwrap_used)]

use std::{
    collections::HashMap,
    sync::{Arc, LazyLock},
};

use axum::{
    body::{Body, to_bytes},
    http::{HeaderValue, Method, Request, StatusCode},
};
use eno_base::edition::EditionConfig;
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_fetch::Fetch;
use serde::Deserialize;
use tower::ServiceExt;

use super::*;
use crate::site_stats::tests::{database, open, run};

const FIXTURE: &str = include_str!("../../tests/fixtures/area-site-stats-1-route.jsonl");

#[derive(Deserialize)]
struct Ua {
    u: String,
    #[serde(rename = "botRequest")]
    bot_request: bool,
}

#[derive(Deserialize)]
struct Head {
    /// The content type of every answer.
    ct: String,
    ua: Vec<Ua>,
    host: HashMap<String, bool>,
}

#[derive(Deserialize)]
struct Record {
    count: bool,
    ua: usize,
}

#[derive(Deserialize)]
struct Case {
    h: Option<String>,
    o: Option<String>,
    u: Option<usize>,
    x: Option<String>,
    #[serde(default)]
    lim: bool,
    body: String,
    hb: Option<String>,
    lc: u32,
    rec: Option<Record>,
}

fn head_of(fixture: &str) -> Head {
    serde_json::from_str(fixture.lines().next().unwrap()).unwrap()
}

static HEAD: LazyLock<Head> = LazyLock::new(|| head_of(FIXTURE));

/// TypeScript's own answers about hosts and crawlers.
const TEST: Gate = Gate {
    bot_request: |headers| {
        let ua = read_header(headers, "user-agent").unwrap_or_default();
        !headers.contains_key("user-agent")
            || HEAD.ua.iter().find(|one| one.u == ua).unwrap().bot_request
    },
    production_host: |host| HEAD.host[host],
    shared: SHARED,
};

fn headers(lines: &[(&'static str, &str)]) -> HeaderMap {
    let mut headers = HeaderMap::new();
    for (name, value) in lines {
        // The fixture has a character for each byte of a header.
        let bytes: Vec<u8> = value.chars().map(|c| u8::try_from(c).unwrap()).collect();
        headers.append(*name, HeaderValue::from_bytes(&bytes).unwrap());
    }
    headers
}

fn of_case(case: &Case) -> HeaderMap {
    let ua = case.u.map(|i| HEAD.ua[i].u.as_str());
    let lines: Vec<(&'static str, &str)> = [
        ("host", case.h.as_deref()),
        ("origin", case.o.as_deref()),
        ("user-agent", ua),
        ("x-eno-count", case.x.as_deref()),
    ]
    .into_iter()
    .filter_map(|(name, value)| Some((name, value?)))
    .collect();
    headers(&lines)
}

/// Which requests reach the limiter and the record, and whether they count, as TypeScript decides it.
#[test]
fn what_is_refused_and_counted_is_what_typescript_does() {
    let zeros = r#"{"visits":0,"now":0,"members":0,"sellers":0}"#;
    let (mut cases, mut wrong) = (0, Vec::new());
    for line in FIXTURE.lines().skip(1) {
        let case: Case = serde_json::from_str(line).unwrap();
        cases += 1;
        let headers = of_case(&case);
        let admitted = origin_allowed(&headers) && !(TEST.bot_request)(&headers);
        let record = (admitted && !case.lim).then(|| {
            let ua = read_header(&headers, "user-agent").unwrap_or_default();
            (counted(TEST, &headers), ua)
        });
        let expected = case.rec.map(|r| (r.count, HEAD.ua[r.ua].u.clone()));
        let shape = if expected.is_some() {
            case.hb.as_deref() == Some("45000") && case.body != zeros
        } else {
            case.hb.is_none() && case.body == zeros
        };
        if u32::from(admitted) != case.lc || record != expected || !shape {
            wrong.push(format!("{line} => {admitted} {record:?}"));
        }
    }
    assert!(cases > 400, "{cases}");
    assert!(
        wrong.is_empty(),
        "{} wrong: {:#?}",
        wrong.len(),
        &wrong[..wrong.len().min(20)]
    );
}

/// As `oracle/repeated.ts` has it: Bun's `node:http` and Next's conversion of its headers.
#[test]
fn of_a_repeated_header() {
    let twice = headers(&[("x-eno-count", "0"), ("x-eno-count", "0")]);
    assert_eq!(read_header(&twice, "x-eno-count").unwrap(), "0, 0");
    let hosts = headers(&[("host", "eno.vn"), ("host", "b")]);
    assert_eq!(read_header(&hosts, "host").unwrap(), "eno.vn");
    let agents = headers(&[("user-agent", "a"), ("user-agent", "b")]);
    assert_eq!(read_header(&agents, "user-agent").unwrap(), "a");
    let origins = headers(&[
        ("host", "eno.vn"),
        ("origin", "https://eno.vn"),
        ("origin", "https://eno.vn"),
    ]);
    assert!(!origin_allowed(&origins));
}

async fn answer(response: Response) -> (StatusCode, Vec<(String, String)>, String) {
    let status = response.status();
    let mut headers: Vec<(String, String)> = response
        .headers()
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_str().unwrap().to_owned()))
        .collect();
    headers.sort();
    let body = to_bytes(response.into_body(), 1000).await.unwrap();
    (status, headers, String::from_utf8(body.to_vec()).unwrap())
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

/// The router as the server has it. No database listens: what is asked here must not need one.
#[test]
fn over_http_without_a_database() {
    run(async {
        let db = open("postgresql://nobody@127.0.0.1:9/none");
        let edition = EditionConfig::from_env(|key| {
            (key == "NEXT_PUBLIC_ENO_EDITION").then(|| "marketplace".to_owned())
        });
        let scope = EditionScope::new(db.clone(), &edition.unwrap());
        let cx = Cx {
            db,
            fetch: Fetch::public().unwrap(),
            bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
            storage: None,
            config: Arc::new(Config::new([])),
        };
        let router = routes(scope).with_state(cx);
        let ask = async |method: Method| {
            let request = Request::builder()
                .method(method)
                .uri("/api/site-stats")
                .header("host", "eno.vn")
                .header("origin", "https://evil.example")
                .extension(ClientIp("203.0.113.1".into()))
                .body(Body::empty())
                .unwrap();
            answer(router.clone().oneshot(request).await.unwrap()).await
        };
        // A foreign origin: zeros, with the type NextResponse gives.
        let sent = pairs(&[
            ("cache-control", "no-store"),
            ("content-length", "44"),
            ("content-type", &HEAD.ct),
        ]);
        let zeros = r#"{"visits":0,"now":0,"members":0,"sellers":0}"#.to_owned();
        assert_eq!(ask(Method::POST).await, (StatusCode::OK, sent, zeros));
        let (status, sent, body) = ask(Method::OPTIONS).await;
        assert_eq!((status, body.as_str()), (StatusCode::NO_CONTENT, ""));
        assert!(
            sent.contains(&("allow".to_owned(), "OPTIONS, POST".to_owned())),
            "{sent:?}"
        );
        for method in [Method::GET, Method::HEAD, Method::PUT, Method::DELETE] {
            let (status, _, body) = ask(method).await;
            assert_eq!(
                (status, body.as_str()),
                (StatusCode::METHOD_NOT_ALLOWED, "")
            );
        }
    });
}

/// Run by the database test of the library, which has emptied and filled the tables before.
pub(crate) fn the_route_on_a_database() {
    const GATE: Gate = Gate {
        bot_request: |headers| !headers.contains_key("user-agent"),
        production_host: |host| host == "eno.vn",
        shared: Shared {
            bot: |_| false,
            coarse: |_| "other|other".to_owned(),
            log: |_, _| {},
        },
    };
    let url = database();
    run(async {
        let db = open(&url);
        let env = |key: &str| match key {
            "NEXT_PUBLIC_ENO_EDITION" => Some("marketplace".to_owned()),
            "HIDDEN_DESK_OWNER_EMAILS" => Some("visa@desk.test".to_owned()),
            _ => None,
        };
        let scope = EditionScope::new(db.clone(), &EditionConfig::from_env(env).unwrap());
        let mut sql = <sqlx::PgConnection as sqlx::Connection>::connect(&url)
            .await
            .unwrap();
        let spent = "SELECT coalesce(string_agg(name || ' ' || key || ' ' || count, ','), '') FROM rl_window";
        let visits = "SELECT count(*)::text FROM site_visit_day";
        for statement in [
            "DELETE FROM rl_window",
            "DELETE FROM site_visit_day",
            "DELETE FROM kv_store",
        ] {
            sqlx::query(statement).execute(&mut sql).await.unwrap();
        }
        let person = headers(&[("host", "eno.vn"), ("user-agent", "x")]);
        let ask = async |ip: &str, sent: &HeaderMap| {
            answer(serve(GATE, &db, scope.clone(), ip, sent).await).await
        };
        let plain_headers = pairs(&[("cache-control", "no-store"), ("content-type", &HEAD.ct)]);
        let zeros = r#"{"visits":0,"now":0,"members":0,"sellers":0}"#.to_owned();
        let nothing = (StatusCode::OK, plain_headers.clone(), zeros.clone());

        // A crawler and a foreign origin write nothing.
        assert_eq!(
            ask("203.0.113.1", &headers(&[("host", "eno.vn")])).await,
            nothing
        );
        let foreign = headers(&[("host", "eno.vn"), ("origin", "null"), ("user-agent", "x")]);
        assert_eq!(ask("203.0.113.1", &foreign).await, nothing);
        let one: String = sqlx::query_scalar(spent).fetch_one(&mut sql).await.unwrap();
        assert_eq!(one, "");

        let (status, sent, body) = ask("203.0.113.1", &person).await;
        let mut with_beat = plain_headers.clone();
        with_beat.push(("x-heartbeat-ms".to_owned(), "45000".to_owned()));
        assert_eq!((status, sent), (StatusCode::OK, with_beat.clone()));
        assert!(body.starts_with(r#"{"visits":"#) && body != zeros, "{body}");
        let one: String = sqlx::query_scalar(spent).fetch_one(&mut sql).await.unwrap();
        assert_eq!(one, "site-stats 203.0.113.1 1");

        // 600 a minute; the next one is four zeros without the heartbeat.
        sqlx::query("UPDATE rl_window SET count = 600")
            .execute(&mut sql)
            .await
            .unwrap();
        let (_, _, body) = ask("203.0.113.1", &person).await;
        // The minute may have turned between the two statements.
        let turned: i64 = sqlx::query_scalar("SELECT count(*) FROM rl_window")
            .fetch_one(&mut sql)
            .await
            .unwrap();
        assert!(body == zeros || turned > 1, "{body}");

        // The caller leaves while the work is under way.
        let before: String = sqlx::query_scalar(visits)
            .fetch_one(&mut sql)
            .await
            .unwrap();
        {
            let mut gone = std::pin::pin!(serve(GATE, &db, scope.clone(), "203.0.113.2", &person));
            std::future::poll_fn(|cx| {
                let _ = gone.as_mut().poll(cx);
                std::task::Poll::Ready(())
            })
            .await;
        }
        let mut after = before.clone();
        for _ in 0..200 {
            after = sqlx::query_scalar(visits)
                .fetch_one(&mut sql)
                .await
                .unwrap();
            if after != before {
                break;
            }
            tokio::task::yield_now().await;
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_ne!(after, before);

        // A broken database: the limiter passes, the numbers fail, the heartbeat stays.
        sqlx::query("ALTER FUNCTION site_touch(text, bytea, interval) RENAME TO site_touch_away")
            .execute(&mut sql)
            .await
            .unwrap();
        let broken = ask("203.0.113.3", &person).await;
        sqlx::query("ALTER FUNCTION site_touch_away(text, bytea, interval) RENAME TO site_touch")
            .execute(&mut sql)
            .await
            .unwrap();
        assert_eq!(broken, (StatusCode::OK, with_beat, zeros));
    });
}
