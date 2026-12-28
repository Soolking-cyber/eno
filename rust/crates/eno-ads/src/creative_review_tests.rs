//! `creative_review.rs` against what the TypeScript answered, asked, logged and left behind (`w/shared-lib_ads-3/oracle/pure.ts` and `run.ts`).
#![allow(clippy::unwrap_used, clippy::panic)]

use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use eno_ai::i18n_gemini_translate::GeminiBench;
use eno_ai::import_photo_check::{Header, Raw};
use eno_base::image_hash::Grey;
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{DbConfig, RoleCheck};
use eno_fetch::HangUp;
use eno_fetch::storage::Storage;
use eno_photos::PhotoError;
use eno_trust::media::{Normalized, Region};
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

const PUBLIC: &str = "https://sb.example.test";

static KNOWN: LazyLock<Value> = LazyLock::new(|| {
    let known = include_str!("../tests/fixtures/shared-lib_ads-3-known.json");
    js_json::parse(known).unwrap()
});

pub(super) mod stand_in {
    use std::cell::RefCell;

    use eno_trust::ai_moderation::ModerationResult;

    use super::*;

    /// What a step says and what was asked in it. Every test runs on one thread.
    #[derive(Default)]
    pub(crate) struct Stage {
        pub(crate) at: String,
        pub(crate) step: Value,
        pub(crate) logs: Vec<Value>,
        pub(crate) judged: Vec<Value>,
        pub(crate) warmed: Vec<Value>,
        pub(crate) stored: u64,
    }

    thread_local! {
        static STAGE: RefCell<Stage> = RefCell::default();
    }

    pub(crate) fn stage<T>(look: impl FnOnce(&mut Stage) -> T) -> T {
        STAGE.with_borrow_mut(look)
    }

    /// Every address is the server of the test, which reads the real one behind the `?`.
    pub(crate) fn address_of(url: &str) -> String {
        let url = js_compat::url::encode_component(url);
        format!("{}/?{url}", stage(|s| s.at.clone()))
    }

    pub(crate) fn source_of(reply: &Reply) -> String {
        reply.header("x-from").unwrap().to_owned()
    }

    pub(crate) fn log_error(_: ErrorInfo, context: Map<String, Value>) {
        stage(|s| s.logs.push(json!(["error", context])));
    }

    pub(crate) fn log_info(said: &str, context: Map<String, Value>) {
        stage(|s| s.logs.push(json!([said, context])));
    }

    pub(crate) async fn warm_translations(_: &Translator, words: &[String]) {
        stage(|s| s.warmed.push(json!(words)));
    }

    pub(crate) fn ad_review_key(gemini: &str) -> String {
        assert_eq!(gemini, KNOWN["gemini"]);
        KNOWN["key"].as_str().unwrap().to_owned()
    }

    pub(crate) fn jev_ad_questions() -> Value {
        KNOWN["questions"].clone()
    }

    pub(crate) fn jev_ad_state(w: &AdWords<'_>) -> String {
        let words = json!({
            "advertiserName": w.advertiser_name, "legalName": w.legal_name, "headline": w.headline, "body": w.body, "permitRef": w.permit_ref,
            "landingHost": w.landing_host, "landingFinalHost": w.landing_final_host, "landingTitle": w.landing_title,
            "landingDescription": w.landing_description,
        });
        format!("STATE {}", js_json::stringify(&words).unwrap())
    }

    pub(crate) fn class(key: AdQuestionKey) -> String {
        json!(key).as_str().unwrap().to_owned()
    }

    pub(crate) fn read_jev_answers(answers: Option<&Value>) -> Option<JevScores> {
        let mut scores = [0.0; 32];
        for (score, key) in scores.iter_mut().zip(AdQuestionKey::ALL) {
            let said = answers?.get(class(key))?.get("noul")?.as_f64()?;
            *score = Some(said).filter(|p| (0.0..=1.0).contains(p))?;
        }
        Some(JevScores(scores))
    }

    pub(crate) fn jev_ad_verdict(
        scores: &JevScores,
    ) -> (Vec<ReviewReasonCode>, Vec<AdQuestionKey>) {
        let (mut refusals, mut permits) = (Vec::new(), Vec::new());
        for (key, score) in AdQuestionKey::ALL.into_iter().zip(scores.0) {
            let judged = &KNOWN["judged"][class(key)];
            let threshold = &KNOWN["thresholds"][judged[0].as_str().unwrap()];
            if score < threshold.as_f64().unwrap() {
                continue;
            }
            if judged[1].is_null() {
                permits.push(key);
            } else {
                refusals.push(serde_json::from_value(judged[1].clone()).unwrap());
            }
        }
        (refusals, permits)
    }

