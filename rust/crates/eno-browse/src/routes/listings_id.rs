//! `src/app/api/listings/[id]/route.ts`; unit `area:listings#1`, note `area-listings-1.md`.
//!
//! GET is the page of a listing as data, for the apps, open to all. PATCH and DELETE are its owner's.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderMap, HeaderName, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_base::{
    acting_account::{ACTING_ACCOUNT_HEADER, acting_account_mismatch},
    app_review_gates::Gates,
    phone::normalize_phone,
    provider_licence::{PROVIDER_LICENCE_REFUSAL_EN, PROVIDER_LICENCE_REFUSAL_VI},
    service_deal::api_reviews_payload,
    taxonomy::TEACHER_PROFILE_REFUSAL,
    teachers_constants::TEACHER_LISTING_TYPE,
    thin_import::is_thin_import,
    types::{SerializedListing, SerializedListingCard},
};
use eno_core::{cx::Cx, edition_scope::RequestMemo, phone_unique::phone_taken_by_other};
use eno_db::DbTime;
use eno_guard::{Json, bare_500, error_text, exports};
use eno_imports::goplus_listing::{tenant_note_applies, with_tenant_note};
use eno_listings::{
    apply_by::native_form_client,
    delete_hold_copy::DELETE_HOLD_COPY,
    listings::{DeleteResult, Refusal, UpdateOpts, delete, update},
    price_stat::{PriceBand, PriceBandBasis, PriceBandQuery, get_price_band},
    routes::id_status::{
        Asked, Door, Failure, Owner, job_words, json_body, one_listing, refusal, status_of,
    },
    seller_metrics::{same_seller_listings, top_seller_reviews},
    serialize::{LISTING_COLUMNS, LISTING_FROM, ListingRow, serialize_listing},
};
use eno_teachers::{
    app_profile::{AppTeacherListing, app_teacher_listing, app_teacher_profile},
    page_row::get_teacher_page_row,
};
use eno_trust::{
    licence_check_copy::LISTING_CHANGED_COPY,
    listing_guard_copy::ListingGuardCode,
    teachers_identity_mark::{MarkInput, mark_shown_on_card},
};
use js_compat::value::{to_text, truthy};
use serde::Serialize;
use serde_json::{Map, Value, json};
use sqlx::{FromRow, Postgres, QueryBuilder, Row, postgres::PgRow};
use uuid::Uuid;

const PUBLIC: &str = "public, s-maxage=60, stale-while-revalidate=120";
const SHOWN_REVIEWS: usize = 2;
const SHELF: usize = 10;

pub fn routes() -> Router<Cx> {
    let door = Arc::new(Door::default());
    let (for_patch, for_delete) = (door.clone(), door.clone());
    let get = async move |State(cx): State<Cx>, request: Request| {
        let door = door.clone();
        one_listing(cx, door, request, bare_500, |asked, _| async move {
            show(&asked).await
        })
        .await
    };
    let patch = async move |State(cx): State<Cx>, request: Request| {
        let door = for_patch.clone();
        one_listing(cx, door, request, bare_500, |asked, request| async move {
            edit(&asked, request).await
        })
        .await
    };
    let remove = async move |State(cx): State<Cx>, request: Request| {
        let door = for_delete.clone();
        one_listing(cx, door, request, bare_500, |asked, request| async move {
            remove(&asked, request.headers()).await
        })
        .await
    };
    let route = exports().get(get).patch(patch).delete(remove).done();
    Router::new().route("/api/listings/{id}", route)
}

// ── GET ──

struct Shown {
    listing: ListingRow,
    external_id: Option<String>,
}

impl FromRow<'_, PgRow> for Shown {
    fn from_row(row: &PgRow) -> sqlx::Result<Self> {
        Ok(Self {
            listing: ListingRow::from_row(row)?,
            external_id: row.try_get("externalId")?,
        })
    }
}

/// A listing's answer, or a teacher's: a person has no price band, no reviews and no shelf.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Page<T> {
    listing: T,
    price_band: Option<PriceBand>,
    reviews: Option<Value>,
    same_seller_listings: Vec<SerializedListingCard>,
}

fn not_found() -> Response {
    error_text(StatusCode::NOT_FOUND, "Not found")
}

