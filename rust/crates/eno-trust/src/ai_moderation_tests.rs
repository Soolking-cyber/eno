//! `ai_moderation.rs` against what the TypeScript asked, answered and left behind (`w/shared-lib-5/oracle/moderate.ts` and `db.ts`).
#![allow(clippy::unwrap_used, clippy::panic)]

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use eno_ai::claude_first::{GeminiApi, GeminiError};
use eno_db::{BoxFuture, DbConfig, RoleCheck};
use eno_fetch::HangUp;
use sha2::{Digest, Sha256};
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

/// The model: keeps the question, changes the rows while it thinks, and gives one answer.
struct Model {
    answer: Option<GenResponse>,
    during: Option<(String, Vec<String>)>,
    asked: Mutex<Vec<GenRequest>>,
}

type Stream = futures_util::stream::BoxStream<'static, Result<GenResponse, GeminiError>>;

fn down() -> GeminiError {
    GeminiError {
        name: "Error".to_owned(),
        status: None,
        message: "down".to_owned(),
    }
}

impl GeminiApi for Model {
    fn generate_content<'a>(
        &'a self,
        req: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<GenResponse, GeminiError>> {
        Box::pin(async move {
            self.asked.lock().unwrap().push(req.clone());
            if let Some((url, during)) = &self.during {
                let mut admin = PgConnection::connect(url).await.unwrap();
                run(&mut admin, during).await;
            }
            self.answer.clone().ok_or_else(down)
        })
    }

    fn generate_content_stream<'a>(
        &'a self,
        _: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<Stream, GeminiError>> {
        Box::pin(async { Err(down()) })
    }

    fn count_tokens<'a>(
        &'a self,
        _: &'a GenRequest,
        _: &'a CallOpts,
    ) -> BoxFuture<'a, Result<Option<i64>, GeminiError>> {
        Box::pin(async { Err(down()) })
    }
}

fn client(model: &Arc<Model>) -> Ai {
    Ai::claude_first(None, Some(model.clone()), "claude").unwrap()
}

/// `candidates` as Gemini sent them.
fn response(text: &str, candidates: &Value) -> GenResponse {
    GenResponse {
        text: text.to_owned(),
        candidates: serde_json::from_value(candidates.clone()).unwrap(),
        ..GenResponse::default()
    }
}

fn plain(text: &str) -> GenResponse {
    let candidates = json!([{ "content": { "role": "model", "parts": [{ "text": text }] } }]);
    response(text, &candidates)
}

/// The photo process of the recording.
struct Script;

impl Pixels for Script {
    async fn thumbnail(&self, photo: &[u8]) -> Result<Vec<u8>, PhotoError> {
        if photo.starts_with(b"bad") {
            return Err(PhotoError::Refused("unsupported image".to_owned()));
        }
        if photo.starts_with(b"gone") {
            return Err(PhotoError::Unavailable("no free place".to_owned()));
        }
        Ok([b"small:", photo].concat())
    }
}

/// A photo the photo process had no place for counts as not seen: an ad needs one that was, and the words are judged all the same.
#[tokio::test]
async fn a_photo_nobody_could_prepare_is_not_a_seen_one() {
    let words = r#"{"prohibited":true,"category":"drugs","confidence":0.9,"reason":"r"}"#;
    for (photo, seen) in [(&b"gone"[..], 0), (b"bad", 0), (b"good", 1)] {
        let model = Arc::new(Model {
            answer: Some(plain(words)),
            during: None,
            asked: Mutex::default(),
        });
        let photos = [Bytes::from_static(photo)];
        let input = ModerationInput {
            title: "t",
            image_buffers: &photos,
            ..ModerationInput::default()
        };
        let fetch = Fetch::inside(HangUp::Fails, &["http://127.0.0.1:9"]).unwrap();
        let got = moderate_listing(Some(&client(&model)), &fetch, &Script, input).await;
        let got = got.unwrap();
        assert_eq!((got.images, got.prohibited), (seen, true));
    }
}

