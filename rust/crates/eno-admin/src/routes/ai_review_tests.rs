//! `oracle/pure.ts` and `oracle/route.ts`: what TypeScript asked the model, kept and answered. With `AI_REVIEW_FULL=<folder>` the tests read
//! the full recordings (`gunzip` of `oracle/full/*.jsonl.gz`) instead of the first cases.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Mutex;

use axum::body::{Body, to_bytes};
use eno_ai::claude_first::{GeminiApi, GeminiError, GenResponse};
use eno_bridge::Bridge;
use eno_db::{BoxFuture, DbConfig, RoleCheck};
use eno_fetch::storage::Storage;
use eno_fetch::{Fetch, HangUp};
use sqlx::{Connection, PgConnection};

use super::*;

/// 2026-12-27T05:00:00.000Z
const NOW: i64 = 1_798_347_600_000;
const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";

fn now() -> DbTime {
    time(NOW)
}

fn time(ms: i64) -> DbTime {
    DbTime::from_millis(ms).unwrap()
}

/// The cases of one recording, a line each.
fn cases(name: &str, few: &str) -> Vec<Value> {
    let full = std::env::var("AI_REVIEW_FULL").ok();
    let full = full.map(|dir| std::fs::read_to_string(format!("{dir}/{name}.jsonl")).unwrap());
    let lines = full.as_deref().unwrap_or(few).lines();
    lines
        // Our own reader: serde refuses the half of an emoji JavaScript writes (U+FFFD here, DECISIONS-2 24).
        .map(|line| js_json::parse(line).unwrap())
        .collect()
}

macro_rules! cases {
    ($name:literal) => {
        cases(
            $name,
            include_str!(concat!(
                "../../tests/fixtures/area-admin-ai-review-1-",
                $name,
                ".jsonl"
            )),
        )
    };
}

fn text_of(row: &Value, name: &str) -> String {
    row[name].as_str().unwrap().to_owned()
}

/// The answer of TypeScript as Rust writes it: half an emoji is U+FFFD.
fn mended(case: &Value) -> String {
    js_json::stringify(&js_json::parse(&text_of(case, "text")).unwrap()).unwrap()
}

fn maybe(row: &Value, name: &str) -> Option<String> {
    row[name].as_str().map(str::to_owned)
}

fn time_of(row: &Value, name: &str) -> Option<DbTime> {
    row[name].as_i64().map(time)
}

fn whole(row: &Value, name: &str) -> i32 {
    i32::try_from(row[name].as_i64().unwrap()).unwrap()
}

fn rows<T>(list: &Value, of: impl Fn(&Value) -> T) -> Vec<T> {
    list.as_array().into_iter().flatten().map(of).collect()
}

fn some<T>(row: &Value, of: impl Fn(&Value) -> T) -> Option<T> {
    (!row.is_null()).then(|| of(row))
}

fn report(row: &Value) -> ReportRow {
    ReportRow {
        reason: maybe(row, "reason").unwrap_or_default(),
        detail: maybe(row, "detail"),
        severity: maybe(row, "severity"),
        created_at: time_of(row, "createdAt").unwrap_or(now()),
        listing_id: None,
        conversation_id: None,
        reporter_profile_id: None,
        target_profile_id: None,
        target_seller_id: None,
        seller_response: maybe(row, "sellerResponse"),
        seller_responded_at: time_of(row, "sellerRespondedAt"),
        appeal_note: maybe(row, "appealNote"),
        appeal_images: maybe(row, "appealImages"),
        appealed_at: time_of(row, "appealedAt"),
        ai_analysis: maybe(row, "aiAnalysis"),
        ai_analyzed_at: time_of(row, "aiAnalyzedAt"),
        last_message_at: time_of(row, "lastMessageAt"),
    }
}

fn listing(row: &Value) -> ListingRow {
    ListingRow {
        title: text_of(row, "title"),
        description: text_of(row, "description"),
        price: row["price"].as_f64().unwrap(),
        condition: maybe(row, "condition"),
        images: text_of(row, "images"),
        category: text_of(row, "category"),
        seller_id: "s1".to_owned(),
        owner_id: row["sellerOwned"].as_bool().unwrap().then(Uuid::nil),
        seller: Shop {
            name: text_of(row, "sellerName"),
            trust_score: whole(row, "sellerTrustScore"),
            trust_tier: text_of(row, "sellerTrustTier"),
            member_since: time_of(row, "sellerMemberSince").unwrap(),
        },
    }
}

