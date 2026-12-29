//! `src/app/api/admin/ai-review/route.ts`; unit `area:admin-ai-review#1`, note `area-admin-ai-review-1.md`.
//!
//! Admin › a report › "ask the AI": the model reads the evidence of one case, photos included, and suggests an outcome. It only advises.
//! Nothing here changes the case; the answer is kept beside it until the thread moves on. Names go to the model, never a phone number or
//! an email address column; what the parties wrote goes as they wrote it.
#![warn(unused, clippy::all, clippy::todo)]

use std::future::Future;
use std::net::IpAddr;
use std::sync::{Arc, LazyLock, OnceLock};
use std::time::Duration;

use axum::Router;
use axum::extract::{Request, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use eno_ai::claude_first::{Ai, AiEnv, CallOpts, GenRequest};
use eno_ai::gemini::GeminiClients;
use eno_base::gemini_model::{GEMINI_MODEL, GEMINI_MODEL_FALLBACK, quick_thinking};
use eno_core::cx::{Config, Cx, Error};
use eno_core::supabase_admin::EVIDENCE_BUCKET;
use eno_core::supabase_server_fetch::SupabaseHttp;
use eno_db::sqlx::{self, FromRow};
use eno_db::{Db, DbError, DbTime, Window, float15};
use eno_fetch::{Bounds, Call, Redirects};
use eno_guard::{ApiError, ClientIp, Json, code, exports, read_json_within};
use eno_messages::admin_reports::{RawReport, linked_conversations};
use eno_photos::{PhotoError, Photos};
use eno_session::admin::Caller;
use js_compat::intl::{Locale, format_number};
use js_compat::{base64, json as js_json, number, text, value};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use uuid::Uuid;

const PATH: &str = "/api/admin/ai-review";
/// The privacy policy prints this number and [`MOST_MESSAGES`].
const MAX_IMAGES: usize = 4;
const MOST_MESSAGES: i64 = 40;
const MOST_STATEMENTS: i64 = 60;
const MAX_IMAGE_BYTES: usize = 4 * 1024 * 1024;
const PHOTO: Bounds = Bounds::new(Duration::from_secs(8), MAX_IMAGE_BYTES);
const HOPS: usize = 3;
/// Paid runs a day, all admins together.
const DAILY_BUDGET: i32 = 200;
/// TypeScript has no limit of its own; Next cuts a longer body off, which then is no JSON either.
const MAX_BODY: usize = 10 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Prompt {
    before_evidence: String,
}

/// Compiled in, and a test reads it. `None` would mean no question at all, never one without its instructions.
static PROMPT: LazyLock<Option<Prompt>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../../contract/ai-review-prompt.json"))
        .map_err(|error| tracing::error!(%error, "ai-review-prompt.json"))
        .ok()
});

/// The photo process.
pub trait Pixels: Send + Sync + 'static {
    /// `sharp(photo, { limitInputPixels: 50_000_000 }).rotate().resize({ width: 640, height: 640, fit: 'inside', withoutEnlargement: true })
    /// .jpeg({ quality: 80 })`. An error is the text of the library.
    fn shrink(&self, photo: &[u8]) -> impl Future<Output = Result<Vec<u8>, PhotoError>> + Send;
}

impl Pixels for Photos {
    async fn shrink(&self, photo: &[u8]) -> Result<Vec<u8>, PhotoError> {
        self.small_jpeg(photo, 640).await
    }
}

/// What the route keeps for the life of the process.
struct Desk<P> {
    pixels: P,
    ai: OnceLock<Option<Ai>>,
    auth: OnceLock<Result<Option<SupabaseHttp>, String>>,
    clock: fn() -> DbTime,
}

impl<P> Desk<P> {
    /// `asJudge(getGemini())`. None only without any key.
    fn ai(&self, config: &Arc<Config>) -> Option<&Ai> {
        let made = self.ai.get_or_init(|| {
            let clients = GeminiClients::new(AiEnv::new(config.clone()));
            clients.get_gemini().map(Ai::as_judge)
        });
        made.as_ref()
    }
}

pub fn routes<P: Pixels>(pixels: P) -> Router<Cx> {
    routes_of(Arc::new(Desk {
        pixels,
        ai: OnceLock::new(),
        auth: OnceLock::new(),
        clock: DbTime::now,
    }))
}

fn routes_of<P: Pixels>(desk: Arc<Desk<P>>) -> Router<Cx> {
    let post = async move |State(cx): State<Cx>, request: Request| post(cx, desk, request).await;
    Router::new().route(PATH, exports().post(post).done())
}

