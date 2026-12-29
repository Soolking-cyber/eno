//! What the recorded cases of the route (`v1_listings_tests.rs`) do not reach: a photo that is stored, and the largest one.

use std::sync::Mutex;

use axum::body::{Body, to_bytes};
use eno_base::image_hash::Grey;
use eno_fetch::storage::Storage;
use eno_photos::PhotoError;
use eno_trust::media::{Normalized, Region};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

use super::*;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nabc";

struct Fake;

impl Grey for Fake {
    async fn grey_9_by_8(&self, _: &[u8]) -> Result<Vec<u8>, PhotoError> {
        Err(PhotoError::Unavailable("no hash here".to_owned()))
    }
}

impl Pixels for Fake {
    async fn on_white(&self, photo: &[u8], _: u32) -> Result<Normalized, PhotoError> {
        Ok(Normalized {
            png: photo.to_vec(),
            width: 100,
            height: 50,
        })
    }
    async fn grey(&self, _: &[u8], _: Region) -> Result<Vec<u8>, PhotoError> {
        Err(PhotoError::Unavailable("no ink here".to_owned()))
    }
    async fn webp(&self, png: &[u8], _: u8) -> Result<Vec<u8>, PhotoError> {
        Ok([b"W:", png].concat())
    }
    async fn small_webp(&self, _: &[u8], _: u32, _: u8) -> Result<Vec<u8>, PhotoError> {
        Err(PhotoError::Unavailable("not asked".to_owned()))
    }
}

fn request(kind: &str, body: Vec<u8>) -> Request {
    let request = Request::builder().header(header::CONTENT_TYPE, kind);
    request.body(Body::from(body)).unwrap()
}

fn form(bytes: &[u8]) -> Vec<u8> {
    let head = b"--B\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a.png\"\r\nContent-Type: image/png\r\n\r\n";
    [&head[..], bytes, b"\r\n--B--\r\n"].concat()
}

#[tokio::test]
async fn a_photo_may_have_twelve_mebibytes() {
    let kind = "multipart/form-data; boundary=B";
    let most = [PNG, &vec![b'x'; IMG_MAX_BYTES - PNG.len()]].concat();
    let more = [&most[..], b"x"].concat();
    let whole = photo(request("image/png", most.clone())).await.unwrap();
    assert_eq!(whole.len(), IMG_MAX_BYTES);
    let in_form = photo(request(kind, form(&most))).await.unwrap();
    assert_eq!(in_form, whole);
    let refused = |message| Err(Fault::Refused(message));
    let answer = photo(request("image/png", more.clone())).await;
    assert_eq!(answer, refused(WRONG_BODY));
    assert_eq!(photo(request(kind, form(&more))).await, refused(WRONG_FILE));
    let far_more = vec![b'x'; IMG_MAX_BYTES + FRAME + 1];
    assert_eq!(photo(request(kind, far_more)).await, refused(WRONG_FILE));
}

/// The storage gets it under `api/`, with the facts a mark would need, and the partner its public address.
#[tokio::test]
async fn a_photo_is_stored_under_api() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let asked = Arc::new(Mutex::new(String::new()));
    let seen = Arc::clone(&asked);
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut buffer = vec![0; 1 << 16];
        let mut read = 0;
        while memmem::find(&buffer[..read], b"W:\x89PNG\r\n\x1a\nabc").is_none() {
            read += stream.read(&mut buffer[read..]).await.unwrap();
        }
        *seen.lock().unwrap() = String::from_utf8_lossy(&buffer[..read]).into_owned();
        let answer =
            b"HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 2\r\n\r\n{}";
        stream.write_all(answer).await.unwrap();
    });
    let storage = Storage::new(&base, Some(&base), "k").unwrap();
    let config = eno_db::DbConfig::new("postgresql://postgres@127.0.0.1:1/none").unwrap();
    let cx = Cx {
        db: eno_db::Db::open(&config).unwrap(),
        fetch: eno_fetch::Fetch::public().unwrap(),
        bridge: eno_bridge::Bridge::new("http://127.0.0.1:1", &"s".repeat(32)).unwrap(),
        storage: Some(storage),
        config: Arc::default(),
    };
    let reply = eno_oauth::respond::PartnerReply {
        iss: "https://eno.vn".into(),
    };
    let rate = eno_db::RateLimit {
        success: true,
        limit: 600,
        remaining: 599,
        reset_sec: 60,
        window_sec: 60,
    };
    let answer = keep(cx, Arc::new(Fake), PNG.into(), &reply, &rate).await;
    assert_eq!(answer.status(), StatusCode::OK);
    let body = to_bytes(answer.into_body(), 9999).await.unwrap();
    let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let url = body["url"].as_str().unwrap();
    let name = url.strip_prefix(&format!("{base}/storage/v1/object/public/listings/api/"));
    let name = name.unwrap();
    assert!(name.ends_with("-ill-100x50.webp"), "{name}");
    let asked = asked.lock().unwrap();
    let line = format!("POST /storage/v1/object/listings/api/{name} ");
    assert!(asked.starts_with(&line), "{asked}");
}
