//! The four files under `/api/upload` against what TypeScript answered, asked of the storage and left in the tables (`oracle/route.ts`), and
//! the form against Bun's (`oracle/forms.ts`). There the caller was mocked; here a token carries the same `sub`.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::{
    collections::HashMap,
    fs,
    io::{Read, Write},
    net::TcpListener,
    os::unix::fs::PermissionsExt,
    path::Path,
    sync::Mutex,
    thread,
};

use axum::{
    body::{Body, to_bytes},
    handler::Handler,
    http::Method,
    routing::any_service,
};
use eno_base::image_hash::Grey;
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig, RoleCheck, sqlx};
use eno_fetch::{Fetch, HangUp, storage::Storage};
use eno_photos::PhotoError;
use eno_trust::media::{Normalized, Region};
use eno_trust::video_transcode::WorkDir;
use js_compat::base64;
use regress::Regex;
use serde::Deserialize;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};

use super::*;
use crate::routes::{upload_video_complete, upload_video_sign, upload_video_transcode};

const NOWHERE: &str = "postgresql://nobody@127.0.0.1:1/none";
const A: &str = "00000000-0000-4000-8000-00000000000a";
const FFMPEG: &str = include_str!("../../../eno-trust/tests/fixtures/area-upload-1-ffmpeg.sh");

/// A photo becomes `W:` and its bytes.
#[derive(Clone)]
struct Fake;

impl Grey for Fake {
    async fn grey_9_by_8(&self, _: &[u8]) -> Result<Vec<u8>, PhotoError> {
        Err(PhotoError::Refused("no hash here".to_owned()))
    }
}

impl Pixels for Fake {
    async fn on_white(&self, photo: &[u8], _: u32) -> Result<Normalized, PhotoError> {
        if memmem::find(photo, b"GONE").is_some() {
            return Err(PhotoError::Unavailable("no free place".to_owned()));
        }
        if memmem::find(photo, b"BROKEN").is_some() {
            return Err(PhotoError::Refused("broken".to_owned()));
        }
        if memmem::find(photo, b"SLOW").is_some() {
            tokio::time::sleep(Duration::from_millis(1500)).await;
        }
        Ok(Normalized {
            png: photo.to_vec(),
            width: 100,
            height: 50,
        })
    }
    async fn grey(&self, _: &[u8], _: Region) -> Result<Vec<u8>, PhotoError> {
        Err(PhotoError::Refused("no ink here".to_owned()))
    }
    async fn webp(&self, png: &[u8], _: u8) -> Result<Vec<u8>, PhotoError> {
        Ok([b"W:", png].concat())
    }
    async fn small_webp(&self, _: &[u8], _: u32, _: u8) -> Result<Vec<u8>, PhotoError> {
        Err(PhotoError::Refused("not asked".to_owned()))
    }
}

// ── The form ──

/// `Buffer.from(text, 'latin1')`: the last byte of each character.
fn latin1(text: &str) -> Vec<u8> {
    text.chars().map(|c| c as u8).collect()
}

/// `AREA_UPLOAD_1_FORMS=<file>`: the whole recording too.
#[test]
fn a_form_is_read_as_bun_reads_it() {
    let mut lines = include_str!("../../tests/fixtures/area-upload-1-forms.jsonl").to_owned();
    if let Ok(file) = std::env::var("AREA_UPLOAD_1_FORMS") {
        lines += &fs::read_to_string(file).unwrap();
    }
    let (mut count, mut texts, mut wrong) = (0, 0, Vec::new());
    for line in lines.lines() {
        let (kind, body, expected): (String, String, Value) = serde_json::from_str(line).unwrap();
        let headers = HeaderMap::from_iter([(header::CONTENT_TYPE, kind.parse().unwrap())]);
        let ours = match Shape::of(&headers) {
            Some(Shape::Parts(boundary)) => fields(&boundary, &latin1(&body)),
            // The route answers without a look at it, which is right as long as Bun finds no file (it would have a third entry).
            Some(Shape::Texts) => {
                let fields = expected.as_array().unwrap();
                assert!(
                    fields
                        .iter()
                        .all(|field| field.as_array().unwrap().len() == 2)
                );
                texts += 1;
                Some(expected.clone())
            }
            None => None,
        };
        let ours = json!(ours);
        if ours != expected {
            wrong.push(format!("{line}\n   {ours}"));
        }
        count += 1;
    }
    let first = wrong.iter().take(8).cloned().collect::<Vec<_>>().join("\n");
    assert!(wrong.is_empty(), "{} of {count}:\n{first}", wrong.len());
    assert!(count >= 180 && texts >= 2, "{count} {texts}");
}

