//! The routes against what the TypeScript handlers answered to the same requests, outside answers and rows
//! (`rust/contract/geo-cases.json`, from `scripts/contract/lib/geo-cases.ts`): status, headers, body, calls made and row stored.
//! `ENO_GEO_CASES=<file>` takes another, larger file.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use axum::{
    Extension,
    body::{Body, to_bytes},
    http::Request,
    response::Response,
};
use eno_geo::{
    Backend, Geo, GoogleKey, Services, Stored, Unavailable, counted_routes, open_routes,
};
use eno_guard::{ClientIp, Limit, RateLimiter, Verdict};
use serde::Deserialize;
use serde_json::Value;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    task::{AbortHandle, JoinSet},
};
use tower::ServiceExt;

#[derive(Clone, Deserialize)]
struct Upstream {
    status: u16,
    body: String,
}

#[derive(Clone, Deserialize)]
struct Row {
    key: String,
    geojson: Value,
    found: bool,
}

type Saved = (String, Option<String>, bool);

#[derive(Clone, Debug, Deserialize, PartialEq)]
struct Answer {
    status: u16,
    headers: BTreeMap<String, String>,
    body: String,
}

#[derive(Clone, Deserialize)]
struct Case {
    path: String,
    upstream: Vec<Upstream>,
    rows: Option<Vec<Row>>,
    answer: Answer,
    calls: Vec<String>,
    saved: Option<Saved>,
}

/// The table of one case. Every limit has room.
#[derive(Clone)]
struct Table {
    rows: Option<Vec<Row>>,
    saved: Arc<Mutex<Option<Saved>>>,
}

impl RateLimiter for Table {
    async fn check(&self, _: &Limit, _: &str) -> Verdict {
        Verdict {
            allowed: true,
            reset_sec: 1,
        }
    }
}

impl Backend for Table {
    async fn outline(&self, key: &str) -> Result<Option<Stored>, Unavailable> {
        Ok(self.outlines(&[key.to_owned()]).await?.pop())
    }

    async fn outlines(&self, keys: &[String]) -> Result<Vec<Stored>, Unavailable> {
        let rows = self.rows.as_ref().ok_or(Unavailable)?;
        let asked = rows.iter().filter(|row| keys.contains(&row.key));
        let stored = asked.map(|row| Stored {
            key: row.key.clone(),
            text: Some(js_compat::json::stringify(&row.geojson).unwrap()),
            found: row.found,
        });
        Ok(stored.collect())
    }

    async fn keep(&self, key: &str, outline: Option<String>) -> Result<(), Unavailable> {
        let found = outline.is_some();
        *self.saved.lock().unwrap() = Some((key.to_owned(), outline, found));
        Ok(())
    }

    async fn to_end(&self, work: impl Future<Output = Response> + Send + 'static) -> Response {
        work.await
    }
}

/// Gives the recorded answers one after the other and writes down what it was asked, by the services' real names.
async fn services(answers: Vec<Upstream>) -> (String, Arc<Mutex<Vec<String>>>, AbortHandle) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = calls.clone();
    let server = tokio::spawn(async move {
        let mut answers = answers.into_iter();
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut head = Vec::new();
            while !head.ends_with(b"\r\n\r\n") {
                head.push(stream.read_u8().await.unwrap());
            }
            let head = String::from_utf8(head).unwrap();
            let target = head.split(' ').nth(1).unwrap();
            let (service, rest) = target[1..].split_once('/').unwrap();
            let host = match service {
                "fx" => "open.er-api.com",
                "nominatim" => "nominatim.openstreetmap.org",
                "google" => "maps.googleapis.com",
                "photon" => "eno-photon:2322",
                other => panic!("{other}"),
            };
            seen.lock().unwrap().push(format!("{host}/{rest}"));
            // One call more than there are answers gets none.
            let Some(Upstream { status, body }) = answers.next() else {
                continue;
            };
            let body = if status == 204 { "" } else { &body };
            let length = body.len();
            let answer = format!(
                "HTTP/1.1 {status} X\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}"
            );
            stream.write_all(answer.as_bytes()).await.unwrap();
        }
    });
    (base, calls, server.abort_handle())
}

async fn settled(case: Case) -> (Case, Vec<String>) {
    let found = differences(case.clone()).await;
    (case, found)
}

