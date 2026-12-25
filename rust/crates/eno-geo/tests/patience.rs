//! What a visitor gets from the slow outside services, and when. The clock moves only when a test moves it.
#![allow(clippy::unwrap_used)]

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    time::Duration,
};

use axum::{
    Extension, Router,
    body::{Body, to_bytes},
    http::Request,
    response::Response,
};
use eno_geo::{Backend, Geo, GoogleKey, Services, Stored, Unavailable, counted_routes};
use eno_guard::{ClientIp, Limit, RateLimiter, Verdict};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    task::JoinHandle,
    time::{Instant, advance, sleep},
};
use tower::ServiceExt;

const SECOND: Duration = Duration::from_secs(1);

#[derive(Clone, Default)]
struct Table {
    rows: Arc<Mutex<HashMap<String, Option<String>>>>,
    counted: Arc<Mutex<Vec<&'static str>>>,
    /// Each limit takes this long to count.
    slow: Duration,
}

impl RateLimiter for Table {
    async fn check(&self, limit: &Limit, _: &str) -> Verdict {
        self.counted.lock().unwrap().push(limit.bucket);
        sleep(self.slow).await;
        Verdict {
            allowed: true,
            reset_sec: 1,
        }
    }
}

impl Backend for Table {
    async fn outline(&self, key: &str) -> Result<Option<Stored>, Unavailable> {
        let row = self.rows.lock().unwrap().get(key).cloned();
        Ok(row.map(|text| Stored {
            key: key.to_owned(),
            found: text.is_some(),
            text,
        }))
    }

    async fn outlines(&self, _: &[String]) -> Result<Vec<Stored>, Unavailable> {
        Err(Unavailable)
    }

    async fn keep(&self, key: &str, outline: Option<String>) -> Result<(), Unavailable> {
        self.rows.lock().unwrap().insert(key.to_owned(), outline);
        Ok(())
    }

    /// As the real one: a task of its own.
    async fn to_end(&self, work: impl Future<Output = Response> + Send + 'static) -> Response {
        tokio::spawn(work).await.unwrap()
    }
}

struct Town {
    app: Router,
    table: Table,
    asked: Arc<AtomicUsize>,
    /// While a blocking task runs, tokio does not move a paused clock by itself. Dropped, it ends.
    _still: mpsc::Sender<()>,
}

/// A service that finds nothing, and takes `takes` to say so.
async fn town(takes: Duration, slow: Duration) -> Town {
    let (still, end) = mpsc::channel::<()>();
    tokio::task::spawn_blocking(move || end.recv());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let asked = Arc::new(AtomicUsize::new(0));
    let count = asked.clone();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            count.fetch_add(1, Ordering::SeqCst);
            tokio::spawn(async move {
                let _ = stream.read(&mut [0; 4096]).await;
                sleep(takes).await;
                let answer = b"HTTP/1.1 200 X\r\nContent-Length: 2\r\n\r\n[]";
                let _ = stream.write_all(answer).await;
            });
        }
    });
    let table = Table {
        slow,
        ..Table::default()
    };
    let geo = Geo::new(Services::fake(&base).unwrap()).unwrap();
    let ip = ClientIp("203.0.113.7".into());
    Town {
        app: counted_routes(&geo, &table, GoogleKey::new("key".to_owned())).layer(Extension(ip)),
        table,
        asked,
        _still: still,
    }
}

struct Got {
    status: u16,
    source: String,
    body: String,
    after: Duration,
}

impl Town {
    fn visit(&self, path: &str) -> JoinHandle<Got> {
        let request = Request::get(path).body(Body::empty()).unwrap();
        let (app, start) = (self.app.clone(), Instant::now());
        tokio::spawn(async move {
            let answer = app.oneshot(request).await.unwrap();
            let after = start.elapsed();
            let source = answer.headers().get("x-boundary-source");
            Got {
                status: answer.status().as_u16(),
                source: source.map_or("", |v| v.to_str().unwrap()).to_owned(),
                body: String::from_utf8(to_bytes(answer.into_body(), 999).await.unwrap().to_vec())
                    .unwrap(),
                after,
            }
        })
    }
}

async fn pass(seconds: u32) {
    for _ in 0..seconds * 4 {
        advance(SECOND / 4).await;
        // Time for the bytes on their way.
        for _ in 0..20 {
            tokio::task::yield_now().await;
            std::thread::sleep(Duration::from_micros(200));
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_long_look_up_goes_on_alone_and_is_shared_until_its_result_is_stored() {
    const DISTRICT: &str = "/api/geo/boundary?kind=district&name=TP%20Th%E1%BB%A7%20%C4%90%E1%BB%A9c&province=H%E1%BB%93%20Ch%C3%AD%20Minh";
    let town = town(5 * SECOND, Duration::ZERO).await;
    let first = town.visit(DISTRICT);
    pass(3).await;
    let second = town.visit(DISTRICT);
    pass(12).await;
    for visitor in [first, second] {
        assert!(visitor.is_finished());
        let got = visitor.await.unwrap();
        assert!(got.after <= 12 * SECOND, "{:?}", got.after);
        assert_eq!(
            (got.status, got.body.as_str(), got.source.as_str()),
            (
                503,
                r#"{"boundary":null,"transient":true}"#,
                "still-running"
            )
        );
    }
    // Every question takes 5 s and the pause after it 1.1 s.
    let mut last = Vec::new();
    while town.table.rows.lock().unwrap().is_empty() {
        last.push(town.visit(DISTRICT));
        pass(1).await;
        assert!(last.len() < 60);
    }
    let questions = town.asked.load(Ordering::SeqCst);
    assert!((4..=6).contains(&questions), "{questions}");
    let got = last.pop().unwrap().await.unwrap();
    assert_eq!(
        (got.status, got.body.as_str(), got.source.as_str()),
        (200, r#"{"boundary":null}"#, "origin")
    );
    let got = town.visit(DISTRICT).await.unwrap();
    assert_eq!((got.status, got.source.as_str()), (200, "cache"));
    assert_eq!(town.asked.load(Ordering::SeqCst), questions);
    let counted = town.table.counted.lock().unwrap();
    let all = counted.iter().filter(|b| **b == "geo-boundary-global");
    assert_eq!(all.count(), 1);
}

#[tokio::test(start_paused = true)]
async fn an_address_is_answered_in_time_even_if_all_behind_it_is_slow() {
    let slow = [
        (60 * SECOND, Duration::ZERO),
        (60 * SECOND, 3 * SECOND),
        (SECOND, 15 * SECOND),
    ];
    for (takes, count) in slow {
        let town = town(takes, count).await;
        let failed = (502, r#"{"error":"geocode_failed"}"#);
        let none = (200, r#"{"results":[],"available":false}"#);
        for (path, expected) in [
            ("/api/geocode/search?q=nguyen%20hue", failed),
            ("/api/geocode/suggest?q=nguyen%20hue", none),
            ("/api/reverse-geocode?lat=10.77&lng=106.7", failed),
        ] {
            let visitor = town.visit(path);
            pass(12).await;
            assert!(visitor.is_finished(), "{path}");
            let got = visitor.await.unwrap();
            assert!(got.after < 12 * SECOND, "{path} {:?}", got.after);
            assert_eq!((got.status, got.body.as_str()), expected, "{path}");
        }
    }
}