async fn show(asked: &Asked) -> Result<Response, Failure> {
    let (cx, db) = (&asked.cx, &asked.cx.db);
    let (scope, memo) = (asked.scope()?, RequestMemo::new());
    let mut q = QueryBuilder::<Postgres>::new(format!(
        r#"SELECT {LISTING_COLUMNS}, l."externalId" FROM {LISTING_FROM} WHERE l.id = "#
    ));
    q.push_bind(&asked.id);
    // One id is asked for, so teachers stay in.
    asked.push_scope(&mut q, Some(&memo), true).await?;
    let row: Option<Shown> = q.build_query_as().fetch_optional(db).await?;
    let live = |row: &Shown| row.listing.verified && row.listing.status == "active";
    let Some(Shown {
        listing,
        external_id,
    }) = row.filter(live)
    else {
        return Ok(not_found());
    };
    let now = DbTime::now();
    if listing.listing_type == TEACHER_LISTING_TYPE {
        return teacher(asked, &listing, now).await;
    }

    let gates = cx.config.get("NEXT_PUBLIC_APP_REVIEW_GATES");
    let gates = Gates::parse(gates.unwrap_or_default());
    let band = PriceBandQuery {
        brand_slug: listing.brand_slug.as_deref(),
        model: listing.model.as_deref(),
        category_slug: Some(&listing.category.slug),
        subcategory_slug: listing.subcategory_slug.as_deref(),
        listing_type: Some(&listing.listing_type),
        condition: listing.condition.as_deref(),
        year: listing.year.map(f64::from),
        attributes: None,
    };
    let seller = &listing.seller;
    let known = Some((seller.review_count, seller.rating));
    let linked = listing
        .affiliate_url
        .as_deref()
        .is_some_and(|url| !url.is_empty())
        || is_thin_import(external_id.as_deref(), Some(&listing.description));
    // As on the page: those posted just before this one, but for a listing that leads elsewhere the newest.
    let after = (!linked).then_some(listing.posted_at);
    let (band, reviews, shelf) = tokio::join!(
        get_price_band(db, band),
        top_seller_reviews(db, &gates, &listing.seller_id, SHOWN_REVIEWS, known),
        same_seller_listings(
            db,
            scope,
            Some(&memo),
            now,
            &listing.seller_id,
            &listing.id,
            SHELF,
            after
        ),
    );

    let mut shown = serialize_listing(&listing, now).map_err(Failure::other)?;
    let (id, sub) = (external_id.as_deref(), listing.subcategory_slug.as_deref());
    if tenant_note_applies(id, sub, seller.official_partner) {
        note_for_tenants(&mut shown);
    }
    let reviews = serde_json::to_value(reviews?).map_err(Failure::other)?;
    let page = Page {
        listing: shown,
        // ⛔ A band of similar things is weaker, and the apps would print it as one of the same model.
        price_band: band.filter(|band| band.basis == PriceBandBasis::Model),
        reviews: Some(api_reviews_payload(reviews)),
        same_seller_listings: shelf.map_err(|error| Failure::other(format!("{error:?}")))?,
    };
    Ok(([(header::CACHE_CONTROL, PUBLIC)], Json(page)).into_response())
}

fn note_for_tenants(shown: &mut SerializedListing) {
    shown.description = with_tenant_note(&shown.description, false);
    if let Some(text) = shown
        .description_vi
        .as_mut()
        .filter(|text| !text.is_empty())
    {
        *text = with_tenant_note(text, true);
    }
}

/// ⛔ Never kept in a cache: a profile taken down, or a mark that lapsed, must not live on there.
async fn teacher(asked: &Asked, listing: &ListingRow, now: DbTime) -> Result<Response, Failure> {
    let db = &asked.cx.db;
    let Some(row) = get_teacher_page_row(db, &asked.id).await? else {
        return Ok(not_found());
    };
    let shown = serialize_listing(listing, now).map_err(Failure::other)?;
    let mark = MarkInput {
        profile_id: row.profile_id,
        full_name: Some(row.full_name.clone()),
        identity_mark_on: row.identity_mark_on,
        identity_mark_withdrawn_at: row.identity_mark_withdrawn_at,
    };
    let mark = mark_shown_on_card(db, &mark, row.identity_mark_notice.as_deref(), now);
    let images: Vec<String> = shown.images.iter().map(|i| to_text(Some(i))).collect();
    let profile = app_teacher_profile(&row, &images, shown.video.as_deref(), mark).await;
    let page: Page<AppTeacherListing> = Page {
        listing: app_teacher_listing(&shown, profile),
        price_band: None,
        reviews: None,
        same_seller_listings: Vec::new(),
    };
    let headers = [
        (header::CACHE_CONTROL, "private, no-store"),
        (HeaderName::from_static("x-robots-tag"), "noindex"),
    ];
    Ok((headers, Json(page)).into_response())
}

// ── PATCH ──