/// A deliberate difference: a browser keeps an answer for a minute, and the edge is told the TypeScript route's own value.
fn short_in_browsers(value: &str) -> String {
    let value = value.split(", stale-while-revalidate=").next().unwrap();
    value
        .replace("max-age=3600, s-maxage", "max-age=60, s-maxage")
        .replace("max-age=600, s-maxage", "max-age=60, s-maxage")
}

async fn differences(mut case: Case) -> Vec<String> {
    if let Some(value) = case.answer.headers.get("cache-control").cloned() {
        let short = short_in_browsers(&value);
        if short != value {
            let headers = &mut case.answer.headers;
            headers.insert("cache-control".into(), short);
            headers.insert("cloudflare-cdn-cache-control".into(), value);
        }
    }
    // Another one: where a text is cut in the middle of an emoji, JavaScript sends the half that is left, Rust sends U+FFFD.
    // A browser shows the same sign for both.
    case.answer.body = case.answer.body.replace("\\ud83c", "\u{fffd}");
    let (base, calls, server) = services(case.upstream.clone()).await;
    let geo = Geo::new(Services::fake(&base).unwrap()).unwrap();
    let table = Table {
        rows: case.rows.clone(),
        saved: Arc::default(),
    };
    let key = GoogleKey::new("contract-google-key".to_owned());
    let app = open_routes(&geo)
        .unwrap()
        .merge(counted_routes(&geo, &table, key))
        .layer(Extension(ClientIp("203.0.113.1".into())));
    let request = Request::get(&case.path).body(Body::empty()).unwrap();
    let response = app.oneshot(request).await.unwrap();
    let status = response.status().as_u16();
    // The length is the transport's.
    let headers = response.headers().iter();
    let headers = headers.filter(|(name, _)| *name != "content-length");
    let headers = headers.map(|(k, v)| (k.to_string(), v.to_str().unwrap().to_owned()));
    let headers = headers.collect();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let got = Answer {
        status,
        headers,
        body: String::from_utf8(body.to_vec()).unwrap(),
    };
    server.abort();
    let mut out = Vec::new();
    if got != case.answer {
        out.push(format!("answer\n  ts   {:?}\n  rust {got:?}", case.answer));
    }
    let calls = calls.lock().unwrap().clone();
    if calls != case.calls {
        out.push(format!("calls\n  ts   {:?}\n  rust {calls:?}", case.calls));
    }
    let saved = table.saved.lock().unwrap().clone();
    if saved != case.saved {
        out.push(format!("saved\n  ts   {:?}\n  rust {saved:?}", case.saved));
    }
    if !out.is_empty() {
        out.insert(0, case.path);
    }
    out
}

#[tokio::test(flavor = "multi_thread")]
async fn every_recorded_case_is_answered_the_same() {
    let text = match std::env::var("ENO_GEO_CASES") {
        Ok(file) => std::fs::read_to_string(file).unwrap(),
        Err(_) => include_str!("../../../contract/geo-cases.json").to_owned(),
    };
    let cases: Vec<Case> = serde_json::from_str(&text).unwrap();
    let count = cases.len();
    assert!(count > 100, "{count}");
    // Six questions for one outline take 5.5 seconds, so those wait side by side; the others have deadlines that a busy machine would miss.
    let mut running = JoinSet::new();
    let mut wrong = Vec::new();
    for case in cases {
        let most = if case.path.starts_with("/api/geo/boundary?") {
            60
        } else {
            8
        };
        while running.len() >= most {
            wrong.push(running.join_next().await.unwrap().unwrap());
        }
        running.spawn(settled(case));
    }
    wrong.extend(running.join_all().await);
    // One that differs is asked again on its own: a busy machine misses a deadline or runs out of ports; a wrong answer stays wrong.
    let mut again = Vec::new();
    for (case, found) in wrong {
        if !found.is_empty() {
            again.push(differences(case).await);
        }
    }
    println!("{count} cases, {} asked twice", again.len());
    let mut wrong = again;
    wrong.retain(|found| !found.is_empty());
    let shown: Vec<String> = wrong.iter().take(8).map(|d| d.join("\n")).collect();
    assert!(
        wrong.is_empty(),
        "{} of {count} differ:\n{}",
        wrong.len(),
        shown.join("\n\n")
    );
}
