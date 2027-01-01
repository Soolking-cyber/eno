#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use eno_core::cx::Config;
use eno_db::sqlx::{Connection, PgConnection};
use eno_db::{DbConfig, RoleCheck};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::*;

/// What `oracle/pure.ts` recorded from the pure functions of `sort.ts`.
const PURE: &str = include_str!("../../tests/fixtures/shared-lib_fb-import-1-pure.jsonl");
const CHIPS: &str = include_str!("../../tests/fixtures/shared-lib_fb-import-1-chips.jsonl");
/// What `oracle/sort.ts` recorded: runs of `sortPendingItems` with the rows they left, the calls of `translateText`, and each
/// question as the SHA-256 of the request to the stand-in, with its answer.
const RUNS: [&str; 2] = [
    include_str!("../../tests/fixtures/shared-lib_fb-import-1-sort-1.jsonl"),
    include_str!("../../tests/fixtures/shared-lib_fb-import-1-sort-2.jsonl"),
];
const TRANSLATIONS: &str =
    include_str!("../../tests/fixtures/shared-lib_fb-import-1-translate.jsonl");
const REQUESTS: [&str; 2] = [
    include_str!("../../tests/fixtures/shared-lib_fb-import-1-requests-1.jsonl"),
    include_str!("../../tests/fixtures/shared-lib_fb-import-1-requests-2.jsonl"),
];
/// What `oracle/backup.ts` recorded: Luna fails, and Gemini answers `replies`, where null is a failure. Each question is the SHA-256 of
/// what `generateContent` got, with its photo.
const BACKUP: &str = include_str!("../../tests/fixtures/shared-lib_fb-import-1-backup.jsonl");
const DUMP: &str = include_str!("../../tests/fixtures/shared-lib_fb-import-1-dump.sql");

fn shelf_of(v: &Value) -> Shelf {
    let listing_type = ["sell", "rent"]
        .into_iter()
        .find(|t| v["listingType"] == *t)
        .unwrap();
    Shelf {
        category_slug: v["categorySlug"].as_str().unwrap().to_owned(),
        subcategory_slug: v["subcategorySlug"].as_str().map(str::to_owned),
        listing_type,
    }
}

#[test]
fn the_pure_functions_answer_as_the_typescript() {
    let mut seen = 0;
    for line in PURE.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let a = &case["a"];
        let got = match case["f"].as_str().unwrap() {
            "categories" => json!(import_categories()),
            "shelf" => json!(valid_shelf(a)),
            "check" => json!(after_vehicle_check(shelf_of(&a[0]), &a[1])),
            "needs" => json!(needs_vehicle_check(&Shelf {
                category_slug: a[0].as_str().unwrap().to_owned(),
                subcategory_slug: a[1].as_str().map(str::to_owned),
                listing_type: "sell",
            })),
            "problem" => json!(text_problem(a[0].as_str().unwrap(), a[1].as_str().unwrap())),
            _ => continue,
        };
        assert_eq!(got, case["out"], "{line}");
        seen += 1;
    }
    assert!(seen > 200, "{seen}");
}

#[test]
fn a_shelf_without_posts_is_not_filed_one_level_up() {
    for shelf in eno_base::taxonomy::POST_HIDDEN_ON_MARKETPLACE {
        let (category, sub) = shelf.split_once('/').unwrap();
        assert!(import_categories().contains(&category));
        let of = |sub| valid_shelf(&json!({ "category": category, "subcategory": sub }));
        assert_eq!(of(sub), None, "{shelf}");
        assert_eq!(of("made-up").unwrap().subcategory_slug, None);
    }
}

#[test]
fn chips_as_the_typescript() {
    // Recorded in 2026, when 2027 was the newest model year on sale and 2028 was refused: both move with the calendar.
    let since = time::OffsetDateTime::now_utc().year() - 2026;
    let mut seen = 0;
    for line in CHIPS.lines() {
        let line = line
            .replace("\"year\":2028", &format!("\"year\":{}", 2028 + since))
            .replace("\"year\":2027", &format!("\"year\":{}", 2027 + since));
        let case: Value = serde_json::from_str(&line).unwrap();
        let (category, sub) = (case["c"].as_str().unwrap(), case["s"].as_str());
        let facets = askable_facets_for(category, sub);
        let ranges = range_facets_for(category, sub);
        let schema = chip_schema(&facets, &ranges);
        // The order of the keys reaches the model.
        assert_eq!(
            json::stringify(&schema).unwrap(),
            json::stringify(&case["schema"]).unwrap(),
            "{category} {sub:?}"
        );
        for pair in case["out"].as_array().unwrap() {
            let got = valid_chips(&pair[0], &facets, &ranges);
            assert_eq!(json!(got), pair[1], "{category} {sub:?} {}", pair[0]);
            seen += 1;
        }
    }
    assert!(seen > 200, "{seen}");
}