fn evidence(case: &Value) -> Evidence {
    Evidence {
        report: report(&case["report"]),
        listing: some(&case["listing"], listing),
        reporter: some(&case["reporter"], |row| ReporterRow {
            display_name: maybe(row, "displayName"),
            trust_score: whole(row, "trustScore"),
            false_report_strikes: whole(row, "falseReportStrikes"),
            created_at: time_of(row, "createdAt").unwrap(),
        }),
        thread: rows(&case["thread"], |row| Statement {
            sender_role: text_of(row, "senderRole"),
            body: text_of(row, "body"),
            images: maybe(row, "images"),
            created_at: time_of(row, "createdAt").unwrap(),
        }),
        messages: rows(&case["messages"], |row| Message {
            from_buyer: row["fromBuyer"].as_bool().unwrap(),
            body: text_of(row, "body"),
            kind: text_of(row, "kind"),
            offer_amount: row["offerAmount"].as_f64(),
            offer_status: maybe(row, "offerStatus"),
        }),
        account: some(&case["target"], |row| AccountRow {
            display_name: maybe(row, "displayName"),
            trust_score: whole(row, "trustScore"),
            trust_tier: text_of(row, "trustTier"),
            created_at: time_of(row, "createdAt").unwrap(),
        }),
        shop: some(&case["targetSeller"], |row| Shop {
            name: text_of(row, "name"),
            trust_score: whole(row, "trustScore"),
            trust_tier: text_of(row, "trustTier"),
            member_since: time_of(row, "memberSince").unwrap(),
        }),
        confirmed_before: case["prior"].as_i64().unwrap(),
        photos: usize::try_from(case["photos"].as_u64().unwrap()).unwrap(),
    }
}

#[test]
fn the_questions_of_typescript() {
    let cases = cases!("prompts");
    assert!(cases.len() > 20);
    for (at, case) in cases.iter().enumerate() {
        assert_eq!(
            sections(&evidence(case), now()).join("\n\n"),
            text_of(case, "prompt"),
            "{at}"
        );
    }
}

#[test]
fn the_instructions_stand_before_the_evidence() {
    let nothing = serde_json::json!({ "report": {}, "prior": 0, "photos": 0 });
    let whole = build_prompt(&evidence(&nothing), now()).unwrap();
    assert!(whole.starts_with("You are a neutral trust-&-safety adjudicator for eno.vn, "));
    assert!(
        whole.contains(
            "\n\nEVIDENCE:\n\nREPORT\n- Reason: \n- Filed: 2026-12-27 (under a day ago)\n"
        )
    );
}

#[test]
fn the_verdicts_of_typescript() {
    let cases = cases!("verdicts");
    assert!(cases.len() > 90);
    for case in &cases {
        let answer = case["in"].as_str().unwrap_or_default();
        let calls = case["calls"].as_u64().unwrap();
        let status = case["status"].as_u64().unwrap();
        match read_verdict(answer) {
            Ok(verdict) => {
                assert_eq!((calls, status), (1, 200), "{answer}");
                let text = js_json::stringify(&verdict).unwrap();
                assert_eq!(text, mended(case), "{answer}");
            }
            Err(VerdictError::Unreadable) => assert_eq!((calls, status), (2, 502), "{answer}"),
            Err(VerdictError::Null) => assert_eq!((calls, status), (1, 500), "{answer}"),
            Err(VerdictError::NoOutcome) => assert_eq!((calls, status), (1, 502), "{answer}"),
        }
    }
}

