//! Expected values come from the TypeScript: `w/shared-lib_mcp-1/oracle/x.ts` ran the handlers of `ad-tools.ts` over stand-ins of the ads
//! modules and zod's `safeParse`; `db.ts`, `waits.ts` and `paid.ts` ran them on rows of a throwaway database.

#![allow(clippy::unwrap_used, clippy::panic)] // a test that cannot read its recording fails

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use eno_ads::book::{AdRow, Settlement};
use eno_ai::import_photo_check::{Header, Raw};
use eno_ai::translate::Translator;
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{Db, DbConfig, DbTime, RoleCheck};
use eno_fetch::{Fetch, HangUp};
use eno_photos::PhotoError;
use eno_trust::media::{Normalized, Region};
use sqlx::{AssertSqlSafe, Connection, PgConnection};

use super::*;

fn lines(text: &str) -> impl Iterator<Item = Value> {
    text.lines().map(|line| js_json::parse(line).unwrap())
}

fn text_of(value: &Value) -> String {
    js_json::stringify(value).unwrap()
}

/// As the recording writes an outcome: `ok` (with `meta`), or `err` and `message`.
fn written(outcome: Result<ToolAnswer, ToolFailure>) -> Value {
    match outcome {
        Ok(ToolAnswer::Plain(answer)) => json!({ "ok": answer }),
        Ok(ToolAnswer::WithMeta(answer, meta)) => json!({ "ok": answer, "meta": meta }),
        Err(ToolFailure::Tool(error)) => json!({ "err": error.code, "message": error.message }),
        Err(ToolFailure::PaymentRequired(asked)) => json!({ "pay": asked }),
        Err(other) => json!({ "other": format!("{other:?}") }),
    }
}