    pub(crate) fn review_reason(code: ReviewReasonCode) -> ReviewReason {
        static WORDS: LazyLock<HashMap<String, [&'static str; 3]>> = LazyLock::new(|| {
            let kept = |s: &str| -> &'static str { Box::leak(s.to_owned().into_boxed_str()) };
            let words = |v: &Value, lang: &str| kept(v[lang].as_str().unwrap());
            let all = KNOWN["reasons"].as_object().unwrap().iter();
            all.map(|(code, v)| (code.clone(), [kept(code), words(v, "en"), words(v, "vi")]))
                .collect()
        });
        let [code, en, vi] = WORDS[json!(code).as_str().unwrap()];
        ReviewReason { code, en, vi }
    }

    pub(crate) async fn moderate_listing(
        ai: Option<&Ai>,
        _: &Fetch,
        _: &impl ai_moderation::Pixels,
        i: ModerationInput<'_>,
    ) -> Option<ModerationResult> {
        assert!(ai.is_none());
        assert_eq!(
            i.extra_categories,
            JUDGE.as_ref().map(|judge| &*judge.rules)
        );
        let bytes: Vec<usize> = i.image_buffers.iter().map(Bytes::len).collect();
        let asked = json!([i.title, i.description, i.image_urls, bytes]);
        let step = stage(|s| {
            s.judged.push(js_json::stringify(&asked).unwrap().into());
            s.step.clone()
        });
        if step["gemini"] == "hang" {
            return std::future::pending().await;
        }
        let verdict = step["gemini"].as_object()?;
        Some(ModerationResult {
            prohibited: verdict["prohibited"] == true,
            category: verdict["category"].as_str().unwrap().to_owned(),
            confidence: verdict["confidence"].as_f64().unwrap(),
            reason: verdict["reason"].as_str().unwrap().to_owned(),
            images: u32::from(step["unseen"] != true),
        })
    }

    pub(crate) async fn store_listing_image(
        cx: &Cx,
        pixels: &impl media::Pixels,
        photo: &[u8],
        watermark: bool,
        options: PutOptions<'_>,
    ) -> Result<Option<String>, Error> {
        assert!(!watermark && options.path_prefix == "ads/");
        stage(|s| s.stored += 1);
        media::store_listing_image(cx, pixels, photo, watermark, options).await
    }
}

use stand_in::stage;

/// `⟦é*2032⟧` stands for a run.
fn unrolled(line: &str) -> Value {
    let mut parts = line.split('⟦');
    let mut out = parts.next().unwrap().to_owned();
    for part in parts {
        let (run, rest) = part.split_once('⟧').unwrap();
        let (unit, times) = run.rsplit_once('*').unwrap();
        out.push_str(&unit.repeat(times.parse().unwrap()));
        out.push_str(rest);
    }
    js_json::parse(&out).unwrap()
}

/// `base` with these fields instead of its own.
fn with(base: &Value, changes: &Value) -> Value {
    let mut all = base.clone();
    for (key, value) in changes.as_object().into_iter().flatten() {
        all[key.as_str()] = value.clone();
    }
    all
}

fn parsed(raw: &Value) -> Value {
    match parse_creative(raw) {
        Err(codes) => json!(codes),
        Ok((f, host)) => json!({
            "legalName": f.legal_name, "taxCode": f.tax_code, "advertiserName": f.advertiser_name, "headline": f.headline,
            "body": f.body, "permitRef": f.permit_ref, "imageUrl": f.image_url, "clickUrl": f.click_url, "landingHost": host,
            "hash": creative_hash(&f),
        }),
    }
}

/// Letters of Unicode 18, which `js_compat::text::nfkc` takes apart and Bun 1.5 (Unicode 17) refuses as unknown.
const NEWER: [std::ops::RangeInclusive<char>; 12] = [
    '\u{558}'..='\u{558}',
    '\u{58b}'..='\u{58c}',
    '\u{209d}'..='\u{209f}',
    '\u{107bb}'..='\u{107bf}',
    '\u{1b123}'..='\u{1b126}',
    '\u{1d6a6}'..='\u{1d6a6}',
    '\u{1df95}'..='\u{1df95}',
    '\u{1dfd0}'..='\u{1dfd6}',
    '\u{1dfd9}'..='\u{1dfda}',
    '\u{1dfdc}'..='\u{1dfdf}',
    '\u{1dfe1}'..='\u{1dfe3}',
    '\u{1dfe5}'..='\u{1dfff}',
];

/// Which letters of all can stand in a registration number, as runs of yes, no and other.
fn letters() -> String {
    let mut runs: Vec<(usize, char)> = Vec::new();
    for c in '\0'..=char::MAX {
        let number = format!("{c}x1");
        let kept = match advertiser_tax_id(Some(&json!(number))) {
            Some(_) if NEWER.iter().any(|new| new.contains(&c)) => 'n',
            None => 'n',
            Some(kept) if kept == number => 'y',
            Some(_) => 'o',
        };
        match runs.last_mut() {
            Some((n, last)) if *last == kept => *n += 1,
            _ => runs.push((1, kept)),
        }
    }
    runs.iter().map(|(n, kept)| format!("{n}{kept}")).collect()
}

/// What Rust says for one recorded line.
fn answer(kind: &str, given: &Value) -> Value {
    let words = |head: LandingHead| json!([head.title, head.description]);
    match kind {
        "parse" => parsed(given),
        "head" => words(landing_head(given.as_str().unwrap())),
        "page" | "other page" => {
            let page = js_compat::base64::decode_lenient(given[1].as_str().unwrap());
            decode_page(&page, given[0].as_str().unwrap())
                .map_or(Value::Null, |html| words(landing_head(&html)))
        }
        "lang" => json!(source_lang_of(given.as_str().unwrap())),
        "reasons" => stored_reasons(given)
            .iter()
            .map(|r| json!([r.code, r.en, r.vi]))
            .collect(),
        "classes" => json!(stored_permit_classes(given)),
        "view" => {
            let row = some_row(given[0].as_str().unwrap());
            let view = review_view_of(&row, given[1] == true);
            json!(js_json::stringify(&view).unwrap())
        }
        "letters" => letters().into(),
        other => panic!("{other}"),
    }
}

