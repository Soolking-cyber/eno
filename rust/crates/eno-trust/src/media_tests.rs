//! Against what `oracle/media.ts` recorded: the TypeScript with sharp, and a storage server on this machine. ⚠️ Recorded on a Mac: the steps
//! between the pixels are compared here, not the pixels.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, LazyLock, Mutex};
use std::thread::JoinHandle;

use eno_core::cx::Config;
use eno_db::{Db, DbConfig};
use eno_fetch::Fetch;
use serde::Deserialize;
use serde_json::{Value, json};

use super::*;

const PHOTOS: &str = include_str!("../tests/fixtures/shared-lib_core-5-photos.jsonl");
const STORES: &str = include_str!("../tests/fixtures/shared-lib_core-5-stores.json");
const RULES: &str = include_str!("../tests/fixtures/shared-lib_core-5-rules.json");

#[derive(Deserialize)]
struct Row {
    label: String,
    watermark: bool,
    steps: Option<Steps>,
    out: Option<String>,
    sha: Option<String>,
    facts: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Steps {
    size: (u32, u32),
    cover: Value,
    contain: Value,
    cover_ink: Option<String>,
    contain_ink: Option<String>,
    px: String,
}

static ROWS: LazyLock<Vec<Row>> = LazyLock::new(|| {
    PHOTOS
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
});

/// What other units have not written yet, from the recording of the TypeScript. ⚠️ Goes with the `cfg`s above the `use` lines in the file itself.
pub(super) mod neighbours {
    use super::*;

    pub static REMEMBERED: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

    pub async fn remember_photo_key(_: &eno_db::Db, key: &str, sha: &str) {
        let pair = (key.to_owned(), sha.to_owned());
        REMEMBERED.lock().unwrap().push(pair);
    }
}

fn region(value: Value) -> Option<Region> {
    serde_json::from_value(value).ok()
}

/// Answers each step as sharp did for one row, and only to the recorded question.
struct Replay<'a> {
    row: &'a Row,
    /// A step that fails although it did not in TypeScript.
    broken: &'a str,
}

impl Replay<'_> {
    fn step(&self, name: &str) -> Result<&Steps, PhotoError> {
        let steps = self.row.steps.as_ref();
        let steps = steps.ok_or_else(|| PhotoError::refused("sharp refused this photo"))?;
        if self.broken.strip_prefix("gone:") == Some(name) {
            return Err(PhotoError::Unavailable("no free place".to_owned()));
        }
        if self.broken == name {
            return Err(PhotoError::refused("broken"));
        }
        Ok(steps)
    }
}

impl Grey for Replay<'_> {
    async fn grey_9_by_8(&self, png: &[u8]) -> Result<Vec<u8>, PhotoError> {
        assert_eq!(png, b"png");
        let px = self.step("hash")?.px.as_bytes().chunks(2);
        Ok(px
            .map(|two| u8::from_str_radix(std::str::from_utf8(two).unwrap(), 16).unwrap())
            .collect())
    }
}

impl Pixels for Replay<'_> {
    async fn on_white(&self, photo: &[u8], edge: u32) -> Result<Normalized, PhotoError> {
        assert_eq!((photo, edge), (&b"photo"[..], 1600));
        let (width, height) = self.step("on_white")?.size;
        Ok(Normalized {
            png: b"png".to_vec(),
            width,
            height,
        })
    }

    async fn grey(&self, png: &[u8], asked: Region) -> Result<Vec<u8>, PhotoError> {
        assert_eq!(png, b"png");
        let steps = self.step("grey")?;
        let ink = if region(steps.cover.clone()) == Some(asked) {
            &steps.cover_ink
        } else {
            assert_eq!(region(steps.contain["region"].clone()), Some(asked));
            &steps.contain_ink
        };
        let ink = ink.as_deref();
        let ink = ink.ok_or_else(|| PhotoError::refused("extract_area: bad extract area"))?;
        Ok(vec![if ink == "dark" { 255 } else { 0 }])
    }

    async fn webp(&self, png: &[u8], quality: u8) -> Result<Vec<u8>, PhotoError> {
        assert_eq!((png, quality), (&b"png"[..], 82));
        self.step("webp")?;
        Ok(self
            .row
            .out
            .as_deref()
            .map_or_else(|| b"big".to_vec(), js_compat::base64::decode_lenient))
    }

    async fn small_webp(
        &self,
        photo: &[u8],
        edge: u32,
        quality: u8,
    ) -> Result<Vec<u8>, PhotoError> {
        assert_eq!((photo, edge, quality), (&b"photo"[..], 2000, 85));
        self.step("small_webp")?;
        Ok(b"evidence".to_vec())
    }
}