/// All fields of a form: the text of one, or the type and the size of a file.
fn fields(boundary: &[u8], body: &[u8]) -> Option<Value> {
    let mut all = Vec::new();
    multipart(boundary, body, |name, field| {
        let name = String::from_utf8_lossy(name);
        all.push(match field {
            Field::Text(text) => json!([name, String::from_utf8_lossy(text)]),
            Field::File { kind, bytes } => {
                let kind = if img_allowed(&kind) { &*kind } else { "" };
                json!([name, kind, bytes.len()])
            }
        });
    })?;
    Some(all.into())
}

/// ⛔ No list of them all.
#[test]
fn of_a_million_fields_only_what_is_asked_for_stays() {
    const MANY: usize = 1_000_000;
    let part = |head: &str, text: &str| {
        format!("--b\r\ncontent-disposition: form-data; {head}\r\n\r\n{text}\r\n")
    };
    let mut body = part("name=\"a\"", "") + &part("name=\"kind\"", "avatar");
    body += &part("name=\"files\"; filename=\"1\"", "one");
    body += &part("name=\"files\"", "a text is no file");
    body = body.repeat(MANY / 4) + "--b--\r\n";
    let form = Form::read(b"b", &body.into(), FILES_OF_GUEST).unwrap();
    assert_eq!((form.sent, form.files.len()), (MANY / 4, FILES_OF_GUEST));
    assert_eq!(form.texts, [("kind", "avatar".to_owned())]);
    assert_eq!((form.text("kind"), form.text("seller")), ("avatar", ""));
}

/// A text of any length is cut, and what is left is still a value nobody knows.
#[test]
fn a_long_text_is_not_kept() {
    let text = |text: String| {
        let body =
            format!("--b\r\ncontent-disposition: form-data; name=\"kind\"\r\n\r\n{text}\r\n--b--");
        let form = Form::read(b"b", &body.into(), FILES_OF_GUEST).unwrap();
        form.text("kind").to_owned()
    };
    assert_eq!(text("x".repeat(1024)), "x".repeat(1024));
    assert_eq!(text("x".repeat(5_000_000)).len(), 1024);
    assert_eq!(text(format!("avatar{}", " ".repeat(2000))).len(), 1024);
}

#[test]
fn a_form_takes_room_by_its_size_and_the_largest_fits() {
    let sized =
        |size: &str| HeaderMap::from_iter([(header::CONTENT_LENGTH, size.parse().unwrap())]);
    let (guest, person) = (max_body(FILES_OF_GUEST), max_body(FILES_OF_PERSON));
    assert_eq!(weight(&sized("1"), guest), 1);
    assert_eq!(weight(&sized("1048577"), guest), 2);
    // More is refused before it is read; one that does not say may be the largest.
    for headers in [sized("999999999999"), sized("many"), HeaderMap::new()] {
        assert_eq!(weight(&headers, guest), 37);
        assert_eq!(weight(&headers, person), 64);
    }
    assert!(weight(&HeaderMap::new(), person) as usize <= LARGEST);
    assert!(weight(&HeaderMap::new(), guest) as usize <= ROOM_OF_GUESTS);
}

// ── A server on this machine: the storage, and the auth server ──

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Stored {
    status: Option<u16>,
    body: String,
    whole: bool,
    /// Hangs up without an answer. Not in the recording.
    cut: bool,
}

#[derive(Clone, Deserialize)]
struct Refused {
    status: u16,
    body: String,
}

#[derive(Default)]
struct World {
    account: String,
    stored: HashMap<String, Stored>,
    fail: HashMap<String, Refused>,
    asks: Vec<Value>,
}

type Shared = Arc<Mutex<World>>;