fn some_row(status: &str) -> CreativeRow {
    let at = DbTime::from_millis(1_766_620_800_007).unwrap();
    let word = || "x".to_owned();
    CreativeRow {
        id: "c1".to_owned(),
        seller_id: word(),
        legal_name: word(),
        tax_code: word(),
        advertiser_name: word(),
        headline: word(),
        body: None,
        source_lang: word(),
        permit_ref: None,
        image_url: word(),
        click_url: word(),
        landing_host: word(),
        content_hash: word(),
        status: status.to_owned(),
        reasons: json!([{ "code": "banned_word" }]),
        scores: json!({ "permitClasses": ["finance"] }),
        review_model: word(),
        reviewed_at: at,
        removed_at: None,
        removed_reason: None,
        created_at: at,
        updated_at: at,
    }
}

/// Reads every line, then fails with all that differ.
fn check_all(text: &str) -> usize {
    let (mut ad, mut parsed_ad) = (Value::Null, Value::Null);
    let mut wrong = Vec::new();
    let mut n = 0;
    for line in text.lines().map(unrolled) {
        n += 1;
        let (given, recorded) = (&line[1], &line[2]);
        let (got, expected) = match line[0].as_str().unwrap() {
            // The ad that `with` lines change, and what comes out for it.
            "first" => {
                (ad, parsed_ad) = (given.clone(), recorded.clone());
                continue;
            }
            "with" if recorded.is_object() => {
                (parsed(&with(&ad, given)), with(&parsed_ad, recorded))
            }
            "with" => (parsed(&with(&ad, given)), recorded.clone()),
            kind => (answer(kind, given), recorded.clone()),
        };
        if got != expected {
            wrong.push(format!("{line}\n  got {got}"));
        }
    }
    let some: Vec<&String> = wrong.iter().take(40).collect();
    assert!(wrong.is_empty(), "{} of {n} differ: {some:#?}", wrong.len());
    n
}

#[test]
fn reads_the_fields_as_the_typescript() {
    let n = check_all(include_str!(
        "../tests/fixtures/shared-lib_ads-3-fields.jsonl"
    ));
    assert!(n > 250, "{n}");
}

#[test]
fn reads_pages_and_rows_as_the_typescript() {
    let n = check_all(include_str!(
        "../tests/fixtures/shared-lib_ads-3-pages.jsonl"
    ));
    assert!(n > 250, "{n}");
}

/// Until the test below runs: such a page is read as the TypeScript reads it, or not at all.
#[test]
fn a_page_in_another_character_set_is_never_misread() {
    let pages = include_str!("../tests/fixtures/shared-lib_ads-3-other-pages.jsonl");
    for line in pages.lines().map(unrolled) {
        assert_eq!(answer("other page", &line[1]), Value::Null, "{line}");
    }
    let labels = include_str!("../tests/fixtures/shared-lib_ads-3-labels.json");
    let labels: Value = serde_json::from_str(labels).unwrap();
    let page = b"<title>\xe9</title>";
    let mut seen = 0;
    for (set, labels) in labels.as_object().unwrap() {
        let read = match set.as_str() {
            "none" | "utf-8" => Some("<title>\u{fffd}</title>".to_owned()),
            "windows-1252" => Some("<title>é</title>".to_owned()),
            _ => None,
        };
        for label in labels.as_array().unwrap() {
            let label = label.as_str().unwrap();
            for label in [label.to_owned(), label.to_ascii_uppercase()] {
                let kind = format!("text/html; charset={label}");
                assert_eq!(decode_page(page, &kind), read, "{label}");
                seen += 1;
            }
        }
    }
    assert!(seen > 1000, "{seen}");
}

#[test]
#[ignore = "waits for encoding_rs in the workspace"]
fn reads_pages_in_every_character_set() {
    let n = check_all(include_str!(
        "../tests/fixtures/shared-lib_ads-3-other-pages.jsonl"
    ));
    assert!(n > 100, "{n}");
}

#[test]
#[ignore = "the full recording is not in the repository: ENO_ADS_REVIEW_FULL names it, unpacked"]
fn reads_all_60000_as_the_typescript() {
    let text = std::fs::read_to_string(std::env::var("ENO_ADS_REVIEW_FULL").unwrap()).unwrap();
    assert_eq!(check_all(&text), 60_001);
}

