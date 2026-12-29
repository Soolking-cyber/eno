//! All route files of the unit: answers, rows and what the cores were asked, as TypeScript gave them on such a database. `oracle/route.ts`
//! made the cases and says what `{…}` means in a step; [`Stub`] stands in for the same functions as its mocks.

use std::{
    collections::BTreeMap,
    path::Path as FilePath,
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    body::{Body, to_bytes},
    http::Method,
};
use eno_ads::{
    book::{
        AdCreativeRef, AdError, AdRow, BookRequest, BookResult, Refusal as AdRefusal, Settlement,
    },
    creative_review::{CreativeRow, ReviewOutcome, ReviewStatus, ReviewView},
    review_reasons::ReviewReason,
    stats::AdStats,
    x402_config::X402Config,
    x402_wire::{PaymentRequired, ResourceInfo},
};
use eno_base::{image_hash::Grey, publish_guard::IdentityBlockCode};
use eno_bridge::Bridge;
use eno_core::cx::Config;
use eno_db::{BoxFuture, DbConfig, RoleCheck};
use eno_fetch::Fetch;
use eno_listings::{
    bulk::BulkRowResult,
    delete_hold_copy::DeleteHoldReason,
    sync::{SyncAction, SyncRowResult},
};
use eno_oauth::{auth::hash_api_key, discovery_links::api_link_header};
use eno_photos::PhotoError;
use eno_trust::media::{Normalized, Pixels, Region};
use serde::Deserialize;
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use tower::ServiceExt;

use super::{
    super::{
        v1_ads::{self, Desk, Tag},
        v1_ads_id_stats, v1_ads_offer, v1_analytics_listings, v1_analytics_summary,
        v1_listings_bulk, v1_listings_id, v1_listings_id_confirm, v1_listings_id_status,
        v1_listings_sync, v1_media, v1_oauth_revoke,
    },
    *,
};

const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";
const ISS: &str = "https://eno.vn";
const IP: &str = "203.0.113.7";
/// These need `delete_hold_message`, of unit `shared:lib/core#4`.
const HOLD: &str = "HOLD ";

/// What the stand-ins answer in this step, and what they were asked.
#[derive(Clone, Default)]
struct Stub(Arc<Mutex<(Value, Vec<Value>)>>);

impl Stub {
    async fn act(&self, db: Option<&Db>, what: &str, args: Vec<Value>) -> Result<Value, Error> {
        let answer = {
            let mut play = self.0.lock().unwrap();
            let mut asked = vec![Value::from(what)];
            asked.extend(args);
            play.1.push(asked.into());
            play.0[what].clone()
        };
        match answer.as_str() {
            Some("throw") => Err(Error::Other("broken".to_owned())),
            Some("throw sql") => {
                let db = db.unwrap();
                let none = sqlx::query(r#"SELECT 1 FROM "NoSuchTable""#)
                    .execute(db)
                    .await;
                Err(db_error(none.unwrap_err()))
            }
            _ => Ok(answer),
        }
    }
}

fn text(value: &Value) -> String {
    value.as_str().unwrap().to_owned()
}

fn maybe(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

/// The codes of the cores are of the program.
fn code(value: &Value) -> &'static str {
    Box::leak(text(value).into_boxed_str())
}

fn count(value: &Value) -> usize {
    usize::try_from(value.as_u64().unwrap()).unwrap()
}

fn done<T>(answer: &Value, ok: impl FnOnce(&Value) -> T) -> Result<T, Refusal> {
    if answer["ok"] == true {
        return Ok(ok(answer));
    }
    Err(Refusal {
        code: u16::try_from(count(&answer["code"])).unwrap(),
        error: code(&answer["error"]),
        detail: maybe(&answer["detail"]),
    })
}

fn shop_of(shop: &BulkSeller) -> Value {
    json!({ "id": shop.id, "ownerId": shop.owner_id, "trustTier": shop.trust_tier, "trustScore": shop.trust_score })
}

impl Cores for Stub {
    async fn create(&self, cx: &Cx, input: CreateInput) -> Result<Created, CreateError> {
        let (s, c) = (&input.seller, &input.category);
        assert!(input.imported.is_none() && !input.require_apply_by);
        assert_eq!(input.client_ip, IP);
        let asked = json!({
            "seller": { "id": s.id, "ownerId": s.owner_id, "trustTier": s.trust_tier, "trustScore": s.trust_score, "phone": s.phone },
            "guestCreate": input.guest_create,
            "category": { "id": c.id, "slug": c.slug, "name": c.name, "nameVi": c.name_vi },
            "title": input.title,
            "price": input.price,
            "body": input.body,
            "probe": input.headers.get("x-probe").map(|probe| probe.to_str().unwrap()),
        });
        let answer = self.act(Some(&cx.db), "create", vec![asked]).await;
        let answer = answer.map_err(CreateError::Failed)?;
        if answer["blocked"].is_string() {
            return Err(CreateError::Blocked(PublishBlocked {
                code: serde_json::from_value(answer["blocked"].clone()).unwrap(),
                detail: maybe(&answer["detail"]),
            }));
        }
        Ok(Created {
            id: text(&answer["id"]),
            verified: answer["verified"] == true,
            held: answer["held"] == true,
        })
    }