#[tokio::test]
async fn prepares_what_the_typescript_prepares() {
    let mut whole = 0;
    for row in ROWS.iter() {
        let pixels = Replay { row, broken: "" };
        let got = prepare_listing_image(&pixels, b"photo", row.watermark).await;
        let got = got.unwrap();
        let facts = got.as_ref().map(|img| &img.name_facts);
        assert_eq!(facts, row.facts.as_ref(), "{}", row.label);
        if let (Some(got), Some(sha)) = (got, &row.sha) {
            assert_eq!(got.sha256, *sha, "{}", row.label);
            whole += 1;
        }
    }
    assert!(ROWS.len() > 50 && whole > 20, "{whole}");
}

fn row(label: &str) -> &'static Row {
    ROWS.iter()
        .find(|row| row.label == label && row.watermark)
        .unwrap()
}

#[tokio::test]
async fn a_failed_measurement_never_costs_the_upload() {
    let row = row("flat-1200x900-235");
    for (broken, facts) in [
        ("", Some("-idd-1200x900-h0000000000000000")),
        ("grey", Some("-ill-1200x900-h0000000000000000")),
        ("hash", Some("-idd-1200x900")),
        ("on_white", None),
        ("webp", None),
    ] {
        let got = prepare_listing_image(&Replay { row, broken }, b"photo", true).await;
        let got = got.unwrap().map(|img| img.name_facts);
        assert_eq!(got.as_deref(), facts, "{broken}");
    }
}

/// The photo process has no place: that is no bad photo, and nothing is stored without its hash or at all.
#[tokio::test]
async fn without_the_photo_process_a_photo_is_neither_refused_nor_stored() {
    let row = row("flat-1200x900-235");
    let cx = context(None);
    for broken in ["gone:on_white", "gone:hash", "gone:grey", "gone:webp"] {
        let pixels = Replay { row, broken };
        let got = prepare_listing_image(&pixels, b"photo", true).await;
        assert!(got.is_err(), "{broken}");
        // A photo that got as far as the storage would name the storage that is not there.
        let options = PutOptions::default();
        let got = store_listing_image(&cx, &pixels, b"photo", true, options).await;
        let error = got.unwrap_err().to_string();
        assert_eq!(error, "the photo process: no free place", "{broken}");
    }
    let pixels = Replay {
        row,
        broken: "gone:small_webp",
    };
    let got = store_evidence_image(None, &pixels, b"photo", "r").await;
    let error = got.unwrap_err().to_string();
    assert_eq!(error, "the photo process: no free place");
}

