#![allow(clippy::unwrap_used)]

use axum::{body::Body, extract::Request};
use js_compat::base64;
use serde_json::{Value, json};
use tokio::sync::Semaphore;

use super::super::ai_rephrase::tests::{
    DATABASE, NO_DATABASE, Prompts, SIGNED_OUT, Visitor, database, model, norm, read, slow_model,
};
use super::*;

/// As the recording's `sharp`.
pub(in crate::routes) struct Sharp;

impl Pixels for Sharp {
    async fn thumbnail(&self, photo: &[u8]) -> Result<Vec<u8>, PhotoError> {
        if photo.windows(6).any(|w| w == b"BROKEN") {
            return Err(PhotoError::Refused("corrupt".to_owned()));
        }
        // As `eno_photos::Photos`, before a process is started.
        if photo.windows(2).filter(|w| *w == b"\xff\xda").count() > 100 {
            return Err(PhotoError::Refused("too many scans".to_owned()));
        }
        if photo.windows(4).any(|w| w == b"GONE") {
            return Err(PhotoError::Unavailable("no free place".to_owned()));
        }
        Ok(format!("JPEG:{}", photo.len()).into_bytes())
    }
}

/// Somebody else each time: nobody waits for the turn of another test.
pub(in crate::routes) fn who() -> Who {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let next = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    Who::new(Some(&format!("test {next}")), &ClientIp("".into()))
}

/// A form with one photo, `size` bytes in all, that names its length.
pub(in crate::routes) fn form_with_photo(size: usize) -> Request {
    let head = b"--b\r\ncontent-disposition: form-data; name=\"file\"; filename=\"1\"\r\ncontent-type: image/jpeg\r\n\r\n\xff\xd8\xff\xe0";
    let end = b"\r\n--b--\r\n";
    let photo = vec![b'x'; size - head.len() - end.len()];
    Request::builder()
        .method("POST")
        .header("content-type", "multipart/form-data; boundary=b")
        .header("content-length", size)
        .body(Body::from([&head[..], &photo, end].concat()))
        .unwrap()
}

/// An ordinary photo, one of the size the route promises, and one beyond it.
#[tokio::test]
async fn a_photo_may_have_twelve_megabytes() {
    let too_big = r#"{"error":"too_big"}"#;
    for (size, status, said) in [
        (300_000, 200, None),
        (12 * MIB, 200, None),
        (MAX_FORM, 400, Some(too_big)),
        (MAX_FORM + 1, 500, Some("")),
    ] {
        let (ai, asked) = model(Some("{}"));
        let request = form_with_photo(size);
        let response = answer(&ai, &Sharp, async { Ok(()) }, &who(), request).await;
        let (got, body) = read(response).await;
        assert_eq!(got, status, "{size}");
        assert!(said.is_none_or(|said| said == body), "{size}: {body}");
        assert_eq!(asked.lock().unwrap().len(), usize::from(status == 200));
    }
}

/// Of a body that names a field a million times the first counts, and the others take no memory.
#[test]
fn only_the_first_of_a_name_is_kept() {
    let mut headers = HeaderMap::new();
    let kind = "application/x-www-form-urlencoded".parse().unwrap();
    headers.insert(header::CONTENT_TYPE, kind);
    let body = Bytes::from(format!("a&lang=vi&{}lang=en", "a&".repeat(1000)));
    let form = Form::read(&headers, &body).unwrap();
    assert!(form.file.is_none());
    assert!(matches!(form.lang, Some(Field::Text(lang)) if lang == "vi"));
}

/// The photo process, once there is a permit.
struct Slow(Semaphore, Semaphore);

impl Pixels for Slow {
    async fn thumbnail(&self, photo: &[u8]) -> Result<Vec<u8>, PhotoError> {
        self.0.add_permits(1);
        self.1.acquire().await.unwrap().forget();
        Sharp.thumbnail(photo).await
    }
}

/// ⛔ The memory of the forms is counted by it. The first photo is let go before the model has answered.
#[tokio::test]
async fn the_second_photo_of_a_person_waits_for_the_first_but_not_for_the_model() {
    let soon = Duration::from_millis(100);
    let may = Arc::new(Semaphore::new(0));
    let (ai, asked) = slow_model(Some("{}"), may.clone());
    let slow = Slow(Semaphore::new(0), Semaphore::new(0));
    let me = who();
    let one = || answer(&ai, &slow, async { Ok(()) }, &me, form_with_photo(300_000));
    let both = async { tokio::join!(one(), one()) };
    let see = async {
        let began = async || slow.0.acquire().await.unwrap().forget();
        began().await;
        assert!(timeout(soon, began()).await.is_err());
        slow.1.add_permits(1);
        // The first is with the model now, which does not answer.
        began().await;
        assert_eq!(asked.lock().unwrap().len(), 1);
        slow.1.add_permits(1);
        may.add_permits(2);
    };
    let done = timeout(Duration::from_secs(20), async { tokio::join!(both, see) });
    let ((a, b), ()) = done.await.unwrap();
    assert_eq!((a.status().as_u16(), b.status().as_u16()), (200, 200));
}