#[test]
fn the_bodies_and_kept_answers_of_typescript() {
    for case in &cases!("asked") {
        let body = text_of(case, "body");
        let status = case["status"].as_u64().unwrap();
        let parsed = js_json::parse_bytes(body.as_bytes()).ok();
        let Some(parsed) = parsed.filter(|body| !body.is_null()) else {
            // `null` is a 500 there; 1e999 is read there and finds a report (DECISIONS-2 21 and 27).
            let on_purpose = body == "null" || body.contains("1e999");
            assert!(status == 400 || on_purpose, "{body}");
            continue;
        };
        let (id, force) = asked(&parsed);
        assert_eq!(id.is_empty(), case["asked"].is_null(), "{body}");
        if id.is_empty() {
            assert_eq!(status, 400, "{body}");
            continue;
        }
        let expected = case["asked"].as_str().unwrap();
        assert_eq!(id, expected, "{body}");
        let kept = kept_answer(&report(case)).filter(|_| !force);
        assert_eq!(kept.is_none(), case["calls"] == 1, "{case}");
        if let Some(kept) = kept {
            assert_eq!(js_json::stringify(&kept).unwrap(), mended(case));
        }
    }
}

// ── Servers of this machine ──

/// Reads one request, its body too.
fn question(stream: &mut impl Read) -> String {
    let (mut got, mut piece) = (Vec::new(), [0; 4096]);
    loop {
        let size = stream.read(&mut piece).unwrap_or(0);
        got.extend_from_slice(&piece[..size]);
        let text = String::from_utf8_lossy(&got).into_owned();
        if let Some((head, body)) = text.split_once("\r\n\r\n") {
            let length = head.to_ascii_lowercase();
            let length = length
                .lines()
                .find_map(|line| line.strip_prefix("content-length: "));
            if body.len() >= length.map_or(0, |n| n.parse().unwrap()) {
                return text;
            }
        }
        if size == 0 {
            return text;
        }
    }
}

fn server(answer: impl Fn(&str) -> Vec<u8> + Send + Sync + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let answer = Arc::new(answer);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let (mut stream, answer) = (stream.unwrap(), answer.clone());
            std::thread::spawn(move || {
                let asked = question(&mut stream);
                // A client that has seen enough hangs up.
                let _ = stream.write_all(&answer(&asked));
            });
        }
    });
    base
}

fn reply(status: u64, kind: Option<&str>, body: &[u8]) -> Vec<u8> {
    let kind = kind.map_or_else(String::new, |kind| format!("Content-Type: {kind}\r\n"));
    let size = body.len();
    let head =
        format!("HTTP/1.1 {status} X\r\n{kind}Connection: close\r\nContent-Length: {size}\r\n\r\n");
    [head.as_bytes(), body].concat()
}

type Files = Arc<Mutex<Map<String, Value>>>;

/// The public photos at `/<name>`, the private ones at their address in the storage server.
fn photo_server() -> (String, Files) {
    let files = Files::default();
    let known = files.clone();
    let base = server(move |asked| {
        let path = asked.split(' ').nth(1).unwrap_or_default();
        let kept = path.strip_prefix("/storage/v1/object/evidence/");
        if kept.is_some() {
            let head = asked.to_ascii_lowercase();
            assert!(head.contains("authorization: bearer a-login-for-files"));
        }
        let name = kept.or(path.strip_prefix('/')).unwrap_or_default();
        let Some(file) = known.lock().unwrap().get(name).cloned() else {
            return reply(404, Some("image/png"), b"gone");
        };
        let body = match file["size"].as_u64() {
            Some(size) => vec![b'x'; usize::try_from(size).unwrap()],
            None => text_of(&file, "body").into_bytes(),
        };
        let kind = match file.get("type") {
            None => Some("image/webp"),
            Some(kind) => kind.as_str(),
        };
        reply(file["status"].as_u64().unwrap_or(200), kind, &body)
    });
    (base, files)
}

/// The photo process of the recording.
struct Script;

impl Pixels for Script {
    async fn shrink(&self, photo: &[u8]) -> Result<Vec<u8>, PhotoError> {
        if photo.starts_with(b"bad") {
            return Err(PhotoError::Refused("unsupported image".to_owned()));
        }
        if photo.starts_with(b"gone") {
            return Err(PhotoError::Unavailable("no free place".to_owned()));
        }
        if photo.starts_with(b"void") {
            return Ok(Vec::new());
        }
        let start = String::from_utf8_lossy(&photo[..photo.len().min(12)]).into_owned();
        Ok(format!("small:{}:{start}", photo.len()).into_bytes())
    }
}