#[test]
fn the_descriptors_are_the_five_in_order() {
    let names: Vec<_> = ad_tool_descriptors()
        .iter()
        .map(|tool| tool.0["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, AdToolName::ALL.map(AdToolName::as_str));
    assert_eq!(ad_tools().len(), 5);
    for tool in ad_tools() {
        assert!(!tool.def.title.is_empty());
        assert!(js_compat::text::utf16_len(tool.def.description) <= 500);
        assert!(tool.input.is_object() && tool.output.is_object());
    }
    let paid = &ad_tools()[1].def;
    assert_eq!(paid.scope, ToolScope::ListingsWrite);
    assert!(paid.annotations.destructive_hint && !paid.annotations.read_only_hint);
}

#[test]
fn arguments_are_parsed_as_zod_parses_them() {
    let mut seen = 0;
    for case in lines(include_str!("../tests/fixtures/shared-lib_mcp-1-zod.jsonl")) {
        let name = AdToolName::by_name(case[0].as_str().unwrap()).unwrap();
        // The recording gave `{}` for absent and for null arguments, as the route does.
        let raw = if case[1].is_null() {
            json!({})
        } else {
            case[1].clone()
        };
        let ours = match parse_ad_args(name, &raw) {
            Ok(parsed) => json!({ "ok": parsed }),
            Err(said) => json!({ "err": said }),
        };
        assert_eq!(text_of(&ours), text_of(&case[2]), "{case}");
        seen += 1;
    }
    assert_eq!(seen, 190);
}

fn row(ad: &Value) -> AdRow {
    let text = |key: &str| ad[key].as_str().map(str::to_owned);
    // 2026-01-02T03:04:05.006Z, the one time of the recording.
    let at = DbTime::from_millis(1_767_323_045_006).unwrap();
    AdRow {
        id: text("id").unwrap(),
        listing_id: text("listingId"),
        creative_id: text("creativeId"),
        seller_id: "s1".to_owned(),
        booked_by_key_id: "k1".to_owned(),
        via: "mcp".to_owned(),
        status: text("status").unwrap(),
        starts_at: ad["startsAt"].as_str().map(|_| at),
        ends_at: ad["endsAt"].as_str().map(|_| at),
        duration_sec: i32::try_from(ad["hours"].as_i64().unwrap() * 3600).unwrap(),
        amount: text("amount").unwrap(),
        asset: String::new(),
        network: text("network").unwrap(),
        pay_to: String::new(),
        payment_id: String::new(),
        auth_from: String::new(),
        auth_nonce: String::new(),
        auth_valid_before: String::new(),
        signature: String::new(),
        payload_json: Value::Null,
        tx_hash: text("txHash"),
        settlement_json: None,
        fail_reason: None,
        impressions: 0,
        clicks: 0,
        created_at: at,
        updated_at: at,
    }
}

fn result_of(book: &Value) -> BookResult {
    let settlement = &book["settlement"];
    match book["kind"].as_str().unwrap() {
        "booked" => BookResult::Booked {
            ad: row(&book["ad"]),
            settlement: Settlement::Stored(settlement.clone()),
            replay: false,
        },
        "pending" => BookResult::Pending {
            ad: row(&book["ad"]),
        },
        "refused" => BookResult::Refused(Refusal {
            status: 400,
            code: "c",
            message: "m".into(),
        }),
        "unavailable" => BookResult::Unavailable { message: "down" },
        other => panic!("{other}"),
    }
}

fn answered(out: Booked) -> Result<ToolAnswer, ToolFailure> {
    match out {
        Booked::Answer(answer) => Ok(answer),
        Booked::Failed(failure) => Err(failure),
        Booked::PayAgain(said) => panic!("{said}"),
    }
}

fn view(recorded: &Value) -> ReviewView {
    let status = match recorded["status"].as_str().unwrap() {
        "approved" => ReviewStatus::Approved,
        "removed" => ReviewStatus::Removed,
        "unavailable" => ReviewStatus::Unavailable,
        "limited" => ReviewStatus::Limited,
        _ => ReviewStatus::Refused,
    };
    let reasons = recorded["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .map(|reason| {
            let kept = |key: &str| &*reason[key].as_str().unwrap().to_owned().leak();
            eno_ads::review_reasons::ReviewReason {
                code: kept("code"),
                en: kept("en"),
                vi: kept("vi"),
            }
        });
    ReviewView {
        status,
        creative_id: Some("cr1".to_owned()),
        reasons: reasons.collect(),
        permit_classes: vec!["cosmetics".to_owned()],
        reused: false,
        reviewed_at: None,
    }
}

fn test_cfg() -> X402Config {
    let env = |name: &str| match name {
        "X402_PAY_TO" => Some("0x209693Bc6afc0C5328bA36FaF03C514EF312287C".to_owned()),
        "X402_FACILITATOR_URL" => Some("http://127.0.0.1:9/f".to_owned()),
        _ => None,
    };
    x402_config(&env).unwrap().unwrap()
}

/// Every outcome of the recording that needs neither a database nor a payment request.
#[test]
fn outcomes_as_typescript() {
    let (cfg, mut compared) = (test_cfg(), 0);
    for case in lines(include_str!(
        "../tests/fixtures/shared-lib_mcp-1-handlers.jsonl"
    )) {
        let (name, state) = (case["name"].as_str().unwrap(), &case["state"]);
        let theirs = &case["r"];
        let args = &case["args"];
        let ours =
            if name.starts_with("booked")
                || name.starts_with("pending")
                || matches!(name, "refused" | "unavailable")
            {
                written(answered(booked(result_of(&state["book"]), None)))
            } else if name.starts_with("create booked") || name.starts_with("create pending") {
                let review = review_out(view(&state["review"]["view"])).unwrap();
                written(answered(booked(result_of(&state["book"]), Some(&review))))
            } else if name.starts_with("review ") {
                let view = view(&state["review"]["view"]);
                let outcome = match state["review"]["kind"].as_str().unwrap() {
                    "refused" => ReviewOutcome::Refused {
                        creative: None,
                        view,
                    },
                    "limited" => ReviewOutcome::Limited(view),
                    _ => ReviewOutcome::Unavailable(view),
                };
                written(not_approved(outcome, "https://eno.vn"))
            } else if name.starts_with("stats") {
                let figures = Some(state["figures"].clone()).filter(|f| !f.is_null());
                written(figures_out(figures))
            } else if name.starts_with("list ") {
                // Only the status is the tool's: the rows are the booking unit's.
                let ads = state["ads"].as_array().unwrap().iter().map(|ad| ShopAd {
                    id: "a".to_owned(),
                    listing_id: None,
                    creative_id: None,
                    status: ad["status"].as_str().unwrap().to_owned(),
                    hours: 3,
                    starts_at: None,
                    ends_at: None,
                    impressions: 0,
                    clicks: 0,
                    listing_views: None,
                    listing_contacts: None,
                    currency: "USDC",
                    amount_usdc_atomic: None,
                    amount_vnd: None,
                    network: String::new(),
                    tx_hash: None,
                });
                let ours = written(ads_out(ads.collect()));
                let statuses = |answer: &Value| -> Vec<Value> {
                    let rows = answer["ok"]["ads"].as_array().unwrap().iter();
                    rows.map(|row| row["status"].clone()).collect()
                };
                assert_eq!(statuses(&ours), statuses(theirs), "{name}");
                compared += 1;
                continue;
            } else if name.starts_with("offer ") {
                let offer = &state["offer"];
                let parts = OfferParts {
                    available: offer["available"].as_bool().unwrap(),
                    price: offer["price"].clone(),
                    price_vnd_reference: offer["price_vnd_reference"].as_f64().unwrap(),
                    duration_days: offer["duration_days"].as_f64().unwrap(),
                    placements: offer["placements"].clone(),
                    creative_ads: offer["creative_ads"].clone(),
                    audience: offer["audience"].clone(),
                };
                let cfg = name.starts_with("offer on").then_some(&cfg);
                let listing = args["listingId"].as_str().filter(|id| !id.is_empty());
                let listing = listing.map_or(Value::Null, |id| {
                    let check = &state["check"];
                    json!({ "id": id, "eligible": check["ok"], "reason": check["message"] })
                });
                written(hours_of(args, AD_MAX_HOURS).and_then(|hours| {
                    offer_answer(&parts, cfg, hours, listing).map(ToolAnswer::Plain)
                }))
            } else if name.starts_with("create hours") {
                written(Err(hours_of(args, AD_CREATIVE_MAX_HOURS).unwrap_err()))
            } else if name == "promote hours" {
                written(Err(hours_of(args, AD_MAX_HOURS).unwrap_err()))
            } else {
                // `create no shop`, `create gate`, `create off`, `promote off`: the database test.
                continue;
            };
        assert_eq!(text_of(&ours), text_of(theirs), "{name}");
        compared += 1;
    }
    assert_eq!(compared, 70);
}

#[test]
fn a_null_payment_is_a_payment() {
    let mut meta = Map::new();
    assert_eq!(payment_of(None), None);
    assert_eq!(payment_of(Some(&meta)), None);
    meta.insert("x402/payment".to_owned(), Value::Null);
    assert_eq!(payment_of(Some(&meta)), Some(&Value::Null));
}

/// A photo process that no case here reaches.
struct NoPhoto;

impl eno_base::image_hash::Grey for NoPhoto {
    async fn grey_9_by_8(&self, _: &[u8]) -> Result<Vec<u8>, PhotoError> {
        Err(PhotoError::Unavailable("no photo".to_owned()))
    }
}

impl import_photo_check::Pixels for NoPhoto {
    async fn header(&self, _: &[u8]) -> Result<Header, PhotoError> {
        Err(PhotoError::Unavailable("no photo".to_owned()))
    }
    async fn entropy(&self, _: &[u8]) -> Result<f64, PhotoError> {
        Err(PhotoError::Unavailable("no photo".to_owned()))
    }
    async fn thumbnail(&self, _: &[u8]) -> Result<Raw, PhotoError> {
        Err(PhotoError::Unavailable("no photo".to_owned()))
    }
    async fn on_white(&self, _: &[u8], _: u32, _: u32) -> Result<Vec<u8>, PhotoError> {
        Err(PhotoError::Unavailable("no photo".to_owned()))
    }
    async fn grey_9_by_8(&self, _: &[u8]) -> Result<Vec<u8>, PhotoError> {
        Err(PhotoError::Unavailable("no photo".to_owned()))
    }
}

impl ai_moderation::Pixels for NoPhoto {
    async fn thumbnail(&self, _: &[u8]) -> Result<Vec<u8>, PhotoError> {
        Err(PhotoError::Unavailable("no photo".to_owned()))
    }
}

impl media::Pixels for NoPhoto {
    async fn on_white(&self, _: &[u8], _: u32) -> Result<Normalized, PhotoError> {
        Err(PhotoError::Unavailable("no photo".to_owned()))
    }
    async fn grey(&self, _: &[u8], _: Region) -> Result<Vec<u8>, PhotoError> {
        Err(PhotoError::Unavailable("no photo".to_owned()))
    }
    async fn webp(&self, _: &[u8], _: u8) -> Result<Vec<u8>, PhotoError> {
        Err(PhotoError::Unavailable("no photo".to_owned()))
    }
    async fn small_webp(&self, _: &[u8], _: u32, _: u8) -> Result<Vec<u8>, PhotoError> {
        Err(PhotoError::Unavailable("no photo".to_owned()))
    }
}

/// The rows of a recording in the database of `ENO_MCP_AD_DB`. One test at a time: the lock goes with the connection.
async fn seeded(head: &Value) -> (Db, PgConnection) {
    let url = std::env::var("ENO_MCP_AD_DB").unwrap();
    assert!(
        url.starts_with("postgresql://postgres@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let mut admin = PgConnection::connect(&url).await.unwrap();
    let lock = "SELECT pg_advisory_lock(1)";
    sqlx::raw_sql(lock).execute(&mut admin).await.unwrap();
    for sql in head["sql"].as_array().unwrap() {
        let sql = sql.as_str().unwrap().to_owned();
        sqlx::raw_sql(AssertSqlSafe(sql))
            .execute(&mut admin)
            .await
            .unwrap();
    }
    let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
    (Db::connect(&config).await.unwrap(), admin)
}

/// Calls every case of a recording and compares; the number of them.
async fn replay(cx: &AdCtx<NoPhoto>, recorded: impl Iterator<Item = Value>) -> usize {
    let mut compared = 0;
    for case in recorded {
        let name = AdToolName::by_name(case["tool"].as_str().unwrap()).unwrap();
        let seller = ["", "s1", "s2", "none"]
            .into_iter()
            .find(|s| case["seller"] == *s)
            .unwrap();
        let args = parse_ad_args(name, &case["args"]).unwrap();
        let meta = case["meta"].as_object();
        let outcome = call_ad_tool(cx, name, auth(seller), args, meta).await;
        let mut ours = written(outcome);
        if let Some(answer) = ours.pointer_mut("/ok").and_then(Value::as_object_mut) {
            answer.shift_remove("updated_at");
        }
        assert_eq!(text_of(&ours), text_of(&case["r"]), "{case}");
        compared += 1;
    }
    compared
}

fn auth(seller_id: &'static str) -> ToolAuth<'static> {
    ToolAuth {
        key_id: "k1",
        seller_id,
        profile_id: "00000000-0000-4000-8000-000000000001",
    }
}

fn ctx(db: &Db, sale: bool, more: &[(&str, &str)]) -> AdCtx<NoPhoto> {
    ctx_with(db, sale, more, Fetch::public().unwrap())
}

fn ctx_with(db: &Db, sale: bool, more: &[(&str, &str)], fetch: Fetch) -> AdCtx<NoPhoto> {
    let mut set = vec![(
        "NEXT_PUBLIC_ENO_EDITION".to_owned(),
        "marketplace".to_owned(),
    )];
    if sale {
        set.extend(
            [
                ("X402_PAY_TO", "0x209693Bc6afc0C5328bA36FaF03C514EF312287C"),
                ("X402_NETWORK", "eip155:84532"),
                ("X402_FACILITATOR_URL", "http://127.0.0.1:9/f"),
            ]
            .map(|(name, value)| (name.to_owned(), value.to_owned())),
        );
    }
    set.extend(
        more.iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned())),
    );
    let cx = Cx {
        db: db.clone(),
        fetch,
        bridge: Bridge::new("http://127.0.0.1:9", &"s".repeat(64)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(set)),
    };
    let translator = Translator::new(cx.clone(), None, Arc::default());
    AdCtx {
        reviewer: Arc::new(AdReviewer::new(cx.clone(), None, NoPhoto, translator)),
        stats: Arc::new(AdStats::new(db.clone())),
        urls: OfferUrls::from_config(&cx.config).unwrap(),
        cx,
    }
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn calls_as_typescript_on_the_same_rows() {
    let mut recorded = lines(include_str!("../tests/fixtures/shared-lib_mcp-1-db.jsonl"));
    let (db, _lock) = seeded(&recorded.next().unwrap()).await;
    assert_eq!(replay(&ctx(&db, true, &[]), recorded).await, 35);

    // Nothing is on sale without a configuration, whatever else is wrong.
    let off = ctx(&db, false, &[]);
    for name in [AdToolName::PromoteListing, AdToolName::CreateAd] {
        let args = json!({ "listingId": "x", "creative": {}, "hours": 999 });
        let outcome = call_ad_tool(&off, name, auth("s1"), args, None).await;
        assert_eq!(
            written(outcome),
            json!({ "err": "ads_unavailable", "message": "Ads are not on sale right now." })
        );
    }
}

const DESK: (&str, &str) = ("HIDDEN_DESK_OWNER_EMAILS", "desk@example.test");

/// The offer, a new payment request and a refused review (`w/shared-lib_mcp-1/oracle/waits.ts`).
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn offer_payment_request_and_review_as_typescript() {
    let mut recorded = lines(include_str!(
        "../tests/fixtures/shared-lib_mcp-1-waits.jsonl"
    ));
    let (db, _lock) = seeded(&recorded.next().unwrap()).await;
    // First without the desk's shop: the offer fails closed, and the log says why. Only an offer that was read is kept.
    let undesked = ctx(&db, true, &[]);
    let args = json!({});
    let outcome = call_ad_tool(&undesked, AdToolName::GetAdOffer, auth("s1"), args, None).await;
    let Err(ToolFailure::Internal(error)) = outcome else {
        panic!("an offer without a desk");
    };
    let said = error.to_string();
    assert!(said.contains("the desk could not be resolved"), "{said}");

    let cx = ctx(&db, true, &[("ADS_CREATIVE_OPEN", "1"), DESK]);
    assert_eq!(replay(&cx, recorded).await, 26);
}

/// A facilitator and a chain node on this computer: they answer what the step names and note what they were asked.
#[derive(Clone, Default)]
struct StandIn(Arc<Mutex<(Value, Vec<Value>)>>);

impl StandIn {
    fn start(&self) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", listener.local_addr().unwrap());
        let shared = self.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                shared.answer(stream.unwrap());
            }
        });
        at
    }

    fn answer(&self, mut stream: std::net::TcpStream) {
        let (mut asked, mut part) = (Vec::new(), [0; 4096]);
        loop {
            let read = stream.read(&mut part).unwrap();
            asked.extend_from_slice(&part[..read]);
            let text = String::from_utf8_lossy(&asked).into_owned();
            let whole = text.split_once("\r\n\r\n").is_some_and(|(head, body)| {
                let head = head.to_ascii_lowercase();
                let length = head.split("content-length: ").nth(1);
                let length = length.and_then(|l| l.split("\r\n").next()?.parse().ok());
                body.len() >= length.unwrap_or(0)
            });
            if whole || read == 0 {
                break;
            }
        }
        let text = String::from_utf8_lossy(&asked).into_owned();
        let path = text.split(' ').nth(1).unwrap_or_default().to_owned();
        let answer = {
            let mut state = self.0.lock().unwrap();
            state.1.push(json!(path));
            state.0.get(&path).cloned().unwrap_or(json!([500, "down"]))
        };
        let (status, body) = (&answer[0], answer[1].to_string());
        let length = body.len();
        let head = format!(
            "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {length}"
        );
        write!(stream, "{head}\r\nconnection: close\r\n\r\n{body}").unwrap();
    }
}