/// Answers one call and returns what was asked: the head in lower case but for its first line, and the body. `None` when nobody called.
fn bucket(host: &str, status: u64) -> (Storage, impl FnOnce() -> Option<(String, Vec<u8>)>) {
    let gate = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = format!("http://{}", gate.local_addr().unwrap());
    let storage = Storage::new(host, Some(&at), "a-login-for-files").unwrap();
    let to = gate.local_addr().unwrap();
    let asked: JoinHandle<Option<(String, Vec<u8>)>> = std::thread::spawn(move || {
        let (mut line, _) = gate.accept().unwrap();
        let mut asked = Vec::new();
        let mut part = [0; 4096];
        loop {
            let read = line.read(&mut part).unwrap();
            if read == 0 {
                return None;
            }
            asked.extend_from_slice(&part[..read]);
            let Some(end) = asked.windows(4).position(|four| four == b"\r\n\r\n") else {
                continue;
            };
            let head = String::from_utf8(asked[..end].to_vec()).unwrap() + "\r\n";
            let length = head.to_lowercase();
            let length = length.split_once("\r\ncontent-length: ").unwrap().1;
            let length: usize = length.split_once("\r\n").unwrap().0.parse().unwrap();
            if asked.len() < end + 4 + length {
                continue;
            }
            let deleted;
            let (status, body) = match status {
                200 if head.starts_with("DELETE") => {
                    let asked: Value = serde_json::from_slice(&asked[end + 4..]).unwrap();
                    deleted = json!([{ "name": asked["prefixes"][0] }]).to_string();
                    ("200 OK", deleted.as_str())
                }
                // A login that may not delete the file.
                204 => ("200 OK", "[]"),
                200 => ("200 OK", r#"{"Id":"1","Key":"k"}"#),
                _ => (
                    "400 Bad Request",
                    r#"{"statusCode":"409","error":"Duplicate","message":"The resource already exists"}"#,
                ),
            };
            let answer = format!(
                "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
                body.len()
            );
            line.write_all(answer.as_bytes()).unwrap();
            return Some((head, asked[end + 4..].to_vec()));
        }
    });
    let done = move || {
        // Wakes a server nobody called; a used one is gone already.
        drop(std::net::TcpStream::connect(to));
        asked.join().unwrap()
    };
    (storage, done)
}

/// The time and the random part of a name, as `NAME`. They must have the form the TypeScript gives them.
fn name(path: &str) -> String {
    let start = path.rfind('/').map_or(0, |at| at + 1);
    let file = &path[start..];
    let (time, rest) = file.split_once('-').unwrap();
    let end = rest.find(['-', '.']).unwrap();
    assert!(time.len() == 13 && time.bytes().all(|b| b.is_ascii_digit()));
    let random = &rest[..end];
    assert!(
        random.len() == 6
            && random
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'z'))
    );
    format!("{}NAME{}", &path[..start], &rest[end..])
}

/// As the oracle wrote a call down, with `sha` left to the caller.
fn upload(asked: Option<(String, Vec<u8>)>, sha: bool) -> Value {
    let Some((head, body)) = asked else {
        return Value::Null;
    };
    let mut first = head.lines().next().unwrap().split(' ');
    let header = |name: &str| {
        let mut lines = head.lines().filter_map(|line| line.split_once(": "));
        let found = lines.find(|(known, _)| known.eq_ignore_ascii_case(name));
        found.map(|(_, value)| value.to_owned())
    };
    let digest: String = Sha256::digest(&body)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    json!({
        "method": first.next(), "path": name(first.next().unwrap()), "type": header("content-type"), "cache": header("cache-control"),
        "upsert": header("x-upsert"), "sha": sha.then_some(digest), "text": null,
    })
}

fn context(storage: Option<Storage>) -> Cx {
    Cx {
        db: Db::open(&DbConfig::new("postgresql://nobody@127.0.0.1:9/none").unwrap()).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: eno_bridge::Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage,
        config: Arc::new(Config::default()),
    }
}