/// What `route()` does with an error nobody caught.
fn unhandled(error: &Error) -> Response {
    tracing::error!(%error, op = "route.unhandled", path = PATH, method = "POST");
    ApiError::internal().into_response()
}

async fn post<P: Pixels>(cx: Cx, desk: Arc<Desk<P>>, request: Request) -> Response {
    let Ok(Some(http)) = desk.auth.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
        return unhandled(&Error::Other("no sign-in with these settings".to_owned()));
    };
    let visitor = request.extensions().get::<ClientIp>();
    let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
    let caller = Caller::new(&cx, http, request.headers(), visitor);
    // The cookies alone: a token in a header opens nothing here.
    let mut answer = if caller.admin().await.is_some() {
        review(&cx, desk, request).await
    } else {
        ApiError::not_admin().into_response()
    };
    // The cookies of a renewed or ended session go on whatever is answered.
    for cookie in caller.take_set_cookies() {
        answer.headers_mut().append(header::SET_COOKIE, cookie);
    }
    answer
}

/// The route behind the gate. Without a model the answer is 503 before the body is looked at.
async fn review<P: Pixels>(cx: &Cx, desk: Arc<Desk<P>>, request: Request) -> Response {
    let Some(ai) = desk.ai(&cx.config).cloned() else {
        let error = ApiError::new(code!("ai_unavailable"), StatusCode::SERVICE_UNAVAILABLE);
        return error.into_response();
    };
    // `null` is a 500 in TypeScript (DECISIONS-2 27).
    let body = match read_json_within(request, MAX_BODY).await {
        Ok(body) if !body.is_null() => body,
        _ => return ApiError::bad_request().into_response(),
    };
    let (id, force) = asked(&body);
    if id.is_empty() {
        let error = ApiError::new(code!("missing_report_id"), StatusCode::BAD_REQUEST);
        return error.into_response();
    }
    // Postgres refuses the character, so no report has such an id (DECISIONS-2 27; TypeScript: 500).
    if id.contains('\0') {
        return not_found();
    }
    // An answer that was paid for is kept also when the admin has left.
    let work = {
        let cx = cx.clone();
        async move { eno_photos::for_one_request(judge(&cx, &desk, &ai, &id, force)).await }
    };
    match cx.db.run_to_end(work).await {
        Ok(answer) => answer,
        Err(error) => unhandled(&error),
    }
}

fn not_found() -> Response {
    ApiError::new(code!("not_found"), StatusCode::NOT_FOUND).into_response()
}

/// `String(body.reportId || '').trim()`, and whether `force` is truthy.
fn asked(body: &Value) -> (String, bool) {
    let id = body.get("reportId").filter(|id| value::truthy(Some(id)));
    let id = id.map(|id| value::to_text(Some(id))).unwrap_or_default();
    (text::trim(&id).to_owned(), value::truthy(body.get("force")))
}

async fn judge<P: Pixels>(
    cx: &Cx,
    desk: &Desk<P>,
    ai: &Ai,
    id: &str,
    force: bool,
) -> Result<Response, Error> {
    let Some(report) = report_of(&cx.db, id).await? else {
        return Ok(not_found());
    };
    if !force && let Some(kept) = kept_answer(&report) {
        return Ok(Json(kept).into_response());
    }
    // Below the two answers above, which cost nothing.
    let budget = cx
        .db
        .rate_limit_strict("admin-ai-review", "global", DAILY_BUDGET, Window::days(1))
        .await;
    if !budget.success {
        let message =
            format!("Daily AI review budget ({DAILY_BUDGET}) is used up — it resets tomorrow.");
        let body = json!({ "error": "budget_exhausted", "message": message });
        return Ok((StatusCode::TOO_MANY_REQUESTS, Json(body)).into_response());
    }

    let mut evidence = gather(&cx.db, id, report).await?;
    let photos = pictures(cx, &desk.pixels, &picture_sources(&evidence)).await;
    evidence.photos = photos.len();
    let prompt = build_prompt(&evidence, (desk.clock)())
        .ok_or_else(|| Error::Other("ai-review-prompt.json cannot be read".to_owned()))?;
    let failed = || {
        let error = ApiError::new(code!("ai_failed"), StatusCode::BAD_GATEWAY);
        Ok(error.into_response())
    };
    let verdict = match ask(ai, &photos, &prompt).await {
        Ok(verdict) => verdict,
        Err(VerdictError::Unreadable | VerdictError::NoOutcome) => return failed(),
        Err(VerdictError::Null) => {
            return Err(Error::Other("the model answered null".to_owned()));
        }
    };
    save(&cx.db, id, &verdict, (desk.clock)()).await;
    Ok(Json(verdict).into_response())
}