/// Moments count in hours from the start of the run, and a new ad's id is its own.
fn since(start: DbTime, ours: &mut Value) {
    if let Some(id) = ours.pointer_mut("/ok/ad/id") {
        *id = json!("<id>");
    }
    for at in [
        "/ok/ad/starts_at",
        "/ok/ad/ends_at",
        "/ok/review/reviewed_at",
    ] {
        if let Some(moment) = ours.pointer_mut(at).filter(|moment| moment.is_string()) {
            let form = &time::format_description::well_known::Rfc3339;
            let read = time::OffsetDateTime::parse(moment.as_str().unwrap(), form).unwrap();
            let passed = read - start.as_utc() + time::Duration::minutes(30);
            *moment = json!(passed.whole_hours());
        }
    }
}

/// Paid calls through the stand-in and approved creatives (`w/shared-lib_mcp-1/oracle/paid.ts`): the answers, whom the site asked, and
/// the rows left.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn paid_calls_as_typescript() {
    let recorded = include_str!("../tests/fixtures/shared-lib_mcp-1-paid.jsonl");
    let mut recorded: Vec<Value> = lines(recorded).collect();
    let rows = recorded.pop().unwrap();
    let (db, mut admin) = seeded(&recorded.remove(0)).await;
    let stand_in = StandIn::default();
    let at = stand_in.start();
    let (facilitator, rpc) = (format!("{at}/f"), format!("{at}/rpc"));
    let more = [
        ("ADS_CREATIVE_OPEN", "1"),
        ("X402_FACILITATOR_URL", &facilitator),
        ("X402_RPC_URL", &rpc),
        DESK,
    ];
    let fetch = Fetch::inside(HangUp::Fails, &[&at]).unwrap();
    let cx = ctx_with(&db, true, &more, fetch);
    let start = DbTime::now();
    for case in &recorded {
        *stand_in.0.lock().unwrap() = (case["answers"].clone(), Vec::new());
        let name = AdToolName::by_name(case["tool"].as_str().unwrap()).unwrap();
        let args = parse_ad_args(name, &case["args"]).unwrap();
        let before = (DbTime::now().millis() / 1000 + 120).to_string();
        let meta = case.get("payment").map(|payment| {
            let payment = text_of(payment).replace("{BEFORE}", &before);
            let payment = js_json::parse(&payment).unwrap();
            Map::from_iter([(MCP_META_PAYMENT.to_owned(), payment)])
        });
        let outcome = call_ad_tool(&cx, name, auth("s1"), args, meta.as_ref()).await;
        let mut ours = written(outcome);
        since(start, &mut ours);
        assert_eq!(text_of(&ours), text_of(&case["r"]), "{case}");
        let asked = Value::Array(stand_in.0.lock().unwrap().1.clone());
        assert_eq!(asked, case["asked"], "{case}");
    }
    assert_eq!(recorded.len(), 25);

    let left: Value = sqlx::query_scalar(
        r#"SELECT json_agg(x) FROM (SELECT "listingId", "creativeId", "sellerId", "bookedByKeyId", via, status, "durationSec", amount,
             "txHash", "failReason", "settlementJson" FROM "ListingAd" ORDER BY "authNonce") x"#,
    )
    .fetch_one(&mut admin)
    .await
    .unwrap();
    assert_eq!(left, rows["rows"]);
}