/// A stand-in for OpenAI on this machine: it answers the recorded questions and notes any other.
async fn stand_in() -> (Config, Arc<Mutex<Vec<String>>>) {
    let answers: HashMap<String, (u64, Option<String>)> = REQUESTS
        .iter()
        .flat_map(|file| file.lines())
        .map(|line| {
            let v: Value = serde_json::from_str(line).unwrap();
            let text = v["text"].as_str().map(str::to_owned);
            (
                v["sha"].as_str().unwrap().to_owned(),
                (v["status"].as_u64().unwrap(), text),
            )
        })
        .collect();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let unknown = Arc::new(Mutex::new(Vec::new()));
    let noted = unknown.clone();
    let answers = Arc::new(answers);
    tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let (answers, noted) = (answers.clone(), noted.clone());
            tokio::spawn(async move {
                let mut got = Vec::new();
                let mut buffer = [0; 4096];
                let body = loop {
                    let n = socket.read(&mut buffer).await.unwrap();
                    if n == 0 {
                        return;
                    }
                    got.extend_from_slice(&buffer[..n]);
                    let Some(end) = got.windows(4).position(|w| w == b"\r\n\r\n") else {
                        continue;
                    };
                    let head = String::from_utf8_lossy(&got[..end]).to_lowercase();
                    let length: usize = head
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length:"))
                        .unwrap()
                        .trim()
                        .parse()
                        .unwrap();
                    if got.len() >= end + 4 + length {
                        assert!(head.starts_with("post /v1/responses "), "{head}");
                        assert!(head.contains("content-type: application/json"), "{head}");
                        assert!(head.contains("authorization: bearer sk-xxxx"), "{head}");
                        break got[end + 4..].to_vec();
                    }
                };
                let sha: String = Sha256::digest(&body)
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect();
                let (status, text) = answers.get(&sha).cloned().unwrap_or_else(|| {
                    noted
                        .lock()
                        .unwrap()
                        .push(String::from_utf8_lossy(&body).into_owned());
                    (599, None)
                });
                let answer = json!({ "status": "completed", "output": [
                    { "type": "reasoning" },
                    { "type": "message", "content": [{ "type": "output_text", "text": text }] },
                ] })
                .to_string();
                let reply = format!(
                    "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}",
                    answer.len()
                );
                socket.write_all(reply.as_bytes()).await.unwrap();
            });
        }
    });
    // Made here: no key-shaped text in a committed file.
    let config = Config::new([
        (
            "OPENAI_API_KEY".to_owned(),
            format!("sk-{}", "x".repeat(24)),
        ),
        (
            "CLASSROOM_TUTOR_STANDIN_URL".to_owned(),
            format!("http://127.0.0.1:{port}"),
        ),
    ]);
    (config, unknown)
}

/// The real Luna call against the stand-in; no Gemini, no photo, and a budget of `calls`.
struct Test {
    openai: Option<OpenAiConfig>,
    calls: usize,
    charged: AtomicUsize,
    photos: Mutex<Vec<String>>,
}

impl Test {
    fn new(config: &Config, calls: usize) -> Self {
        Self {
            openai: open_ai_config(config, &Fetch::public().unwrap()),
            calls,
            charged: AtomicUsize::new(0),
            photos: Mutex::default(),
        }
    }
}

impl Brain for Test {
    fn ready(&self) -> bool {
        self.openai.is_some()
    }

    async fn charge(&self) -> bool {
        self.charged.fetch_add(1, Ordering::SeqCst) < self.calls
    }

    async fn photo(&self, url: &str) -> Option<String> {
        self.photos.lock().unwrap().push(url.to_owned());
        None
    }

    async fn luna(&self, q: Question<'_>) -> Result<String, ErrorInfo> {
        ask_luna(self.openai.as_ref(), q.system, q.schema, q.listing, q.photo)
            .await
            .map_err(|error| failed("Error", error.to_string()))
    }