// ── The case ──

#[derive(FromRow)]
#[sqlx(rename_all = "camelCase")]
struct ReportRow {
    reason: String,
    detail: Option<String>,
    severity: Option<String>,
    created_at: DbTime,
    listing_id: Option<String>,
    conversation_id: Option<String>,
    reporter_profile_id: Option<Uuid>,
    target_profile_id: Option<Uuid>,
    target_seller_id: Option<String>,
    seller_response: Option<String>,
    seller_responded_at: Option<DbTime>,
    appeal_note: Option<String>,
    appeal_images: Option<String>,
    appealed_at: Option<DbTime>,
    ai_analysis: Option<String>,
    ai_analyzed_at: Option<DbTime>,
    last_message_at: Option<DbTime>,
}

#[derive(FromRow)]
#[sqlx(rename_all = "camelCase")]
struct ListingRow {
    title: String,
    description: String,
    price: f64,
    condition: Option<String>,
    images: String,
    category: String,
    seller_id: String,
    owner_id: Option<Uuid>,
    #[sqlx(flatten)]
    seller: Shop,
}

#[derive(FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Shop {
    name: String,
    trust_score: i32,
    trust_tier: String,
    member_since: DbTime,
}

#[derive(FromRow)]
#[sqlx(rename_all = "camelCase")]
struct ReporterRow {
    display_name: Option<String>,
    trust_score: i32,
    false_report_strikes: i32,
    created_at: DbTime,
}

#[derive(FromRow)]
#[sqlx(rename_all = "camelCase")]
struct AccountRow {
    display_name: Option<String>,
    trust_score: i32,
    trust_tier: String,
    created_at: DbTime,
}

#[derive(FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Statement {
    sender_role: String,
    body: String,
    images: Option<String>,
    created_at: DbTime,
}

#[derive(FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Message {
    from_buyer: bool,
    body: String,
    kind: String,
    offer_amount: Option<f64>,
    offer_status: Option<String>,
}

/// Everything the model is told. It names people: no `Debug`.
struct Evidence {
    report: ReportRow,
    listing: Option<ListingRow>,
    reporter: Option<ReporterRow>,
    /// Oldest first.
    thread: Vec<Statement>,
    /// Newest first.
    messages: Vec<Message>,
    /// The reported account.
    account: Option<AccountRow>,
    /// The reported shop, asked for only where neither the account nor the listing tells who it is.
    shop: Option<Shop>,
    confirmed_before: i64,
    /// How many photos go along.
    photos: usize,
}

async fn report_of(db: &Db, id: &str) -> Result<Option<ReportRow>, DbError> {
    Ok(sqlx::query_as(
        r#"SELECT reason, detail, severity, "createdAt", "listingId", "conversationId", "reporterProfileId", "targetProfileId", "targetSellerId",
               "sellerResponse", "sellerRespondedAt", "appealNote", "appealImages", "appealedAt", "aiAnalysis", "aiAnalyzedAt", "lastMessageAt"
             FROM "Report" WHERE id = $1"#,
    )
    .bind(id)
    .fetch_optional(db)
    .await?)
}

/// The stored answer with its two marks, while no message is newer. One that cannot be read counts as none.
///
/// ⚠️ As in TypeScript, a message written while the model is thinking is older than the answer that does not know it.
fn kept_answer(report: &ReportRow) -> Option<Value> {
    let kept = filled(report.ai_analysis.as_ref())?;
    let analyzed = report.ai_analyzed_at?;
    if report.last_message_at.is_some_and(|last| last > analyzed) {
        return None;
    }
    let mut answer = spread(js_json::parse(kept).ok()?);
    answer.insert("cached".to_owned(), true.into());
    answer.insert("analyzedAt".to_owned(), analyzed.to_string().into());
    Some(Value::Object(answer))
}

