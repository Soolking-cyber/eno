//! `/api/fx` while nothing is remembered yet.
#![allow(clippy::unwrap_used)]

use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use axum::{
    body::{Body, to_bytes},
    http::Request,
};
use eno_geo::{Geo, Services, open_routes};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    task::JoinSet,
};
use tower::ServiceExt;

/// Twenty visitors at once, then one more: the answers, and how often the service was asked.
async fn twenty_and_one(status: u16, body: &'static str) -> (Vec<String>, usize) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let asked = Arc::new(AtomicUsize::new(0));
    let counted = asked.clone();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            counted.fetch_add(1, Ordering::SeqCst);
            tokio::spawn(async move {
                let _ = stream.read(&mut [0; 2048]).await;
                tokio::time::sleep(Duration::from_millis(200)).await;
                let length = body.len();
                let answer =
                    format!("HTTP/1.1 {status} X\r\nContent-Length: {length}\r\n\r\n{body}");
                let _ = stream.write_all(answer.as_bytes()).await;
            });
        }
    });
    let app = open_routes(&Geo::new(Services::fake(&base).unwrap()).unwrap()).unwrap();
    let ask = move || {
        let app = app.clone();
        async move {
            let request = Request::get("/api/fx").body(Body::empty()).unwrap();
            let answer = app.oneshot(request).await.unwrap();
            let body = to_bytes(answer.into_body(), 9999).await.unwrap();
            String::from_utf8(body.to_vec()).unwrap()
        }
    };
    let mut visitors = JoinSet::new();
    for _ in 0..20 {
        visitors.spawn(ask());
    }
    let mut answers = visitors.join_all().await;
    answers.push(ask().await);
    (answers, asked.load(Ordering::SeqCst))
}

#[tokio::test]
async fn twenty_visitors_at_once_are_one_question() {
    const GOOD: &str = r#"{"result":"success","time_last_update_unix":7,"rates":{"USD":0.00004}}"#;
    let full = r#"{"base":"VND","rates":{"USD":0.00004},"updated":7}"#;
    let none = r#"{"base":"VND","rates":{},"updated":0}"#;
    // The last one is not kept, but given to those who wait.
    for (status, body, expected) in [(200, GOOD, full), (503, "", none), (500, GOOD, full)] {
        let (answers, asked) = twenty_and_one(status, body).await;
        assert_eq!(answers, vec![expected; 21], "{status}");
        assert_eq!(asked, 1, "{status}");
    }
}
