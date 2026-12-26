#![allow(clippy::unwrap_used, clippy::panic)]
use std::{
    net::SocketAddr,
    time::{Duration, Instant},
};

use axum::{Router, routing::get};
use eno_guard::{Guard, Settings};
use eno_server::{Stopped, app, guarded, listen_addr, pilot, probe, serve};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::oneshot,
    task::JoinHandle,
    time::sleep,
};

struct Running {
    addr: SocketAddr,
    stop: oneshot::Sender<()>,
    server: JoinHandle<std::io::Result<Stopped>>,
}

async fn start(app: Router, limit: Duration) -> Running {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (stop, stopped) = oneshot::channel::<()>();
    let stop_signal = async {
        let _ = stopped.await;
    };
    let server = tokio::spawn(serve(listener, app, stop_signal, limit));
    Running { addr, stop, server }
}

async fn request(addr: SocketAddr, path: &str) -> TcpStream {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    let head = format!("GET {path} HTTP/1.1\r\nHost: t\r\nConnection: close\r\n\r\n");
    stream.write_all(head.as_bytes()).await.unwrap();
    stream
}

async fn answer(mut stream: TcpStream) -> String {
    let mut text = String::new();
    let _ = stream.read_to_string(&mut text).await;
    text
}

fn slow(millis: u64) -> Router {
    Router::new().route(
        "/slow",
        get(move || async move {
            sleep(Duration::from_millis(millis)).await;
            "done"
        }),
    )
}

#[tokio::test]
async fn a_panic_is_a_plain_500_for_that_request_only() {
    let app = guarded(
        Router::new()
            .route(
                "/panic",
                get(|| async {
                    if true {
                        panic!("secret detail");
                    }
                }),
            )
            .route("/fine", get(|| async { "fine" })),
    );
    let running = start(app, Duration::from_secs(5)).await;
    let failed = answer(request(running.addr, "/panic").await).await;
    assert!(failed.starts_with("HTTP/1.1 500 "), "{failed}");
    assert!(failed.contains("cache-control: no-store"), "{failed}");
    assert!(
        failed.ends_with("\r\n\r\nInternal Server Error"),
        "{failed}"
    );
    let fine = answer(request(running.addr, "/fine").await).await;
    assert!(fine.starts_with("HTTP/1.1 200 "), "{fine}");
}

#[tokio::test]
async fn a_running_request_is_answered_after_the_stop_signal() {
    let running = start(slow(300), Duration::from_secs(5)).await;
    let stream = request(running.addr, "/slow").await;
    sleep(Duration::from_millis(100)).await;
    running.stop.send(()).unwrap();
    assert!(answer(stream).await.ends_with("done"));
    assert_eq!(running.server.await.unwrap().unwrap(), Stopped::Drained);
}

#[tokio::test]
async fn a_request_that_never_ends_does_not_hold_the_stop_past_the_limit() {
    let running = start(slow(60_000), Duration::from_millis(200)).await;
    let _stream = request(running.addr, "/slow").await;
    sleep(Duration::from_millis(100)).await;
    let began = Instant::now();
    running.stop.send(()).unwrap();
    assert_eq!(
        running.server.await.unwrap().unwrap(),
        Stopped::LimitReached
    );
    assert!(began.elapsed() < Duration::from_secs(5));
}

#[tokio::test]
async fn the_probe_passes_on_a_live_server_and_fails_without_one() {
    let running = start(
        app(
            Guard::new(Settings::default()).unwrap(),
            pilot(|_| None).unwrap(),
            None,
        )
        .unwrap(),
        Duration::from_secs(5),
    )
    .await;
    let everywhere = SocketAddr::from(([0, 0, 0, 0], running.addr.port()));
    probe(everywhere).await.unwrap();
    running.stop.send(()).unwrap();
    running.server.await.unwrap().unwrap();
    assert!(probe(everywhere).await.is_err());
}

#[tokio::test]
async fn the_probe_fails_on_an_error_answer() {
    let running = start(Router::new(), Duration::from_secs(5)).await;
    assert!(probe(running.addr).await.is_err());
}

#[test]
fn a_bad_address_names_the_variable() {
    assert_eq!(listen_addr(None).unwrap().to_string(), "127.0.0.1:3003");
    assert_eq!(
        listen_addr(Some("0.0.0.0:8080")).unwrap().to_string(),
        "0.0.0.0:8080"
    );
    for bad in ["", "localhost:3003", "3003"] {
        assert!(listen_addr(Some(bad)).unwrap_err().contains("ENO_RS_ADDR"));
    }
}