    async fn gemini(&self, _: Question<'_>) -> Result<String, ErrorInfo> {
        Err(failed("Error", "gemini_off"))
    }
}

#[tokio::test]
async fn translations_as_the_typescript() {
    let (config, unknown) = stand_in().await;
    let mut seen = 0;
    for line in TRANSLATIONS.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let off = case["off"] == true;
        let none = Config::default();
        let brain = Test::new(if off { &none } else { &config }, usize::MAX);
        let a = &case["a"];
        let field = if a[1] == "title" {
            Field::Title
        } else {
            Field::Description
        };
        let lang = if a[2] == "vi" { Lang::Vi } else { Lang::En };
        let got = translate_with(&brain, a[0].as_str().unwrap(), field, lang).await;
        assert_eq!(json!(got), case["answer"], "{a}");
        seen += 1;
    }
    assert_eq!(seen, 29);
    assert_eq!(*unknown.lock().unwrap(), Vec::<String>::new());
}

#[tokio::test]
async fn a_refused_budget_translates_nothing() {
    let (config, unknown) = stand_in().await;
    let brain = Test::new(&config, 0);
    assert_eq!(
        translate_with(&brain, "chair", Field::Title, Lang::Vi).await,
        None
    );
    assert!(unknown.lock().unwrap().is_empty());
}