fn sha(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// `§n§` stands for n letters.
fn bytes(text: &str) -> Vec<u8> {
    let mut parts = text.split('§');
    let mut out = latin1(parts.next().unwrap());
    while let (Some(n), Some(rest)) = (parts.next(), parts.next()) {
        out.resize(out.len() + n.parse::<usize>().unwrap(), b'x');
        out.extend(latin1(rest));
    }
    out
}

struct Asked {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

fn read_request(stream: &mut impl Read) -> Option<Asked> {
    let (mut head, mut one) = (Vec::new(), [0]);
    while !head.ends_with(b"\r\n\r\n") {
        if stream.read(&mut one).ok()? == 0 {
            return None;
        }
        head.push(one[0]);
    }
    let head = String::from_utf8(head).unwrap();
    let mut lines = head.lines();
    let mut first = lines.next()?.split(' ');
    let headers: HashMap<_, _> = lines
        .filter_map(|line| line.split_once(": "))
        .map(|(name, value)| (name.to_ascii_lowercase(), value.to_owned()))
        .collect();
    let size = headers.get("content-length");
    let mut body = vec![0; size.map_or(0, |size| size.parse().unwrap())];
    stream.read_exact(&mut body).ok()?;
    Some(Asked {
        method: first.next()?.to_owned(),
        path: first.next()?.to_owned(),
        headers,
        body,
    })
}

/// None: it hangs up. As `Bun.serve` in `oracle/route.ts`.
fn answer(world: &mut World, names: &Names, asked: &Asked) -> Option<(u16, Vec<u8>)> {
    let json = |status, text: &str| Some((status, text.as_bytes().to_vec()));
    if asked.path.starts_with("/auth/v1/") {
        return json(200, &json!({ "id": world.account }).to_string());
    }
    let header = |name: &str| asked.headers.get(name);
    let said = |name: &str, value: &str| header(name).is_some_and(|known| known == value);
    let upload = asked.method == "POST" && !asked.path.contains("/upload/sign/");
    let body = if upload {
        json!([
            header("content-type"),
            header("cache-control"),
            header("x-upsert"),
            sha(&asked.body)
        ])
    } else {
        names.plain(&String::from_utf8_lossy(&asked.body)).into()
    };
    let key = said("apikey", "k") && said("authorization", "Bearer k");
    let path = names.plain(&asked.path);
    world
        .asks
        .push(json!([asked.method, path, key, header("range"), body]));
    let kind = match (&*asked.method, upload) {
        ("DELETE", _) => "remove",
        (_, true) => "upload",
        ("POST", _) => "sign",
        _ => "get",
    };
    if let Some(refused) = world.fail.get(kind) {
        return json(refused.status, &refused.body);
    }
    let file = asked.path.rsplit('/').next().unwrap();
    match kind {
        "remove" => return json(200, r#"[{"name":"x"}]"#),
        "upload" => return json(200, r#"{"Key":"x","Id":"y"}"#),
        "sign" => {
            let url = format!("/object/upload/sign/listing-videos/{file}?token=TOK.en-1");
            return json(200, &json!({ "url": url }).to_string());
        }
        _ => {}
    }
    let Some(stored) = world.stored.get(file) else {
        return json(400, r#"{"statusCode":"404","message":"Object not found"}"#);
    };
    if stored.cut {
        return None;
    }
    let mut body = bytes(&stored.body);
    if header("range").is_some() && !stored.whole && stored.status.is_none() {
        if body.is_empty() {
            return json(416, "{}");
        }
        body.truncate(16);
        return Some((206, body));
    }
    Some((stored.status.unwrap_or(200), body))
}

fn server(world: Shared) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let names = Names::new(&base);
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let Some(asked) = read_request(&mut stream) else {
                continue;
            };
            let Some((status, body)) = answer(&mut world.lock().unwrap(), &names, &asked) else {
                continue;
            };
            let size = body.len();
            let head = format!(
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {size}\r\n\r\n"
            );
            // The route may hang up as soon as it has seen enough.
            let _ = stream.write_all(&[head.as_bytes(), &body].concat());
        }
    });
    base
}

/// What differs from run to run, by a word for it.
struct Names {
    origin: String,
    file: Regex,
    token: Regex,
    time: Regex,
}

impl Names {
    fn new(origin: &str) -> Self {
        let regex = |text| Regex::new(text).unwrap();
        Self {
            origin: origin.to_owned(),
            file: regex(r"\b\d{13}-[a-z0-9]{1,6}((?:-i[dl]{2}-\d+x\d+)?)\.(mp4|webm|mov|webp)"),
            token: regex(r#"\b\d{13}-[a-z0-9]{1,8}(?=\\?")"#),
            time: regex(r#"startedAt\\":\d{13}"#),
        }
    }

    fn plain(&self, text: &str) -> String {
        let text = text
            .replace(&self.origin, "ORIGIN")
            .replace("1792300000000-abc123.mp4", "<P>")
            .replace("1792300000001-zzz999.mov", "<Q>");
        let text = self.file.replace_all(&text, "<new$1.$2>");
        let text = self.token.replace_all(&text, "<token>");
        self.time.replace_all(&text, r#"startedAt\":<now>"#)
    }
}

// ── The routes ──

fn cx(database: &str, base: &str, ffmpeg: Option<&Path>) -> Cx {
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    let mut settings = vec![
        ("NEXT_PUBLIC_SUPABASE_URL".to_owned(), base.to_owned()),
        (
            "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY".to_owned(),
            "k".to_owned(),
        ),
    ];
    settings.extend(ffmpeg.map(|path| ("FFMPEG_BIN".to_owned(), path.display().to_string())));
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::inside(HangUp::Fails, &[base]).unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"s".repeat(32)).unwrap(),
        storage: Some(Storage::new(base, Some(base), "k").unwrap()),
        config: Arc::new(Config::new(settings)),
    }
}

/// Our fault is told as our fault, checked or not: "Upload failed" and not a list of bad photos. No database and no storage is asked.
#[tokio::test]
async fn without_the_photo_process_no_photo_is_called_bad() {
    let form = |kind: &str| {
        let head = "--b\r\ncontent-disposition: form-data; name=";
        let file = "content-type: image/jpeg\r\n\r\n\u{0}GONE\r\n--b--\r\n";
        let body =
            format!("{head}\"kind\"\r\n\r\n{kind}\r\n{head}\"files\"; filename=\"1\"\r\n{file}");
        let body = body.replace('\u{0}', "JPEG");
        let mut bytes = body.into_bytes();
        let at = memmem::find(&bytes, b"JPEG").unwrap();
        bytes.splice(at..at + 4, *b"\xff\xd8\xff\xe0");
        Form::read(b"b", &bytes.into(), FILES_OF_GUEST).unwrap()
    };
    let there = Arc::new(());
    let batch = |kind| Batch {
        cx: cx(NOWHERE, "http://127.0.0.1:1", None),
        me: None,
        form: form(kind),
        visitor: Arc::downgrade(&there),
        unnoted: AtomicBool::new(false),
    };
    let said = "no photo could be made";
    let plain = batch("avatar").store(&Fake).await;
    assert_eq!(plain.unwrap_err().to_string(), said);
    let checked = batch("").checked(&Fake, Vec::new(), true).await;
    assert_eq!(checked.unwrap_err().to_string(), said);

    // A note that failed is not forgotten when the next one is written.
    let batch = batch("");
    batch.remember(&Ok(()));
    assert!(batch.still_there().is_ok());
    batch.remember(&Err(Error::Other("no".to_owned())));
    batch.remember(&Ok(()));
    assert!(batch.still_there().is_err());
}

#[tokio::test(start_paused = true)]
async fn an_answer_comes_before_the_proxy_gives_up() {
    let began = Instant::now();
    let late = in_time(began, std::future::pending::<Result<(), Error>>()).await;
    assert_eq!(late.unwrap_err().to_string(), "no answer in time");
    assert!(began.elapsed() < Duration::from_secs(100));
    // Time to note the files, once the photos have ended.
    assert!(ONE_REQUEST + Duration::from_secs(15) < ANSWER_WITHIN);
}

/// The third request of one address waits, holds no room, and keeps nobody else out.
#[tokio::test]
async fn two_uploads_of_one_visitor_at_a_time() {
    let hall = Hall::new();
    let first = hall.enter("a", true, 20).await.unwrap();
    let second = hall.enter("a", true, 1).await.unwrap();
    let soon = Duration::from_millis(50);
    assert!(
        tokio::time::timeout(soon, hall.enter("a", true, 1))
            .await
            .is_err()
    );
    assert_eq!(hall.of_guests.available_permits(), ROOM_OF_GUESTS - 21);
    drop(hall.enter("b", true, 10).await.unwrap());
    drop(first);
    drop(hall.enter("a", true, 1).await.unwrap());
    drop(second);
    drop(hall.enter("c", true, 1).await.unwrap());
    assert_eq!(hall.turns.lock().unwrap().len(), 1);
}

/// Somebody signed in sends the largest forms there are, and a second person does too: everybody else goes on.
#[tokio::test]
async fn large_forms_keep_nobody_else_waiting() {
    let hall = Hall::new();
    let soon = Duration::from_millis(50);
    let largest = u32::try_from(max_body(FILES_OF_PERSON) / MIB).unwrap();
    let _first = hall.enter("a", false, largest).await.unwrap();
    let mut next = Box::pin(hall.enter("a", false, 1));
    let mut second = Box::pin(hall.enter("b", false, largest));
    assert!(tokio::time::timeout(soon, &mut next).await.is_err());
    assert!(tokio::time::timeout(soon, &mut second).await.is_err());
    // Beside them there is room for two more, whoever came first.
    let small = u32::try_from(LARGE).unwrap();
    let c = tokio::time::timeout(soon, hall.enter("c", false, small)).await;
    let d = tokio::time::timeout(soon, hall.enter("d", false, small)).await;
    assert!(c.unwrap().is_ok() && d.unwrap().is_ok());
}

/// Two guests with the largest form: the second waits, and a person's form of any size does not.
#[tokio::test]
async fn guests_have_a_room_of_their_own() {
    let hall = Hall::new();
    let _first = hall.enter("a", true, 37).await.unwrap();
    let soon = Duration::from_millis(50);
    let second = hall.enter("b", true, 37);
    assert!(tokio::time::timeout(soon, second).await.is_err());
    let person = tokio::time::timeout(soon, hall.enter("c", false, 64)).await;
    drop(person.unwrap().unwrap());
}

/// Made here, so that no file holds text in the shape of a token.
fn token(sub: &str) -> String {
    let part = |value: Value| base64::encode_url(value.to_string().as_bytes());
    let claims = json!({ "exp": 4_102_444_800_u64, "sub": sub });
    let head = part(json!({ "alg": "HS256" }));
    format!("{head}.{}.{}", part(claims), part(json!("s")))
}

#[derive(Deserialize)]
struct Step {
    route: String,
    me: Option<String>,
    ct: Option<String>,
    body: Option<String>,
    #[serde(default)]
    query: String,
    /// While the job runs.
    #[serde(default)]
    between: Vec<String>,
}

impl Step {
    fn request(&self) -> Request {
        let path = match self.route.as_str() {
            "upload" => "/api/upload",
            "sign" => "/api/upload/video/sign",
            "complete" => "/api/upload/video/complete",
            _ => "/api/upload/video/transcode",
        };
        let mut request = Request::builder().uri(format!("{path}{}", self.query));
        if self.route != "poll" {
            request = request.method(Method::POST);
        }
        if let Some(me) = &self.me {
            request = request.header(header::AUTHORIZATION, format!("Bearer {}", token(me)));
        }
        if let Some(kind) = self.ct.as_deref().filter(|kind| !kind.is_empty()) {
            request = request.header(header::CONTENT_TYPE, kind);
        }
        let body = bytes(self.body.as_deref().unwrap_or_default());
        request.body(body.into()).unwrap()
    }
}

async fn ask(cx: &Cx, request: Request) -> (u16, HeaderMap, String) {
    ask_at(&service(cx), request).await
}

fn service(cx: &Cx) -> Router {
    let all = routes(Fake, Fake)
        .merge(upload_video_sign::routes())
        .merge(upload_video_complete::routes())
        .merge(upload_video_transcode::routes());
    all.with_state(cx.clone())
}

async fn ask_at(service: &Router, mut request: Request) -> (u16, HeaderMap, String) {
    let ip = ClientIp("203.0.113.9".into());
    request.extensions_mut().insert(ip);
    let answer = Handler::call(any_service(service.clone()), request, ()).await;
    let (head, body) = answer.into_parts();
    let body = to_bytes(body, 100_000).await.unwrap();
    let body = String::from_utf8(body.to_vec()).unwrap();
    (head.status.as_u16(), head.headers, body)
}

#[tokio::test]
async fn other_methods_answer_as_next_does() {
    let cx = cx(NOWHERE, "http://127.0.0.1:1", None);
    for (path, allow) in [
        ("/api/upload", "OPTIONS, POST"),
        ("/api/upload/video/sign", "OPTIONS, POST"),
        ("/api/upload/video/complete", "OPTIONS, POST"),
        ("/api/upload/video/transcode", "GET, HEAD, OPTIONS, POST"),
    ] {
        for method in [Method::GET, Method::PUT, Method::PATCH, Method::OPTIONS] {
            if method == Method::GET && allow.starts_with("GET") {
                continue;
            }
            let request = Request::builder().method(&method).uri(path);
            let (status, head, body) = ask(&cx, request.body(Body::empty()).unwrap()).await;
            let options = method == Method::OPTIONS;
            let expected = if options { 204 } else { 405 };
            assert_eq!((status, &*body), (expected, ""), "{method} {path}");
            if options {
                assert_eq!(head[header::ALLOW], allow);
            }
        }
    }
}

#[test]
fn the_limits_are_those_of_the_typescript_code() {
    let file = include_str!("../../../../contract/rate-limits.json");
    let file: Value = serde_json::from_str(file).unwrap();
    let sites = file["sites"].as_array().unwrap().iter();
    let ours = |site: &&Value| {
        let file = site["file"].as_str().unwrap();
        file.starts_with("src/app/api/upload/")
    };
    let sites: Vec<_> = sites
        .filter(ours)
        .map(|site| {
            assert_eq!(site["window"], "1 h");
            json!([site["bucket"], site["limit"], site["strict"]])
        })
        .collect();
    let ours = [
        PER_GUEST,
        PER_PERSON,
        upload_video_complete::LIMIT,
        upload_video_sign::LIMIT,
        upload_video_transcode::LIMIT,
        upload_video_transcode::POLL_LIMIT,
    ];
    let ours = ours.map(|limit| {
        assert_eq!(limit.window_sec, 3600);
        json!([limit.bucket, limit.max, limit.strict])
    });
    assert_eq!(sites, ours);
}

#[derive(Deserialize)]
struct Head {
    empty: String,
    left: String,
    known: Map<String, Value>,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    #[serde(default)]
    before: Vec<String>,
    #[serde(default)]
    after: Vec<String>,
    #[serde(default)]
    kv: Map<String, Value>,
    #[serde(default)]
    known: bool,
    #[serde(default)]
    stored: HashMap<String, Stored>,
    #[serde(default)]
    fail: HashMap<String, Refused>,
    steps: Vec<Step>,
    /// Status, whether it says when to come again, and the text.
    answers: Vec<(u16, bool, String)>,
    asks: Vec<Value>,
    left: Vec<String>,
}

struct Bench {
    url: String,
    admin: PgConnection,
    world: Shared,
    base: String,
    names: Names,
    dir: WorkDir,
}

/// `AREA_UPLOAD_1_DB` is `W/bin/fleetdb area-upload-1`: its tables are emptied.
async fn bench() -> Bench {
    let url = std::env::var("AREA_UPLOAD_1_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not the throwaway database"
    );
    let world = Shared::default();
    let base = server(world.clone());
    let dir = WorkDir::new("xt-", "test").unwrap();
    let ffmpeg = dir.file("ffmpeg");
    fs::write(&ffmpeg, FFMPEG).unwrap();
    fs::set_permissions(&ffmpeg, fs::Permissions::from_mode(0o755)).unwrap();
    Bench {
        admin: PgConnection::connect(&url).await.unwrap(),
        names: Names::new(&base),
        url,
        world,
        base,
        dir,
    }
}

impl Bench {
    async fn run(&mut self, sql: &str) {
        let sql = sql.replace("ORIGIN", &self.base);
        let sql = sqlx::raw_sql(AssertSqlSafe(sql));
        sql.execute(&mut self.admin).await.unwrap();
    }

    async fn keep(&mut self, kv: &Map<String, Value>) {
        for (key, value) in kv {
            let value = value.to_string().replace("ORIGIN", &self.base);
            sqlx::query("INSERT INTO kv_store (key, value, expires_at) VALUES ($1, $2::text::jsonb, now() + interval '1 hour')")
                .bind(key)
                .bind(value)
                .execute(&mut self.admin)
                .await
                .unwrap();
        }
    }

    async fn left(&mut self, head: &Head) -> Vec<String> {
        let rows = sqlx::query(AssertSqlSafe(head.left.clone()));
        let rows = rows.fetch_all(&mut self.admin).await.unwrap();
        let rows = rows.iter().map(|row| self.names.plain(row.get(0)));
        let mut rows: Vec<String> = rows
            .filter(|row| !row.starts_with(r#"["kv", "listing-photo:v2:sha:"#))
            .collect();
        rows.sort();
        rows
    }

    /// The answer, once the work after it has ended as well.
    async fn step(&mut self, step: &Step) -> (u16, bool, String) {
        let account = step.me.as_deref().filter(|me| me.len() == 36).unwrap_or(A);
        account.clone_into(&mut self.world.lock().unwrap().account);
        let cx = cx(&self.url, &self.base, Some(&self.dir.file("ffmpeg")));
        let (status, head, text) = ask(&cx, step.request()).await;
        if !step.between.is_empty() {
            // The claim is written, and the stand-in sleeps for a second.
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        for sql in &step.between {
            self.run(sql).await;
        }
        assert!(cx.db.shutdown(Duration::from_secs(20)).await);
        assert_eq!(head[header::CONTENT_TYPE], eno_guard::JSON_CONTENT_TYPE);
        let mut text = self.names.plain(&text);
        let again = head.get(header::RETRY_AFTER);
        if let Some(seconds) = again {
            let said = format!(r#""retryAfterSeconds":{}"#, seconds.to_str().unwrap());
            text = text.replace(&said, r#""retryAfterSeconds":0"#);
        }
        (status, again.is_some(), text)
    }

    async fn empty(&mut self, head: &Head) {
        self.run(&head.empty).await;
        let mut world = self.world.lock().unwrap();
        *world = World::default();
    }

    /// What differs from the recording.
    async fn play(&mut self, head: &Head, case: &Case) -> Option<String> {
        self.empty(head).await;
        self.keep(if case.known { &head.known } else { &case.kv })
            .await;
        {
            let mut world = self.world.lock().unwrap();
            world.stored.clone_from(&case.stored);
            world.fail.clone_from(&case.fail);
        }
        for sql in &case.before {
            self.run(sql).await;
        }
        let mut answers = Vec::new();
        for step in &case.steps {
            answers.push(self.step(step).await);
        }
        for sql in &case.after {
            self.run(sql).await;
        }
        let left = self.left(head).await;
        let asks = std::mem::take(&mut self.world.lock().unwrap().asks);
        let ours = json!([answers, asks, left]);
        let theirs = json!([case.answers, case.asks, case.left]);
        (ours != theirs).then(|| format!("{}\n ours   {ours}\n theirs {theirs}", case.name))
    }
}

/// `AREA_UPLOAD_1_FULL=<file>`: the whole recording too. One test for all, because they share the database.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_calls_and_rows_as_typescript() {
    let mut bench = bench().await;
    let mut files = vec![
        include_str!("../../tests/fixtures/area-upload-1-video.jsonl").to_owned(),
        include_str!("../../tests/fixtures/area-upload-1-job.jsonl").to_owned(),
        include_str!("../../tests/fixtures/area-upload-1-kept.jsonl").to_owned(),
        include_str!("../../tests/fixtures/area-upload-1-photos.jsonl").to_owned(),
    ];
    if let Ok(file) = std::env::var("AREA_UPLOAD_1_FULL") {
        files = vec![fs::read_to_string(file).unwrap()];
    }
    let (mut count, mut wrong, mut head) = (0, Vec::new(), None);
    for file in &files {
        let mut lines = file.lines();
        let first: Head = serde_json::from_str(lines.next().unwrap()).unwrap();
        for line in lines {
            let case: Case = serde_json::from_str(line).unwrap();
            wrong.extend(bench.play(&first, &case).await);
            count += 1;
        }
        head = Some(first);
    }
    let first = wrong.iter().take(12).cloned().collect::<Vec<_>>();
    let first = first.join("\n");
    assert!(wrong.is_empty(), "{} of {count}:\n{first}", wrong.len());
    assert!(count > 250, "{count}");
    println!("{count} cases");

    // What no recording holds. A body that is `null`.
    let head = head.unwrap();
    let step = |route: &str, body: &str| Step {
        route: route.to_owned(),
        me: Some(A.to_owned()),
        ct: None,
        body: Some(body.to_owned()),
        query: String::new(),
        between: Vec::new(),
    };
    bench.empty(&head).await;
    for (route, status, code) in [
        ("sign", 415, "bad_type"),
        ("complete", 400, "bad_path"),
        ("transcode", 400, "bad_path"),
    ] {
        for body in ["null", r#"{"type":{"toString":1},"path":{"toString":1}}"#] {
            let got = bench.step(&step(route, body)).await;
            assert_eq!(got, (status, false, format!(r#"{{"error":"{code}"}}"#)));
        }
    }
    // A form a person may send is too much from a guest, and one of texts alone is answered without reading them.
    let photo = "--b\r\ncontent-disposition: form-data; name=\"files\"; filename=\"a.jpg\"\r\n\r\n";
    let large = format!("{photo}§{}§\r\n--b--\r\n", max_body(FILES_OF_GUEST));
    let nothing = r#"{"urls":[],"failed":0}"#;
    for (me, kind, body, expected) in [
        (
            None,
            "multipart/form-data; boundary=b",
            &large,
            (500, r#"{"error":"Upload failed"}"#),
        ),
        (
            Some(A),
            "multipart/form-data; boundary=b",
            &large,
            (200, r#"{"urls":[],"failed":1,"reasons":["size"]}"#),
        ),
        (
            None,
            "application/x-www-form-urlencoded",
            &"a&".repeat(1_000_000),
            (200, nothing),
        ),
    ] {
        let mut step = step("upload", body);
        step.me = me.map(str::to_owned);
        step.ct = Some(kind.to_owned());
        let got = bench.step(&step).await;
        assert_eq!((got.0, &*got.2), expected, "{kind} {me:?}");
    }
    // A storage that hangs up.
    const PATH: &str = r#"{"path":"1792300000000-abc123.mp4"}"#;
    let owner = json!({ "vown:1792300000000-abc123.mp4": A });
    bench.keep(owner.as_object().unwrap()).await;
    let cut = Stored {
        cut: true,
        ..Stored::default()
    };
    let stored = HashMap::from([("1792300000000-abc123.mp4".to_owned(), cut)]);
    bench.world.lock().unwrap().stored = stored;
    let got = bench.step(&step("complete", PATH)).await;
    assert_eq!((got.0, &*got.2), (500, r#"{"error":"complete_failed"}"#));
    let got = bench.step(&step("transcode", PATH)).await;
    assert_eq!((got.0, &*got.2), (202, r#"{"status":"running"}"#));
    let raw = "ORIGIN/storage/v1/object/public/listing-videos/<P>";
    let got = bench.step(&step("transcode", PATH)).await;
    let kept = format!(r#"{{"url":"{raw}","fallback":true}}"#);
    assert_eq!((got.0, got.2), (200, kept));

    // A visitor who leaves: the job goes on.
    bench.empty(&head).await;
    bench.keep(owner.as_object().unwrap()).await;
    let clip = Stored {
        body: "slow mp4 3000\n".to_owned(),
        ..Stored::default()
    };
    let stored = HashMap::from([("1792300000000-abc123.mp4".to_owned(), clip)]);
    bench.world.lock().unwrap().stored = stored;
    A.clone_into(&mut bench.world.lock().unwrap().account);
    let cx = cx(&bench.url, &bench.base, Some(&bench.dir.file("ffmpeg")));
    let request = step("transcode", PATH).request();
    assert_eq!(ask(&cx, request).await.0, 202);
    assert!(cx.db.shutdown(Duration::from_secs(20)).await);
    let asks = bench.world.lock().unwrap().asks.clone();
    let methods: Vec<_> = asks.iter().map(|ask| ask[0].as_str().unwrap()).collect();
    assert_eq!(methods, ["GET", "POST", "DELETE"]);

    // Two clips of one account at once; the third is told to ask again and leaves no claim. A tap on a job that runs needs no place.
    bench.empty(&head).await;
    let path = |n: usize| format!("179230000000{n}-abc123.mp4");
    let owners = (1..=3).map(|n| (format!("vown:{}", path(n)), json!(A)));
    bench.keep(&owners.collect()).await;
    let clip = |n| {
        let body = "slow mp4 3000\n".to_owned();
        let clip = Stored {
            body,
            ..Stored::default()
        };
        (path(n), clip)
    };
    {
        let mut world = bench.world.lock().unwrap();
        world.stored = (1..=3).map(clip).collect();
        A.clone_into(&mut world.account);
    }
    let cx = self::cx(&bench.url, &bench.base, Some(&bench.dir.file("ffmpeg")));
    let service = service(&cx);
    for (n, status) in [(1, 202), (2, 202), (3, 503), (1, 202)] {
        let body = json!({ "path": path(n) }).to_string();
        let got = ask_at(&service, step("transcode", &body).request()).await;
        assert_eq!(got.0, status, "clip {n}: {}", got.2);
    }
    let claimed = "SELECT count(*) FROM kv_store WHERE key LIKE 'xc:%'";
    let claimed: i64 = sqlx::query_scalar(claimed)
        .fetch_one(&mut bench.admin)
        .await
        .unwrap();
    assert_eq!(claimed, 2);
    assert!(cx.db.shutdown(Duration::from_secs(20)).await);

    // Photos nobody is told of: the visitor leaves during the second of three, and nothing more is stored, and
    // the first is noted for deletion. A photo that was told stays off the list, also when one beside it could not be made.
    let photo = |what: &str| {
        let head = "--b\r\ncontent-disposition: form-data; name=\"files\"; filename=\"1.jpg\"\r\ncontent-type: image/jpeg\r\n\r\n";
        format!("{head}\u{ff}\u{d8}\u{ff}\u{e0}{what}\r\n")
    };
    for (what, leaves, status, stored, noted) in [
        ("SLOW", true, 0, 1, 1),
        ("SLOW", false, 200, 3, 0),
        ("GONE", false, 200, 2, 0),
    ] {
        bench.empty(&head).await;
        bench.run(r#"DELETE FROM "StorageTombstone""#).await;
        let mut step = step(
            "upload",
            &format!("{}{}{}--b--\r\n", photo("one"), photo(what), photo("three")),
        );
        step.ct = Some("multipart/form-data; boundary=b".to_owned());
        let cx = self::cx(&bench.url, &bench.base, None);
        let asked = ask(&cx, step.request());
        let got = if leaves {
            tokio::time::timeout(Duration::from_millis(700), asked)
                .await
                .map_or(0, |got| got.0)
        } else {
            asked.await.0
        };
        assert!(cx.db.shutdown(Duration::from_secs(20)).await);
        let uploads = bench.world.lock().unwrap().asks.len();
        let rows: Vec<(String, String, String)> =
            sqlx::query_as(r#"SELECT bucket, path, reason FROM "StorageTombstone""#)
                .fetch_all(&mut bench.admin)
                .await
                .unwrap();
        assert_eq!(
            (got, uploads, rows.len()),
            (status, stored, noted),
            "{what} {leaves}"
        );
        for (bucket, path, reason) in rows {
            assert_eq!(
                (&*bucket, &*reason),
                ("listings", "listing_image_rehost_pending")
            );
            assert_eq!(bench.names.plain(&path), "<new-ill-100x50.webp>");
        }
    }
}