#[test]
fn the_constants_are_those_of_the_typescript() {
    let k = &*KNOWN;
    let judge = JUDGE.as_ref().unwrap();
    assert_eq!(judge.name, k["gemini"]);
    assert_eq!(text::utf16_len(&judge.rules), 733);
    let l = AD_FIELD_LIMITS;
    let limits = json!({
        "legalName": l.legal_name, "taxCode": l.tax_code, "advertiserName": l.advertiser_name, "headline": l.headline, "body": l.body,
        "permitRef": l.permit_ref, "url": l.url,
    });
    for (ours, theirs) in [
        (limits, "limits"),
        (json!(AD_IMAGE_MIN_EDGE), "edge"),
        (json!(AD_IMAGE_ASPECT), "aspect"),
        (json!(AD_IMAGE_MAX_BYTES), "bytes"),
        (json!(AD_IMAGE_MAX_PIXELS as i64), "pixels"),
        (json!(AD_LANDING_MAX_BYTES), "landing"),
        (json!(AD_MODERATION_THRESHOLD), "threshold"),
        (json!(AD_REVIEW_REUSE_MS), "reuse"),
        (json!(AD_REVIEWS_PER_DAY), "day"),
        (json!(AD_REVIEW_FETCHES_PER_HOUR), "hour"),
        (json!(JEV_AD_MODEL), "model"),
        (json!(JEV_AD_THRESHOLDS), "thresholds"),
        (json!(JEV_AD_CALIBRATION), "calibration"),
    ] {
        assert_eq!(ours, k[theirs], "{theirs}");
    }
    let classes = AdQuestionKey::ALL.into_iter().map(stand_in::class);
    assert!(classes.eq(k["questions"].as_object().unwrap().keys().cloned()));
    for code in k["reasons"].as_object().unwrap().keys() {
        let read: ReviewReasonCode = serde_json::from_value(json!(code)).unwrap();
        assert_eq!(json!(read), *code);
    }
}

/// 256 KB of openings that never close, as somebody would write them who wants to cost us time.
#[test]
fn a_hostile_page_is_read_in_time() {
    let started = std::time::Instant::now();
    for part in [
        "<title ",
        "<title>",
        "<meta ",
        "<meta  ",
        "<meta name='",
        "<meta charset=",
        "<",
        "&",
        "<title>&#",
    ] {
        let page = part.repeat(AD_LANDING_MAX_BYTES / part.len());
        landing_head(&decode_page(page.as_bytes(), "text/html").unwrap());
        landing_head(&format!("{page}></title>"));
    }
    landing_head(&format!("<meta{}>", " ".repeat(1999)).repeat(130));
    let took = started.elapsed();
    assert!(took < Duration::from_secs(20), "{took:?}");
}

/// The photo process. Of all steps only the size matters here.
struct Script;

impl Grey for Script {
    async fn grey_9_by_8(&self, _: &[u8]) -> Result<Vec<u8>, PhotoError> {
        Ok(vec![0; 72])
    }
}

impl import_photo_check::Pixels for Script {
    async fn header(&self, _: &[u8]) -> Result<Header, PhotoError> {
        let size = stage(|s| s.step["size"].clone());
        if size == "gone" {
            return Err(PhotoError::Unavailable("no free place".to_owned()));
        }
        let size = size.as_array();
        let size = size.ok_or_else(|| PhotoError::refused("unsupported image"))?;
        let edge = |i: usize| size[i].as_u64().and_then(|n| u32::try_from(n).ok());
        Ok(Header {
            width: edge(0),
            height: edge(1),
            orientation: None,
        })
    }
    async fn entropy(&self, _: &[u8]) -> Result<f64, PhotoError> {
        Ok(7.0)
    }
    async fn thumbnail(&self, _: &[u8]) -> Result<Raw, PhotoError> {
        Ok(Raw {
            data: vec![9; 64 * 64 * 3],
            channels: 3,
        })
    }
    async fn on_white(&self, _: &[u8], _: u32, _: u32) -> Result<Vec<u8>, PhotoError> {
        Ok(b"png".to_vec())
    }
    async fn grey_9_by_8(&self, _: &[u8]) -> Result<Vec<u8>, PhotoError> {
        Ok(vec![0; 72])
    }
}

impl ai_moderation::Pixels for Script {
    async fn thumbnail(&self, photo: &[u8]) -> Result<Vec<u8>, PhotoError> {
        Ok(photo.to_vec())
    }
}

impl media::Pixels for Script {
    async fn on_white(&self, _: &[u8], _: u32) -> Result<Normalized, PhotoError> {
        Ok(Normalized {
            png: b"png".to_vec(),
            width: 800,
            height: 800,
        })
    }
    async fn grey(&self, _: &[u8], _: Region) -> Result<Vec<u8>, PhotoError> {
        Err(PhotoError::Refused(
            "no mark, so nothing to measure".to_owned(),
        ))
    }
    async fn webp(&self, _: &[u8], _: u8) -> Result<Vec<u8>, PhotoError> {
        Ok(b"webp".to_vec())
    }
    async fn small_webp(&self, _: &[u8], _: u32, _: u8) -> Result<Vec<u8>, PhotoError> {
        Err(PhotoError::Refused("not evidence".to_owned()))
    }
}

/// An ad whose picture could not be measured is not refused for its picture.
#[tokio::test]
async fn without_the_photo_process_no_picture_is_refused() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            head_and_body(&mut stream);
            send(
                &mut stream,
                200,
                "content-type: image/jpeg\r\n",
                b"\xff\xd8\xff\xe0 and more than twelve bytes",
            );
        }
    });
    let fetch = Fetch::inside(HangUp::Fails, &[&at]).unwrap();
    for (size, refused) in [
        (json!("gone"), None),
        (Value::Null, Some(ReviewReasonCode::ImageType)),
    ] {
        stage(|s| {
            s.at.clone_from(&at);
            s.step = json!({ "size": size });
        });
        let got = fetch_ad_image(&fetch, &Script, "https://a.test/x.jpg").await;
        assert_eq!(got.err(), Some(refused));
    }
}

