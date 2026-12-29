//! `src/app/api/v1/listings/route.ts`; unit `area:v1#1`, note `area-v1-1.md`.
//!
//! The listings of the shop behind the API key, and posting one. What a post must be and what happens after it is decided in
//! `eno_listings::listings`, for the site and the partners alike; here is only how a partner asks and is answered.
#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use axum::{
    Extension, Router,
    extract::{Path, RawQuery, Request, State, rejection::PathRejection},
    http::{HeaderMap, StatusCode},
    response::Response,
};
use eno_base::{
    edition::EditionConfig,
    feed_text::cut_text,
    listing_removed::LISTING_REMOVED,
    pagination::{Page, build_page, parse_page},
    phone::contains_phone_number,
    publish_guard::{PublishBlockCode, PublishBlocked},
    taxonomy::{pays_salary, resolve_listing_type},
};
use eno_core::{
    catalogue_seller::DeskScope,
    cx::{Cx, Error},
    edition_scope::EditionScope,
};
use eno_db::{Db, DbTime, RateLimit, sqlx};
use eno_guard::{ClientIp, exports, read_json_within};
use eno_listings::{
    bulk::{BulkOutcome, BulkRow, BulkSeller, bulk_import_core},
    listings::{
        CreateCategory, CreateError, CreateInput, CreateSeller, Created, DeleteResult, Refusal,
        Saved, UpdateOpts, confirm, create, delete, set_status, update,
    },
    serialize::{LISTING_FROM, ListingRow, RAIL_COLUMNS, serialize_listing},
    sync::{SyncMode, SyncOutcome, SyncRow, sync_listings_core},
};
use eno_oauth::{
    auth::resolve_api_key,
    idempotency::{Outcome, with_idempotency},
    publish_blocked_message::publish_blocked_api_message,
    respond::{PartnerApi, PartnerReply, or_500},
};
use eno_send::webhooks::{ListingEvent, dispatch_listing_events_batch};
use eno_trust::{compliance_publish_block_response::publish_blocked_v1, enforcement::posting_gate};
use js_compat::{
    text::{trim, utf16_len},
    url::Query,
    value::{to_number, to_text, truthy},
};
use serde_json::{Map, Value, json};
use sqlx::{Postgres, QueryBuilder};
use uuid::Uuid;

use super::v1_shop::{BODY_CAP, no_json};

/// UTF-16 units.
const TITLE_MAX: f64 = 140.0;
const TITLE_MIN: usize = 3;
const PRICE_MAX: f64 = 1e12;
/// The webhooks of 200 new listings, each delivery with a limit of its own.
const EVENTS_LIMIT: Duration = Duration::from_secs(600);

pub(super) type Refusable<T> = Result<Result<T, Refusal>, Error>;

/// How a listing leaves the site, or comes back to it. `key`: the id of the API key that asks.
pub(super) trait Takedown: Clone + Send + Sync + 'static {
    fn set_status(
        &self,
        cx: &Cx,
        key: &str,
        id: &str,
        status: &str,
    ) -> impl Future<Output = Refusable<String>> + Send;
    fn delete(
        &self,
        cx: &Cx,
        key: &str,
        id: &str,
    ) -> impl Future<Output = Result<DeleteResult, Error>> + Send;
}

/// What the routes of listings leave to the site's own functions; the tests stand in for them.
pub(super) trait Cores: Takedown {
    fn create(
        &self,
        cx: &Cx,
        input: CreateInput,
    ) -> impl Future<Output = Result<Created, CreateError>> + Send;
    fn update(
        &self,
        cx: &Cx,
        id: &str,
        body: &Map<String, Value>,
    ) -> impl Future<Output = Refusable<Saved>> + Send;
    /// Whether it moved up in the feed.
    fn confirm(
        &self,
        cx: &Cx,
        id: &str,
        person: Uuid,
    ) -> impl Future<Output = Refusable<bool>> + Send;
    fn import(
        &self,
        cx: &Cx,
        shop: &BulkSeller,
        rows: &[BulkRow],
    ) -> impl Future<Output = Result<BulkOutcome, Error>> + Send;
    fn sync(
        &self,
        cx: &Cx,
        shop: &BulkSeller,
        rows: &[SyncRow],
        mode: SyncMode,
    ) -> impl Future<Output = Result<SyncOutcome, Error>> + Send;
    /// Tells the partner's webhooks of these new listings, after the answer.
    fn announce(&self, cx: &Cx, shop: String, created: Vec<String>);
}