    async fn update(&self, cx: &Cx, id: &str, body: &Map<String, Value>) -> Refusable<Saved> {
        let asked = vec![json!(id), json!(body)];
        let answer = self.act(Some(&cx.db), "update", asked).await?;
        Ok(done(&answer, |answer| Saved {
            held: answer["held"] == true,
            unpublished: answer["unpublished"] == true,
        }))
    }

    async fn set_status(&self, cx: &Cx, id: &str, status: &str) -> Refusable<String> {
        let asked = vec![json!(id), json!(status)];
        let answer = self.act(Some(&cx.db), "status", asked).await?;
        Ok(done(&answer, |answer| text(&answer["status"])))
    }

    async fn confirm(&self, cx: &Cx, id: &str, person: Uuid) -> Refusable<bool> {
        let asked = vec![json!(id), json!(person)];
        let answer = self.act(Some(&cx.db), "confirm", asked).await?;
        Ok(done(&answer, |answer| answer["bumped"] == true))
    }

    async fn delete(&self, cx: &Cx, id: &str) -> Result<DeleteResult, Error> {
        let answer = self.act(Some(&cx.db), "delete", vec![json!(id)]).await?;
        let hidden = |answer: &Value| {
            (answer["hidden"] == true).then(|| {
                serde_json::from_value::<DeleteHoldReason>(answer["reason"].clone()).unwrap()
            })
        };
        Ok(match done(&answer, hidden) {
            Ok(None) => DeleteResult::Deleted,
            Ok(Some(reason)) => DeleteResult::Hidden(reason),
            Err(Refusal { code: 404, .. }) => DeleteResult::NotFound,
            Err(refusal) => DeleteResult::Refused(refusal),
        })
    }

    async fn import(
        &self,
        cx: &Cx,
        shop: &BulkSeller,
        rows: &[BulkRow],
    ) -> Result<BulkOutcome, Error> {
        let rows = rows.iter().map(|row| row.0.clone()).collect();
        let answer = self
            .act(Some(&cx.db), "bulk", vec![shop_of(shop), rows])
            .await?;
        let results = answer["results"].as_array().unwrap().iter();
        let results = results.map(|r| BulkRowResult {
            row: count(&r["row"]),
            id: maybe(&r["id"]),
            external_id: maybe(&r["external_id"]),
            error: maybe(&r["error"]),
        });
        Ok(BulkOutcome {
            created: count(&answer["created"]),
            failed: count(&answer["failed"]),
            results: results.collect(),
            image_budget_reached: answer["imageBudgetReached"] == true,
            blocked: answer["blocked"]
                .as_str()
                .and_then(IdentityBlockCode::parse),
        })
    }