/// The admin's review goes on without it and counts only the photos the model saw.
#[tokio::test]
async fn a_photo_without_the_photo_process_is_left_out() {
    let (base, files) = photo_server();
    for name in ["gone", "good"] {
        let file = json!({ "body": name });
        files.lock().unwrap().insert(name.to_owned(), file);
    }
    let cx = cx_on("postgresql://nobody@127.0.0.1:1/none", &base, &[]);
    let web = |name: &str| Picture::Web(format!("{base}/{name}"));
    let seen = pictures(&cx, &Script, &[web("gone"), web("good")]).await;
    assert_eq!(seen, [js_compat::base64::encode(b"small:4:good")]);
}

fn cx_on(database: &str, photos: &str, settings: &[(&str, &str)]) -> Cx {
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    let settings = settings.iter();
    let settings = settings.map(|(name, value)| ((*name).to_owned(), (*value).to_owned()));
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::inside(HangUp::Fails, &[photos]).unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"s".repeat(32)).unwrap(),
        storage: Some(Storage::new(photos, Some(photos), "a-login-for-files").unwrap()),
        config: Arc::new(Config::new(settings)),
    }
}

#[tokio::test]
async fn the_photos_of_typescript() {
    let (base, files) = photo_server();
    let cx = cx_on(NOWHERE, &base, &[]);
    let here = |raw: &Value| {
        let raw = raw.as_str()?;
        Some(raw.replace("https://img.test/", &format!("{base}/")))
    };
    let cases = cases!("photos");
    assert!(cases.len() > 90);
    for (at, case) in cases.iter().enumerate() {
        *files.lock().unwrap() = case["files"].as_object().unwrap().clone();
        let nothing = serde_json::json!({ "report": {}, "prior": 0, "photos": 0 });
        let mut e = evidence(&nothing);
        e.report.appeal_images = here(&case["appeal"]);
        e.report.appealed_at = (case["appealed"] == true).then(now);
        e.thread = rows(&case["thread"], |images| Statement {
            sender_role: String::new(),
            body: String::new(),
            images: images.as_str().map(str::to_owned),
            created_at: now(),
        });
        e.listing = here(&case["listing"]).map(|images| {
            let mut shown = listing(&serde_json::json!({ "title": "", "description": "", "price": 1, "images": "", "category": "",
                "sellerOwned": false, "sellerName": "", "sellerTrustScore": 1, "sellerTrustTier": "", "sellerMemberSince": 0 }));
            shown.images = images;
            shown
        });
        let shown = pictures(&cx, &Script, &picture_sources(&e)).await;
        let expected = rows(&case["shown"], |one| {
            base64::encode(one.as_str().unwrap().as_bytes())
        });
        assert_eq!(shown, expected, "{at}");
    }
    // Without a login for files the private ones are left out.
    let nowhere = Cx {
        storage: None,
        ..cx
    };
    let kept = [Picture::Kept("p1".to_owned())];
    assert!(pictures(&nowhere, &Script, &kept).await.is_empty());
}

// ── The route behind the gate ──

