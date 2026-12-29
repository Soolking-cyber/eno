//! The route of the events against the TypeScript one (`oracle/event.ts`), for which the set of ads and the counters were mocked, as here.
//! `ENO_AREA_ADS_EVENTS`: the full recording, unpacked.
#![allow(clippy::unwrap_used)]

use std::{sync::Mutex, time::Duration};

use axum::{
    body::to_bytes,
    extract::Request,
    handler::Handler,
    http::{HeaderName, Method},
    routing::any_service,
};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig};
use eno_fetch::Fetch;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::Semaphore,
    time::{sleep, timeout},
};

use super::*;

#[derive(Clone, Default)]
struct Caught {
    state: String,
    asked: Arc<Mutex<Vec<String>>>,
    counted: Arc<Mutex<Value>>,
    /// The set of ads is read as long as it has no permit.
    reads: Option<Arc<Semaphore>>,
}

impl Ads for Caught {
    async fn state(&self, id: &str, _: DbTime) -> AdEventState {
        self.asked.lock().unwrap().push(id.to_owned());
        if let Some(reads) = &self.reads {
            reads.acquire().await.unwrap().forget();
        }
        match self.state.as_str() {
            "known" => AdEventState::Known,
            "unknown" => AdEventState::Unknown,
            _ => AdEventState::Running,
        }
    }

    fn count(&self, e: AdEvent<'_>) {
        assert!(DbTime::now().millis() - e.now.millis() < 10_000);
        let kind = if e.kind == AdEventKind::Click {
            "c"
        } else {
            "i"
        };
        *self.counted.lock().unwrap() = json!([kind, e.sid, e.ip, e.givt, e.running, e.ad_id]);
    }
}

fn cx() -> Cx {
    let database = DbConfig::new("postgresql://nobody@127.0.0.1:1/none").unwrap();
    Cx {
        db: Db::open(&database).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::default()),
    }
}

fn bytes(hex: &str) -> Vec<u8> {
    let pair = |i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap();
    (0..hex.len()).step_by(2).map(pair).collect()
}

fn body(case: &Value) -> Vec<u8> {
    if let Some(bad) = case["bad"].as_str() {
        let many = bytes(bad).repeat(case["n"].as_u64().unwrap() as usize);
        return [&b"{\"t\":\"i\",\"x\":\""[..], &many, b"\"}"].concat();
    }
    if let Some(hex) = case["hex"].as_str() {
        return bytes(hex);
    }
    let mut body = case["body"].as_str().unwrap_or_default().to_owned();
    body.push_str(&" ".repeat(case["pad"].as_u64().unwrap_or(0) as usize));
    body.into_bytes()
}

#[tokio::test]
async fn events_as_in_typescript() {
    let kept = include_str!("../../tests/fixtures/area-ads-1-event.jsonl");
    let full = std::env::var("ENO_AREA_ADS_EVENTS").ok();
    let full = full.map(|path| std::fs::read_to_string(path).unwrap());
    let cx = cx();
    let agent = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1";
    let mut counted = 0;
    for line in full.as_deref().unwrap_or(kept).lines() {
        // Not the reader of js-compat: a case holds the half of an emoji only as text of a body.
        let line: Value = serde_json::from_str(line).unwrap();
        let (case, asked, event) = (&line[0], &line[1], &line[2]);
        let id = case["id"].as_str().unwrap_or("cmad0000001");
        if id.is_empty() {
            continue;
        }
        let id: String = id.bytes().map(|b| format!("%{b:02X}")).collect();
        let request = Request::builder().method(Method::POST);
        let mut request = request
            .uri(format!("/api/ads/{id}/event"))
            .body(Body::from(body(case)))
            .unwrap();
        let usual = json!([["user-agent", agent]]);
        for pair in case.get("head").unwrap_or(&usual).as_array().unwrap() {
            let name = pair[0].as_str().unwrap().to_lowercase();
            // As the server reads a header: a byte for each letter, and no space around it.
            let value = pair[1].as_str().unwrap().trim().chars();
            let value: Vec<u8> = value.map(|c| u8::try_from(u32::from(c)).unwrap()).collect();
            request.headers_mut().append(
                HeaderName::try_from(name).unwrap(),
                HeaderValue::from_bytes(&value).unwrap(),
            );
        }
        let ip = case["ip"].as_str().unwrap_or("1.2.3.4").trim();
        request.extensions_mut().insert(ClientIp(ip.into()));
        let ads = Caught {
            state: case["state"].as_str().unwrap_or_default().to_owned(),
            ..Caught::default()
        };
        let service = any_service(routes_for(ads.clone()).with_state(cx.clone()));
        let answer = Handler::call(service, request, ()).await;
        assert_eq!(answer.status(), StatusCode::NO_CONTENT, "{case}");
        assert_eq!(answer.headers()[header::CACHE_CONTROL], "no-store");
        assert!(to_bytes(answer.into_body(), 1).await.unwrap().is_empty());
        assert_eq!(json!(*ads.asked.lock().unwrap()), *asked, "{case}");
        assert_eq!(*ads.counted.lock().unwrap(), *event, "{case}");
        counted += usize::from(!event.is_null());
    }
    assert!(counted > 100, "{counted}");
}

