//! `src/app/api/fb-import/route.ts`; unit `area:fb-import#1`, note `area-fb-import-1.md`.
//!
//! My listings › Import from Facebook: the latest import, its drafts (only what isn't on eno.vn yet, new ones first), and what already is.
//! What the routes of the import share stands here as well.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    collections::HashSet,
    future::Future,
    net::IpAddr,
    sync::{Arc, OnceLock},
};

use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_auth::{facebook::FacebookProbe, facebook_connect::connection_state};
use eno_base::{
    listing_removed::LISTING_REMOVED,
    log::{ErrorInfo, log_error},
};
use eno_core::{
    cx::Cx, fb_import_known::listings_from_facebook, supabase_server_fetch::SupabaseHttp,
};
use eno_db::{Db, DbError, DbTime, float15, sqlx};
use eno_guard::{ApiError, ClientIp, Json, Limit, code, enforce, only_get};
use eno_session::admin::{Caller, put_set_cookies};
use js_compat::{
    json::{as_javascript, parse},
    number::from_text,
};
use serde::Serialize;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::fb_import_available::fb_import_on;

const PATH: &str = "/api/fb-import";
/// The folded "Already imported" list, not a page of its own.
const ALREADY_SHOWN: usize = 50;

// ── What the routes share ──

/// Next cuts a longer body off, and what is left of it is no JSON.
pub(super) const MOST_READ: usize = 10 * 1024 * 1024;

/// The length `.max()` of zod 4 measures: code points, not UTF-16 units.
pub(super) fn characters(text: &str) -> usize {
    text.chars().count()
}

pub(super) fn invalid_body() -> ApiError {
    ApiError::new(code!("invalid_body"), StatusCode::BAD_REQUEST)
}

/// JSON that no cache may keep.
pub(super) fn unkept(status: StatusCode, body: impl Serialize) -> Response {
    let kept = [(header::CACHE_CONTROL, HeaderValue::from_static("no-store"))];
    (status, kept, Json(body)).into_response()
}

fn log(error: &DbError, context: &[(&str, &str)]) {
    let error = ErrorInfo {
        name: None,
        message: error.to_string(),
        stack: None,
    };
    let context = context
        .iter()
        .map(|(name, value)| ((*name).to_owned(), Value::from(*value)));
    log_error(error, context.collect());
}

pub(super) fn log_failed(error: &DbError, op: &str) {
    log(error, &[("op", op)]);
}

/// What `route()` does with an error nobody caught: the log gets the cause, the visitor `internal_error`.
pub(super) fn unhandled(error: &DbError, path: &str, method: &Method) -> Response {
    let method = method.as_str();
    log(
        error,
        &[
            ("op", "route.unhandled"),
            ("path", path),
            ("method", method),
        ],
    );
    ApiError::internal().into_response()
}

/// The `{id}` of `/api/fb-import/items/{id}` followed by `after`. None where it is no text, and with a NUL (decision 27): no row has such
/// an id.
pub(super) fn item_id(request: &Request, after: &str) -> Option<String> {
    let path = request.uri().path().strip_suffix(after)?;
    let id = path.strip_prefix("/api/fb-import/items/")?;
    let id = percent_decoded(id)?;
    (!id.contains('\0')).then_some(id)
}

fn percent_decoded(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.bytes();
    while let Some(byte) = rest.next() {
        if byte == b'%' {
            let digit = |byte: Option<u8>| char::from(byte?).to_digit(16);
            let value = digit(rest.next())? * 16 + digit(rest.next())?;
            bytes.push(u8::try_from(value).ok()?);
        } else {
            bytes.push(byte);
        }
    }
    String::from_utf8(bytes).ok()
}

/// Why a route here gives no answer of its own.
pub(super) enum Refusal {
    Code(ApiError),
    /// Nobody expected it.
    Fault(DbError),
}

impl From<ApiError> for Refusal {
    fn from(error: ApiError) -> Self {
        Self::Code(error)
    }
}

impl From<DbError> for Refusal {
    fn from(error: DbError) -> Self {
        Self::Fault(error)
    }
}

/// The signed-in person of a request.
pub(super) struct Visit {
    pub me: Uuid,
    pub caller: Arc<Caller>,
}

/// `route({ auth: 'userId' })`: who asks, then the limit, then the work.
#[derive(Default)]
pub(super) struct Door(OnceLock<Result<Option<SupabaseHttp>, String>>);