    async fn sync(
        &self,
        cx: &Cx,
        shop: &BulkSeller,
        rows: &[SyncRow],
        mode: SyncMode,
    ) -> Result<SyncOutcome, Error> {
        let rows = rows.iter().map(|row| row.0.clone()).collect();
        let mode = match mode {
            SyncMode::Full => "full",
            SyncMode::Partial => "partial",
        };
        let asked = vec![shop_of(shop), rows, mode.into()];
        let answer = self.act(Some(&cx.db), "sync", asked).await?;
        let results = answer["results"].as_array().unwrap().iter();
        let results = results.map(|r| SyncRowResult {
            external_id: maybe(&r["external_id"]),
            id: maybe(&r["id"]),
            action: match r["action"].as_str().unwrap() {
                "created" => SyncAction::Created,
                "updated" => SyncAction::Updated,
                _ => SyncAction::Failed,
            },
            error: maybe(&r["error"]),
            detail: maybe(&r["detail"]),
        });
        Ok(SyncOutcome {
            created: count(&answer["created"]),
            updated: count(&answer["updated"]),
            retired: answer["retired"].as_u64().unwrap(),
            failed: count(&answer["failed"]),
            results: results.collect(),
            blocked: answer["blocked"]
                .as_str()
                .and_then(IdentityBlockCode::parse),
        })
    }

    fn announce(&self, _: &Cx, shop: String, created: Vec<String>) {
        let asked = json!(["webhooks", "listing.created", created, shop]);
        self.0.lock().unwrap().1.push(asked);
    }
}

fn view(answer: &Value) -> ReviewView {
    let view = &answer["view"];
    let reasons = view["reasons"].as_array().unwrap().iter();
    let reasons = reasons.map(|reason| ReviewReason {
        code: code(&reason["code"]),
        en: code(&reason["en"]),
        vi: code(&reason["vi"]),
    });
    ReviewView {
        status: match view["status"].as_str().unwrap() {
            "approved" => ReviewStatus::Approved,
            "refused" => ReviewStatus::Refused,
            "unavailable" => ReviewStatus::Unavailable,
            _ => ReviewStatus::Limited,
        },
        creative_id: maybe(&view["creative_id"]),
        reasons: reasons.collect(),
        permit_classes: serde_json::from_value(view["permit_classes"].clone()).unwrap(),
        reused: view["reused"] == true,
        reviewed_at: maybe(&view["reviewed_at"]),
    }
}

fn creative(id: String) -> CreativeRow {
    let now = DbTime::now();
    CreativeRow {
        id,
        seller_id: String::new(),
        legal_name: String::new(),
        tax_code: String::new(),
        advertiser_name: String::new(),
        headline: String::new(),
        body: None,
        source_lang: String::new(),
        permit_ref: None,
        image_url: String::new(),
        click_url: String::new(),
        landing_host: String::new(),
        content_hash: String::new(),
        status: String::new(),
        reasons: Value::Null,
        scores: Value::Null,
        review_model: String::new(),
        reviewed_at: now,
        removed_at: None,
        removed_reason: None,
        created_at: now,
        updated_at: now,
    }
}

fn time(value: &Value) -> Option<DbTime> {
    let ms = js_compat::date::parse(value.as_str()?).unwrap();
    DbTime::from_millis(ms as i64)
}

/// `ROW` of `oracle/route.ts`.
fn ad(answer: &Value) -> AdRow {
    let ad = &answer["ad"];
    let epoch = DbTime::from_millis(0).unwrap();
    AdRow {
        id: text(&ad["id"]),
        listing_id: maybe(&ad["listingId"]),
        creative_id: maybe(&ad["creativeId"]),
        seller_id: "s1".to_owned(),
        booked_by_key_id: "ka".to_owned(),
        via: "http".to_owned(),
        status: text(&ad["status"]),
        starts_at: time(&ad["startsAt"]),
        ends_at: time(&ad["endsAt"]),
        duration_sec: i32::try_from(count(&ad["durationSec"])).unwrap(),
        amount: text(&ad["amount"]),
        asset: "0xa".to_owned(),
        network: "eip155:8453".to_owned(),
        pay_to: "0xb".to_owned(),
        payment_id: "p".to_owned(),
        auth_from: "f".to_owned(),
        auth_nonce: "n".to_owned(),
        auth_valid_before: "1".to_owned(),
        signature: "s".to_owned(),
        payload_json: json!({}),
        tx_hash: maybe(&ad["txHash"]),
        settlement_json: None,
        fail_reason: None,
        impressions: 0,
        clicks: 0,
        created_at: epoch,
        updated_at: epoch,
    }
}

fn ad_refusal(answer: &Value) -> AdRefusal {
    AdRefusal {
        status: u16::try_from(count(&answer["status"])).unwrap(),
        code: code(&answer["code"]),
        message: text(&answer["message"]).into(),
    }
}

fn ad_error(error: Error) -> AdError {
    match error {
        Error::Db(error) => AdError::Db(error),
        error => AdError::Other(error.to_string()),
    }
}

/// As the `Stub`, with the database for "throw sql".
#[derive(Clone)]
struct Ads(Stub, Db);

impl Desk for Ads {
    fn price(&self, _: &X402Config, tag: &Tag<'_>) -> PaymentRequired {
        let kind = tag.creative.map_or("listing", |_| "creative");
        PaymentRequired {
            x402_version: 2,
            error: Some(tag.error.to_owned()),
            resource: ResourceInfo {
                url: format!("http {} {kind}", tag.hours),
                ..ResourceInfo::default()
            },
            accepts: Vec::new(),
            extensions: None,
        }
    }