/// The step the server answers for, and what it was asked.
#[derive(Default)]
struct Played {
    step: Value,
    image_url: String,
    asked: Vec<Value>,
    jev: Value,
    removed: Vec<String>,
}

fn header(head: &str, name: &str) -> Option<String> {
    let mut lines = head.lines().filter_map(|line| line.split_once(": "));
    let found = lines.find(|(known, _)| known.eq_ignore_ascii_case(name))?;
    Some(found.1.to_owned())
}

fn head_and_body(stream: &mut TcpStream) -> Option<(String, Vec<u8>)> {
    let mut asked = Vec::new();
    let mut part = [0; 8192];
    loop {
        let read = stream.read(&mut part).ok().filter(|n| *n > 0)?;
        asked.extend_from_slice(&part[..read]);
        let Some(end) = asked.windows(4).position(|four| four == b"\r\n\r\n") else {
            continue;
        };
        let head = String::from_utf8(asked[..end].to_vec()).unwrap() + "\r\n";
        let length = header(&head, "content-length").map_or(0, |n| n.parse().unwrap());
        if asked.len() >= end + 4 + length {
            return Some((head, asked[end + 4..].to_vec()));
        }
    }
}

fn send(stream: &mut TcpStream, status: u64, headers: &str, body: &[u8]) {
    let head = format!("HTTP/1.1 {status} X\r\nconnection: close\r\n{headers}\r\n");
    // Whoever has read enough hangs up.
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
}

fn send_page(stream: &mut TcpStream, page: &Value, url: &str) {
    let spaces = |key: &str| vec![b' '; page[key].as_u64().unwrap_or(0) as usize];
    let mut bytes = spaces("lead");
    match page["b64"].as_str() {
        Some(b64) => bytes.extend(js_compat::base64::decode_lenient(b64)),
        None => bytes.extend_from_slice(page["text"].as_str().unwrap_or_default().as_bytes()),
    }
    bytes.extend(spaces("pad"));
    let mut headers = format!("x-from: {}\r\n", page["from"].as_str().unwrap_or(url));
    for (name, key) in [("content-type", "type"), ("location", "to")] {
        if let Some(value) = page[key].as_str().filter(|value| !value.is_empty()) {
            headers += &format!("{name}: {value}\r\n");
        }
    }
    // A body that breaks off is shorter than it said.
    let cut = (page["cut"] == true).then_some(bytes.len() as u64 + 5);
    if let Some(length) = page["declared"].as_u64().or(cut) {
        headers += &format!("content-length: {length}\r\n");
    }
    send(
        stream,
        page["status"].as_u64().unwrap_or(200),
        &headers,
        &bytes,
    );
}

/// What Jev says to all 32 questions.
fn jev_says(j: &Value) -> String {
    let high = j["high"].as_array().into_iter().flatten();
    let high: HashSet<&str> = high.filter_map(Value::as_str).collect();
    let (usual, usual_tokens) = (json!(0.02), json!(640));
    let answers: Map<String, Value> = AdQuestionKey::ALL
        .into_iter()
        .map(stand_in::class)
        .filter(|class| j["drop"] != **class)
        .map(|class| {
            let hot = high.contains(&*class);
            let cold = j.get("value").unwrap_or(&usual);
            let said = json!({ "noul": if hot { &j["hot"] } else { cold } });
            (class, said)
        })
        .collect();
    let tokens = json!({ "input_tokens": j.get("tokens").unwrap_or(&usual_tokens) });
    json!({ "answers": answers, "usage": j.get("usage").unwrap_or(&tokens) }).to_string()
}

/// The internet, Jev and the storage of one step.
fn serve(mut stream: TcpStream, played: &Mutex<Played>) {
    let Some((head, body)) = head_and_body(&mut stream) else {
        return;
    };
    let mut p = played.lock().unwrap();
    let mut first = head.lines().next().unwrap().split(' ');
    let (method, path) = (first.next().unwrap(), first.next().unwrap());
    let json_type = "content-type: application/json\r\n";
    let fails = |p: &Played, what: &str| if p.step[what] == "fail" { 500 } else { 200 };
    if let Some(url) = path.strip_prefix("/?") {
        let url = js_compat::url::decode_component(url).unwrap();
        let asked = json!([url, header(&head, "accept"), header(&head, "user-agent")]);
        p.asked.push(asked);
        let what = if url == p.image_url {
            "image"
        } else {
            "landing"
        };
        send_page(&mut stream, &p.step[what], &url);
    } else if path == "/jev" {
        let text = String::from_utf8(body).unwrap();
        let asked: Value = serde_json::from_str(&text).unwrap();
        let (key, kind) = (
            header(&head, "authorization"),
            header(&head, "content-type"),
        );
        p.jev = json!([method, key, kind, sha256(&text)[..16], asked["state"]]);
        let j = p.step["jev"].clone();
        drop(p);
        if j == "timeout" {
            std::thread::sleep(Duration::from_secs(3));
        }
        if j.is_string() {
            return;
        }
        let answer = j["text"]
            .as_str()
            .map_or_else(|| jev_says(&j), str::to_owned);
        let status = j["status"].as_u64().unwrap_or(200);
        send(&mut stream, status, "", answer.as_bytes());
    } else if method == "DELETE" {
        let names: Value = serde_json::from_slice(&body).unwrap();
        let bucket = path.rsplit('/').next().unwrap();
        for name in names["prefixes"].as_array().unwrap() {
            p.removed
                .push(format!("{bucket}/{}", name.as_str().unwrap()));
        }
        send(&mut stream, fails(&p, "remove"), json_type, b"[]");
    } else {
        assert!(
            path.starts_with("/storage/v1/object/listings/ads/"),
            "{path}"
        );
        assert_eq!((method, &*body), ("POST", &b"webp"[..]));
        let answer = br#"{"Id":"1","Key":"k"}"#;
        send(&mut stream, fails(&p, "store"), json_type, answer);
    }
}