#[derive(Clone, Copy)]
pub(super) struct Live;

impl Takedown for Live {
    async fn set_status(&self, cx: &Cx, _: &str, id: &str, status: &str) -> Refusable<String> {
        set_status(cx, id, status, None, None).await
    }

    async fn delete(&self, cx: &Cx, _: &str, id: &str) -> Result<DeleteResult, Error> {
        delete(cx, id).await
    }
}

impl Cores for Live {
    async fn create(&self, cx: &Cx, input: CreateInput) -> Result<Created, CreateError> {
        create(cx, input).await
    }

    async fn update(&self, cx: &Cx, id: &str, body: &Map<String, Value>) -> Refusable<Saved> {
        let options = UpdateOpts {
            photo_refusal: true,
            require_apply_by: false,
        };
        update(cx, id, body, options).await
    }

    async fn confirm(&self, cx: &Cx, id: &str, person: Uuid) -> Refusable<bool> {
        confirm(cx, id, person).await
    }

    async fn import(
        &self,
        cx: &Cx,
        shop: &BulkSeller,
        rows: &[BulkRow],
    ) -> Result<BulkOutcome, Error> {
        bulk_import_core(cx, shop, rows, None).await
    }

    async fn sync(
        &self,
        cx: &Cx,
        shop: &BulkSeller,
        rows: &[SyncRow],
        mode: SyncMode,
    ) -> Result<SyncOutcome, Error> {
        sync_listings_core(cx, shop, rows, mode).await
    }

    fn announce(&self, cx: &Cx, shop: String, created: Vec<String>) {
        let own = cx.clone();
        cx.db
            .spawn_tracked("v1.listings.bulk", EVENTS_LIMIT, async move {
                let event = ListingEvent::Created;
                dispatch_listing_events_batch(&own, &event, &created, &shop).await;
            });
    }
}

/// The address for its reads alone, while Next has the rest.
pub fn reads() -> Router<Cx> {
    Router::new().route("/api/v1/listings", exports().get(list).done())
}

pub fn routes() -> Router<Cx> {
    group(Live)
}

pub(super) fn group(cores: impl Cores) -> Router<Cx> {
    let post = async move |cx: State<Cx>, api: PartnerApi, ip: Extension<ClientIp>, r: Request| {
        post(cx, api, ip, r, cores).await
    };
    Router::new().route("/api/v1/listings", exports().get(list).post(post).done())
}