    async fn review(&self, shop: &str, sent: &Value) -> Result<ReviewOutcome, Error> {
        let asked = vec![json!(shop), sent.clone()];
        let answer = self.0.act(Some(&self.1), "review", asked).await?;
        let view = view(&answer);
        Ok(match answer["kind"].as_str().unwrap() {
            "approved" => ReviewOutcome::Approved {
                creative: Box::new(creative(text(&answer["creative"]["id"]))),
                view,
            },
            "refused" => ReviewOutcome::Refused {
                creative: None,
                view,
            },
            "limited" => ReviewOutcome::Limited(view),
            _ => ReviewOutcome::Unavailable(view),
        })
    }

    async fn check(
        &self,
        _: &Cx,
        creative: &str,
        shop: &str,
    ) -> Result<Result<AdCreativeRef, AdRefusal>, AdError> {
        let asked = vec![json!(creative), json!(shop)];
        let answer = self.0.act(Some(&self.1), "check", asked).await;
        let answer = answer.map_err(ad_error)?;
        Ok(if answer["ok"] == true {
            Ok(AdCreativeRef {
                id: text(&answer["creative"]["id"]),
                content_hash: text(&answer["creative"]["contentHash"]),
            })
        } else {
            Err(ad_refusal(&answer))
        })
    }