fn replaced(text: &str, pattern: &str, with: impl Fn(&str) -> String) -> String {
    let mut out = String::new();
    let mut end = 0;
    for found in Regex::new(pattern).unwrap().find_iter(text) {
        out.push_str(&text[end..found.start()]);
        out.push_str(&with(&text[found.range()]));
        end = found.end();
    }
    out + &text[end..]
}

/// The milliseconds of `2026-12-27T10:00:00.5`, with or without its `Z`.
fn millis(text: &str) -> i64 {
    let n = |from: usize, to: usize| text[from..to].parse::<i64>().unwrap();
    let month = time::Month::try_from(n(5, 7) as u8).unwrap();
    let day = time::Date::from_calendar_date(n(0, 4) as i32, month, n(8, 10) as u8).unwrap();
    let day = day.midnight().assume_utc().unix_timestamp();
    let seconds = day + n(11, 13) * 3600 + n(14, 16) * 60 + n(17, 19);
    let part = text.get(20..).unwrap_or_default().trim_end_matches('Z');
    seconds * 1000 + format!("{part:0<3}").parse::<i64>().unwrap()
}

/// As the oracle: no ids, no names of files, and times to two minutes from the start of the scenario.
fn norm(text: &str, start: i64) -> String {
    let text = replaced(text, r"\bc[a-z0-9]{24}\b", |_| "{id}".to_owned());
    let file = r#"ads/\d{13}-[a-z0-9]{6}[^".]*\.webp"#;
    let text = replaced(&text, file, |_| "ads/NAME.webp".to_owned());
    let time = r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(\.\d{1,3})?Z?";
    replaced(&text, time, |t| {
        let since = millis(t) - start * 1000;
        format!("{{t{}}}", (since + 60_000).div_euclid(120_000) * 120)
    })
}

/// What was not as recorded, all of it at once.
#[derive(Default)]
struct Wrong(Vec<String>);

impl Wrong {
    /// A long text of the recording is its hash.
    fn same(&mut self, expected: &Value, got: &Value, step: &str) {
        match (expected, got) {
            (Value::Array(some), Value::Array(others)) if some.len() == others.len() => {
                for (one, other) in some.iter().zip(others) {
                    self.same(one, other, step);
                }
            }
            (Value::String(hash), Value::String(text))
                if hash.strip_prefix('#') == sha256(text).get(..16) => {}
            _ if expected == got => {}
            _ => self
                .0
                .push(format!("{step}\n  want {expected}\n  got  {got}")),
        }
    }
}

fn texts(list: &Value) -> Vec<String> {
    let list = list.as_array().into_iter().flatten();
    list.map(|text| text.as_str().unwrap().to_owned()).collect()
}

struct Theatre {
    db: Db,
    admin: PgConnection,
    at: String,
    played: Arc<Mutex<Played>>,
    top: Value,
}