/// The database of `fleetdb shared-lib_fb-import-1` in `ENO_FB_IMPORT_DB`. It is emptied.
async fn throwaway() -> (Db, PgConnection) {
    let url = std::env::var("ENO_FB_IMPORT_DB").unwrap();
    assert!(
        url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    let admin = PgConnection::connect(&url).await.unwrap();
    (Db::connect(&config).await.unwrap(), admin)
}

async fn seed(admin: &mut PgConnection, line: &Value) {
    for sql in line["seed"].as_array().unwrap() {
        let sql = sqlx::AssertSqlSafe(sql.as_str().unwrap().to_owned());
        sqlx::raw_sql(sql).execute(&mut *admin).await.unwrap();
    }
}

async fn state(admin: &mut PgConnection) -> Value {
    let text: String = sqlx::query_scalar(DUMP).fetch_one(admin).await.unwrap();
    serde_json::from_str(&text).unwrap()
}

/// Both tests empty the same database.
static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_runs_and_rows_as_the_typescript() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let (db, mut admin) = throwaway().await;
    let (config, unknown) = stand_in().await;
    let lines = RUNS
        .iter()
        .flat_map(|file| file.lines())
        .map(|l| serde_json::from_str::<Value>(l).unwrap());
    let mut runs = 0;
    let mut rows = Value::Null;
    let mut photos = Vec::new();
    for line in lines {
        if line.get("seed").is_some() {
            seed(&mut admin, &line).await;
            continue;
        }
        // The last seed has no key, as the run without one.
        let no_ai = line["answer"]["stoppedBy"] == "no_ai";
        let none = Config::default();
        let brain = Test::new(if no_ai { &none } else { &config }, usize::MAX);
        let limit = u32::try_from(line["limit"].as_u64().unwrap()).unwrap();
        let got = sort_with(&db, &brain, limit).await.unwrap();
        assert_eq!(json!(got), line["answer"], "run {runs}");
        if !line["state"].is_null() {
            rows = line["state"].clone();
        }
        assert_eq!(state(&mut admin).await, rows, "rows after run {runs}");
        photos.extend(brain.photos.into_inner().unwrap());
        runs += 1;
    }
    assert_eq!(runs, 4);
    assert_eq!(photos, ["https://127.0.0.1/x.jpg"]);
    assert_eq!(*unknown.lock().unwrap(), Vec::<String>::new());
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_refused_budget_stops_the_run_and_leaves_the_rest_raw() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let (db, mut admin) = throwaway().await;
    let (config, _) = stand_in().await;
    let first: Value = serde_json::from_str(RUNS[0].lines().next().unwrap()).unwrap();
    seed(&mut admin, &first).await;
    let brain = Test::new(&config, 0);
    let got = sort_with(&db, &brain, 100).await.unwrap();
    assert_eq!(
        got,
        SortRun {
            sorted: 0,
            stopped_by: Some(Stopped::Budget)
        }
    );
    // One chunk of four asked, and nothing after it.
    assert_eq!(brain.charged.load(Ordering::SeqCst), 4);
    let rows = state(&mut admin).await;
    let raw = rows["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["status"] == "raw")
        .count();
    assert_eq!(raw, 17);
    // The job whose items are all sorted is ready all the same.
    let done = rows["jobs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|j| j["k"] == "done")
        .unwrap();
    assert_eq!(done["status"], "ready");
}

/// Luna always fails here, and Gemini gives the answers of the recording.
struct Backup {
    replies: Mutex<VecDeque<Option<String>>>,
    asked: Mutex<Vec<Value>>,
    photo: Option<String>,
}

impl Backup {
    fn new(case: &Value) -> Self {
        let replies = case["replies"].as_array().unwrap().iter();
        Self {
            replies: Mutex::new(replies.map(|r| r.as_str().map(str::to_owned)).collect()),
            asked: Mutex::default(),
            photo: case["asked"][0]["photo"].as_str().map(str::to_owned),
        }
    }

    fn check(self, case: &Value) {
        assert_eq!(json!(self.asked.into_inner().unwrap()), case["asked"]);
        assert_eq!(
            json!(self.replies.into_inner().unwrap().len()),
            case["left"]
        );
    }
}

impl Brain for Backup {
    fn ready(&self) -> bool {
        true
    }

    async fn charge(&self) -> bool {
        true
    }

    async fn photo(&self, _: &str) -> Option<String> {
        self.photo.clone()
    }

    async fn luna(&self, _: Question<'_>) -> Result<String, ErrorInfo> {
        Err(failed("Error", "luna_500"))
    }

    async fn gemini(&self, q: Question<'_>) -> Result<String, ErrorInfo> {
        let request = gemini_request(q);
        let request = json!({
            "model": request.model, "contents": request.contents, "config": request.config,
        });
        let digest = Sha256::digest(json::stringify(&request).unwrap());
        let sha: String = digest.iter().map(|b| format!("{b:02x}")).collect();
        self.asked
            .lock()
            .unwrap()
            .push(json!({ "sha": sha, "photo": q.photo }));
        let reply = self.replies.lock().unwrap().pop_front().flatten();
        reply.ok_or_else(|| failed("Error", "503"))
    }
}

fn backups(op: &str) -> Vec<Value> {
    let cases = BACKUP.lines().map(|l| serde_json::from_str(l).unwrap());
    cases.filter(|case: &Value| case["op"] == op).collect()
}

#[tokio::test]
async fn gemini_is_asked_what_the_typescript_asks_and_twice_at_most() {
    let cases = backups("translate");
    assert_eq!(cases.len(), 6);
    for case in cases {
        let brain = Backup::new(&case);
        let text = case["a"][0].as_str().unwrap();
        let got = translate_with(&brain, text, Field::Title, Lang::Vi).await;
        assert_eq!(json!(got), case["answer"], "{case}");
        brain.check(&case);
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn gemini_sorts_as_in_the_typescript_when_luna_fails() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let (db, mut admin) = throwaway().await;
    let cases = backups("sort");
    assert_eq!(cases.len(), 7);
    for case in cases {
        seed(&mut admin, &case).await;
        let brain = Backup::new(&case);
        let got = sort_with(&db, &brain, 5).await.unwrap();
        assert_eq!(json!(got), case["answer"], "{case}");
        assert_eq!(state(&mut admin).await, case["state"], "{case}");
        brain.check(&case);
    }
}

/// The photo process, which here turns the bytes around.
struct Turned;

impl Pixels for Turned {
    async fn thumbnail(&self, bytes: &[u8]) -> Result<Vec<u8>, PhotoError> {
        if bytes == b"404" {
            return Err(PhotoError::Unavailable("no free place".to_owned()));
        }
        Ok(bytes.iter().rev().copied().collect())
    }
}

/// OpenAI, which fails, Claude, which answers, and a host of photos, all on one port. It notes the paths.
async fn everybody() -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let noted = seen.clone();
    tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut got = Vec::new();
            let mut buffer = [0; 4096];
            let (path, body) = loop {
                let n = socket.read(&mut buffer).await.unwrap();
                got.extend_from_slice(&buffer[..n]);
                let Some(end) = got.windows(4).position(|w| w == b"\r\n\r\n") else {
                    assert!(n > 0, "half a question");
                    continue;
                };
                let head = String::from_utf8_lossy(&got[..end]).to_lowercase();
                let length = head
                    .lines()
                    .find_map(|l| l.strip_prefix("content-length:"))
                    .map_or(0, |l| l.trim().parse().unwrap());
                if got.len() >= end + 4 + length {
                    let path = head.split(' ').nth(1).unwrap().to_owned();
                    break (path, String::from_utf8_lossy(&got[end + 4..]).into_owned());
                }
            };
            let (status, answer) = match path.as_str() {
                "/v1/messages" => {
                    assert!(body.contains("eno.vn"), "{body}");
                    let text = json!({ "text": " Ghế " }).to_string();
                    let answer = json!({
                        "id": "m", "type": "message", "role": "assistant", "model": "c", "stop_reason": "end_turn",
                        "content": [{ "type": "text", "text": text }], "usage": { "input_tokens": 1, "output_tokens": 1 },
                    });
                    (200, answer.to_string())
                }
                "/photo" => (200, "abc".to_owned()),
                "/moved" => (302, String::new()),
                "/no-place" => (200, "404".to_owned()),
                "/gone" => (404, "abc".to_owned()),
                _ => (500, "{}".to_owned()),
            };
            noted.lock().unwrap().push(path);
            let reply = format!(
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\nlocation: /photo\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}",
                answer.len()
            );
            socket.write_all(reply.as_bytes()).await.unwrap();
        }
    });
    (address, seen)
}