async fn edit(asked: &Asked, request: Request) -> Result<Response, Failure> {
    let owner = asked.owner().await?;
    // `Headers.get`: a byte is a character.
    let agent = request.headers().get(header::USER_AGENT);
    let agent: Option<String> =
        agent.map(|v| v.as_bytes().iter().copied().map(char::from).collect());
    let body = match json_body(request).await? {
        Value::Object(body) => body,
        // Nothing the edit reads is in another value.
        _ => Map::new(),
    };
    // ⛔ Before the edit, and it stays when the edit is refused, as in TypeScript.
    if let Some(phone) = body.get("contactPhone")
        && let Some(refused) = set_phone(asked, &owner, phone).await?
    {
        return Ok(refused);
    }
    let opts = UpdateOpts {
        require_apply_by: !native_form_client(agent.as_deref()),
        ..UpdateOpts::default()
    };
    Ok(match update(&asked.cx, &asked.id, &body, opts).await? {
        Ok(saved) if saved.held => Json(json!({ "ok": true, "held": true })).into_response(),
        Ok(saved) if saved.unpublished => {
            Json(json!({ "ok": true, "unpublished": true })).into_response()
        }
        Ok(_) => Json(json!({ "ok": true })).into_response(),
        Err(refused) => edit_refusal(&refused),
    })
}

/// The number of the shop, as the form for a new listing sets it. `Some`: another account has it.
async fn set_phone(
    asked: &Asked,
    owner: &Owner,
    phone: &Value,
) -> Result<Option<Response>, Failure> {
    let db = &asked.cx.db;
    if !truthy(Some(phone)) {
        return Ok(None);
    }
    let phone = normalize_phone(&to_text(Some(phone)));
    if phone.bytes().filter(u8::is_ascii_digit).count() < 9 {
        return Ok(None);
    }
    let stored: Option<Option<String>> =
        sqlx::query_scalar(r#"SELECT phone FROM "Seller" WHERE id = $1"#)
            .bind(&owner.seller_id)
            .fetch_optional(db)
            .await?;
    if stored.is_none_or(|stored| stored.as_deref() == Some(&*phone)) {
        return Ok(None);
    }
    if phone_taken_by_other(db, &phone, Some(owner.profile_id)).await? {
        return Ok(Some(error_text(StatusCode::CONFLICT, "phone_taken")));
    }
    sqlx::query(r#"UPDATE "Seller" SET phone = $1 WHERE id = $2"#)
        .bind(&phone)
        .bind(&owner.seller_id)
        .execute(db.one_write())
        .await?;
    Ok(None)
}

fn edit_refusal(refused: &Refusal) -> Response {
    let message = match refused.error {
        "teacher_profile_instead" => Some(json!(*TEACHER_PROFILE_REFUSAL)),
        "provider_licence_required" | "provider_licence_invalid" => {
            Some(json!({ "en": PROVIDER_LICENCE_REFUSAL_EN, "vi": PROVIDER_LICENCE_REFUSAL_VI }))
        }
        "listing_changed" => Some(json!(LISTING_CHANGED_COPY)),
        code => match ListingGuardCode::parse(code) {
            Some(code) => Some(json!(code.refusal())),
            None => job_words(code),
        },
    };
    refusal(refused, message)
}

// ── DELETE ──

async fn remove(asked: &Asked, headers: &HeaderMap) -> Result<Response, Failure> {
    // ⛔ First: the page waits before it sends this, and may belong to somebody else by then.
    if headers.contains_key(ACTING_ACCOUNT_HEADER) {
        let caller = asked.caller()?.profile_id().await;
        let caller = caller.and_then(|id| Uuid::parse_str(id).ok());
        if acting_account_mismatch(headers, caller) {
            return Ok(error_text(StatusCode::CONFLICT, "account_changed"));
        }
    }
    asked.owner().await?;
    Ok(removal(delete(&asked.cx, &asked.id).await?))
}

fn removal(done: DeleteResult) -> Response {
    match done {
        // While the account or the listing is under investigation it is hidden, and the apps say why in these words.
        DeleteResult::Hidden(reason) => Json(json!({
            "ok": true, "deleted": false, "hidden": true, "reason": reason, "message": DELETE_HOLD_COPY.get(reason),
        }))
        .into_response(),
        DeleteResult::Refused(refused) => error_text(status_of(refused.code), refused.error),
        // Gone already counts as done.
        DeleteResult::Deleted | DeleteResult::NotFound => Json(json!({ "ok": true })).into_response(),
    }
}

#[cfg(test)]
#[path = "listings_id_tests.rs"]
mod tests;