#[tokio::test]
async fn stores_what_the_typescript_stores() {
    let recorded: Value = serde_json::from_str(STORES).unwrap();
    let rules: Value = serde_json::from_str(RULES).unwrap();
    let host = rules["host"].as_str().unwrap();
    let photo = Row {
        label: String::new(),
        watermark: true,
        steps: Some(Steps {
            size: (1, 1),
            cover: json!({ "left": 0, "top": 0, "width": 1, "height": 1 }),
            contain: json!({ "region": { "left": 0, "top": 0, "width": 1, "height": 1 } }),
            cover_ink: Some("dark".to_owned()),
            contain_ink: Some("dark".to_owned()),
            px: "c8".repeat(72),
        }),
        out: recorded["out"].as_str().map(str::to_owned),
        sha: None,
        facts: None,
    };
    let no_photo = Row {
        steps: None,
        ..serde_json::from_str(PHOTOS.lines().next().unwrap()).unwrap()
    };
    // The size is part of the names in the recording.
    let sized = |text: &Value| {
        let text = text.to_string().replace("-64x48-", "-1x1-");
        serde_json::from_str::<Value>(&text).unwrap()
    };
    let rows = recorded["rows"].as_array().unwrap();
    for case in rows {
        let expected = sized(case);
        let (storage, asked) = bucket(host, case["code"].as_u64().unwrap());
        if let Some(evidence) = case["evidence"].as_bool() {
            let row = if evidence { &photo } else { &no_photo };
            let pixels = Replay { row, broken: "" };
            let path = store_evidence_image(Some(&storage), &pixels, b"photo", "rep1").await;
            let path = path.unwrap().map(|path| name(&path));
            assert_eq!(json!(path), expected["path"], "{case}");
            assert_eq!(upload(asked(), false), expected["asked"], "{case}");
        } else if let Some(prefix) = case["prefix"].as_str() {
            neighbours::REMEMBERED.lock().unwrap().clear();
            let told = Mutex::new(None);
            let before: Option<BeforeUpload<'_>> = match case["before"].as_str().unwrap() {
                "none" => None,
                before => {
                    let told = &told;
                    let fails = before == "fails";
                    Some(Box::new(move |key| {
                        Box::pin(async move {
                            *told.lock().unwrap() = Some(key);
                            if fails {
                                return Err(Error::Other("no".to_owned()));
                            }
                            Ok(())
                        })
                    }))
                }
            };
            let options = PutOptions {
                path_prefix: prefix,
                before_upload: before,
            };
            let pixels = Replay {
                row: &photo,
                broken: "",
            };
            let cx = context(Some(storage));
            let url = store_listing_image(&cx, &pixels, b"photo", true, options).await;
            let url = url.unwrap().map(|url| name(&url));
            assert_eq!(json!(url), expected["url"], "{case}");
            let told = told.into_inner().unwrap().map(|key| name(&key));
            assert_eq!(json!(told), expected["told"], "{case}");
            assert_eq!(upload(asked(), true), expected["asked"], "{case}");
            let remembered = neighbours::REMEMBERED.lock().unwrap();
            let remembered: Vec<Value> = remembered
                .iter()
                .map(|(key, sha)| json!([name(key), recorded["sha"] == **sha]))
                .collect();
            assert_eq!(json!(remembered), expected["remembered"], "{case}");
        } else {
            let gone = remove_listing_video_by_url(Some(&storage), case["remove"].as_str()).await;
            let asked = asked().map_or(Value::Null, |(head, body)| {
                let mut first = head.split(' ');
                json!({ "method": first.next(), "path": first.next(), "text": String::from_utf8(body).unwrap() })
            });
            assert_eq!(asked, expected["asked"], "{case}");
            assert_eq!(gone, case["code"] == 200 && !asked.is_null(), "{case}");
        }
    }
    assert_eq!(rows.len(), 38);
}

