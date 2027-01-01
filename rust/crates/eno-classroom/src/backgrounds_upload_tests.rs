//! `oracle/pure.ts`.
#![allow(clippy::unwrap_used)]

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Mutex;
use std::thread;

use eno_ai::claude_first::{AiEnv, claude_first};
use eno_base::gemini_model::CLAUDE_MODEL;
use eno_core::cx::Config;

use super::*;

const ROOMS: &str = include_str!("../tests/fixtures/area-classroom-2-rooms.jsonl");

fn recorded(what: &str) -> Vec<Value> {
    let all = ROOMS.lines().map(|line| js_json::parse(line).unwrap());
    let some: Vec<Value> = all.filter(|case: &Value| case[0] == what).collect();
    assert!(!some.is_empty(), "{what}");
    some
}

/// As TypeScript has a verdict.
fn shown_as(verdict: RoomVerdict) -> Value {
    match verdict {
        RoomVerdict::Ok => json!({ "ok": true }),
        RoomVerdict::Refused(reason) => json!({ "ok": false, "reason": reason }),
    }
}

#[test]
fn the_decision_of_the_typescript() {
    for case in recorded("verdict") {
        let ours = json!(room_verdict(&case[1]).map(shown_as));
        assert_eq!(ours, case[2], "{case}");
    }
    let verdicts = [
        RoomVerdict::Ok,
        RoomVerdict::Refused(RoomReason::Unsafe),
        RoomVerdict::Refused(RoomReason::Person),
        RoomVerdict::Refused(RoomReason::PersonalDetails),
    ];
    for case in recorded("agree") {
        let given = case[1].as_array().unwrap().iter();
        let given = given.map(|v| *verdicts.iter().find(|ours| shown_as(**ours) == *v).unwrap());
        let ours = both_agree(&given.collect::<Vec<_>>());
        assert_eq!(shown_as(ours), case[2], "{case}");
    }
}

#[test]
fn the_room_of_the_typescript() {
    let ok = ["b1", "b 2/é", ""].map(str::to_owned).into();
    for case in recorded("roomOf") {
        let ours = room_of(&case[1], case[2].as_str(), &ok);
        // As text: the order counts.
        assert_eq!(js_json::stringify(&ours).unwrap(), case[3].to_string());
    }
}

#[test]
fn the_questions_of_the_typescript() {
    let asked = &recorded("asked")[0][1];
    let ours = [FLASH_LITE_MODEL, GEMINI_MODEL].map(|model| {
        let asked = question(model, &[1, 2, 255]).unwrap();
        json!({ "model": asked.model, "contents": asked.contents, "config": asked.config })
    });
    assert_eq!(
        js_json::stringify(&ours).unwrap(),
        js_json::stringify(asked).unwrap()
    );
}

/// Claude on this machine. `None`: it refuses the request. Which of the two seats asks is told by the model.
fn claude(answers: [Option<String>; 2]) -> Ai {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let (mut head, mut one) = (Vec::new(), [0]);
            while !head.ends_with(b"\r\n\r\n") && stream.read(&mut one).unwrap() == 1 {
                head.push(one[0]);
            }
            let head = String::from_utf8(head).unwrap().to_lowercase();
            let size = head
                .lines()
                .find_map(|l| l.strip_prefix("content-length: "));
            let mut body = vec![0; size.unwrap().parse().unwrap()];
            stream.read_exact(&mut body).unwrap();
            let body: Value = serde_json::from_slice(&body).unwrap();
            let seat = usize::from(body["model"] != CLAUDE_MODEL);
            let (status, body) = match &answers[seat] {
                Some(text) => (
                    200,
                    json!({ "content": [{ "type": "text", "text": text }], "stop_reason": "end_turn", "usage": { "input_tokens": 1, "output_tokens": 1 } }),
                ),
                None => (
                    400,
                    json!({ "type": "error", "error": { "type": "invalid_request_error", "message": "no" } }),
                ),
            };
            let body = body.to_string();
            let answer = format!(
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            // The other call may have ended this one.
            let _ = stream.write_all(answer.as_bytes());
        }
    });
    let set = [("ANTHROPIC_API_KEY", "x"), ("ANTHROPIC_BASE_URL", &*url)];
    let config = Config::new(set.map(|(name, value)| (name.to_owned(), value.to_owned())));
    claude_first(&AiEnv::new(Arc::new(config)), None, CLAUDE_MODEL).unwrap()
}

/// ⛔ Kept only when both say so. Without Gemini as a backup, an answer of Claude's that is no JSON is an error of the client.
#[tokio::test]
async fn both_have_to_agree() {
    let cases = recorded("check");
    assert!(cases.len() > 100);
    for case in cases {
        let answer = |n: usize| case[n].as_str().map(str::to_owned);
        let ours = check_room(&claude([answer(1), answer(2)]), Bytes::from_static(b"x")).await;
        match ours {
            Ok(verdict) => assert_eq!(shown_as(verdict), case[3], "{case}"),
            Err(_) => assert!(case[3].get("error").is_some(), "{case}"),
        }
    }
    assert_eq!(RoomCheckError::Unreadable.name(), "SyntaxError");
}