/// `{ ...value }`
fn spread(value: Value) -> Map<String, Value> {
    let numbered = |(at, item): (usize, Value)| (at.to_string(), item);
    match value {
        Value::Object(map) => map,
        Value::Array(items) => items.into_iter().enumerate().map(numbered).collect(),
        Value::String(text) => {
            let units: Vec<u16> = text.encode_utf16().collect();
            let unit = |unit: &u16| Value::String(String::from_utf16_lossy(&[*unit]));
            units.iter().map(unit).enumerate().map(numbered).collect()
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => Map::new(),
    }
}

async fn listing_of(db: &Db, id: Option<&str>) -> Result<Option<ListingRow>, DbError> {
    let Some(id) = id else { return Ok(None) };
    Ok(sqlx::query_as(
        r#"SELECT l.title, l.description, l.price, l.condition, l.images, c.name AS category, s.id AS "sellerId", s."ownerId", s.name,
               s."trustScore", s."trustTier", s."memberSince"
             FROM "Listing" l JOIN "Category" c ON c.id = l."categoryId" JOIN "Seller" s ON s.id = l."sellerId" WHERE l.id = $1"#,
    )
    .bind(id)
    .fetch_optional(db)
    .await?)
}

async fn reporter_of(db: &Db, id: Option<Uuid>) -> Result<Option<ReporterRow>, DbError> {
    let Some(id) = id else { return Ok(None) };
    Ok(sqlx::query_as(
        r#"SELECT "displayName", "trustScore", "falseReportStrikes", "createdAt" FROM "Profile" WHERE id = $1"#,
    )
    .bind(id)
    .fetch_optional(db)
    .await?)
}

async fn thread_of(db: &Db, report: &str) -> Result<Vec<Statement>, DbError> {
    Ok(sqlx::query_as(
        r#"SELECT "senderRole", body, images, "createdAt" FROM "DisputeMessage" WHERE "reportId" = $1 ORDER BY "createdAt", id LIMIT $2"#,
    )
    .bind(report)
    .bind(MOST_STATEMENTS)
    .fetch_all(db)
    .await?)
}

/// The newest messages. One its sender took back keeps its words in the table, for a case like this, and is told too.
async fn messages_of(db: &Db, conversation: Option<&str>) -> Result<Vec<Message>, DbError> {
    let Some(conversation) = conversation else {
        return Ok(Vec::new());
    };
    Ok(sqlx::query_as(
        r#"SELECT m."senderProfileId" = c."buyerProfileId" AS "fromBuyer", m.body, m.kind, m."offerAmount", m."offerStatus"
             FROM "Message" m JOIN "Conversation" c ON c.id = m."conversationId" WHERE c.id = $1
             ORDER BY m."createdAt" DESC, m.id DESC LIMIT $2"#,
    )
    .bind(conversation)
    .bind(MOST_MESSAGES)
    .fetch_all(db)
    .await?)
}

async fn account_of(db: &Db, id: Option<Uuid>) -> Result<Option<AccountRow>, DbError> {
    let Some(id) = id else { return Ok(None) };
    Ok(sqlx::query_as(
        r#"SELECT "displayName", "trustScore", "trustTier", "createdAt" FROM "Profile" WHERE id = $1"#,
    )
    .bind(id)
    .fetch_optional(db)
    .await?)
}

/// How many other reports against the account or the shop were confirmed.
async fn confirmed_before(
    db: &Db,
    report: &str,
    account: Option<Uuid>,
    shop: Option<&str>,
) -> Result<i64, DbError> {
    if account.is_none() && shop.is_none() {
        return Ok(0);
    }
    Ok(sqlx::query_scalar(
        r#"SELECT count(*) FROM "Report" WHERE status = 'confirmed' AND id <> $1 AND ("targetProfileId" = $2 OR "targetSellerId" = $3)"#,
    )
    .bind(report)
    .bind(account)
    .bind(shop)
    .fetch_one(db)
    .await?)
}

async fn shop_of(db: &Db, id: &str) -> Result<Option<Shop>, DbError> {
    Ok(sqlx::query_as(
        r#"SELECT name, "trustScore", "trustTier", "memberSince" FROM "Seller" WHERE id = $1"#,
    )
    .bind(id)
    .fetch_optional(db)
    .await?)
}

async fn gather(db: &Db, id: &str, report: ReportRow) -> Result<Evidence, DbError> {
    let raw = [RawReport {
        id: id.to_owned(),
        reporter_profile_id: report.reporter_profile_id,
        listing_id: report.listing_id.clone(),
        conversation_id: report.conversation_id.clone(),
        target_seller_id: report.target_seller_id.clone(),
        target_profile_id: report.target_profile_id,
    }];
    let (listing, linked, reporter, thread) = tokio::try_join!(
        listing_of(db, filled(report.listing_id.as_ref())),
        linked_conversations(db, &raw),
        reporter_of(db, report.reporter_profile_id),
        thread_of(db, id),
    )?;
    let account = report
        .target_profile_id
        .or(listing.as_ref().and_then(|listing| listing.owner_id));
    // `??`: an empty text in the report is not filled in from the listing.
    let shop = report.target_seller_id.as_ref();
    let shop = filled(shop.or(listing.as_ref().map(|listing| &listing.seller_id)));
    let (messages, account, confirmed_before) = tokio::try_join!(
        messages_of(db, linked.get(id).map(String::as_str)),
        account_of(db, account),
        confirmed_before(db, id, account, shop),
    )?;
    let shop = match shop {
        Some(shop) if account.is_none() && listing.is_none() => shop_of(db, shop).await?,
        _ => None,
    };
    Ok(Evidence {
        report,
        listing,
        reporter,
        thread,
        messages,
        account,
        shop,
        confirmed_before,
        photos: 0,
    })
}

// ── Photos ──

#[derive(Clone, Debug, PartialEq, Eq)]
enum Picture {
    /// A file of the private bucket.
    Kept(String),
    Web(String),
}

/// The texts of a JSON list; anything else is an empty one.
fn parse_images(raw: Option<&str>) -> Vec<String> {
    let Some(Ok(Value::Array(items))) = raw.map(js_json::parse) else {
        return Vec::new();
    };
    let text = |item| match item {
        Value::String(text) => Some(text),
        _ => None,
    };
    items.into_iter().filter_map(text).collect()
}

fn evidence_paths(thread: &[Statement]) -> impl Iterator<Item = String> {
    let images = thread
        .iter()
        .flat_map(|said| parse_images(said.images.as_deref()));
    images.filter(|path| !path.starts_with("http"))
}

/// What the parties handed in to be judged comes first, then the proof of an appeal, then the listing's own. Twice as many as are shown,
/// because some will not load.
fn picture_sources(e: &Evidence) -> Vec<Picture> {
    let listing = parse_images(e.listing.as_ref().map(|listing| listing.images.as_str()));
    let appeal = parse_images(e.report.appeal_images.as_deref());
    let web = if e.report.appealed_at.is_some() {
        [appeal, listing]
    } else {
        [listing, appeal]
    };
    evidence_paths(&e.thread)
        .map(Picture::Kept)
        .chain(web.into_iter().flatten().map(Picture::Web))
        .take(MAX_IMAGES * 2)
        .collect()
}

async fn load(cx: &Cx, picture: &Picture) -> Option<Vec<u8>> {
    let reply = match picture {
        Picture::Kept(path) => {
            let bucket = cx.storage.as_ref()?.bucket(EVIDENCE_BUCKET);
            bucket.download(path, MAX_IMAGE_BYTES).await.ok()?
        }
        Picture::Web(url) => {
            let call = Call::get(url.as_str()).redirects(Redirects::Follow(HOPS));
            let reply = cx.fetch.send(call, PHOTO).await.ok()?;
            let kind = reply.header("content-type").unwrap_or_default();
            if !reply.ok() || !kind.starts_with("image/") {
                return None;
            }
            reply
        }
    };
    reply.bytes().await.ok().filter(|bytes| !bytes.is_empty())
}

/// One photo as base64 of a small JPEG. Whatever goes wrong, the review goes on without it.
async fn shown<P: Pixels>(cx: &Cx, pixels: &P, picture: Option<&Picture>) -> Option<String> {
    let photo = load(cx, picture?).await?;
    let jpeg = pixels.shrink(&photo).await;
    if let Err(PhotoError::Unavailable(error)) = &jpeg {
        tracing::warn!(error, "[ai-review] a photo was not looked at");
    }
    let jpeg = jpeg.ok()?;
    (!jpeg.is_empty()).then(|| base64::encode(&jpeg))
}

/// The first [`MAX_IMAGES`] that load, in their order. Four at a time; the second four only when they are needed.
async fn pictures<P: Pixels>(cx: &Cx, pixels: &P, sources: &[Picture]) -> Vec<String> {
    let mut photos = Vec::new();
    for four in sources.chunks(MAX_IMAGES) {
        if photos.len() >= MAX_IMAGES {
            break;
        }
        let one = |at| shown(cx, pixels, four.get(at));
        let loaded: [Option<String>; MAX_IMAGES] =
            tokio::join!(one(0), one(1), one(2), one(3)).into();
        photos.extend(loaded.into_iter().flatten());
    }
    photos.truncate(MAX_IMAGES);
    photos
}

// ── The question ──

/// JavaScript's truth of a text.
fn filled(text: Option<&String>) -> Option<&str> {
    text.map(String::as_str).filter(|text| !text.is_empty())
}

fn vnd(amount: f64) -> String {
    let whole = number::round(amount);
    format!("{} VND", format_number(whole, Locale::En, 0, 3))
}

fn age(since: DbTime, now: DbTime) -> String {
    match (now.millis() - since.millis()).div_euclid(86_400_000) {
        ..1 => "under a day".to_owned(),
        days @ 1..60 => format!("{days} days"),
        days => format!("{} months", days / 30),
    }
}

fn day(time: DbTime) -> String {
    time.to_string().chars().take(10).collect()
}

fn quoted(text: Option<&String>, none: &str) -> String {
    filled(text).map_or_else(|| none.to_owned(), |text| format!("\"{text}\""))
}

/// None only when the text around the evidence cannot be read.
fn build_prompt(e: &Evidence, now: DbTime) -> Option<String> {
    let before = &PROMPT.as_ref()?.before_evidence;
    Some(format!("{before}{}", sections(e, now).join("\n\n")))
}

fn sections(e: &Evidence, now: DbTime) -> Vec<String> {
    let age = |since| age(since, now);
    let report = &e.report;
    let filed = report.created_at;
    let mut sections = vec![format!(
        "REPORT\n- Reason: {}\n- Filed: {} ({} ago)\n- Severity preset in queue: {}\n- Reporter's complaint: {}",
        report.reason,
        day(filed),
        age(filed),
        filled(report.severity.as_ref()).unwrap_or("not set"),
        quoted(report.detail.as_ref(), "none provided"),
    )];

    let reporter = e.reporter.as_ref().map(|reporter| {
        format!(
            "- \"{}\": trust {}, false-report strikes {}, account age {}",
            filled(reporter.display_name.as_ref()).unwrap_or("Reporter"),
            reporter.trust_score,
            reporter.false_report_strikes,
            age(reporter.created_at),
        )
    });
    let reporter = reporter.unwrap_or_else(|| "- Reporter account removed / unknown.".to_owned());
    sections.push(format!("REPORTER CONTEXT\n{reporter}"));

    sections.push(format!(
        "REPORTED PARTY CONTEXT\n{}\n- Prior CONFIRMED reports against them: {}",
        reported_party(e, now),
        e.confirmed_before,
    ));

    if let Some(listing) = &e.listing {
        sections.push(format!(
            "REPORTED LISTING\n- Title: {}\n- Price: {}\n- Category: {}\n- Condition: {}\n- Description: {}",
            listing.title,
            vnd(float15(listing.price)),
            listing.category,
            filled(listing.condition.as_ref()).unwrap_or("not stated"),
            text::utf16_truncate(&listing.description, 1500),
        ));
    }

    // A reply given in the case thread leaves only its time here.
    let silent = match report.seller_responded_at {
        Some(_) => "Provided as their statement in the dispute-case thread below.".to_owned(),
        None => format!("Not provided (asked {} ago).", age(filed)),
    };
    sections.push(format!(
        "SELLER'S FORMAL REPLY TO THIS REPORT\n{}",
        quoted(report.seller_response.as_ref(), &silent),
    ));

    let proofs = parse_images(report.appeal_images.as_deref()).len();
    if let Some(appealed) = report.appealed_at {
        sections.push(format!(
            "APPEAL (the reported party contests the decision)\n- Filed: {}\n- Statement: {}\n- Proof photos submitted: {proofs}",
            day(appealed),
            quoted(report.appeal_note.as_ref(), "none"),
        ));
    }

    if !e.thread.is_empty() {
        let lines: Vec<String> = e.thread.iter().map(statement_line).collect();
        sections.push(format!(
            "DISPUTE CASE THREAD (statements + evidence both parties submitted for judgment, oldest first)\n{}",
            lines.join("\n"),
        ));
    }

    sections.push(if e.messages.is_empty() {
        "CONVERSATION\nNo conversation between the parties is on record.".to_owned()
    } else {
        let lines: Vec<String> = e.messages.iter().rev().map(message_line).collect();
        format!(
            "CONVERSATION BETWEEN THE PARTIES (last {} messages, oldest first)\n{}",
            lines.len(),
            lines.join("\n"),
        )
    });

    sections.push(match e.photos {
        0 => "ATTACHED IMAGES\nNone available.".to_owned(),
        photos => {
            let handed_in = evidence_paths(&e.thread).next().is_some();
            format!(
                "ATTACHED IMAGES\n{photos} photo(s) attached ({}{} photos).",
                if handed_in {
                    "dispute evidence first, then "
                } else {
                    ""
                },
                if report.appealed_at.is_some() && proofs > 0 {
                    "appeal proof, then listing"
                } else {
                    "listing"
                },
            )
        }
    });
    sections
}

/// The name comes from the first row that has one, the trust from the first row there is.
fn reported_party(e: &Evidence, now: DbTime) -> String {
    let listing = e.listing.as_ref().map(|listing| &listing.seller);
    let name = filled(e.account.as_ref().and_then(|a| a.display_name.as_ref()))
        .or(filled(listing.map(|shop| &shop.name)))
        .or(filled(e.shop.as_ref().map(|shop| &shop.name)));
    let of_shop = |shop: &Shop| {
        format!(
            "trust {} ({}), storefront age {}",
            shop.trust_score,
            shop.trust_tier,
            age(shop.member_since, now),
        )
    };
    let trust = if let Some(account) = &e.account {
        format!(
            "trust {} ({}), account age {}",
            account.trust_score,
            account.trust_tier,
            age(account.created_at, now),
        )
    } else if let Some(listing) = &e.listing {
        let guest = match listing.owner_id {
            Some(_) => "",
            None => ", GUEST storefront (unclaimed account)",
        };
        format!("{}{guest}", of_shop(&listing.seller))
    } else {
        e.shop
            .as_ref()
            .map_or_else(|| "unknown".to_owned(), of_shop)
    };
    format!("- \"{}\": {trust}", name.unwrap_or("Unknown"))
}

fn statement_line(said: &Statement) -> String {
    let role = match said.sender_role.as_str() {
        "reporter" => "Reporter",
        "respondent" => "Reported party",
        "admin" => "eno.vn moderator",
        _ => "System",
    };
    let photos = match parse_images(said.images.as_deref()).len() {
        0 => String::new(),
        photos => format!(" [+{photos} evidence photo(s)]"),
    };
    format!(
        "{role} ({}): {}{photos}",
        day(said.created_at),
        text::utf16_truncate(&said.body, 600),
    )
}

fn message_line(message: &Message) -> String {
    let who = if message.from_buyer {
        "Buyer"
    } else {
        "Seller"
    };
    if message.kind != "offer" {
        return format!("{who}: {}", text::utf16_truncate(&message.body, 500));
    }
    // An offer without words of its own has a body the app wrote, which starts with the money bag.
    let note = if message.body.is_empty() || message.body.starts_with('\u{1f4b0}') {
        String::new()
    } else {
        format!(" {}", text::utf16_truncate(&message.body, 300))
    };
    format!(
        "{who}: [OFFER {} — {}]{note}",
        vnd(float15(message.offer_amount.unwrap_or(0.0))),
        filled(message.offer_status.as_ref()).unwrap_or("pending"),
    )
}

// ── The answer ──

fn settings(own: Value) -> Map<String, Value> {
    let texts = json!({ "type": "ARRAY", "items": { "type": "STRING" } });
    let quote = json!({
        "type": "OBJECT",
        "properties": { "source": { "type": "STRING" }, "quote": { "type": "STRING" } },
        "required": ["source", "quote"],
    });
    let schema = json!({
        "type": "OBJECT",
        "properties": {
            "outcome": { "type": "STRING" },
            "severity": { "type": "STRING" },
            "confidence": { "type": "NUMBER" },
            "reasoning": texts,
            "keyEvidence": { "type": "ARRAY", "items": quote },
            "counterpoints": texts,
            "missing": texts,
        },
        "required": ["outcome", "confidence", "reasoning"],
    });
    let mut config = Map::new();
    config.insert("temperature".to_owned(), json!(0.2));
    config.extend(spread(own));
    config.insert("responseMimeType".to_owned(), "application/json".into());
    config.insert("responseSchema".to_owned(), schema);
    config
}

/// The photos, then the question. The second model is asked only when the first gave nothing that can be read.
async fn ask(ai: &Ai, photos: &[String], prompt: &str) -> Result<Verdict, VerdictError> {
    let photo = |data| json!({ "inlineData": { "mimeType": "image/jpeg", "data": data } });
    let mut parts: Vec<Value> = photos.iter().map(photo).collect();
    parts.push(json!({ "text": prompt }));
    let contents = json!([{ "role": "user", "parts": parts }]);
    let (thinking, tokens) = quick_thinking(GEMINI_MODEL_FALLBACK, 768);
    let attempts = [
        // The model's own thinking counts against the limit.
        (GEMINI_MODEL, json!({ "maxOutputTokens": 8192 })),
        (
            GEMINI_MODEL_FALLBACK,
            json!({ "thinkingConfig": thinking, "maxOutputTokens": tokens }),
        ),
    ];
    for (model, own) in attempts {
        let request = GenRequest {
            model: model.to_owned(),
            contents: contents.clone(),
            config: settings(own),
        };
        match ai.generate_content(&request, &CallOpts::default()).await {
            Ok(answer) => match read_verdict(&answer.text) {
                Err(VerdictError::Unreadable) => {
                    tracing::error!("[admin/ai-review] {model}: the answer is not JSON");
                }
                verdict => return verdict,
            },
            Err(error) => tracing::error!(%error, "[admin/ai-review] {model}"),
        }
    }
    Err(VerdictError::Unreadable)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VerdictError {
    /// Not JSON: the next model may do better.
    Unreadable,
    /// `null`, where TypeScript throws.
    Null,
    /// JSON without one of the three outcomes: no other model is asked.
    NoOutcome,
}

#[derive(Debug, PartialEq, Serialize)]
struct Quote {
    source: &'static str,
    quote: String,
}

/// In the order in which it is stored and sent.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Verdict {
    outcome: &'static str,
    severity: Option<&'static str>,
    confidence: f64,
    reasoning: Vec<String>,
    key_evidence: Vec<Quote>,
    counterpoints: Vec<String>,
    missing: Vec<String>,
}

const OUTCOMES: [&str; 3] = ["confirm", "dismiss", "abusive"];
const SEVERITIES: [&str; 3] = ["minor", "moderate", "severe"];
const SOURCES: [&str; 6] = [
    "conversation",
    "listing",
    "images",
    "report",
    "seller_response",
    "dispute_thread",
];

fn one_of(known: &[&'static str], said: Option<&Value>) -> Option<&'static str> {
    let said = said?.as_str()?;
    known.iter().find(|word| **word == said).copied()
}

/// Without the fence some answers come in.
fn unfenced(answer: &str) -> &str {
    let answer = text::trim(answer);
    let Some(rest) = answer.strip_prefix("```") else {
        return answer;
    };
    let rest = match rest.get(..4) {
        Some(word) if word.eq_ignore_ascii_case("json") => &rest[4..],
        _ => rest,
    };
    text::trim(rest.strip_suffix("```").unwrap_or(rest))
}

/// A text with something in it, trimmed and then cut.
fn said(value: &Value, most: usize) -> Option<String> {
    let said = text::trim(value.as_str()?);
    (!said.is_empty()).then(|| text::utf16_truncate(said, most))
}

fn said_all(list: Option<&Value>, most: usize, length: usize) -> Vec<String> {
    let items = list.and_then(Value::as_array).into_iter().flatten();
    let said = items.filter_map(|item| said(item, length));
    said.take(most).collect()
}

fn quote_of(item: &Value) -> Option<Quote> {
    Some(Quote {
        source: one_of(&SOURCES, item.get("source")).unwrap_or("report"),
        quote: said(item.get("quote")?, 300)?,
    })
}

/// The model's answer, every field checked: nothing it wrote is trusted.
fn read_verdict(answer: &str) -> Result<Verdict, VerdictError> {
    let answer = unfenced(answer);
    let answer = if answer.is_empty() { "{}" } else { answer };
    let parsed = js_json::parse(answer).map_err(|_| VerdictError::Unreadable)?;
    if parsed.is_null() {
        return Err(VerdictError::Null);
    }
    let outcome = one_of(&OUTCOMES, parsed.get("outcome")).ok_or(VerdictError::NoOutcome)?;
    let severity = one_of(&SEVERITIES, parsed.get("severity"));
    let confidence = value::to_number(parsed.get("confidence"));
    let quotes = parsed.get("keyEvidence").and_then(Value::as_array);
    Ok(Verdict {
        outcome,
        severity: severity.filter(|_| outcome == "confirm"),
        // NaN is not above 0.
        confidence: if confidence > 0.0 {
            confidence.min(1.0)
        } else {
            0.0
        },
        reasoning: said_all(parsed.get("reasoning"), 5, 300),
        key_evidence: quotes
            .into_iter()
            .flatten()
            .filter_map(quote_of)
            .take(5)
            .collect(),
        counterpoints: said_all(parsed.get("counterpoints"), 3, 300),
        missing: said_all(parsed.get("missing"), 4, 200),
    })
}

/// Keeps the answer beside the case. The admin gets it also when this fails.
async fn save(db: &Db, id: &str, verdict: &Verdict, now: DbTime) {
    let kept = match js_json::stringify(verdict) {
        Ok(kept) => kept,
        Err(error) => {
            tracing::error!(%error, op = "ai-review.call");
            return;
        }
    };
    let saved =
        sqlx::query(r#"UPDATE "Report" SET "aiAnalysis" = $2, "aiAnalyzedAt" = $3 WHERE id = $1"#)
            .bind(id)
            .bind(kept)
            .bind(now)
            .execute(db.one_write())
            .await
            .map_err(DbError::from);
    match saved {
        Ok(done) if done.rows_affected() == 0 => {
            tracing::error!(op = "ai-review.call", "the report is gone");
        }
        Ok(_) => {}
        Err(error) => tracing::error!(%error, op = "ai-review.call"),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
#[path = "ai_review_tests.rs"]
mod tests;