#[derive(Default)]
struct Model {
    /// None: the call fails. So does one past the end.
    script: Mutex<Vec<Option<String>>>,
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
        let mut asked = self.asked.lock().unwrap();
        let answer = self.script.lock().unwrap().get(asked.len()).cloned();
        asked.push(req.clone());
        Box::pin(async move {
            let text = answer.flatten().ok_or_else(down)?;
            Ok(GenResponse {
                text,
                ..GenResponse::default()
            })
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

fn desk(ai: OnceLock<Option<Ai>>) -> Arc<Desk<Script>> {
    Arc::new(Desk {
        pixels: Script,
        ai,
        auth: OnceLock::new(),
        clock: now,
    })
}

async fn send(cx: &Cx, desk: Arc<Desk<Script>>, body: &str) -> (u64, String) {
    let request = Request::new(Body::from(body.to_owned()));
    let answer = review(cx, desk, request).await;
    let status = u64::from(answer.status().as_u16());
    let body = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

#[tokio::test]
async fn without_a_model_the_body_is_not_looked_at() {
    let cx = cx_on(NOWHERE, "http://127.0.0.1:1", &[]);
    let answer = send(&cx, desk(OnceLock::new()), "{").await;
    assert_eq!(answer, (503, r#"{"error":"ai_unavailable"}"#.to_owned()));
}

#[tokio::test]
async fn a_judge_thinks_hard_and_sees_the_photos_first() {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let seen = asked.clone();
    let claude = server(move |question| {
        let (_, body) = question.split_once("\r\n\r\n").unwrap();
        seen.lock()
            .unwrap()
            .push(serde_json::from_str::<Value>(body).unwrap());
        let text = r#"{"outcome":"dismiss","confidence":1}"#;
        let answer = serde_json::json!({ "content": [{ "type": "text", "text": text }], "stop_reason": "end_turn", "model": "m",
            "usage": { "input_tokens": 1, "output_tokens": 1 } });
        reply(200, Some("application/json"), answer.to_string().as_bytes())
    });
    let settings = [
        ("ANTHROPIC_API_KEY", "k"),
        ("ANTHROPIC_BASE_URL", claude.as_str()),
    ];
    let cx = cx_on(NOWHERE, "http://127.0.0.1:1", &settings);
    let desk = desk(OnceLock::new());
    let ai = desk.ai(&cx.config).unwrap();
    let verdict = ask(ai, &["AAAA".to_owned()], "the question").await.unwrap();
    assert_eq!((verdict.outcome, verdict.confidence), ("dismiss", 1.0));
    let asked = asked.lock().unwrap();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0]["model"], "claude-sonnet-5-6");
    assert_eq!(asked[0]["max_tokens"], 12_288);
    assert_eq!(asked[0]["output_config"]["effort"], "high");
    let content = &asked[0]["messages"][0]["content"];
    assert_eq!(content[0]["source"]["data"], "AAAA");
    assert_eq!(content[1]["text"], "the question");
}

/// An admin gets as far as the missing model; anybody else is refused before that.
#[tokio::test]
async fn only_an_admin_with_a_cookie_comes_in() {
    use tower::ServiceExt;
    let auth = server(|asked| {
        let asked = asked.to_ascii_lowercase();
        let token = asked.split("authorization: bearer ").nth(1);
        let who = token
            .and_then(|rest| rest.lines().next())
            .unwrap_or_default();
        if who == "ended" {
            let body = br#"{"error_code":"session_not_found"}"#;
            return reply(403, Some("application/json"), body);
        }
        let id = Uuid::nil();
        let body = format!(r#"{{"id":"{id}","email":"{who}@Example.test"}}"#);
        reply(200, Some("application/json"), body.as_bytes())
    });
    let settings = [
        ("NEXT_PUBLIC_SUPABASE_URL", auth.as_str()),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
        ("ADMIN_EMAILS", "boss@example.test"),
    ];
    let cx = cx_on(NOWHERE, "http://127.0.0.1:1", &settings);
    let routes = routes(Script).with_state(cx);
    let at = DbTime::now().millis() / 1000 + 3600;
    let cookie = |who: &str| {
        format!(
            r#"sb-127-auth-token={{"access_token":"{who}","refresh_token":"r","expires_at":{at}}}"#
        )
    };
    let forbidden = r#"{"error":"Forbidden"}"#;
    for (name, value, status, body) in [
        (
            "cookie",
            cookie("boss"),
            503,
            r#"{"error":"ai_unavailable"}"#,
        ),
        ("cookie", cookie("member"), 403, forbidden),
        ("cookie", cookie("ended"), 403, forbidden),
        ("authorization", "Bearer boss".to_owned(), 403, forbidden),
        ("x-nothing", String::new(), 403, forbidden),
    ] {
        let request = Request::post(PATH)
            .header(name, &value)
            .body(Body::from("{"));
        let answer = routes.clone().oneshot(request.unwrap()).await.unwrap();
        assert_eq!(answer.status(), status, "{value}");
        let ended = answer.headers().contains_key("set-cookie");
        assert_eq!(ended, value.contains("ended"), "{value}");
        let got = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
        assert_eq!(got, body, "{value}");
    }
}

/// `AI_REVIEW_DB=$(W/bin/fleetdb area-admin-ai-review-1)`
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_answers_and_rows_of_typescript() {
    let url = std::env::var("AI_REVIEW_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway"
    );
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let mut lines = include_str!("../../tests/fixtures/area-admin-ai-review-1-route.jsonl").lines();
    let head: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    let (base, files) = photo_server();
    *files.lock().unwrap() = head["files"].as_object().unwrap().clone();
    // The login of `oracle/grants.toml`, if there is one: then a grant that is missing there fails the test.
    let login = std::env::var("AI_REVIEW_ROLE_DB").unwrap_or_else(|_| url.clone());
    let cx = cx_on(&login, &base, &[]);
    let full = text_of(&head, "full");
    let instructions = &PROMPT.as_ref().unwrap().before_evidence;
    let before = |case: &Value| {
        let sql = |list: &Value| rows(list, |sql| sql.as_str().unwrap().to_owned());
        [sql(&head["seed"]), sql(&case["before"])].concat()
    };
    let mut seen = HashMap::new();
    for line in lines {
        let case: Value = serde_json::from_str(line).unwrap();
        let name = text_of(&case, "name");
        for sql in before(&case) {
            let sql = sql.replace("https://img.test/", &format!("{base}/"));
            run(&mut admin, &sql).await;
        }
        let model = Arc::new(Model::default());
        *model.script.lock().unwrap() = rows(&case["script"], |text| {
            text.as_str().map(|text| text.replace("{FULL}", &full))
        });
        let ai = if case["configured"] == false {
            OnceLock::new()
        } else {
            let ai = Ai::claude_first(None, Some(model.clone()), "claude").unwrap();
            OnceLock::from(Some(ai.as_judge()))
        };
        let got = send(&cx, desk(ai), &text_of(&case, "body")).await;
        for sql in rows(&case["after"], |sql| sql.as_str().unwrap().to_owned()) {
            run(&mut admin, &sql).await;
        }
        let expected = match case.get("differs") {
            Some(ours) => (
                ours[0].as_u64().unwrap(),
                ours[1].as_str().unwrap().to_owned(),
            ),
            None => (
                case["status"].as_u64().unwrap(),
                text_of(&case, "text").replace("{FULL}", &full),
            ),
        };
        assert_eq!(got, expected, "{name}");

        let asked = model.asked.lock().unwrap().clone();
        let expected = case["model"].as_array().unwrap();
        assert_eq!(asked.len(), expected.len(), "{name}");
        for (at, (asked, expected)) in asked.iter().zip(expected).enumerate() {
            assert_eq!(asked.model, expected["model"], "{name}");
            if let Some(config) = expected.get("config") {
                let config = js_json::stringify(config).unwrap();
                assert_eq!(js_json::stringify(&asked.config).unwrap(), config, "{name}");
            }
            if at == 0 {
                let contents = asked.contents.to_string();
                let words = js_json::stringify(instructions).unwrap();
                let contents = contents.replace(words.trim_matches('"'), "{PROMPT}");
                assert_eq!(contents, expected["contents"].to_string(), "{name}");
                seen.insert(name.clone(), contents);
            }
        }
        let left: String = sqlx::query_scalar(sqlx::AssertSqlSafe(text_of(&head, "state")))
            .fetch_one(&mut admin)
            .await
            .unwrap();
        let left = serde_json::from_str::<Value>(&left).unwrap().to_string();
        let expected = case["left"].to_string();
        let in_json = js_json::stringify(&full).unwrap();
        let expected = expected.replace(
            "{FULL}",
            in_json.trim_start_matches('"').trim_end_matches('"'),
        );
        assert_eq!(left, expected, "{name}");
        let spent: i32 = sqlx::query_scalar(sqlx::AssertSqlSafe(text_of(&head, "spent")))
            .fetch_one(&mut admin)
            .await
            .unwrap();
        assert_eq!(i64::from(spent), case["spent"].as_i64().unwrap(), "{name}");
    }
    assert!(seen["report r7"].contains("4 photo(s) attached"));
}

async fn run(admin: &mut PgConnection, sql: &str) {
    sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_owned()))
        .execute(admin)
        .await
        .unwrap();
}