/// Next refuses such an address with a 400 before the route.
#[tokio::test]
async fn an_address_that_is_no_text_counts_nothing() {
    let ads = Caught::default();
    let service = any_service(routes_for(ads.clone()).with_state(cx()));
    let mut request = Request::builder()
        .method(Method::POST)
        .uri("/api/ads/%FF%FF%FF%FF%FF%FF%FF%FF/event")
        .body(Body::from(r#"{"t":"i"}"#))
        .unwrap();
    request.extensions_mut().insert(ClientIp("1.2.3.4".into()));
    let answer = Handler::call(service, request, ()).await;
    assert_eq!(answer.status(), StatusCode::NO_CONTENT);
    assert!(ads.asked.lock().unwrap().is_empty());
}

/// `sendBeacon` goes out while the page is left. axum drops the handler of a closed connection; a Next route goes on.
#[tokio::test]
async fn a_visitor_who_leaves_while_the_ads_are_read_is_counted() {
    let cx = cx();
    let reads = Arc::new(Semaphore::new(0));
    let ads = Caught {
        reads: Some(reads.clone()),
        ..Caught::default()
    };
    let service = any_service(routes_for(ads.clone()).with_state(cx.clone()));
    let mut request = Request::builder()
        .method(Method::POST)
        .uri("/api/ads/cmad0000001/event")
        .header(header::USER_AGENT, "Mozilla/5.0 Safari/604.1")
        .body(Body::from(r#"{"t":"c","s":"0123456789abcdef"}"#))
        .unwrap();
    request.extensions_mut().insert(ClientIp("1.2.3.4".into()));
    let mut answer = Box::pin(Handler::call(service, request, ()));
    while ads.asked.lock().unwrap().is_empty() {
        let waits = timeout(Duration::from_millis(5), &mut answer).await;
        assert!(waits.is_err(), "answered before the ads were read");
    }
    drop(answer);
    reads.add_permits(1);
    assert!(cx.db.shutdown(Duration::from_secs(10)).await);
    let event = json!([
        "c",
        "0123456789abcdef",
        "1.2.3.4",
        false,
        true,
        "cmad0000001"
    ]);
    assert_eq!(*ads.counted.lock().unwrap(), event);
}

/// Through a real connection: a body in parts is read whole, one that breaks off is nothing (`req.text()` throws there).
#[tokio::test]
async fn a_body_in_parts_and_one_that_breaks_off() {
    let ads = Caught::default();
    let app = routes_for(ads.clone()).with_state(cx());
    let app = app.layer(Extension(ClientIp("1.2.3.4".into())));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await });
    let body = r#"{"x":"ạ","t":"i"}"#.as_bytes();
    let head = |length: usize| {
        format!(
            "POST /api/ads/cmad0000001/event HTTP/1.1\r\nHost: x\r\nConnection: close\r\nContent-Length: {length}\r\n\r\n"
        )
    };

    let mut visitor = TcpStream::connect(address).await.unwrap();
    visitor.set_nodelay(true).unwrap();
    visitor
        .write_all(head(body.len()).as_bytes())
        .await
        .unwrap();
    // The second cut is inside a letter.
    for part in [&body[..3], &body[3..7], &body[7..]] {
        sleep(Duration::from_millis(30)).await;
        visitor.write_all(part).await.unwrap();
    }
    let mut answer = String::new();
    visitor.read_to_string(&mut answer).await.unwrap();
    assert!(answer.starts_with("HTTP/1.1 204 "), "{answer}");
    assert_eq!(ads.counted.lock().unwrap()[0], "i");

    *ads.counted.lock().unwrap() = Value::Null;
    let mut visitor = TcpStream::connect(address).await.unwrap();
    // All of an event, but not all of the body.
    let broken = [head(body.len() + 5).as_bytes(), body].concat();
    visitor.write_all(&broken).await.unwrap();
    visitor.shutdown().await.unwrap();
    let _ = visitor.read_to_end(&mut Vec::new()).await;
    assert_eq!(*ads.counted.lock().unwrap(), Value::Null);
    assert_eq!(ads.asked.lock().unwrap().len(), 1);
    server.abort();
}