/// The one test of [`Live`]: its clients are kept for the life of the process, with the settings of the first call.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_brain_of_the_server() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let (db, mut admin) = throwaway().await;
    let clear = "DELETE FROM rl_window";
    sqlx::query(clear).execute(&mut admin).await.unwrap();
    let (address, seen) = everybody().await;
    let config = Config::new([
        (
            "OPENAI_API_KEY".to_owned(),
            format!("sk-{}", "x".repeat(24)),
        ),
        ("CLASSROOM_TUTOR_STANDIN_URL".to_owned(), address.clone()),
        ("ANTHROPIC_API_KEY".to_owned(), "none".to_owned()),
        ("ANTHROPIC_BASE_URL".to_owned(), address.clone()),
    ]);
    let cx = Cx {
        db,
        fetch: Fetch::inside(eno_fetch::HangUp::Fails, &[&address]).unwrap(),
        bridge: eno_bridge::Bridge::new("http://127.0.0.1:9", &"s".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(config),
    };

    // Two calls, one client: a new one each time would ask Google for a new token each time.
    let (first, second) = (Live::new(&cx, Some(&Turned)), Live::new(&cx, Some(&Turned)));
    let claude = |live: &Live<'_, Turned>| live.gemini.clone().unwrap().claude.unwrap();
    assert!(Arc::ptr_eq(&claude(&first), &claude(&second)));

    assert!(first.ready());
    let photo = async |path: &str| first.photo(&format!("{address}{path}")).await;
    assert_eq!(photo("/photo").await, Some(base64::encode(b"cba")));
    assert_eq!(photo("/moved").await, Some(base64::encode(b"cba")));
    assert_eq!(photo("/gone").await, None);
    // The item is sorted by its words, as with a photo that does not load; a person looks at the draft.
    assert_eq!(photo("/no-place").await, None);
    assert_eq!(first.photo("http://127.0.0.1:9/elsewhere").await, None);
    seen.lock().unwrap().clear();

    // Luna fails, Claude answers in its place, and the call is charged.
    let got = translate_text(&cx, "chair", Field::Title, Lang::Vi).await;
    assert_eq!(got.as_deref(), Some("Ghế"));
    assert_eq!(*seen.lock().unwrap(), ["/v1/responses", "/v1/messages"]);
    let charged = "SELECT count(*) FROM rl_window";
    let charged: i64 = sqlx::query_scalar(charged)
        .fetch_one(&mut admin)
        .await
        .unwrap();
    assert_eq!(charged, 2);
}

/// The report's route and the cron spawn these.
#[allow(dead_code)]
fn the_futures_are_send(cx: &Cx) {
    fn send<T: Send>(_: T) {}
    send(sort_pending_items(cx, &NoPhoto, 1));
    send(translate_text(cx, "", Field::Title, Lang::En));
}