/// As when no model answers, and not "this is no photo".
#[tokio::test]
async fn without_the_photo_process_the_photo_is_not_called_bad() {
    for (photo, status, said) in [
        ("GONE", 502, r#"{"error":"ai_failed"}"#),
        (
            "BROKEN",
            400,
            r#"{"error":"decode_failed","type":"image/jpeg"}"#,
        ),
    ] {
        let (ai, asked) = model(None);
        let head = "--b\r\ncontent-disposition: form-data; name=\"file\"; filename=\"1\"\r\ncontent-type: image/jpeg\r\n\r\n";
        let end = format!("{photo} and more\r\n--b--\r\n");
        let body = [head.as_bytes(), b"\xff\xd8\xff\xe0", end.as_bytes()].concat();
        let request = Request::builder()
            .method("POST")
            .header("content-type", "multipart/form-data; boundary=b")
            .body(Body::from(body))
            .unwrap();
        let response = answer(&ai, &Sharp, async { Ok(()) }, &who(), request).await;
        assert_eq!(read(response).await, (status, said.to_owned()));
        assert!(asked.lock().unwrap().is_empty());
    }
}

const CASES: [&str; 3] = [
    include_str!("../../tests/fixtures/area-ai-1-classify-1.jsonl"),
    include_str!("../../tests/fixtures/area-ai-1-classify-2.jsonl"),
    include_str!("../../tests/fixtures/area-ai-1-classify-3.jsonl"),
];

#[tokio::test]
async fn answers_as_the_typescript() {
    let mut prompts = Prompts::default();
    let mut n = 0;
    for line in CASES.iter().flat_map(|file| file.lines()) {
        let case = js_compat::json::parse(line).unwrap();
        let (ai, asked) = model(case["case"]["model"].as_str());
        let mut request = Request::builder().method("POST");
        let kind = case["case"]["type"].as_str().unwrap();
        if !kind.is_empty() {
            request = request.header("content-type", kind);
        }
        let body = base64::decode_lenient(case["case"]["body"].as_str().unwrap());
        let request = request.body(Body::from(body)).unwrap();
        let response = answer(&ai, &Sharp, async { Ok(()) }, &who(), request).await;
        let (status, out) = read(response).await;
        assert_eq!(json!(status), case["status"], "{line}");
        // Where JavaScript cuts a character in half it writes the half; Rust writes U+FFFD.
        let theirs = case["out"].as_str().unwrap().replace("\\ud835", "\u{fffd}");
        assert_eq!(out, theirs, "{line}");
        let mut calls = Vec::new();
        for call in case["calls"].as_array().unwrap() {
            let mut call = call[1].clone();
            let text = prompts.open(&call["contents"][0]["parts"][1]["text"]);
            call["contents"][0]["parts"][1]["text"] = text.into();
            // The schema was recorded as its text: the order of its keys reaches the model.
            let schema = call["config"]["responseSchema"]
                .as_str()
                .unwrap()
                .to_owned();
            call["config"]["responseSchema"] = serde_json::from_str(&schema).unwrap();
            calls.push((norm(&call), schema));
        }
        let asked: Vec<(Value, String)> = asked
            .lock()
            .unwrap()
            .iter()
            .map(|a| (norm(a), a["config"]["responseSchema"].to_string()))
            .collect();
        assert_eq!(asked, calls, "{line}");
        n += 1;
    }
    assert!(n >= 124, "{n}");
}

#[tokio::test]
async fn without_a_model_nobody_is_asked_who_they_are() {
    let visitor = Visitor::new(NO_DATABASE, &[]).await;
    let routes = routes(Sharp, Sharp, visitor.clients());
    let got = visitor.post(&routes, PATH, true, "").await;
    let expected = r#"{"error":"ai_unavailable"}"#;
    assert_eq!(got, (503, Vec::new(), expected.to_owned()));
}

/// No request of this test gets as far as the model: a body that is no form is the bare 500 of the route.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_guest_may_ask_ten_times_a_day() {
    let _turn = DATABASE.lock().await;
    let visitor = Visitor::new(&database(), &[("GEMINI_API_KEY", "k")]).await;
    let routes = routes(Sharp, Sharp, visitor.clients());
    for n in 0..10 {
        let got = visitor.post(&routes, PATH, false, "no form").await;
        assert_eq!(got, (500, Vec::new(), String::new()), "{n}");
    }
    let got = visitor.post(&routes, PATH, false, "no form").await;
    assert_eq!(got, (401, Vec::new(), SIGNED_OUT.to_owned()));
    // The account has a limit of its own.
    let got = visitor.post(&routes, PATH, true, "no form").await;
    assert_eq!(got, (500, vec![visitor.fresh.clone()], String::new()));
}