    async fn book(&self, _: &Cx, p: BookRequest) -> Result<BookResult, AdError> {
        assert!(matches!(p.via, eno_ads::book::Via::Http));
        let mut asked = json!({ "keyId": p.key_id, "sellerId": p.seller_id, "rawPayload": p.raw_payload, "via": "http", "hours": p.hours });
        for (name, value) in [
            ("profileId", p.profile_id),
            ("listingId", p.listing_id),
            ("creativeId", p.creative_id),
        ] {
            if let Some(value) = value {
                asked[name] = value.into();
            }
        }
        let asked = vec![json!(p.cfg.ad_price_atomic.to_string()), asked];
        let answer = self.0.act(Some(&self.1), "book", asked).await;
        let answer = answer.map_err(ad_error)?;
        let settlement = || {
            let paid = &answer["settlement"];
            (!paid.is_null()).then(|| Settlement::Stored(paid.clone()))
        };
        let reason = || text(&answer["reason"]);
        Ok(match answer["kind"].as_str().unwrap() {
            "booked" => BookResult::Booked {
                ad: ad(&answer),
                settlement: settlement().unwrap(),
                replay: answer["replay"] == true,
            },
            "pending" => BookResult::Pending { ad: ad(&answer) },
            "payment_invalid" => BookResult::PaymentInvalid { reason: reason() },
            "payment_failed" => BookResult::PaymentFailed {
                reason: reason(),
                settlement: settlement(),
            },
            "refused" => BookResult::Refused(ad_refusal(&answer)),
            _ => BookResult::Unavailable {
                message: code(&answer["message"]),
            },
        })
    }
}

/// Notes the photo it is given, and reads none.
impl Grey for Stub {
    async fn grey_9_by_8(&self, _: &[u8]) -> Result<Vec<u8>, PhotoError> {
        Err(PhotoError::refused("not asked"))
    }
}

impl Pixels for Stub {
    async fn on_white(&self, photo: &[u8], _: u32) -> Result<Normalized, PhotoError> {
        // A key is stored as the SHA-256 of its text; a photo of these cases is no UTF-8, so its bytes are noted.
        let asked = vec![json!(hex(photo))];
        self.act(None, "photo", asked).await.unwrap();
        Err(PhotoError::refused("no photo"))
    }
    async fn grey(&self, _: &[u8], _: Region) -> Result<Vec<u8>, PhotoError> {
        Err(PhotoError::refused("not asked"))
    }
    async fn webp(&self, _: &[u8], _: u8) -> Result<Vec<u8>, PhotoError> {
        Err(PhotoError::refused("not asked"))
    }
    async fn small_webp(&self, _: &[u8], _: u32, _: u8) -> Result<Vec<u8>, PhotoError> {
        Err(PhotoError::refused("not asked"))
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn cx(database: &str, env: &BTreeMap<String, String>) -> Cx {
    let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
    let keys = eno_oauth::oauth::OAuth::settings_from("test-secret-for-oauth-grant");
    let settings = [
        ("NEXT_PUBLIC_APP_URL", ISS),
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("VISA_SHOP_OWNER_EMAIL", "desk@example.test"),
        ("TRIP_DESK_OWNER_EMAIL", "desk@example.test"),
        ("ADMIN_EMAILS", "admin@example.test"),
        (keys[0].0, &keys[0].1),
        (keys[1].0, &keys[1].1),
    ];
    let settings = settings.map(|(name, value)| (name.to_owned(), value.to_owned()));
    let more = env
        .iter()
        .map(|(name, value)| (name.clone(), value.clone()));
    Cx {
        db: Db::open(&config).unwrap(),
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"s".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(settings.into_iter().chain(more))),
    }
}

fn all(cx: Cx, stub: &Stub) -> Router {
    let own = || stub.clone();
    let offer = own();
    let offer =
        move |_: Cx, cfg: Option<X402Config>| -> BoxFuture<'static, Result<Value, String>> {
            let stub = offer.clone();
            Box::pin(async move {
                let cfg = cfg.map(|cfg| json!([cfg.network, cfg.ad_price_atomic.to_string()]));
                let offer = stub.act(None, "offer", vec![json!(cfg)]).await;
                offer.map_err(|error| error.to_string())
            })
        };
    Router::new()
        .merge(super::group(own()))
        .merge(v1_listings_id::group(own()))
        .merge(v1_listings_id_status::group(own()))
        .merge(v1_listings_id_confirm::group(own()))
        .merge(v1_listings_bulk::group(own()))
        .merge(v1_listings_sync::group(own()))
        .merge(v1_ads::group(Ads(own(), cx.db.clone())))
        .merge(v1_ads_offer::group(offer))
        .merge(v1_ads_id_stats::routes(Arc::new(AdStats::new(
            cx.db.clone(),
        ))))
        .merge(v1_analytics_listings::routes())
        .merge(v1_analytics_summary::routes())
        .merge(v1_media::routes(own()))
        .merge(v1_oauth_revoke::routes())
        .with_state(cx)
}

#[derive(Deserialize)]
struct Start {
    setup: Vec<String>,
    state: String,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    #[serde(default)]
    env: BTreeMap<String, String>,
    steps: Vec<Step>,
    answers: Vec<Option<Answer>>,
    left: String,
}

/// Status, headers, body, and what the stand-ins were asked.
type Answer = (u16, BTreeMap<String, String>, String, Vec<Value>);

#[derive(Deserialize)]
struct Step {
    m: Option<String>,
    #[serde(default)]
    p: String,
    #[serde(default)]
    h: BTreeMap<String, Sent>,
    b: Option<String>,
    #[serde(default)]
    sql: Vec<String>,
    #[serde(default)]
    core: Value,
    /// Our answer where a decision differs from TypeScript.
    decided: Option<(u16, Value)>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Sent {
    Once(String),
    Often(Vec<String>),
}

fn api_key(letter: &str) -> String {
    format!("eno_live_{}", letter.repeat(32))
}

/// Made here, so that no file holds text in the shape of a token.
fn refresh(letter: &str) -> String {
    format!("eno_rt_{}_{}", letter.repeat(25), "t".repeat(43))
}

fn fill(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('{') {
        out += before;
        let known = after.split_once('}').and_then(|(inside, after)| {
            let mut parts = inside.split(':');
            let made = match (parts.next()?, parts.next()?, parts.next()) {
                ("K", key, None) => api_key(key),
                ("H", key, None) => hash_api_key(&api_key(key)),
                ("R", x, None) => refresh(x),
                ("RH", x, None) => hash_api_key(&format!("eno-rt:{}", refresh(x))),
                ("RAW", n, Some(c)) => c.repeat(n.parse().ok()?),
                _ => return None,
            };
            Some((made, after))
        });
        match known {
            Some((made, after)) => {
                out += &made;
                rest = after;
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out + rest
}

/// Without what is a moment of now.
fn plain(text: &str) -> String {
    let mut text = text.to_owned();
    if let Some((before, _)) = text.split_once("reset=") {
        text = format!("{before}reset=R");
    }
    for (name, length, word) in [
        ("updated_at", 24, "NOW"),
        ("from", 10, "DAY"),
        ("to", 10, "DAY"),
    ] {
        let mark = format!("\"{name}\":\"");
        if let Some(at) = text.find(&mark) {
            let from = at + mark.len();
            if name == "updated_at" || &text[from..from + 4] >= "2026" {
                text.replace_range(from..from + length, word);
            }
        }
    }
    text
}

/// Numbers as JavaScript writes them.
fn as_javascript(value: &Value) -> Value {
    let text = js_compat::json::stringify(value).unwrap();
    serde_json::from_str(&text).unwrap()
}

struct Runner {
    url: String,
    admin: PgConnection,
    wrong: Vec<String>,
}

impl Runner {
    async fn run(&mut self, statements: &[String]) {
        for sql in statements {
            let sql = AssertSqlSafe(fill(sql));
            sqlx::raw_sql(sql).execute(&mut self.admin).await.unwrap();
        }
    }

    async fn ask(routes: &Router, stub: &Stub, method: &str, step: &Step) -> Answer {
        *stub.0.lock().unwrap() = (step.core.clone(), Vec::new());
        let mut request = Request::builder()
            .method(Method::from_bytes(method.as_bytes()).unwrap())
            .uri(format!("/api/v1/{}", step.p))
            .extension(ClientIp(IP.into()));
        for (name, sent) in &step.h {
            let sent = match sent {
                Sent::Once(value) => std::slice::from_ref(value),
                Sent::Often(values) => values,
            };
            for value in sent {
                request = request.header(name, fill(value));
            }
        }
        let body = fill(step.b.as_deref().unwrap_or_default());
        let body = if step.p == "media" {
            body.chars().map(|c| c as u8).collect()
        } else {
            body.into_bytes()
        };
        let request = request.body(Body::from(body)).unwrap();
        let answer = routes.clone().oneshot(request).await.unwrap();
        let (parts, body) = answer.into_parts();
        let body = to_bytes(body, 1 << 20).await.unwrap();
        let body = plain(std::str::from_utf8(&body).unwrap());
        let mut headers = BTreeMap::new();
        for (name, value) in &parts.headers {
            let value = value.to_str().unwrap();
            let value = match name.as_str() {
                // Of the server, not of the route.
                "content-length" => continue,
                "x-request-id" if Uuid::parse_str(value).is_ok() => "ID".to_owned(),
                "link" if value == api_link_header(ISS) => "LINK".to_owned(),
                "retry-after" => "R".to_owned(),
                _ => plain(value),
            };
            assert!(headers.insert(name.to_string(), value).is_none(), "{name}");
        }
        let seen = std::mem::take(&mut stub.0.lock().unwrap().1);
        let seen = seen.iter().map(as_javascript).collect();
        (parts.status.as_u16(), headers, body, seen)
    }

    async fn case(&mut self, start: &Start, case: &Case) {
        // The limits count by the minute.
        while DbTime::now().millis() % 60_000 > 50_000 {
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        self.run(&start.setup).await;
        let stub = Stub::default();
        let cx = cx(&self.url, &case.env);
        let routes = all(cx.clone(), &stub);
        for (n, (step, expected)) in case.steps.iter().zip(&case.answers).enumerate() {
            self.run(&step.sql).await;
            let Some(method) = &step.m else {
                continue;
            };
            let got = Self::ask(&routes, &stub, method, step).await;
            let place = format!("{} {n}: {method} {} {:?}", case.name, step.p, step.b);
            if let Some((status, body)) = &step.decided {
                let got_body: Value = serde_json::from_str(&got.2).unwrap_or_default();
                if (got.0, &got_body) != (*status, body) {
                    self.wrong.push(format!("{place}\n  got {got:?}"));
                }
                continue;
            }
            let mut expected = expected.clone().unwrap();
            for asked in &mut expected.3 {
                // Only the bytes reach the photo process.
                if asked[0] == "photo" {
                    asked.as_array_mut().unwrap().truncate(2);
                }
            }
            if got != expected {
                let wrong = format!("{place}\n  got      {got:?}\n  expected {expected:?}");
                self.wrong.push(wrong);
            }
        }
        assert!(cx.db.shutdown(Duration::from_secs(5)).await);
        let left: String = sqlx::query_scalar(AssertSqlSafe(start.state.clone()))
            .fetch_one(&mut self.admin)
            .await
            .unwrap();
        let [left, expected]: [Value; 2] =
            [&left, &case.left].map(|left| serde_json::from_str(left).unwrap());
        // A decided answer may stop at another place than an exception did.
        if left != expected && case.steps.iter().all(|step| step.decided.is_none()) {
            let wrong = format!(
                "{}: rows\n  got      {left}\n  expected {expected}",
                case.name
            );
            self.wrong.push(wrong);
        }
    }
}

fn database() -> String {
    let url = std::env::var("AREA_V1_1_DB").unwrap();
    let ours = url.contains("@127.0.0.1:") && url.contains("/eno_gate_u_");
    assert!(ours, "not a throwaway database");
    url
}

fn recorded() -> (Start, Vec<Case>) {
    let dir = FilePath::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let read = |name: String| std::fs::read_to_string(dir.join(name));
    let start = read("area-v1-1-start.json".to_owned()).unwrap();
    let files = (1..).map_while(|n| read(format!("area-v1-1-{n}.jsonl")).ok());
    let cases = files.flat_map(|file| {
        let cases = file.lines().map(|line| serde_json::from_str(line).unwrap());
        cases.collect::<Vec<Case>>()
    });
    (serde_json::from_str(&start).unwrap(), cases.collect())
}

/// `AREA_V1_1_CASES` picks those whose name begins with it.
async fn replay(fits: impl Fn(&str) -> bool) -> usize {
    let url = database();
    let picked = std::env::var("AREA_V1_1_CASES").unwrap_or_default();
    let mut runner = Runner {
        admin: PgConnection::connect(&url).await.unwrap(),
        url,
        wrong: Vec::new(),
    };
    // `scripts/rust-login-reads.sql` makes it on the site's database; Prisma's schema has it not.
    let desks = r#"CREATE OR REPLACE FUNCTION public.desk_seller_ids(emails text[]) RETURNS SETOF text LANGUAGE sql STABLE AS $$
        SELECT s.id FROM "Seller" s JOIN "Profile" p ON p.id = s."ownerId" WHERE p.email = ANY (emails) ORDER BY s.id $$"#;
    runner.run(&[desks.to_owned()]).await;
    let (start, cases) = recorded();
    let mut steps = 0;
    for case in cases {
        if fits(&case.name) && case.name.starts_with(&picked) {
            runner.case(&start, &case).await;
            steps += case.steps.iter().filter(|step| step.m.is_some()).count();
        }
    }
    let wrong = &runner.wrong;
    let all = wrong.join("\n");
    assert!(wrong.is_empty(), "{} wrong\n{all}", wrong.len());
    println!("compared {steps}");
    steps
}

/// `AREA_V1_1_DB="$(fleetdb area-v1-1)"`, one test after the other.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_same_answers_and_rows_as_typescript() {
    let steps = replay(|name| !name.starts_with(HOLD)).await;
    assert!(steps > 0);
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn a_listing_under_investigation_is_hidden_as_in_typescript() {
    assert_eq!(replay(|name| name.starts_with(HOLD)).await, 3);
}

/// `oracle/route.ts` calls the handlers alone. This is what Next puts around them.
#[tokio::test]
async fn the_methods_a_route_has() {
    let routes = all(cx(NOWHERE, &BTreeMap::new()), &Stub::default());
    let ask = async |method: &str, path: &str| {
        let request = Request::builder().method(method);
        let request = request.uri(format!("/api/v1/{path}"));
        let request = request.extension(ClientIp(IP.into())).body(Body::empty());
        let answer = routes.clone().oneshot(request.unwrap()).await.unwrap();
        let (parts, body) = answer.into_parts();
        let allow = parts.headers.get("allow").cloned();
        let body = to_bytes(body, 9999).await.unwrap();
        let allow = allow.map(|allow| allow.to_str().unwrap().to_owned());
        (parts.status.as_u16(), allow, body.len())
    };
    for (path, allow, lacks) in [
        ("ads", "GET, HEAD, OPTIONS, POST", "PATCH"),
        ("ads/offer", "GET, HEAD, OPTIONS", "POST"),
        ("ads/a1/stats", "GET, HEAD, OPTIONS", "POST"),
        ("analytics/listings", "GET, HEAD, OPTIONS", "POST"),
        ("analytics/summary", "GET, HEAD, OPTIONS", "POST"),
        ("listings", "GET, HEAD, OPTIONS, POST", "DELETE"),
        ("listings/l1", "DELETE, GET, HEAD, OPTIONS, PATCH", "POST"),
        ("listings/l1/status", "OPTIONS, POST", "GET"),
        ("listings/l1/confirm", "OPTIONS, POST", "GET"),
        ("listings/bulk", "OPTIONS, POST", "GET"),
        ("listings/sync", "OPTIONS, POST", "GET"),
        ("media", "OPTIONS, POST", "GET"),
        ("oauth/revoke", "OPTIONS, POST", "GET"),
    ] {
        let expected = (204, Some(allow.to_owned()), 0);
        assert_eq!(ask("OPTIONS", path).await, expected, "{path}");
        let (status, _, body) = ask(lacks, path).await;
        assert_eq!((status, body), (405, 0), "{path}");
    }
}

/// Without a database: nobody is let in, nothing is said to have been ended, and only the offer is public.
#[tokio::test]
async fn without_a_database_nothing_is_done() {
    let stub = Stub::default();
    let env = [
        ("X402_PAY_TO", format!("0x{}", "a".repeat(40))),
        ("X402_FACILITATOR_URL", "http://127.0.0.1:1".to_owned()),
    ];
    let env = env.map(|(name, value)| (name.to_owned(), value));
    let routes = all(cx(NOWHERE, &env.into()), &stub);
    let bearer = format!("Bearer {}", api_key("a"));
    for (method, path, body, status) in [
        ("GET", "ads/offer", "", 200),
        ("GET", "listings", "", 503),
        ("POST", "listings", "{}", 503),
        ("DELETE", "listings/l1", "", 503),
        ("POST", "media", "x", 503),
        ("POST", "ads", "{}", 402),
        (
            "POST",
            "oauth/revoke",
            r#"{"token":"x","client_id":"y"}"#,
            200,
        ),
        (
            "POST",
            "oauth/revoke",
            &format!(r#"{{"token":"{}","client_id":"y"}}"#, refresh("a")),
            503,
        ),
    ] {
        let request = Request::builder().method(method);
        let request = request
            .uri(format!("/api/v1/{path}"))
            .header("authorization", &bearer)
            .header("content-type", "application/json")
            .extension(ClientIp(IP.into()));
        let request = request.body(Body::from(body.to_owned())).unwrap();
        let answer = routes.clone().oneshot(request).await.unwrap();
        assert_eq!(answer.status().as_u16(), status, "{method} {path}");
    }
    let asked = stub.0.lock().unwrap().1.clone();
    assert_eq!(asked.len(), 1, "only the offer: {asked:?}");
}