/// Newest first, whatever their status; never one that was removed.
async fn list(
    PartnerApi { grants, reply }: PartnerApi,
    Extension(ip): Extension<ClientIp>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Response {
    let asked = resolve_api_key(&grants, &headers, &ip, Some("listings:read"), None).await;
    let (auth, rate) = match asked {
        Ok(caller) => caller,
        Err(refusal) => return reply.refused(&refusal),
    };
    let page = parse_page(&Query::parse(query.as_deref().unwrap_or_default()));
    let answer = listings(&grants.db, &auth.seller_id, &page).await;
    let answer = answer.map(|(listings, next)| {
        let answer = json!({ "listings": listings, "next_cursor": next });
        reply.ok(&answer, Some(&rate), StatusCode::OK)
    });
    or_500(answer, "v1.listings.get")
}

async fn listings(db: &Db, shop: &str, page: &Page) -> Result<(Vec<Value>, Option<String>), Error> {
    let mut q = select(r#"l."sellerId" = "#);
    q.push_bind(shop);
    q.push(" AND l.status <> ").push_bind(LISTING_REMOVED);
    if let Some(cursor) = &page.cursor {
        q.push(r#" AND (l."createdAt", l.id) <= (SELECT c."createdAt", c.id FROM "Listing" c WHERE c.id = "#);
        q.push_bind(cursor).push(")");
    }
    q.push(r#" ORDER BY l."createdAt" DESC, l.id DESC LIMIT "#);
    q.push_bind(page.take());
    if page.cursor.is_some() {
        // As Prisma pages: the first row is taken for the cursor's own.
        q.push(" OFFSET 1");
    }
    let rows: Vec<ListingRow> = q.build_query_as().fetch_all(db).await.map_err(db_error)?;
    let (rows, next) = build_page(rows, page.limit, |row| &row.id);
    let shown = rows.iter().map(shown).collect::<Result<_, _>>()?;
    Ok((shown, next))
}

/// Whole listings; `wanted` begins the condition.
/// Without the photo of the shop's owner, which TypeScript does not load here.
pub(super) fn select(wanted: &'static str) -> QueryBuilder<Postgres> {
    QueryBuilder::new(format!(
        "SELECT {RAIL_COLUMNS} FROM {LISTING_FROM} WHERE {wanted}"
    ))
}

pub(super) fn shown(row: &ListingRow) -> Result<Value, Error> {
    let listing = serialize_listing(row, DbTime::now());
    let listing = listing.map_err(|error| Error::Other(error.to_string()))?;
    Ok(serde_json::to_value(listing)?)
}

pub(super) fn db_error(error: sqlx::Error) -> Error {
    Error::Db(error.into())
}

async fn post(
    State(cx): State<Cx>,
    PartnerApi { grants, reply }: PartnerApi,
    Extension(ip): Extension<ClientIp>,
    request: Request,
    cores: impl Cores,
) -> Response {
    let headers = request.headers().clone();
    let asked = resolve_api_key(&grants, &headers, &ip, Some("listings:write"), None).await;
    let (auth, rate) = match asked {
        Ok(caller) => caller,
        Err(refusal) => return reply.refused(&refusal),
    };
    let work = publish(cx, cores, auth.seller_id, ip.0.to_string(), request);
    let answer = with_idempotency(&grants.db, &headers, &auth.key_id, &rate, work).await;
    or_500(answer, "v1.listings.post")
}

async fn publish(
    cx: Cx,
    cores: impl Cores,
    shop: String,
    client_ip: String,
    request: Request,
) -> Result<Outcome, Error> {
    let headers = request.headers().clone();
    let Some(body) = body_of(request).await else {
        return Ok(broken_body());
    };
    let slug = text_of(&body, "categorySlug");
    let slug = trim(&slug);
    let title = cut_text(trim(&text_of(&body, "title")), TITLE_MAX);
    let kind = resolve_listing_type(slug, body.get("listingType").unwrap_or(&Value::Null));
    // The price of a job comes from its salary, whatever was sent.
    let price = if pays_salary(Some(kind.as_str())) {
        0.0
    } else {
        to_number(body.get("price"))
    };
    // Not a number is in no range.
    let priced = (0.0..=PRICE_MAX).contains(&price);
    if slug.is_empty() || utf16_len(&title) < TITLE_MIN || !priced {
        let message = "categorySlug, a title (≥3 chars) and a valid price are required.";
        return Ok(refused(422, "invalid_input", message));
    }
    if contains_phone_number(&title) || contains_phone_number(&text_of(&body, "description")) {
        let message = "Phone numbers are not allowed in the title or description.";
        return Ok(refused(422, "no_phone_in_listing", message));
    }
    let Some(category) = category(&cx.db, slug).await? else {
        let message = format!("Unknown category \"{slug}\".");
        return Ok(refused(422, "unknown_category", &message));
    };
    let Some(seller) = seller(&cx.db, &shop).await? else {
        return Ok(no_shop());
    };
    if let Some(shut) = shut(&cx, &seller).await? {
        return Ok(shut);
    }
    let input = CreateInput {
        seller,
        // A key is a credential. A shop without an owner is an import of the platform.
        guest_create: false,
        category,
        title,
        price,
        body: match body {
            Value::Object(body) => body,
            _ => Map::new(),
        },
        headers,
        client_ip,
        imported: None,
        require_apply_by: false,
    };
    match cores.create(&cx, input).await {
        Ok(created) => {
            let mut listing = json!({ "id": created.id, "verified": created.verified });
            if created.held {
                listing["held"] = true.into();
            }
            Ok(Outcome {
                status: 201,
                body: json!({ "listing": listing }),
            })
        }
        Err(CreateError::Blocked(blocked)) => not_published(&blocked),
        Err(CreateError::Failed(error)) => Err(error),
    }
}

fn not_published(blocked: &PublishBlocked) -> Result<Outcome, Error> {
    use PublishBlockCode as Code;
    let PublishBlocked { code, detail } = blocked;
    if let Some(identity) = code.identity() {
        return Ok(Outcome {
            status: 403,
            body: serde_json::to_value(publish_blocked_v1(identity))?,
        });
    }
    let status = match code {
        Code::AccountRestricted | Code::ReleasedChargeListingCap => 403,
        Code::DuplicateListing => 409,
        _ => 422,
    };
    let message = publish_blocked_api_message(*code, detail.as_deref());
    let body = with_detail(code.as_str(), &message, detail.as_deref());
    Ok(Outcome { status, body })
}

/// An error, with where in the listing it lies if that is known.
pub(super) fn with_detail(code: &str, message: &str, detail: Option<&str>) -> Value {
    let mut error = json!({ "code": code, "message": message });
    if let Some(detail) = detail.filter(|detail| !detail.is_empty()) {
        error["detail"] = detail.into();
    }
    json!({ "error": error })
}

// ── What the routes of listings share ──

/// None for what is no JSON, and for `null`, on which TypeScript fails with a 500.
pub(super) async fn body_of(request: Request) -> Option<Value> {
    let body = read_json_within(request, BODY_CAP).await.ok()?;
    (!body.is_null()).then_some(body)
}

/// `String(body.name || '')`
pub(super) fn text_of(body: &Value, name: &str) -> String {
    let value = body.get(name);
    if truthy(value) {
        to_text(value)
    } else {
        String::new()
    }
}

/// None for an address that names no listing: Postgres holds no NUL.
pub(super) fn listing_id(id: Result<Path<String>, PathRejection>) -> Option<String> {
    id.ok().map(|Path(id)| id).filter(|id| !id.contains('\0'))
}

pub(super) fn no_listing(reply: &PartnerReply, rate: &RateLimit) -> Response {
    let status = StatusCode::NOT_FOUND;
    reply.error(status, "not_found", "Listing not found.", Some(rate))
}

pub(super) fn bad_json(reply: &PartnerReply, rate: &RateLimit) -> Response {
    no_json(reply, rate)
}

pub(super) fn refused(status: u16, code: &str, message: &str) -> Outcome {
    let body = with_detail(code, message, None);
    Outcome { status, body }
}

pub(super) fn broken_body() -> Outcome {
    refused(400, "bad_request", "Invalid JSON body.")
}

pub(super) fn no_shop() -> Outcome {
    refused(404, "not_found", "Shop not found.")
}

async fn category(db: &Db, slug: &str) -> Result<Option<CreateCategory>, Error> {
    if slug.contains('\0') {
        return Ok(None);
    }
    let row: Option<(String, String, String, String)> =
        sqlx::query_as(r#"SELECT id, slug, name, "nameVi" FROM "Category" WHERE slug = $1"#)
            .bind(slug)
            .fetch_optional(db)
            .await
            .map_err(db_error)?;
    Ok(row.map(|(id, slug, name, name_vi)| CreateCategory {
        id,
        slug,
        name,
        name_vi,
    }))
}

pub(super) async fn seller(db: &Db, id: &str) -> Result<Option<CreateSeller>, Error> {
    type Row = (String, Option<Uuid>, String, i32, Option<String>);
    let row: Option<Row> = sqlx::query_as(
        r#"SELECT id, "ownerId", "trustTier", "trustScore", phone FROM "Seller" WHERE id = $1"#,
    )
    .bind(id)
    .fetch_optional(db)
    .await
    .map_err(db_error)?;
    let seller = |(id, owner_id, trust_tier, trust_score, phone)| CreateSeller {
        id,
        owner_id,
        trust_tier,
        trust_score,
        phone,
    };
    Ok(row.map(seller))
}

/// ⛔ Every way to post asks this: a shop that is held must not bring its listings back through the API. `trustTier`, at which the cores
/// look, is another matter.
pub(super) async fn shut(cx: &Cx, seller: &CreateSeller) -> Result<Option<Outcome>, Error> {
    let Some(owner) = seller.owner_id else {
        return Ok(None);
    };
    let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned));
    let edition = edition.map_err(Error::Other)?;
    let desks = DeskScope::new(EditionScope::new(cx.db.clone(), &edition));
    let gate = posting_gate(&cx.db, &desks, owner, &seller.id).await?;
    Ok(gate.map(|gate| {
        let message = "Posting is blocked for this account right now.";
        refused(403, gate.error, message)
    }))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
#[path = "v1_listings_tests.rs"]
mod tests;