/// Pictures of a given size, and what was asked for.
struct Sizes {
    /// From here on a picture fits.
    fits: usize,
    fail: usize,
    asked: Mutex<Vec<String>>,
}

impl Sizes {
    fn answer(&self, asked: String, size: usize) -> BoxFuture<'_, Result<Bytes, PhotoError>> {
        let mut all = self.asked.lock().unwrap();
        all.push(asked);
        let failed = all.len() == self.fail;
        Box::pin(async move {
            if failed {
                return Err(PhotoError::refused("unsupported image format"));
            }
            Ok(vec![0; size].into())
        })
    }
}

impl RoomPixels for Sizes {
    fn crop(&self, _: Bytes, size: Size) -> BoxFuture<'_, Result<Bytes, PhotoError>> {
        self.answer(format!("crop {}x{}", size.width, size.height), 1)
    }
    fn webp(
        &self,
        crop: Bytes,
        size: Size,
        quality: u8,
    ) -> BoxFuture<'_, Result<Bytes, PhotoError>> {
        assert_eq!(crop.len(), 1);
        let steps = [(1080, 80), (1080, 65), (1080, 50), (1080, 35), (720, 35)];
        let step = steps.iter().position(|step| *step == (size.width, quality));
        let bytes = match step {
            Some(step) if step < self.fits => 1_000_001,
            Some(step) if step == self.fits => 1_000_000,
            _ => 10,
        };
        let asked = format!("webp {}x{} {quality}", size.width, size.height);
        self.answer(asked, bytes)
    }
    fn jpeg(
        &self,
        crop: Bytes,
        size: Size,
        quality: u8,
    ) -> BoxFuture<'_, Result<Bytes, PhotoError>> {
        assert_eq!(crop.len(), 1);
        let asked = format!("jpeg {}x{} {quality}", size.width, size.height);
        self.answer(asked, 10)
    }
}

/// What TypeScript told sharp, in the words above.
fn in_our_words(sharp: &str) -> String {
    let (from, steps) = sharp.split_once(": ").unwrap();
    if from == "photo" {
        let whole = r##"open {"failOn":"error","limitInputPixels":40000000}; rotate; resize [1080,1920,{"fit":"cover","position":"attention"}]; flatten [{"background":"#ffffff"}]; png"##;
        assert_eq!(steps, whole);
        return "crop 1080x1920".to_owned();
    }
    let known = [
        (r#"webp [{"quality":80}]"#, "webp 1080x1920 80"),
        (r#"webp [{"quality":65}]"#, "webp 1080x1920 65"),
        (r#"webp [{"quality":50}]"#, "webp 1080x1920 50"),
        (r#"webp [{"quality":35}]"#, "webp 1080x1920 35"),
        (
            r#"resize [720,1280]; webp [{"quality":35}]"#,
            "webp 720x1280 35",
        ),
        (
            r#"resize [288,512]; webp [{"quality":72}]"#,
            "webp 288x512 72",
        ),
        (
            r#"resize [768,768,{"fit":"inside"}]; jpeg [{"quality":82}]"#,
            "jpeg 432x768 82",
        ),
    ];
    let known = known.iter().find(|(theirs, _)| *theirs == steps);
    known.unwrap().1.to_owned()
}

#[tokio::test]
async fn the_pictures_of_the_typescript() {
    let file = include_str!("../tests/fixtures/area-classroom-2-prepare.jsonl");
    let mut seen = 0;
    for line in file.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let number = |n: usize| usize::try_from(case[n].as_u64().unwrap()).unwrap();
        let sizes = Arc::new(Sizes {
            fits: number(0),
            fail: number(1),
            asked: Mutex::default(),
        });
        let photos: PhotoProcess = sizes.clone();
        let ours = match prepare_background(&photos, Bytes::from_static(b"photo")).await {
            Ok(made) => json!([made.image.len(), made.thumb.len(), made.check.len()]),
            Err(why) => json!(why.to_string()),
        };
        assert_eq!(ours, case[2], "{line}");
        let theirs = case[3].as_array().unwrap().iter();
        let theirs: Vec<String> = theirs.map(|s| in_our_words(s.as_str().unwrap())).collect();
        assert_eq!(*sizes.asked.lock().unwrap(), theirs, "{line}");
        seen += 1;
    }
    assert_eq!(seen, 24);
}

/// `sharp` makes the check 432 x 768 from a square of 768.
#[test]
fn the_small_pictures_have_the_shape_of_the_crop() {
    for size in [SMALLER, THUMB, CHECK] {
        assert_eq!(size.width * FULL.height, size.height * FULL.width);
    }
}