impl Theatre {
    /// The database of `fleetdb shared-lib_ads-3` in `ENO_ADS_REVIEW_DB`. It is emptied.
    async fn open(top: Value) -> Self {
        let url = std::env::var("ENO_ADS_REVIEW_DB").unwrap();
        assert!(
            url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"),
            "not a throwaway database"
        );
        let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", listener.local_addr().unwrap());
        let played = Arc::<Mutex<Played>>::default();
        let shared = played.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let shared = shared.clone();
                std::thread::spawn(move || serve(stream.unwrap(), &shared));
            }
        });
        let mut theatre = Self {
            db: Db::connect(&config).await.unwrap(),
            admin: PgConnection::connect(&url).await.unwrap(),
            at,
            played,
            top,
        };
        let seed = theatre.top["seed"].clone();
        theatre.run(&seed, 0).await;
        theatre
    }

    /// `{t-60}` is a minute before the start.
    async fn run(&mut self, sql: &Value, start: i64) {
        for sql in texts(sql) {
            let sql = replaced(&sql, r"\{t-?\d+\}", |t| {
                let since: i64 = t[2..t.len() - 1].parse().unwrap();
                let at = DbTime::from_millis((start + since) * 1000);
                at.unwrap().to_string()
            });
            let sql = sqlx::raw_sql(AssertSqlSafe(sql));
            sql.execute(&mut self.admin).await.unwrap();
        }
    }

    fn reviewer(&self, step: &Value) -> AdReviewer<Script> {
        let mut settings = HashMap::from([
            ("NEXT_PUBLIC_SUPABASE_URL", PUBLIC),
            ("TYPESAFE_API_KEY", "key-1"),
        ]);
        for (name, value) in step["env"].as_object().into_iter().flatten() {
            settings.insert(name, value.as_str().unwrap());
        }
        let settings = settings.into_iter();
        let config = Config::new(settings.map(|(name, value)| (name.to_owned(), value.to_owned())));
        let storage = Storage::new(PUBLIC, Some(&self.at), "a-login-for-files").unwrap();
        let cx = Cx {
            db: self.db.clone(),
            fetch: Fetch::inside(HangUp::Fails, &[&self.at]).unwrap(),
            bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
            storage: (step["store"] != "none").then_some(storage),
            config: Arc::new(config),
        };
        let translator = Translator::new(cx.clone(), None, Arc::new(GeminiBench::default()));
        let mut reviewer = AdReviewer::new(cx, None, Script, translator);
        assert_eq!(reviewer.jev_url, "https://api.typesafe.ai/v1/systemone");
        reviewer.jev_url = format!("{}/jev", self.at);
        let soon = Duration::from_millis(700);
        if step["jev"] == "timeout" {
            reviewer.jev_deadline = soon;
        }
        if step["gemini"] == "hang" {
            reviewer.gemini_deadline = soon;
        }
        reviewer
    }

    async fn rows(&mut self, start: i64) -> Vec<String> {
        let sql = AssertSqlSafe(self.top["state"].as_str().unwrap().to_owned());
        let rows: Vec<(String, String)> = sqlx::query_as(sql)
            .fetch_all(&mut self.admin)
            .await
            .unwrap();
        rows.iter()
            .map(|(a, b)| format!("{} {}", norm(a, start), norm(b, start)))
            .collect()
    }

    async fn counts(&mut self) -> Value {
        let sql = AssertSqlSafe(self.top["counts"].as_str().unwrap().to_owned());
        let rows: Vec<(String, String, i32)> = sqlx::query_as(sql)
            .fetch_all(&mut self.admin)
            .await
            .unwrap();
        json!(rows)
    }
}