impl Door {
    /// None where the settings name no sign-in service.
    fn caller(&self, cx: &Cx, request: &Request) -> Option<Arc<Caller>> {
        let Ok(Some(http)) = self.0.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
            tracing::error!(
                path = request.uri().path(),
                "no sign-in with these settings"
            );
            return None;
        };
        let visitor = request.extensions().get::<ClientIp>();
        let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
        // No sign-in record here: until sign-in moves, only Next writes it.
        Some(Arc::new(Caller::new(cx, http, request.headers(), visitor)))
    }

    pub(super) async fn person<F>(
        &self,
        cx: &Cx,
        limit: Option<&Limit>,
        request: Request,
        work: impl FnOnce(Visit, Request) -> F,
    ) -> Response
    where
        F: Future<Output = Result<Response, Refusal>>,
    {
        // `getCurrentProfileId()` never throws: without a sign-in service nobody is signed in.
        let Some(caller) = self.caller(cx, &request) else {
            return ApiError::auth_required().into_response();
        };
        let (path, method) = (request.uri().path().to_owned(), request.method().clone());
        let done = async {
            // The session names an account by its uuid, or nobody.
            let me = caller.profile_id().await;
            let me = me.and_then(|me| Uuid::parse_str(me).ok());
            let me = me.ok_or(ApiError::auth_required())?;
            if let Some(limit) = limit {
                enforce(&cx.db, limit, &me.to_string()).await?;
            }
            let caller = caller.clone();
            work(Visit { me, caller }, request).await
        };
        let mut answer = match done.await {
            Ok(answer) => answer,
            Err(Refusal::Code(error)) => error.into_response(),
            Err(Refusal::Fault(error)) => unhandled(&error, &path, &method),
        };
        put_set_cookies(&caller, answer.headers_mut());
        answer
    }
}

// ── GET /api/fb-import ──

