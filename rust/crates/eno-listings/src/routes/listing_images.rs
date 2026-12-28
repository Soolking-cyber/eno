//! `src/app/listing-images/route.ts`; unit `area:page-listing_images#1`, note `area-page-listing_images-1.md`.
//!
//! Public raster objects only: one storage GET at an address our own configuration names. No session, no client header, no redirect.
//! The browser gets the site-wide `Content-Security-Policy` instead of the one set here, as in production: the guard's headers win.

use std::{
    sync::{Arc, OnceLock},
    time::Duration,
};

use axum::{
    Router,
    body::Body,
    extract::{RawQuery, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_base::listing_image::listing_object_key;
use eno_core::cx::{Config, Cx};
use eno_fetch::{Bounds, Call, Failure, Fetch, HangUp, Redirects, Reply};
use eno_guard::only_get;
use futures_util::{StreamExt, stream};
use js_compat::{number::from_text, text, url::parse_query};
use tokio::time::timeout;

/// Next's ceiling for a source image. The streamed bytes are counted too: `Content-Length` is optional and cannot be trusted.
const MAX_BYTES: usize = 50_000_000;
/// Connect, head and first piece of the body together.
const CONNECT: Duration = Duration::from_millis(5000);
/// The longest silence between two later pieces.
const IDLE: Duration = Duration::from_millis(15_000);
/// Stands for "no limit on the whole transfer": a slow reader of a large image is never cut off.
const NO_TOTAL: Duration = Duration::from_secs(u32::MAX as u64);
const RASTER_TYPES: [&str; 5] = [
    "image/webp",
    "image/jpeg",
    "image/png",
    "image/avif",
    "image/gif",
];
const OBJECTS: &str = "/storage/v1/object/public/listings/";

pub fn routes() -> Router<Cx> {
    let service = Arc::new(OnceLock::new());
    let get = async move |State(cx): State<Cx>, RawQuery(query): RawQuery| {
        let service = service.get_or_init(|| Service::new(&cx.config));
        service.answer(query.as_deref()).await
    };
    Router::new().route("/listing-images", only_get(get))
}

/// What the settings say, read at the first request.
struct Service {
    /// No storage address: every key is refused.
    stored: bool,
    origin: String,
    /// None where the address is none a call can be made to: a 502, as the failed `fetch` is.
    fetch: Option<Fetch>,
}

impl Service {
    fn new(config: &Config) -> Self {
        let host = config.get("NEXT_PUBLIC_SUPABASE_URL").unwrap_or_default();
        let host = host.trim_end_matches('/');
        let origin = if config.get("LISTING_IMAGES_INTERNAL") == Some("true") {
            "http://supabase-envoy:8000"
        } else {
            host
        };
        let fetch = Fetch::inside(HangUp::Fails, &[origin]);
        if let (false, Err(error)) = (host.is_empty(), &fetch) {
            tracing::error!(%error, "listing-images: the storage cannot be asked");
        }
        Self {
            stored: !host.is_empty(),
            origin: origin.to_owned(),
            fetch: fetch.ok(),
        }
    }

    async fn answer(&self, query: Option<&str>) -> Response {
        let Some(key) = object_key(query).filter(|_| self.stored) else {
            return failure(StatusCode::BAD_REQUEST);
        };
        let Some(fetch) = &self.fetch else {
            return failure(StatusCode::BAD_GATEWAY);
        };
        let call =
            Call::get(format!("{}{OBJECTS}{key}", self.origin)).redirects(Redirects::HandBack);
        // Dropping what is not finished closes the connection.
        match timeout(CONNECT, open(fetch, call)).await {
            Err(_) => failure(StatusCode::GATEWAY_TIMEOUT),
            Ok(Err(status)) => failure(status),
            Ok(Ok(image)) => image,
        }
    }
}

/// The head of the storage's answer and the first piece of its body; then the answer, which carries the rest as it arrives.
async fn open(fetch: &Fetch, call: Call) -> Result<Response, StatusCode> {
    let bad = |_: Failure| StatusCode::BAD_GATEWAY;
    let bounds = Bounds::new(NO_TOTAL, MAX_BYTES);
    let mut reply = fetch.send(call, bounds).await.map_err(bad)?;
    match reply.status() {
        200 => {}
        404 => return Err(StatusCode::NOT_FOUND),
        _ => return Err(StatusCode::BAD_GATEWAY),
    }
    let kind = joined(&reply, header::CONTENT_TYPE.as_str()).unwrap_or_default();
    let kind = text::to_lower_case(text::trim(kind.split(';').next().unwrap_or_default()));
    let kind = RASTER_TYPES.into_iter().find(|raster| *raster == kind);
    let declared = joined(&reply, header::CONTENT_LENGTH.as_str());
    let too_large = declared.is_some_and(|length| from_text(&length) > MAX_BYTES as f64);
    let Some(kind) = kind.filter(|_| !too_large) else {
        return Err(StatusCode::BAD_GATEWAY);
    };
    let first = reply.chunk(NO_TOTAL).await.map_err(bad)?;
    let Some(first) = first.filter(|piece| !piece.is_empty()) else {
        return Err(StatusCode::BAD_GATEWAY);
    };
    // A failure here breaks the connection to the visitor: the 200 has left, and a clean end would pass for the whole image.
    let rest = stream::unfold(Some(reply), |reply| async move {
        let mut reply = reply?;
        match reply.chunk(IDLE).await {
            Ok(Some(piece)) => Some((Ok(piece), Some(reply))),
            Ok(None) => None,
            Err(error) => Some((Err(error), None)),
        }
    });
    let body = Body::from_stream(stream::iter([Ok::<_, Failure>(first)]).chain(rest));
    let headers = [
        (header::CONTENT_TYPE, kind),
        (header::CACHE_CONTROL, "public, max-age=3600"),
        (header::CONTENT_DISPOSITION, "attachment"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (
            header::CONTENT_SECURITY_POLICY,
            "default-src 'none'; sandbox",
        ),
    ];
    Ok((headers, body).into_response())
}

/// `headers.get(name)`: every value of the name, byte for byte as Latin-1.
fn joined(reply: &Reply, name: &str) -> Option<String> {
    let values = reply.headers().get_all(name);
    let values: Vec<String> = values
        .iter()
        .map(|value| value.as_bytes().iter().copied().map(char::from).collect())
        .collect();
    (!values.is_empty()).then(|| values.join(", "))
}

fn failure(status: StatusCode) -> Response {
    (status, [(header::CACHE_CONTROL, "no-store")]).into_response()
}

/// The object a request asks for: exactly one parameter, `key`, that is the plain name of a raster object.
fn object_key(query: Option<&str>) -> Option<String> {
    let query = query.unwrap_or_default();
    // The URL's own `?` is already gone, so a second one is part of the first name; `parse_query` would drop it.
    if query.starts_with('?') {
        return None;
    }
    let mut pairs = parse_query(query);
    let (name, key) = pairs.pop()?;
    // 2048 is counted in UTF-16 units there; a key that passes the rule below is ASCII.
    if !pairs.is_empty() || name != "key" || key.len() > 2048 {
        return None;
    }
    // The rule reads whole addresses; whose they are does not matter here.
    let host = "http://storage";
    listing_object_key(&format!("{host}{OBJECTS}{key}"), host).map(|object| object.key)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use std::sync::Mutex;

    use axum::{body::to_bytes, extract::Request, handler::Handler, routing::any_service};
    use eno_bridge::Bridge;
    use eno_db::{Db, DbConfig, RoleCheck};
    use eno_guard::as_next_sends;
    use serde_json::{Value, json};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::{TcpListener, TcpStream},
        sync::oneshot,
        time::{Instant, sleep},
    };

    use super::*;

    fn lines(text: &str) -> Vec<Value> {
        text.lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn service(settings: &[(&str, &str)]) -> Service {
        let settings = settings
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()));
        Service::new(&Config::new(settings))
    }

    /// A storage on this machine: it hands each connection and the head of its question to `play`.
    async fn storage<F, P>(play: P) -> (Service, Arc<Mutex<Vec<String>>>)
    where
        P: Fn(TcpStream) -> F + Send + 'static,
        F: Future<Output = ()> + Send + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let heard = asked.clone();
        tokio::spawn(async move {
            loop {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut head = Vec::new();
                while !head.ends_with(b"\r\n\r\n") {
                    head.push(socket.read_u8().await.unwrap());
                }
                heard.lock().unwrap().push(String::from_utf8(head).unwrap());
                tokio::spawn(play(socket));
            }
        });
        let service = service(&[("NEXT_PUBLIC_SUPABASE_URL", &format!("{address}//"))]);
        (service, asked)
    }

    /// One whole answer, then the end of the connection.
    async fn says(answer: Vec<u8>) -> (Service, Arc<Mutex<Vec<String>>>) {
        storage(move |mut socket| {
            let answer = answer.clone();
            async move {
                let _ = socket.write_all(&answer).await;
            }
        })
        .await
    }

    const IMAGE: &str = "HTTP/1.1 200 OK\r\ncontent-type: image/webp\r\n";
    const CHUNKED: &str =
        "HTTP/1.1 200 OK\r\ncontent-type: image/webp\r\ntransfer-encoding: chunked\r\n\r\n";

    fn chunk(bytes: &[u8]) -> Vec<u8> {
        let mut chunk = format!("{:x}\r\n", bytes.len()).into_bytes();
        chunk.extend_from_slice(bytes);
        chunk.extend_from_slice(b"\r\n");
        chunk
    }

    async fn shown(response: Response) -> (u16, Value, Option<Vec<u8>>) {
        let status = response.status().as_u16();
        let headers = response.headers().iter();
        let headers: serde_json::Map<String, Value> = headers
            .map(|(name, value)| (name.to_string(), json!(value.to_str().unwrap())))
            .collect();
        let body = to_bytes(response.into_body(), usize::MAX).await.ok();
        (status, headers.into(), body.map(|body| body.to_vec()))
    }

    #[test]
    fn a_query_names_the_object_typescript_names() {
        let cases = lines(include_str!(
            "../../tests/fixtures/area-page-listing_images-1-queries.jsonl"
        ));
        assert!(cases.len() > 100);
        for case in cases {
            let got = object_key(case["q"].as_str()).map(|key| format!("{OBJECTS}{key}"));
            assert_eq!(got.as_deref(), case["asked"].as_str(), "{}", case["q"]);
        }
    }

    #[tokio::test]
    async fn an_answer_of_the_storage_is_passed_on_as_by_typescript() {
        let cases = lines(include_str!(
            "../../tests/fixtures/area-page-listing_images-1-upstream.jsonl"
        ));
        assert!(cases.len() > 40);
        for case in cases {
            let up = &case["up"];
            let body: Vec<u8> = serde_json::from_value(up["body"].clone()).unwrap();
            let mut answer = format!("HTTP/1.1 {} X\r\nconnection: close\r\n", up["status"]);
            for pair in up["headers"].as_array().unwrap() {
                let (name, value): (String, String) = serde_json::from_value(pair.clone()).unwrap();
                answer += &format!("{name}: {value}\r\n");
            }
            if up["status"] != 304 {
                answer += &format!("content-length: {}\r\n", body.len());
            }
            let mut answer = (answer + "\r\n").into_bytes();
            answer.extend(body);
            let (service, asked) = says(answer).await;
            let (status, headers, body) = shown(service.answer(Some("key=a.webp")).await).await;
            assert_eq!(json!(status), case["status"], "{up}");
            assert_eq!(headers, case["headers"], "{up}");
            assert_eq!(json!(body), case["body"], "{up}");
            assert_eq!(asked.lock().unwrap().len(), 1, "one call: {up}");
        }
    }

    #[tokio::test]
    async fn the_question_carries_nothing_of_the_visitor() {
        let (service, asked) =
            says(format!("{IMAGE}content-length: 1\r\n\r\nx").into_bytes()).await;
        let answer = service.answer(Some("key=affiliate%2Fproduct.webp")).await;
        assert_eq!(answer.status(), 200);
        let asked = asked.lock().unwrap();
        let head = asked[0].to_ascii_lowercase();
        assert!(head.starts_with("get /storage/v1/object/public/listings/affiliate/product.webp "));
        for name in ["cookie", "authorization", "range", "referer"] {
            assert!(!head.contains(&format!("\r\n{name}:")), "{head}");
        }
    }

    #[test]
    fn the_settings_choose_the_storage() {
        let host = ("NEXT_PUBLIC_SUPABASE_URL", "https://proj.supabase.co/");
        let public = service(&[host, ("LISTING_IMAGES_INTERNAL", "1")]);
        assert_eq!(public.origin, "https://proj.supabase.co");
        let inside = service(&[host, ("LISTING_IMAGES_INTERNAL", "true")]);
        assert_eq!(inside.origin, "http://supabase-envoy:8000");
        assert!(public.fetch.is_some() && inside.fetch.is_some() && public.stored);
    }

    #[tokio::test]
    async fn what_cannot_be_asked_is_refused() {
        let key = Some("key=a.webp");
        for (settings, status) in [
            (vec![], 400),
            (vec![("LISTING_IMAGES_INTERNAL", "true")], 400),
            (vec![("NEXT_PUBLIC_SUPABASE_URL", "///")], 400),
            (vec![("NEXT_PUBLIC_SUPABASE_URL", "nonsense")], 502),
            // Nobody listens there.
            (
                vec![("NEXT_PUBLIC_SUPABASE_URL", "http://127.0.0.1:9")],
                502,
            ),
        ] {
            let (got, headers, body) = shown(service(&settings).answer(key).await).await;
            assert_eq!(got, status, "{settings:?}");
            assert_eq!(headers, json!({ "cache-control": "no-store" }));
            assert_eq!(body, Some(Vec::new()));
        }
    }

    #[tokio::test]
    async fn a_declared_size_over_the_limit_is_refused() {
        for (length, status) in [(50_000_001, 502), (50_000_000, 200)] {
            let answer = format!("{IMAGE}content-length: {length}\r\n\r\nx");
            let (service, _) = says(answer.into_bytes()).await;
            let answer = service.answer(Some("key=a.webp")).await;
            assert_eq!(answer.status(), status, "{length}");
        }
    }

    /// Exactly the limit is served; one byte more breaks the body off, whatever the head said.
    #[tokio::test]
    async fn the_bytes_are_counted() {
        for (size, whole) in [(MAX_BYTES, true), (MAX_BYTES + 1, false)] {
            let mut answer = CHUNKED.as_bytes().to_vec();
            answer.extend(chunk(&vec![7; size]));
            answer.extend_from_slice(b"0\r\n\r\n");
            let (service, _) = says(answer).await;
            let (status, _, body) = shown(service.answer(Some("key=a.webp")).await).await;
            assert_eq!(status, 200);
            assert_eq!(body.map(|body| body.len()), whole.then_some(size));
        }
    }

    #[tokio::test]
    async fn a_body_that_breaks_off_does_not_end_cleanly() {
        let mut chunked = CHUNKED.as_bytes().to_vec();
        chunked.extend(chunk(b"abc"));
        for answer in [
            chunked,
            format!("{IMAGE}content-length: 9\r\n\r\nabc").into(),
        ] {
            let (service, _) = says(answer).await;
            let (status, _, body) = shown(service.answer(Some("key=a.webp")).await).await;
            assert_eq!((status, body), (200, None));
        }
    }

    /// Says `start`, then waits until the other side hangs up, and reports it.
    async fn stalls(start: Vec<u8>) -> (Service, oneshot::Receiver<()>) {
        let (gone, is_gone) = oneshot::channel();
        let gone = Arc::new(Mutex::new(Some(gone)));
        let (service, _) = storage(move |mut socket| {
            let (start, gone) = (start.clone(), gone.clone());
            async move {
                socket.write_all(&start).await.unwrap();
                let _ = socket.read(&mut [0; 1]).await;
                if let Some(gone) = gone.lock().unwrap().take() {
                    let _ = gone.send(());
                }
            }
        })
        .await;
        (service, is_gone)
    }

    #[tokio::test]
    async fn five_seconds_cover_the_head_and_the_first_piece() {
        for start in ["", CHUNKED] {
            let (service, gone) = stalls(start.into()).await;
            let began = Instant::now();
            let (status, headers, _) = shown(service.answer(Some("key=a.webp")).await).await;
            assert_eq!(status, 504, "{start:?}");
            assert_eq!(headers, json!({ "cache-control": "no-store" }));
            assert!(began.elapsed() >= CONNECT && began.elapsed() < CONNECT * 2);
            gone.await.unwrap();
        }
    }

    #[tokio::test]
    async fn a_visitor_who_leaves_ends_the_call() {
        let mut start = CHUNKED.as_bytes().to_vec();
        start.extend(chunk(b"abc"));
        let (service, gone) = stalls(start).await;
        let answer = service.answer(Some("key=a.webp")).await;
        assert_eq!(answer.status(), 200);
        drop(answer);
        timeout(CONNECT, gone).await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn silence_in_the_middle_ends_the_call_after_fifteen_seconds() {
        let mut start = CHUNKED.as_bytes().to_vec();
        start.extend(chunk(b"abc"));
        let (service, gone) = stalls(start).await;
        let began = Instant::now();
        let (status, _, body) = shown(service.answer(Some("key=a.webp")).await).await;
        assert_eq!((status, body), (200, None));
        assert!(began.elapsed() >= IDLE && began.elapsed() < IDLE + CONNECT);
        gone.await.unwrap();
    }

    /// Longer than the five seconds and, in all, than the fifteen.
    #[tokio::test]
    async fn a_slow_body_that_keeps_coming_is_served_whole() {
        let (service, _) = storage(|mut socket| async move {
            socket.write_all(CHUNKED.as_bytes()).await.unwrap();
            for piece in [b"a", b"b", b"c"] {
                socket.write_all(&chunk(piece)).await.unwrap();
                sleep(Duration::from_secs(6)).await;
            }
            socket.write_all(b"0\r\n\r\n").await.unwrap();
        })
        .await;
        let (status, _, body) = shown(service.answer(Some("key=a.webp")).await).await;
        assert_eq!((status, body), (200, Some(b"abc".to_vec())));
    }

    /// Nobody listens at the storage's address: a GET and a HEAD show that the handler ran by its 502.
    #[tokio::test]
    async fn the_methods_are_those_of_next() {
        let config = DbConfig::new("postgresql://nobody@127.0.0.1:9/none").unwrap();
        let settings = ("NEXT_PUBLIC_SUPABASE_URL", "http://127.0.0.1:9");
        let cx = Cx {
            db: Db::open(&config.role_check(RoleCheck::Off)).unwrap(),
            fetch: Fetch::public().unwrap(),
            bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
            storage: None,
            config: Arc::new(Config::new([(
                settings.0.to_owned(),
                settings.1.to_owned(),
            )])),
        };
        let router = as_next_sends(routes()).with_state(cx);
        for (method, status) in [
            ("GET", 502),
            ("HEAD", 502),
            ("OPTIONS", 204),
            ("POST", 405),
            ("PUT", 405),
            ("PATCH", 405),
            ("DELETE", 405),
        ] {
            let request = Request::builder()
                .method(method)
                .uri("/listing-images?key=a.webp")
                .body(Body::empty())
                .unwrap();
            let answer = Handler::call(any_service(router.clone()), request, ()).await;
            assert_eq!(answer.status().as_u16(), status, "{method}");
            let vary = answer.headers()["vary"].to_str().unwrap();
            assert!(vary.starts_with("rsc, next-router-state-tree"), "{vary}");
        }
    }
}