/// The recorded form of an answer.
fn told(got: Result<ReviewOutcome, Error>, start: i64) -> Value {
    let (kind, creative, view) = match got {
        Err(error) => {
            println!("{error}");
            return json!("throws");
        }
        Ok(ReviewOutcome::Approved { creative, view }) => ("approved", Some(creative), view),
        Ok(ReviewOutcome::Refused { creative, view }) => ("refused", creative, view),
        Ok(ReviewOutcome::Unavailable(view)) => ("unavailable", None, view),
        Ok(ReviewOutcome::Limited(view)) => ("limited", None, view),
    };
    assert_eq!(creative.as_ref().map(|c| &c.id), view.creative_id.as_ref());
    let view = norm(&js_json::stringify(&view).unwrap(), start);
    json!([kind, view, creative.is_some()])
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn reviews_as_the_typescript() {
    let mut lines = [
        include_str!("../tests/fixtures/shared-lib_ads-3-reviews-0.jsonl"),
        include_str!("../tests/fixtures/shared-lib_ads-3-reviews-1.jsonl"),
        include_str!("../tests/fixtures/shared-lib_ads-3-reviews-2.jsonl"),
        include_str!("../tests/fixtures/shared-lib_ads-3-reviews-3.jsonl"),
    ]
    .into_iter()
    .flat_map(str::lines)
    .map(|line| js_json::parse(line).unwrap());
    let mut t = Theatre::open(lines.next().unwrap()).await;
    let top = t.top.clone();
    let mut wrong = Wrong::default();
    let mut steps = 0;
    for scenario in lines {
        t.run(&top["reset"], 0).await;
        let start = DbTime::now().millis() / 1000;
        let mut rows: Vec<String> = Vec::new();
        let mut counts = json!([]);
        for step in scenario["steps"].as_array().unwrap() {
            steps += 1;
            let raw = step.get("whole").cloned();
            let raw = raw.unwrap_or_else(|| with(&top["fields"], &step["raw"]));
            let usual = json!({
                "size": [800, 800], "gemini": top["gemini"], "image": top["image"], "landing": top["page"], "jev": {},
            });
            let mut whole = with(&usual, step);
            // Somebody's own network, behind a redirect: the client refuses it.
            for what in ["image", "landing"] {
                if whole[what] == "refuse" {
                    whole[what] = json!({ "status": 302, "to": "http://10.0.0.1/" });
                }
            }
            *t.played.lock().unwrap() = Played {
                step: whole.clone(),
                image_url: raw["imageUrl"].as_str().unwrap_or_default().to_owned(),
                ..Played::default()
            };
            stage(|s| {
                *s = stand_in::Stage {
                    at: t.at.clone(),
                    step: whole.clone(),
                    ..stand_in::Stage::default()
                }
            });
            t.run(&step["sql"], start).await;
            let seller = step["seller"].as_str().unwrap_or("s1");
            let now = (start + step["now"].as_i64().unwrap_or(0)) * 1000;
            let now = DbTime::from_millis(now).unwrap();
            let got = t.reviewer(&whole).review_creative(seller, &raw, now).await;
            t.run(&step["after"], start).await;
            // The translations are warmed behind the answer.
            tokio::time::sleep(Duration::from_millis(5)).await;

            let at = format!("{} {}", scenario["name"], step["seller"]);
            let mut same = |key: &str, got: Value| {
                let nothing = if got.is_array() {
                    json!([])
                } else {
                    Value::Null
                };
                wrong.same(
                    step.get(key).unwrap_or(&nothing),
                    &got,
                    &format!("{at} {key}"),
                );
            };
            same("out", told(got, start));
            let s = stage(std::mem::take);
            let logs = norm(&js_json::stringify(&s.logs).unwrap(), start);
            same("logs", js_json::parse(&logs).unwrap());
            same("judged", json!(s.judged));
            same("warmed", json!(s.warmed));
            same(
                "stored",
                if s.stored == 0 {
                    Value::Null
                } else {
                    json!(s.stored)
                },
            );
            {
                let p = t.played.lock().unwrap();
                same("jevAsked", p.jev.clone());
                let removed: Vec<String> = p.removed.iter().map(|n| norm(n, start)).collect();
                same("removed", json!(removed));
                let usual = top["usual"].as_array().unwrap();
                let as_usual = usual.get(..p.asked.len()) == Some(&p.asked[..]);
                same(
                    "asked",
                    if as_usual {
                        json!(p.asked.len())
                    } else {
                        json!(p.asked)
                    },
                );
            }
            let left = t.rows(start).await;
            if let Some(new) = step.get("rows") {
                same("total", json!(left.len()));
                let known = left.len().saturating_sub(new.as_array().unwrap().len());
                same("rows", json!(left[known..]));
            } else if left != rows {
                same("rows", json!(left));
            }
            rows = left;
            counts = step.get("counts").cloned().unwrap_or(counts);
            let counted = t.counts().await;
            if counted != counts {
                same("counts", counted);
            }
        }
    }
    an_unread_page_is_never_judged(&mut t).await;
    let Wrong(wrong) = wrong;
    let some: String = wrong.iter().take(40).map(|w| format!("{w}\n")).collect();
    assert!(wrong.is_empty(), "{} differ:\n{some}", wrong.len());
    assert!(steps > 130, "{steps}");
}

/// ⚠️ Not as the TypeScript, which reads these pages: [`decode_page`].
async fn an_unread_page_is_never_judged(t: &mut Theatre) {
    let top = t.top.clone();
    t.run(&top["reset"], 0).await;
    let wide: Vec<u8> =
        "<title>Casino online</title><meta name=\"description\" content=\"Bet now\">"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
    // `ma túy` in windows-1258, where the accent is a letter of its own.
    let one_byte = b"<title>ma tu\xecy</title>".to_vec();
    let start = DbTime::now().millis() / 1000;
    for (charset, page, headline, want) in [
        ("utf-16le", &wide, "Saigon Bean", "unavailable"),
        ("windows-1258", &one_byte, "Saigon Bean", "unavailable"),
        // What can be read is still judged first.
        ("utf-16le", &wide, "Bán vape", "refused"),
    ] {
        let raw = with(&top["fields"], &json!({ "headline": headline }));
        let page = js_compat::base64::encode(page);
        let step = json!({
            "size": [800, 800], "gemini": top["gemini"], "image": top["image"], "jev": {},
            "landing": { "type": format!("text/html; charset={charset}"), "b64": page },
        });
        *t.played.lock().unwrap() = Played {
            step: step.clone(),
            image_url: raw["imageUrl"].as_str().unwrap().to_owned(),
            ..Played::default()
        };
        stage(|s| {
            *s = stand_in::Stage {
                at: t.at.clone(),
                step: step.clone(),
                ..stand_in::Stage::default()
            }
        });
        let now = DbTime::from_millis(start * 1000).unwrap();
        let got = t.reviewer(&step).review_creative("s1", &raw, now).await;
        assert_eq!(told(got, start)[0], want, "{charset} {headline}");
        let s = stage(std::mem::take);
        assert!(s.judged.is_empty() && s.stored == 0, "{charset}");
        assert_eq!(t.played.lock().unwrap().jev, Value::Null, "{charset}");
        assert!(t.rows(start).await.is_empty(), "{charset}");
        let logs = js_json::stringify(&s.logs).unwrap();
        assert_eq!(
            logs.contains("ad_review_landing_charset"),
            want == "unavailable",
            "{logs}"
        );
    }
}

#[tokio::test]
async fn only_a_picture_of_the_review_is_deleted() {
    let config = Config::new([("NEXT_PUBLIC_SUPABASE_URL".to_owned(), PUBLIC.to_owned())]);
    let cx = Cx {
        db: Db::open(&DbConfig::new("postgresql://nobody@127.0.0.1:9/none").unwrap()).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(config),
    };
    let logs = || stage(|s| std::mem::take(&mut s.logs));
    let at = |path: &str| format!("{PUBLIC}/storage/v1/object/public/{path}");
    for url in [
        String::new(),
        at("listings/a.webp"),
        at("listings/xads/a.webp"),
        at("listing-videos/ads/a.mp4"),
    ] {
        assert!(!remove_ad_image(&cx, &url).await, "{url}");
    }
    assert!(logs().is_empty());
    // One of the review's own, but there is no login for files.
    assert!(!remove_ad_image(&cx, &at("listings/ads/a.webp")).await);
    assert_eq!(logs(), [json!(["error", { "op": "ads.image.remove" }])]);
}