/// `probe`: the one of the service, which keeps the auth server's answer.
pub fn routes(probe: FacebookProbe) -> Router<Cx> {
    let door = Arc::new(Door::default());
    let get = async move |State(cx): State<Cx>, request: Request| {
        let (own, probe) = (&cx, &probe);
        let work = |visit: Visit, _| async move { read(own, probe, &visit).await };
        door.person(&cx, None, request, work).await
    };
    Router::new().route(PATH, only_get(get))
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Item {
    id: String,
    job_id: String,
    fb_item_id: String,
    raw: String,
    status: String,
    category_slug: Option<String>,
    subcategory_slug: Option<String>,
    listing_type: Option<String>,
    title: Option<String>,
    description: Option<String>,
    title_vi: Option<String>,
    description_vi: Option<String>,
    price: Option<f64>,
    district: Option<String>,
    city: Option<String>,
    condition: Option<String>,
    attributes: Option<String>,
    reason: Option<String>,
    listing_id: Option<String>,
    created_at: DbTime,
}

macro_rules! items {
    ($rest:literal) => {
        concat!(
            r#"SELECT i.id, i."jobId", i."fbItemId", i.raw::text AS raw, i.status, i."categorySlug", i."subcategorySlug", i."listingType",
                 i.title, i.description, i."titleVi", i."descriptionVi", i.price, i.district, i.city, i.condition,
                 i.attributes::text AS attributes, i.reason, i."listingId", i."createdAt"
               FROM "FacebookImportItem" i "#,
            $rest
        )
    };
}

struct Job {
    id: String,
    status: String,
    created_at: DbTime,
    items: Vec<Item>,
}

async fn latest(db: &Db, me: Uuid) -> Result<Option<Job>, DbError> {
    let job: Option<(String, String, DbTime)> = sqlx::query_as(
        r#"SELECT id, status, "createdAt" FROM "FacebookImportJob" WHERE "profileId" = $1
           ORDER BY "createdAt" DESC, id DESC LIMIT 1"#,
    )
    .bind(me)
    .fetch_optional(db)
    .await?;
    let Some((id, status, created_at)) = job else {
        return Ok(None);
    };
    let items = sqlx::query_as(items!(
        r#"WHERE i."jobId" = $1 ORDER BY i."createdAt" ASC, i.id ASC"#
    ))
    .bind(&id)
    .fetch_all(db)
    .await?;
    Ok(Some(Job {
        id,
        status,
        created_at,
        items,
    }))
}

/// An import that found nothing must not hide what the seller already edited from the last one.
async fn drafts(db: &Db, me: Uuid) -> Result<Vec<Item>, DbError> {
    let drafts = sqlx::query_as(items!(
        r#"JOIN "FacebookImportJob" j ON j.id = i."jobId" WHERE i.status = 'draft' AND j."profileId" = $1
           ORDER BY i."createdAt" DESC, i.id DESC"#
    ));
    Ok(drafts.bind(me).fetch_all(db).await?)
}

/// Whether Facebook is connected, and the shop's phone number.
async fn person(db: &Db, me: Uuid) -> Result<(bool, Option<String>), DbError> {
    let connected = match connection_state(db, &me.to_string()).await {
        Ok(state) => state.connected,
        Err(error) => {
            log_failed(&error, "fb-import.state");
            false
        }
    };
    let phone: Option<Option<String>> =
        sqlx::query_scalar(r#"SELECT phone FROM "Seller" WHERE "ownerId" = $1"#)
            .bind(me)
            .fetch_optional(db)
            .await?;
    Ok((connected, phone.flatten().filter(|phone| !phone.is_empty())))
}

async fn read(cx: &Cx, probe: &FacebookProbe, visit: &Visit) -> Result<Response, Refusal> {
    let (db, me) = (&cx.db, visit.me);
    let on = fb_import_on(cx, probe).await;
    // Four questions to the database at once.
    let (job, older, person, verified, found) = tokio::join!(
        latest(db, me),
        drafts(db, me),
        person(db, me),
        visit.caller.verified_phone(),
        listings_from_facebook(db, me),
    );
    let (mut job, older, (connected, phone)) = (job?, older?, person?);
    // A failed lookup costs the folded list, never the drafts.
    let found = found
        .inspect_err(|error| log_failed(error, "fb-import.known"))
        .ok();
    let imported = found.as_deref().unwrap_or_default();
    let known: HashSet<&str> = imported.iter().map(|l| l.fb_item_id.as_str()).collect();
    let already: Vec<Value> = imported
        .iter()
        .filter(|l| l.status != LISTING_REMOVED)
        .map(|l| json!({ "id": l.id, "title": l.title, "titleVi": l.title_vi }))
        .collect();
    let items = job
        .as_mut()
        .map(|job| shown(job, older, &known))
        .unwrap_or_default();
    let job = job.map(|job| {
        json!({ "id": job.id, "status": job.status, "createdAt": job.created_at, "items": items })
    });
    let body = json!({
        "on": on,
        "connected": connected,
        "phone": phone.or(verified.filter(|phone| !phone.is_empty())),
        "already": already.iter().take(ALREADY_SHOWN).collect::<Vec<_>>(),
        "alreadyCount": already.len(),
        "known": found.is_some().then_some(known.len()),
        "job": job,
    });
    Ok(unkept(StatusCode::OK, body))
}

/// The rows of the page: this import's, those read for the first time first, then drafts of older imports, one for each Facebook listing.
fn shown(job: &mut Job, older: Vec<Item>, known: &HashSet<&str>) -> Vec<Value> {
    // ⛔ Never offer what is already here. A published one keeps its row: it says the import had something.
    let open = |i: &Item| {
        !(matches!(i.status.as_str(), "draft" | "raw") && known.contains(i.fb_item_id.as_str()))
    };
    let mut items = std::mem::take(&mut job.items);
    let mut seen: HashSet<String> = items.iter().map(|i| i.fb_item_id.clone()).collect();
    items.retain(open);
    // Stable: `false`, the new ones, first.
    items.sort_by_key(|i| i.created_at < job.created_at);
    let older = older
        .into_iter()
        .filter(|i| i.job_id != job.id && seen.insert(i.fb_item_id.clone()))
        .filter(open);
    items
        .into_iter()
        .chain(older)
        .map(|i| row(i, &job.id))
        .collect()
}

/// One draft as the page reads it. A key whose value JavaScript does not have is left out.
fn row(i: Item, job: &str) -> Value {
    // The columns are jsonb.
    let raw = parse(&i.raw).unwrap_or_default();
    // The words, or Facebook's own while neither language has any.
    let words = |en: Option<String>, vi: &Option<String>, facebook: Option<Value>| match (en, vi) {
        (Some(text), _) => Some(Value::from(text)),
        (None, Some(_)) => Some(Value::Null),
        (None, None) => facebook,
    };
    let title = words(i.title, &i.title_vi, raw.get("title").cloned());
    let about = raw.get("description").filter(|text| !text.is_null());
    let about = about.cloned().unwrap_or_else(|| Value::from(""));
    let description = words(i.description, &i.description_vi, Some(about));
    let price = i.price.map(float15);
    let fb_price = raw.get("priceAmount").and_then(Value::as_str);
    let fb_price = fb_price.filter(|amount| {
        let ours = price.is_some_and(|price| from_text(amount) != price);
        raw.get("currency").and_then(Value::as_str) == Some("VND") && !amount.is_empty() && ours
    });
    let photos = raw.get("photos").and_then(Value::as_array);
    let attributes = i.attributes.as_deref().and_then(|text| parse(text).ok());
    let mut out = Map::new();
    let mut put = |key: &str, value: Value| {
        out.insert(key.to_owned(), value);
    };
    put("id", i.id.into());
    put("status", i.status.into());
    if let Some(title) = title {
        put("title", title);
    }
    if let Some(description) = description {
        put("description", description);
    }
    put("titleVi", i.title_vi.into());
    put("descriptionVi", i.description_vi.into());
    if let Some(title) = raw.get("title") {
        put("fbTitle", title.clone());
    }
    put("fresh", (i.job_id == job).into());
    put("price", price.into());
    put("fbPrice", fb_price.into());
    put("district", i.district.into());
    put("city", i.city.into());
    put("categorySlug", i.category_slug.into());
    put("subcategorySlug", i.subcategory_slug.into());
    put("listingType", i.listing_type.into());
    put("condition", i.condition.into());
    put("attributes", attributes.map(as_javascript).into());
    put("reason", i.reason.into());
    put("listingId", i.listing_id.into());
    let first = photos.and_then(|photos| photos.first()).cloned();
    put("photo", first.into());
    put("photoCount", photos.map_or(0, Vec::len).into());
    Value::Object(out)
}

#[cfg(test)]
#[path = "fb_import_tests.rs"]
mod tests;
