//! `src/app/api/listings/route.ts`; unit `area:listings#2`, note `area-listings-2.md`.
//!
//! `GET`: the public feed, or with `ids` those listings. `POST`: a signed-in person posts a listing; this route screens and finds
//! the shop, `createListingCore` writes. Every answer to a `POST` is counted in the publish funnel.

#![warn(unused, clippy::all, clippy::todo)]

use std::{
    net::IpAddr,
    sync::{Arc, OnceLock},
    time::Duration,
};

use axum::{
    Router,
    extract::{Extension, RawQuery, Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_base::app_review_gates::{Gate, Gates, is_native_app_ua};
use eno_base::edition::EditionConfig;
use eno_base::feed_text::cut_text;
use eno_base::phone::{contains_phone_number, normalize_phone};
use eno_base::provider_licence::{PROVIDER_LICENCE_REFUSAL_EN, PROVIDER_LICENCE_REFUSAL_VI};
use eno_base::publish_guard::{
    PublishBlockCode, PublishBlocked, contains_contact_info, find_banned_word,
};
use eno_base::taxonomy::{
    ListingType, TEACHER_PROFILE_REFUSAL, migrate_legacy_category_params, resolve_listing_type,
};
use eno_core::{
    catalogue_seller::DeskScope,
    cx::{Cx, Error},
    edition_scope::{EditionScope, RequestMemo},
    handle::consolidate_seller_handle,
    job_listing::job_text_refusal,
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::{BoxFuture, Db, DbError, DbTime, Window, sqlx};
use eno_guard::{ApiError, ClientIp, Json, exports, only_get, read_bytes};
use eno_listings::apply_by::native_form_client;
use eno_listings::listings::{
    CreateCategory, CreateError, CreateInput, CreateSeller, Created, create as create_listing,
};
use eno_listings::publish_funnel::{publish_outcome, record_publish_outcome};
use eno_listings::resolve_seller::resolve_seller_for_post;
use eno_listings::semantic_rank::Engine;
use eno_session::admin::{Caller, PhoneCredit, put_set_cookies};
use eno_trust::compliance_publish_block_response::publish_blocked_json;
use eno_trust::enforcement::posting_gate;
use eno_trust::listing_guard_copy::ListingGuardCode;
use eno_trust::released_charge_copy::RELEASED_CHARGE_MAX_ACTIVE;
use eno_trust::trust::record_phone_verified;
use js_compat::url::{Query, parse_query};
use js_compat::value::{to_number, to_text, truthy};
use js_compat::{json as js_json, text};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::listings_feed_answer::{FeedAnswers, answer_feed};
use crate::listings_feed_payload::FeedError;

#[cfg(test)]
#[path = "listings_tests.rs"]
mod tests;

/// Next cuts a longer body off, and what is left of it parses as nothing.
const MOST_READ: usize = 10 * 1024 * 1024;
const FUNNEL: Duration = Duration::from_secs(15);

/// `createListingCore`. A test puts a stand-in here; [`routes`] has the real one.
pub trait CreateCore: Send + Sync + 'static {
    fn create(
        &self,
        cx: Cx,
        input: CreateInput,
    ) -> BoxFuture<'static, Result<Created, CreateError>>;
}

/// [`eno_listings::listings::create`] (unit `shared:lib/core#4`).
struct Core;

impl CreateCore for Core {
    fn create(
        &self,
        cx: Cx,
        input: CreateInput,
    ) -> BoxFuture<'static, Result<Created, CreateError>> {
        Box::pin(async move { create_listing(&cx, input).await })
    }
}

struct Own<E: Engine> {
    answers: Arc<FeedAnswers<E>>,
    core: Arc<dyn CreateCore>,
    gates: OnceLock<Gates>,
    sign_in: OnceLock<Result<Option<SupabaseHttp>, String>>,
    scope: OnceLock<EditionScope>,
}

/// `answers`: the process's own feed.
pub fn routes<E: Engine>(answers: Arc<FeedAnswers<E>>) -> Router<Cx> {
    routes_with(answers, Arc::new(Core))
}

/// Only the feed: posting stays with Next.
pub fn reads<E: Engine>(answers: Arc<FeedAnswers<E>>) -> Router<Cx> {
    Router::new()
        .route("/api/listings", only_get(get::<E>))
        .layer(Extension(own(answers, Arc::new(Core))))
}

fn own<E: Engine>(answers: Arc<FeedAnswers<E>>, core: Arc<dyn CreateCore>) -> Arc<Own<E>> {
    Arc::new(Own {
        answers,
        core,
        gates: OnceLock::new(),
        sign_in: OnceLock::new(),
        scope: OnceLock::new(),
    })
}

fn routes_with<E: Engine>(answers: Arc<FeedAnswers<E>>, core: Arc<dyn CreateCore>) -> Router<Cx> {
    let own = own(answers, core);
    Router::new()
        .route(
            "/api/listings",
            exports().get(get::<E>).post(post::<E>).done(),
        )
        .layer(Extension(own))
}

// ── GET ──

fn feed_failed(error: &FeedError) -> Response {
    // An address no query takes: 400 (decision 27). Anything else is Next's bare 500.
    if matches!(error, FeedError::Refused(_)) {
        return ApiError::bad_request().into_response();
    }
    tracing::error!(%error, "[GET /api/listings] failed");
    error.note();
    eno_guard::bare_500()
}

/// The first `User-Agent`. JavaScript reads a header as Latin-1: each byte is one character.
fn agent_of(headers: &HeaderMap) -> Option<String> {
    let agent = headers.get(header::USER_AGENT)?.as_bytes();
    Some(agent.iter().copied().map(char::from).collect())
}

async fn get<E: Engine>(
    State(cx): State<Cx>,
    Extension(own): Extension<Arc<Own<E>>>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Response {
    // The `?` is put back because `URLSearchParams` drops one, and the URL's own is already gone.
    let pairs = parse_query(&format!("?{}", query.unwrap_or_default()));
    let p = migrate_legacy_category_params(&pairs);
    feed(&cx, &own, &p, &headers).await
}

async fn feed<E: Engine>(cx: &Cx, own: &Own<E>, p: &Query, headers: &HeaderMap) -> Response {
    let memo = RequestMemo::new();
    let feeds = own.answers.payloads().feeds();
    match feeds.ids_fast_path(Some(&memo), p, DbTime::now()).await {
        Ok(Some(ids)) => return Json(ids).into_response(),
        Ok(None) => {}
        Err(error) => return feed_failed(&error),
    }
    let gates = own.gates.get_or_init(|| {
        Gates::parse(
            cx.config
                .get("NEXT_PUBLIC_APP_REVIEW_GATES")
                .unwrap_or_default(),
        )
    });
    let agent = agent_of(headers);
    // ⛔ The apps' typed words never go to the outside ranking.
    let no_ai = gates.on(Gate::AppAiNotice) && is_native_app_ua(agent.as_deref());
    match answer_feed(&own.answers, &memo, p, no_ai).await {
        Ok(answer) => (
            [(header::CACHE_CONTROL, answer.cache_control)],
            Json(answer.body()),
        )
            .into_response(),
        Err(error) => feed_failed(&error),
    }
}

// ── POST ──

/// What a phone confirmed after the account was made adds to its trust.
struct Credit(Db);

impl PhoneCredit for Credit {
    fn record_phone_verified(&self, profile: Uuid) -> BoxFuture<'_, Result<(), Error>> {
        Box::pin(async move { record_phone_verified(&self.0, profile).await.map(drop) })
    }
}

/// None without a sign-in service, where TypeScript throws.
fn caller_of<E: Engine>(cx: &Cx, own: &Own<E>, request: &Request) -> Option<Caller> {
    let sign_in = own.sign_in.get_or_init(|| SupabaseHttp::new(&cx.config));
    let Ok(Some(http)) = sign_in else {
        return None;
    };
    let visitor = request.extensions().get::<ClientIp>();
    let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
    let credit = Arc::new(Credit(cx.db.clone()));
    Some(Caller::new(cx, http, request.headers(), visitor).with_credit(credit))
}

/// The status and body of a `POST`, so that the funnel can read them.
type Answer = (StatusCode, Value);

fn refused(status: StatusCode, error: &str) -> Answer {
    (status, json!({ "error": error }))
}

fn invalid() -> Answer {
    refused(StatusCode::BAD_REQUEST, "invalid_input")
}

fn failed(error: impl std::fmt::Display) -> Answer {
    // Only the error: the body holds a phone number and a name.
    tracing::error!(%error, "[POST /api/listings]");
    refused(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Failed to create listing",
    )
}

async fn post<E: Engine>(
    State(cx): State<Cx>,
    Extension(own): Extension<Arc<Own<E>>>,
    request: Request,
) -> Response {
    let caller = caller_of(&cx, &own, &request).map(Arc::new);
    let whose = caller.clone();
    let db = cx.db.clone();
    // To its end, the count too: a visitor who leaves stops nothing.
    let done = db.run_to_end(async move {
        let (status, body) = create(&cx, &own, whose, request).await;
        // Every exit is counted, the refusals before the work too.
        let outcome = publish_outcome(status.as_u16(), body.get("error"));
        let db = cx.db.clone();
        cx.db.spawn_tracked("publish.funnel", FUNNEL, async move {
            record_publish_outcome(&db, &outcome).await;
        });
        Ok::<_, DbError>((status, body))
    });
    let (status, body) = done.await.unwrap_or_else(failed);
    let mut response = (status, Json(body)).into_response();
    if let Some(caller) = &caller {
        put_set_cookies(caller, response.headers_mut());
    }
    response
}

/// `String(body.name || '')`
fn text_of(body: &Value, name: &str) -> String {
    let value = body.get(name);
    if truthy(value) {
        to_text(value)
    } else {
        String::new()
    }
}

/// What the body asks for, screened.
struct Asked {
    category_slug: String,
    title: String,
    phone: String,
    name: String,
    price: f64,
}

/// Every check that needs no database.
fn screen(body: &Value) -> Result<Asked, Answer> {
    let category_slug = text::trim(&text_of(body, "categorySlug")).to_owned();
    let title = cut_text(text::trim(&text_of(body, "title")), 140.0);
    let phone = normalize_phone(&text_of(body, "contactPhone"));
    let name = cut_text(text::trim(&text_of(body, "contactName")), 80.0);
    let requested = body.get("listingType").unwrap_or(&Value::Null);
    // ⛔ A job is paid a salary: there is no price to require.
    let price = if resolve_listing_type(&category_slug, requested) == ListingType::Job {
        0.0
    } else {
        to_number(body.get("price"))
    };
    if category_slug.is_empty()
        || text::utf16_len(&title) < 3
        || phone.chars().filter(char::is_ascii_digit).count() < 9
        || !price.is_finite()
        || !(0.0..=1e12).contains(&price)
    {
        return Err(invalid());
    }
    let description = text_of(body, "description");
    // The database takes no NUL, and TypeScript's insert throws on it (decision 27).
    if [&title, &name, &description, &category_slug]
        .iter()
        .any(|t| t.contains('\0'))
    {
        return Err(invalid());
    }
    for tx in [&title, &description, &name] {
        if contains_phone_number(tx) || contains_contact_info(tx) {
            return Err(refused(StatusCode::BAD_REQUEST, "contact_in_text"));
        }
        if let Some(word) = find_banned_word(tx) {
            let body = json!({ "error": "banned_words", "detail": word });
            return Err((StatusCode::BAD_REQUEST, body));
        }
    }
    Ok(Asked {
        category_slug,
        title,
        phone,
        name,
        price,
    })
}

async fn create<E: Engine>(
    cx: &Cx,
    own: &Own<E>,
    caller: Option<Arc<Caller>>,
    request: Request,
) -> Answer {
    // ⛔ A session is required.
    let me = match &caller {
        Some(caller) => caller.profile_id().await.filter(|id| !id.is_empty()),
        None => None,
    };
    let (Some(me), Some(caller)) = (me.map(str::to_owned), caller.clone()) else {
        return refused(StatusCode::UNAUTHORIZED, "auth_required");
    };
    // Signed in, so a broken limiter lets the post through.
    let limit = cx
        .db
        .rate_limit("listing-create-user", &me, 15, Window::hours(1));
    if !limit.await.success {
        return refused(StatusCode::TOO_MANY_REQUESTS, "rate_limited");
    }
    let headers = request.headers().clone();
    let client_ip = request.extensions().get::<ClientIp>();
    let client_ip = client_ip.map_or_else(|| "anon".to_owned(), |ClientIp(ip)| ip.to_string());
    let Ok(bytes) = read_bytes(request, MOST_READ).await else {
        return failed("the body could not be read");
    };
    let Ok(body) = js_json::parse_bytes(&bytes) else {
        return failed("the body is not JSON");
    };
    // TypeScript answers 500 to `null`: decision 27.
    if body.is_null() {
        return invalid();
    }
    let asked = match screen(&body) {
        Ok(asked) => asked,
        Err(answer) => return answer,
    };
    let Ok(me) = Uuid::parse_str(&me) else {
        return failed("the session's id is no uuid");
    };
    let from = Origin { headers, client_ip };
    write(cx, own, &caller, me, asked, body, from).await
}

/// Where the post came from.
struct Origin {
    headers: HeaderMap,
    client_ip: String,
}

async fn write<E: Engine>(
    cx: &Cx,
    own: &Own<E>,
    caller: &Caller,
    me: Uuid,
    asked: Asked,
    body: Value,
    from: Origin,
) -> Answer {
    let Origin { headers, client_ip } = from;
    let category: Option<(String, String, String, String)> =
        match sqlx::query_as(r#"SELECT id, slug, name, "nameVi" FROM "Category" WHERE slug = $1"#)
            .bind(&asked.category_slug)
            .fetch_optional(&cx.db)
            .await
        {
            Ok(category) => category,
            Err(error) => return failed(error),
        };
    let Some((id, slug, name, name_vi)) = category else {
        return refused(StatusCode::BAD_REQUEST, "unknown_category");
    };
    let seller = match resolve_seller_for_post(cx, me, &asked.phone, &asked.name, caller).await {
        Ok(seller) => seller,
        Err(error) => {
            return match error.code() {
                Some(code) => refused(StatusCode::CONFLICT, code),
                None => failed("the shop could not be resolved"),
            };
        }
    };
    consolidate_seller_handle(&cx.db, &seller.id, Some(&seller.name), seller.owner_id).await;
    let scope = match scope_of(cx, &own.scope) {
        Ok(scope) => scope,
        Err(error) => return failed(error),
    };
    match posting_gate(&cx.db, &DeskScope::new(scope), me, &seller.id).await {
        Ok(None) => {}
        Ok(Some(gate)) => {
            return match serde_json::to_value(gate) {
                Ok(gate) => (StatusCode::FORBIDDEN, gate),
                Err(error) => failed(error),
            };
        }
        Err(error) => return failed(error),
    }
    let agent = agent_of(&headers);
    // Only an object has a `categorySlug`, so the screen has let nothing else through.
    let Value::Object(body) = body else {
        return invalid();
    };
    let input = CreateInput {
        seller: CreateSeller {
            id: seller.id,
            trust_tier: seller.trust_tier,
            trust_score: seller.trust_score,
            phone: seller.phone,
            owner_id: seller.owner_id,
        },
        guest_create: false,
        category: CreateCategory {
            id,
            slug,
            name,
            name_vi,
        },
        title: asked.title,
        price: asked.price,
        body,
        // The apps' own post forms ask no "apply by" day yet.
        require_apply_by: !native_form_client(agent.as_deref()),
        headers,
        client_ip,
        imported: None,
    };
    match own.core.create(cx.clone(), input).await {
        Ok(created) => (StatusCode::CREATED, created_json(&created)),
        Err(CreateError::Blocked(blocked)) => blocked_answer(&blocked),
        Err(CreateError::Failed(error)) => failed(error),
    }
}

/// `{ id, verified, held? }`
fn created_json(created: &Created) -> Value {
    let mut body = json!({ "id": created.id, "verified": created.verified });
    if created.held {
        body["held"] = Value::Bool(true);
    }
    body
}

fn scope_of(cx: &Cx, kept: &OnceLock<EditionScope>) -> Result<EditionScope, Error> {
    if let Some(scope) = kept.get() {
        return Ok(scope.clone());
    }
    let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned))
        .map_err(Error::Other)?;
    Ok(kept
        .get_or_init(|| EditionScope::new(cx.db.clone(), &edition))
        .clone())
}