/// The photo server of the recording, and the names it was asked for.
fn photo_server() -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let asked = Arc::new(Mutex::new(Vec::new()));
    let seen = asked.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut head = Vec::new();
            let mut piece = [0; 1024];
            while !head.windows(4).any(|w| w == b"\r\n\r\n") {
                match stream.read(&mut piece) {
                    Ok(size @ 1..) => head.extend_from_slice(&piece[..size]),
                    _ => break,
                }
            }
            let head = String::from_utf8_lossy(&head).into_owned();
            let Some(name) = head
                .split(' ')
                .nth(1)
                .and_then(|path| path.strip_prefix('/'))
            else {
                continue;
            };
            seen.lock().unwrap().push(name.to_owned());
            let (status, body) = match name.split('-').next().unwrap_or_default() {
                "cut" => continue,
                "missing" => (404, format!("photo {name}")),
                "broken" => (500, format!("photo {name}")),
                "other" => (203, format!("photo {name}")),
                "bad" => (200, format!("bad {name}")),
                _ => (200, format!("photo {name}")),
            };
            let size = body.len();
            let _ = write!(
                stream,
                "HTTP/1.1 {status} X\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n{body}"
            );
        }
    });
    (base, asked)
}

#[derive(Deserialize)]
struct Asked {
    title: String,
    /// So many times the letter a, then `description`.
    a: usize,
    description: String,
    urls: Vec<String>,
    buffers: Option<Vec<String>>,
    extra: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Said {
    Plain(String),
    Parts(String, Value),
}

#[derive(Deserialize)]
struct Case {
    input: Asked,
    #[serde(default)]
    none: bool,
    answer: Option<Said>,
    asked: Vec<String>,
    photos: Option<Vec<String>>,
    prompt: Option<String>,
    out: Option<String>,
}

#[tokio::test]
async fn asks_and_reads_as_the_typescript() {
    let mut lines = include_str!("../tests/fixtures/shared-lib-5-moderation.jsonl").lines();
    let settings: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    let (base, asked) = photo_server();
    let fetch = Fetch::inside(HangUp::Fails, &[&base]).unwrap();
    let mut n = 0;
    for line in lines {
        let case: Case = serde_json::from_str(line).unwrap();
        let model = Arc::new(Model {
            answer: case.answer.map(|said| match said {
                Said::Plain(text) => plain(&text),
                Said::Parts(text, candidates) => response(&text, &candidates),
            }),
            during: None,
            asked: Mutex::default(),
        });
        let i = &case.input;
        let description = "a".repeat(i.a) + &i.description;
        let urls: Vec<String> = i
            .urls
            .iter()
            .map(|url| match url.as_str() {
                "" => String::new(),
                url if url.starts_with('/') || url.contains(':') => url.to_owned(),
                name => format!("{base}/{name}"),
            })
            .collect();
        let buffers: Vec<Bytes> = i
            .buffers
            .iter()
            .flatten()
            .map(|b| Bytes::from(b.clone()))
            .collect();
        asked.lock().unwrap().clear();
        let ai = client(&model);
        let got = moderate_listing(
            (!case.none).then_some(&ai),
            &fetch,
            &Script,
            ModerationInput {
                title: &i.title,
                description: &description,
                image_urls: &urls,
                image_buffers: &buffers,
                extra_categories: i.extra.as_deref(),
            },
        )
        .await;
        let out = got.map(|r| js_json::stringify(&r).unwrap());
        assert_eq!(out, case.out, "{line}");
        assert_eq!(*asked.lock().unwrap(), case.asked, "{line}");
        let mut questions = std::mem::take(&mut *model.asked.lock().unwrap());
        let Some(prompt) = case.prompt else {
            assert!(questions.is_empty(), "{line}");
            continue;
        };
        let mut question = questions.pop().unwrap();
        assert!(questions.is_empty(), "{line}");
        let Value::Array(mut parts) = question.contents[0]["parts"].take() else {
            panic!("no parts: {line}")
        };
        let words = parts.pop().unwrap();
        let hash: String = Sha256::digest(words["text"].as_str().unwrap())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(hash, prompt, "{line}");
        let photos: Vec<String> = parts
            .iter()
            .map(|p| {
                assert_eq!(p["inlineData"]["mimeType"], "image/jpeg");
                let data = p["inlineData"]["data"].as_str().unwrap();
                String::from_utf8(base64::decode_lenient(data)).unwrap()
            })
            .collect();
        assert_eq!(Some(photos), case.photos, "{line}");
        question.contents[0]["parts"] = json!([]);
        let around = json!({ "model": question.model, "config": question.config, "contents": question.contents });
        assert_eq!(
            js_json::stringify(&around).unwrap(),
            settings["request"].as_str().unwrap()
        );
        n += 1;
    }
    assert!(n > 150, "{n}");
}

#[test]
fn a_random_number_is_from_zero_up_to_one() {
    let rolls: Vec<f64> = (0..1000).map(|_| roll()).collect();
    assert!(rolls.iter().all(|r| (0.0..1.0).contains(r)));
    assert!(rolls.iter().any(|r| *r < 0.05) && rolls.iter().any(|r| *r > 0.9));
}

async fn run(admin: &mut PgConnection, statements: &[String]) {
    for sql in statements {
        let sql = AssertSqlSafe(sql.clone());
        sqlx::raw_sql(sql).execute(&mut *admin).await.unwrap();
    }
}

#[derive(Deserialize)]
struct Recorded {
    setup: Vec<String>,
    left: String,
    cases: Vec<Row1>,
}

#[derive(Deserialize)]
struct Row1 {
    name: String,
    id: String,
    before: Vec<String>,
    during: Vec<String>,
    after: Vec<String>,
    none: bool,
    answer: String,
    roll: f64,
    asked: usize,
    refreshed: Vec<Value>,
    logs: Vec<String>,
    left: Value,
}

/// `SHARED_LIB_5_DB="$(fleetdb shared-lib-5)"`: a throwaway database with the site's tables. It is emptied.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_rows_as_typescript() {
    let url = std::env::var("SHARED_LIB_5_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let recorded: Recorded =
        serde_json::from_str(include_str!("../tests/fixtures/shared-lib-5-db.json")).unwrap();
    let mut admin = PgConnection::connect(&url).await.unwrap();
    // Nothing listens there: no photo is read.
    let fetch = Fetch::inside(HangUp::Fails, &["http://127.0.0.1:9"]).unwrap();
    assert!(recorded.cases.len() > 60);
    for case in recorded.cases {
        run(&mut admin, &recorded.setup).await;
        run(&mut admin, &case.before).await;
        let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
        let model = Arc::new(Model {
            answer: Some(plain(&case.answer)),
            during: Some((url.clone(), case.during)),
            asked: Mutex::default(),
        });
        let ai = client(&model);
        let ai = (!case.none).then_some(&ai);
        let got = check(&db, &fetch, ai, &Script, &case.id, case.roll).await;
        run(&mut admin, &case.after).await;
        let left: String = sqlx::query_scalar(AssertSqlSafe(recorded.left.clone()))
            .fetch_one(&mut admin)
            .await
            .unwrap();
        let name = &case.name;
        let left: Value = serde_json::from_str(&left).unwrap();
        assert_eq!(left, case.left, "{name}");
        assert_eq!(model.asked.lock().unwrap().len(), case.asked, "{name}");
        let log = case.logs.first().map_or("", String::as_str);
        match got {
            Err(_) => assert_eq!(log, "[ai-moderation] moderateListingById failed", "{name}"),
            Ok(Outcome::Left) => assert!(
                log.is_empty() || log == "[ai-moderation] classify failed (fail-open)",
                "{name}"
            ),
            Ok(Outcome::Removed) => assert!(log.contains("was removed during the check"), "{name}"),
            Ok(Outcome::Held {
                teacher,
                category,
                confidence,
            }) => {
                let confidence = number::to_fixed(confidence, 2);
                let ours = format!(
                    "[ai-moderation] auto-held {} ({category}, {confidence})",
                    case.id
                );
                assert_eq!(log, ours, "{name}");
                let refreshed =
                    json!([[case.id], "aiModeration", { "home": true, "teachers": teacher }]);
                assert_eq!(case.refreshed, [refreshed], "{name}");
                continue;
            }
        }
        assert!(case.refreshed.is_empty(), "{name}");
    }
}