#[tokio::test]
async fn a_video_the_storage_keeps_is_not_called_deleted() {
    let url =
        "https://files.example/storage/v1/object/public/listing-videos/1700000000000-abcdef.mp4";
    for (answer, gone) in [(200, true), (204, false), (400, false)] {
        let (storage, asked) = bucket("https://files.example", answer);
        assert_eq!(
            remove_listing_video_by_url(Some(&storage), Some(url)).await,
            gone,
            "{answer}"
        );
        let (head, body) = asked().unwrap();
        assert!(head.starts_with("DELETE /storage/v1/object/listing-videos "));
        assert_eq!(body, br#"{"prefixes":["1700000000000-abcdef.mp4"]}"#);
    }
}

#[tokio::test]
async fn without_a_storage_it_is_an_error_and_not_a_lost_photo() {
    let img = PreparedListingImage {
        out: Bytes::from_static(b"x"),
        sha256: String::new(),
        name_facts: String::new(),
    };
    let error = put_listing_image(None, &img, PutOptions::default()).await;
    let expected =
        "Supabase admin not configured: set NEXT_PUBLIC_SUPABASE_URL and SUPABASE_SECRET_KEY";
    assert_eq!(error.unwrap_err().to_string(), expected);
    let row = row("flat-1200x900-235");
    let pixels = Replay { row, broken: "" };
    let error = store_evidence_image(None, &pixels, b"photo", "r").await;
    assert_eq!(error.unwrap_err().to_string(), expected);
    let url = "/storage/v1/object/public/listing-videos/x";
    assert!(!remove_listing_video_by_url(None, Some(url)).await);
}

#[test]
fn the_rules_of_the_typescript() {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Rules {
        host: String,
        img_max: usize,
        video_max: u64,
        extensions: Vec<String>,
        allowed: Vec<(String, String)>,
        heads: Vec<(String, Option<String>, bool)>,
        /// Address, a stored name?, the name in it, a video of ours?, one a listing may keep?
        urls: Vec<(String, bool, Option<String>, bool, bool)>,
        mimes: Vec<(String, bool, Option<String>)>,
    }
    let rules: Rules = serde_json::from_str(RULES).unwrap();
    assert_eq!(
        (rules.img_max, rules.video_max),
        (IMG_MAX_BYTES, VIDEO_MAX_BYTES)
    );
    let allowed = VIDEO_ALLOWED.map(|(mime, ext)| (mime.to_owned(), ext.to_owned()));
    assert_eq!(rules.allowed, allowed);
    // Otherwise a video would be stored and then refused on save.
    assert!(
        allowed
            .iter()
            .all(|(_, ext)| rules.extensions.contains(ext))
    );
    for (head, image, video) in &rules.heads {
        let head: Vec<u8> = head
            .as_bytes()
            .chunks(2)
            .map(|two| u8::from_str_radix(std::str::from_utf8(two).unwrap(), 16).unwrap())
            .collect();
        let mime = sniff_image_type(&head).map(ImageType::mime);
        assert_eq!(mime, image.as_deref(), "{head:?}");
        assert_eq!(looks_like_video(&head), *video, "{head:?}");
    }
    let cfg = Config::new([("NEXT_PUBLIC_SUPABASE_URL".to_owned(), rules.host)]);
    let mut kept = 0;
    for (url, stored_name, path, _, canonical) in &rules.urls {
        assert_eq!(is_video_path(url), *stored_name, "{url:?}");
        assert_eq!(video_path_from_url(url), *path, "{url:?}");
        assert_eq!(is_canonical_video_url(url, &cfg), *canonical, "{url:?}");
        kept += usize::from(*canonical);
    }
    assert!(kept > 3, "{kept}");
    for (mime, image, video) in &rules.mimes {
        assert_eq!(img_allowed(mime), *image, "{mime}");
        assert_eq!(video_ext(mime), video.as_deref(), "{mime}");
    }
}

/// The bytes, the hash and the size in the name of every picture that `photo-helper/compare/record.mjs` recorded from sharp. Runs in the `photo`
/// job of rust.yml.
#[tokio::test]
async fn a_photo_is_stored_as_typescript_stores_it() {
    #[derive(serde::Deserialize)]
    struct Case {
        picture: String,
        file: String,
        step: String,
        made: Option<String>,
        size: Option<(u32, u32, u32)>,
    }
    let folder = std::env::var_os("ENO_PHOTO_CASES").map(std::path::PathBuf::from);
    let (Some(photos), Some(folder)) = (eno_photos::Photos::installed(), folder) else {
        eprintln!("no photo process or no recording: nothing was tested");
        return;
    };
    let read = |file: &str| std::fs::read(folder.join(file)).unwrap();
    let cases: Vec<Case> = serde_json::from_slice(&read("cases.json")).unwrap();
    let made_of = |step: &str, picture: &str| {
        let found = cases
            .iter()
            .find(|c| c.step == step && c.picture == picture);
        found.and_then(|c| c.made.as_deref()).map(read)
    };
    let mut stored = 0;
    for case in cases.iter().filter(|case| case.step == "on_white") {
        let made = prepare_listing_image(&photos, &read(&case.file), true).await;
        let made = made.unwrap();
        let own = format!("on_white of {}", case.picture);
        let Some(webp) = made_of("webp", &own) else {
            assert!(made.is_none(), "{} is refused by sharp", case.picture);
            continue;
        };
        let made = made.unwrap_or_else(|| panic!("{} is refused here", case.picture));
        assert!(made.out == webp, "{}: other bytes", case.picture);
        let grey = made_of("grey_9_by_8", &own).unwrap();
        let hash = eno_base::image_hash::d_hash_of_grey(&grey).unwrap();
        let (width, height, _) = case.size.unwrap();
        let end = format!("-{width}x{height}-h{hash}");
        // The inks as each region gives them when it is read from the PNG by itself.
        let png = read(case.made.as_ref().unwrap());
        let (w, h) = (f64::from(width), f64::from(height));
        let mut inks = String::new();
        for region in [card_region(w, h), placement(w, h).region] {
            let grey = Pixels::grey(&photos, &png, region).await;
            inks.push(ink(PhotoError::or_refused(grey).unwrap().as_deref()));
        }
        assert_eq!(
            made.name_facts,
            format!("-i{inks}{end}"),
            "{}",
            case.picture
        );
        stored += 1;
    }
    assert!(stored > 40, "{stored}");
}