/// The sentence some refusals carry for the apps, which do not word them themselves.
fn message_of(code: PublishBlockCode) -> Option<Value> {
    let pair = |en: &str, vi: &str| Some(json!({ "en": en, "vi": vi }));
    if code == PublishBlockCode::TeacherProfileInstead {
        return pair(&TEACHER_PROFILE_REFUSAL.en, &TEACHER_PROFILE_REFUSAL.vi);
    }
    if matches!(
        code.as_str(),
        "provider_licence_required" | "provider_licence_invalid"
    ) {
        return pair(PROVIDER_LICENCE_REFUSAL_EN, PROVIDER_LICENCE_REFUSAL_VI);
    }
    if let Some(job) = job_text_refusal(code) {
        return pair(&job.en, &job.vi);
    }
    let guard = ListingGuardCode::parse(code.as_str())?.refusal();
    pair(guard.en, guard.vi)
}

/// What the `catch` answers to a `PublishBlockedError`.
fn blocked_answer(blocked: &PublishBlocked) -> Answer {
    let code = blocked.code;
    // The legal refusal of an identity: its own body, with the link and the law.
    if let Some(identity) = code.identity() {
        return match serde_json::to_value(publish_blocked_json(identity)) {
            Ok(body) => (StatusCode::FORBIDDEN, body),
            Err(error) => failed(error),
        };
    }
    // A limit of the account, not of the form.
    if code.as_str() == "released_charge_listing_cap" {
        let body = json!({ "error": code.as_str(), "limit": RELEASED_CHARGE_MAX_ACTIVE });
        return (StatusCode::FORBIDDEN, body);
    }
    let status = match code.as_str() {
        "account_restricted" => StatusCode::FORBIDDEN,
        "duplicate_listing" => StatusCode::CONFLICT,
        _ => StatusCode::BAD_REQUEST,
    };
    let mut body = json!({ "error": code.as_str() });
    if let Some(detail) = &blocked.detail {
        body["detail"] = Value::String(detail.clone());
    }
    if let Some(message) = message_of(code) {
        body["message"] = message;
    }
    (status, body)
}
