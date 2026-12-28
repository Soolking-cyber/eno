//! `src/app/api/admin/listings/route.ts`; unit `area:admin-listings#1`, note `area-admin-listings-1.md`.
//!
//! The admin's listings table: `GET` browses, `POST` runs one action over up to 500 ids. Admins only, by the cookies, asked before the
//! query or the body is read. The answers are those of TypeScript's `route()`.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    collections::{HashMap, HashSet},
    net::IpAddr,
    sync::{Arc, OnceLock},
    time::Duration,
};

use axum::{
    Router,
    extract::{Request, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_base::{
    edition::EditionConfig,
    fold::fold,
    listing_removed::LISTING_REMOVED,
    provider_licence::{
        ProviderLicence, is_enterprise_code_form, provider_licence_from_input, provider_licence_of,
    },
    review_seat_accounts::is_review_seat_email,
    taxonomy::{
        LICENCE_CHECK_SUBCATEGORIES, VISA_CATEGORY_SLUG, attribute_bag, is_licence_check_slot,
    },
    trade_loop::REACTIVATION_SALE_RESET,
    trust_math::removal_closed_by,
};
use eno_core::{
    cx::{Cx, Error},
    edition_scope::EditionScope,
    review_seat_listings::review_seat_listing_ids,
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::{DbError, DbTime, TxOptions};
use eno_guard::{ApiError, ClientIp, Json, exports, read_json_within};
use eno_listings::serialize::{CARD_COLUMNS, CardRow, LISTING_FROM};
use eno_session::admin::Caller;
use eno_trust::{
    compliance_audit::{ActorType, AuditInput, SubjectType},
    dispute::Notice,
    licence_check::LicenceError,
    licence_stamp::{LicenceRow, LicenceState},
    listing_photo_hold::PHOTO_HELD_NOTE,
    listing_tombstone::{RemovalActor, RemovalReason, TombstoneOptions},
    publish_listings::{PublishCounts, PublishMode},
};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{FromRow, Postgres, QueryBuilder, Row, postgres::PgRow};
use uuid::Uuid;

#[cfg(test)]
use tests::neighbours::*;
// The other units' functions, in one place: the tests put stand-ins for some of them in their place.
#[cfg(not(test))]
use {
    eno_base::{
        compliance_legal_basis::LegalBasisKey, provider_licence::provider_licence_problems,
    },
    eno_core::{brand::bump_brand_count, listing_surfaces::refresh_listing_surfaces},
    eno_listings::{sale_withdraw::withdraw_sale_questions, serialize::serialize_listing_card},
    eno_trust::{
        compliance_audit::append_audit,
        compliance_seller_publish_gate::{partition_by_identity_gate, settle_holds},
        dispute::notify,
        licence_check::licence_blocked_ids,
        licence_stamp::{
            licence_stamp_for, licence_state_of, push_licence_cleared, push_licence_whitelist,
        },
        licence_whitelist::is_licence_whitelisted,
        listing_tombstone::tombstone_listings_tx,
        publish_listings::publish_listings,
    },
};

/// TypeScript has no limit of its own; Next cuts a longer body off, which then is no JSON either.
const MAX_BODY: usize = 10 * 1024 * 1024;
const MAX_IDS: usize = 500;
/// `timeout: 60_000` of the two long transactions.
const LONG_TX: Duration = Duration::from_secs(60);
/// `LICENCE_HELD_NOTE` and `LICENCE_STAMP_PREFIX` of `licence-stamp.ts`, which its Rust file does not say yet.
const LICENCE_HELD_NOTE: &str = "licence:held";
const LICENCE_STAMP_PREFIX: &str = "licence:v1:";
/// `LICENCE_STAMP_CLEARED` without the note.
const STAMP_CLEARED: &str =
    r#""verificationMethod" = NULL, "verifiedAt" = NULL, "verifiedBy" = NULL"#;

pub fn routes() -> Router<Cx> {
    let shared = Arc::new(Shared::default());
    let of_get = shared.clone();
    let get = async move |State(cx): State<Cx>, request: Request| {
        admin_route(cx, &of_get, request, Method::Get).await
    };
    let post = async move |State(cx): State<Cx>, request: Request| {
        admin_route(cx, &shared, request, Method::Post).await
    };
    Router::new().route("/api/admin/listings", exports().get(get).post(post).done())
}

#[derive(Default)]
struct Shared {
    auth: OnceLock<Result<Option<SupabaseHttp>, String>>,
    scope: OnceLock<Result<EditionScope, String>>,
}

#[derive(Clone, Copy)]
enum Method {
    Get,
    Post,
}

async fn admin_route(cx: Cx, shared: &Shared, request: Request, method: Method) -> Response {
    let Ok(Some(http)) = shared.auth.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
        tracing::error!(op = "route.unhandled", "no sign-in with these settings");
        return ApiError::internal().into_response();
    };
    let visitor = request.extensions().get::<ClientIp>();
    let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
    let caller = Caller::new(&cx, http, request.headers(), visitor);
    let answer = match caller.admin().await {
        None => ApiError::not_admin().into_response(),
        Some(admin) => match edition_scope(&cx, shared) {
            Err(error) => error.into_response(),
            Ok(scope) => match method {
                Method::Get => {
                    let query = request.uri().query().unwrap_or("").to_owned();
                    answered(list(&cx, &scope, &query).await)
                }
                Method::Post => match read_json_within(request, MAX_BODY).await {
                    Err(_) => ApiError::bad_request().into_response(),
                    Ok(body) => {
                        // A visitor who leaves has still asked for the action.
                        let (db, cx) = (cx.db.clone(), cx.clone());
                        answered(
                            db.run_to_end(async move { act(&cx, &scope, &admin, &body).await })
                                .await,
                        )
                    }
                },
            },
        },
    };
    let mut answer = answer;
    for cookie in caller.take_set_cookies() {
        answer.headers_mut().append(header::SET_COOKIE, cookie);
    }
    answer
}

fn edition_scope(cx: &Cx, shared: &Shared) -> Result<EditionScope, ApiError> {
    let scope = shared.scope.get_or_init(|| {
        let config = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned))?;
        Ok(EditionScope::new(cx.db.clone(), &config))
    });
    scope.clone().map_err(|error| {
        tracing::error!(%error, op = "route.unhandled", "no edition");
        ApiError::internal()
    })
}

fn answered(answer: Result<Response, Error>) -> Response {
    answer.unwrap_or_else(|error| {
        tracing::error!(%error, op = "route.unhandled", "a request failed");
        ApiError::internal().into_response()
    })
}

fn refuse(status: StatusCode, body: Value) -> Response {
    (status, Json(body)).into_response()
}

async fn desk_sellers(scope: &EditionScope) -> Result<Vec<String>, Error> {
    scope
        .desk_seller_ids()
        .await
        .map_err(|error| Error::Other(format!("desk sellers: {error:?}")))
}

// ---------------------------------------------------------------- GET

struct AdminRow {
    card: CardRow,
    status: String,
    featured: bool,
    verification_method: Option<String>,
    seller_name: String,
    owner_email: Option<String>,
}

impl FromRow<'_, PgRow> for AdminRow {
    fn from_row(row: &PgRow) -> sqlx::Result<Self> {
        Ok(Self {
            card: CardRow::from_row(row)?,
            status: row.try_get("status")?,
            featured: row.try_get("featured")?,
            verification_method: row.try_get("verificationMethod")?,
            seller_name: row.try_get("seller_name")?,
            owner_email: row.try_get("owner_email")?,
        })
    }
}

struct Filters {
    q: Option<String>,
    status: Option<String>,
    verified: Option<bool>,
    limit: f64,
    offset: f64,
    before: Option<(DbTime, String)>,
}

/// The query as the route reads it: the first value of each name.
fn filters(query: &str) -> Filters {
    let mut first: HashMap<String, String> = HashMap::new();
    for (name, value) in js_compat::url::parse_query(query) {
        first.entry(name).or_insert(value);
    }
    let number = |name: &str, default: f64| {
        let n = first
            .get(name)
            .map_or(0.0, |v| js_compat::number::from_text(v));
        if n == 0.0 || n.is_nan() { default } else { n }
    };
    Filters {
        q: first
            .get("q")
            .map(|q| js_compat::text::trim(q))
            .filter(|q| !q.is_empty())
            .map(fold),
        status: first
            .get("status")
            .filter(|s| !s.is_empty() && *s != "all")
            .cloned(),
        verified: match first.get("verified").map(String::as_str) {
            Some("true") => Some(true),
            Some("false") => Some(false),
            _ => None,
        },
        limit: number("limit", 50.0).clamp(1.0, 100.0),
        offset: number("offset", 0.0).max(0.0),
        before: first.get("before").and_then(|b| keyset(b)),
    }
}

/// `<createdAt as toISOString writes it>~<id>`; anything else counts as absent (note, answered).
fn keyset(before: &str) -> Option<(DbTime, String)> {
    let (at, id) = before.split_once('~')?;
    if at.is_empty() || id.is_empty() || id.contains(['\n', '\r', '\u{2028}', '\u{2029}']) {
        return None;
    }
    let ms = js_compat::date::parse(at).ok()?;
    if js_compat::date::to_iso_string(ms)? != at {
        return None;
    }
    // Exact: a date that was written by toISOString has no more than 9e15 milliseconds.
    Some((DbTime::from_millis(ms as i64)?, id.to_owned()))
}

fn push_filters(q: &mut QueryBuilder<Postgres>, f: &Filters) {
    q.push(" WHERE TRUE");
    if let Some(folded) = &f.q {
        q.push(r#" AND l."searchText" LIKE "#)
            .push_bind(format!("%{folded}%"));
    }
    if let Some(status) = &f.status {
        q.push(" AND l.status = ").push_bind(status.clone());
    }
    if let Some(verified) = f.verified {
        q.push(" AND l.verified = ").push_bind(verified);
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LicenceFacts {
    state: LicenceState,
    legal_name: String,
    licence_no: String,
    enterprise_code: bool,
}

/// Prisma drops the fraction of a `take` or a `skip` (measured), and refuses what is no finite number of rows.
fn whole(n: f64) -> Result<i64, Error> {
    if (0.0..9.2e18).contains(&n) {
        Ok(n.trunc() as i64)
    } else {
        Err(Error::Other("limit or offset is out of range".to_owned()))
    }
}

async fn list(cx: &Cx, scope: &EditionScope, query: &str) -> Result<Response, Error> {
    let f = filters(query);
    let (limit, offset) = (whole(f.limit)?, whole(f.offset)?);
    let mut rows = QueryBuilder::<Postgres>::new(format!(
        r#"SELECT {CARD_COLUMNS}, l.status, l.featured, l."verificationMethod", s.name AS seller_name, p.email AS owner_email FROM {LISTING_FROM}"#
    ));
    push_filters(&mut rows, &f);
    if let Some((at, id)) = &f.before {
        rows.push(r#" AND (l."createdAt" < "#)
            .push_bind(*at)
            .push(r#" OR (l."createdAt" = "#)
            .push_bind(*at)
            .push(" AND l.id < ")
            .push_bind(id.clone())
            .push("))");
    }
    rows.push(r#" ORDER BY l."createdAt" DESC, l.id DESC LIMIT "#)
        .push_bind(limit)
        .push(" OFFSET ")
        .push_bind(offset);
    let mut count = QueryBuilder::<Postgres>::new(r#"SELECT count(*) FROM "Listing" l"#);
    push_filters(&mut count, &f);
    let (rows, total) = tokio::join!(
        rows.build_query_as::<AdminRow>().fetch_all(&cx.db),
        count.build_query_scalar::<i64>().fetch_one(&cx.db),
    );
    let (rows, total) = (rows.map_err(DbError::from)?, total.map_err(DbError::from)?);

    let aisle = |r: &AdminRow| {
        is_licence_check_slot(&r.card.category.slug, r.card.subcategory_slug.as_deref())
    };
    let desk = if rows.iter().any(aisle) {
        desk_sellers(scope).await?
    } else {
        Vec::new()
    };
    let now = DbTime::now();
    let listings = rows
        .iter()
        .map(|r| listed(r, &desk, now))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Json(json!({ "listings": listings, "total": total })).into_response())
}

fn listed(r: &AdminRow, desk: &[String], now: DbTime) -> Result<Value, Error> {
    let card = serialize_listing_card(&r.card, now).map_err(|e| Error::Other(e.to_string()))?;
    let card = serde_json::to_value(&card)?;
    let title = match card.get("titleVi") {
        Some(Value::String(vi)) if !vi.is_empty() => card["titleVi"].clone(),
        _ => card["title"].clone(),
    };
    let mut row = json!({
        "id": r.card.id,
        "title": title,
        "price": card["price"],
        "currency": card["currency"],
        "image": card["images"].get(0).cloned().unwrap_or(Value::Null),
        "status": r.status,
        "verified": r.card.verified,
        "featured": r.featured,
        "sellerName": r.seller_name,
        "category": card["category"]["name"],
        "subcategory": r.card.subcategory_slug,
        "createdAt": js_compat::date::to_iso_string(r.card.created_at.millis() as f64),
    });
    if is_review_seat_email(r.owner_email.as_deref()) {
        row["reviewSeat"] = Value::Bool(true);
    }
    let state = licence_state_of(
        &LicenceRow {
            category_slug: &r.card.category.slug,
            subcategory_slug: r.card.subcategory_slug.as_deref(),
            seller_id: &r.card.seller_id,
            attributes: r.card.attributes.as_deref(),
            verification_method: r.verification_method.as_deref(),
        },
        r.card.verified,
        desk.contains(&r.card.seller_id),
        now.millis() as f64,
    );
    if !matches!(state, LicenceState::NotAisle | LicenceState::Exempt) {
        let v = r
            .card
            .attributes
            .as_ref()
            .and_then(|a| attribute_bag(&Value::String(a.clone())))
            .and_then(|bag| provider_licence_from_input(&Value::Object(bag.into_iter().collect())))
            .unwrap_or(ProviderLicence {
                legal_name: String::new(),
                licence_no: String::new(),
            });
        row["licence"] = serde_json::to_value(LicenceFacts {
            state,
            enterprise_code: is_enterprise_code_form(&Value::String(v.licence_no.clone())),
            legal_name: v.legal_name,
            licence_no: v.licence_no,
        })?;
    }
    Ok(row)
}

// ---------------------------------------------------------------- POST

/// The success body. A count of nothing is left out, so the body is the same as before each gate existed.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Outcome {
    ok: bool,
    affected: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    approved: Option<u64>,
    #[serde(skip_serializing_if = "is_zero")]
    held: u64,
    #[serde(skip_serializing_if = "is_zero")]
    already_held: u64,
    #[serde(skip_serializing_if = "is_zero")]
    still_held: u64,
    #[serde(skip_serializing_if = "is_zero")]
    not_live: u64,
    #[serde(skip_serializing_if = "is_zero")]
    stale: u64,
    #[serde(skip_serializing_if = "is_zero")]
    invalid: u64,
    #[serde(skip_serializing_if = "is_zero")]
    licence_check: u64,
    #[serde(skip_serializing_if = "is_zero")]
    photo_check: u64,
    #[serde(skip_serializing_if = "is_zero")]
    resolved: u64,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// The part of `POST` behind the gate, for a body that is JSON.
async fn act(cx: &Cx, scope: &EditionScope, admin: &str, body: &Value) -> Result<Response, Error> {
    if body.is_null() {
        // `body.ids` of null throws.
        return Err(Error::Other("the body is null".to_owned()));
    }
    let ids: Vec<String> = body
        .get("ids")
        .and_then(Value::as_array)
        .map(|ids| {
            ids.iter()
                .filter_map(Value::as_str)
                .take(MAX_IDS)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    if ids.is_empty() {
        return Ok(refuse(
            StatusCode::BAD_REQUEST,
            json!({ "error": "no_ids" }),
        ));
    }
    let action = body.get("action").and_then(Value::as_str).unwrap_or("");
    if matches!(action, "activate" | "verify" | "licence-approve") {
        let seat = review_seat_listing_ids(&cx.db, &ids).await?;
        if !seat.is_empty() {
            return Ok(refuse(
                StatusCode::CONFLICT,
                json!({ "error": "review_seat_listing", "ids": seat }),
            ));
        }
    }
    let mut out = Outcome {
        ok: true,
        ..Outcome::default()
    };
    match action {
        "delete" => delete(cx, admin, &ids, &mut out).await?,
        "hide" => out.affected = hide(cx, &ids).await?,
        "activate" => activate(cx, scope, &ids, &mut out).await?,
        "feature" => out.affected = set_columns(cx, &ids, "featured = TRUE").await?,
        "unfeature" => out.affected = set_columns(cx, &ids, "featured = FALSE").await?,
        "verify" => {
            let desk = desk_sellers(scope).await?;
            let c: PublishCounts =
                publish_listings(cx, scope, &ids, &desk, PublishMode::Admin).await?;
            out.affected = c.affected;
            out.held = c.held;
            out.already_held = c.already_held;
            out.licence_check = c.licence_check;
            out.photo_check = c.photo_check;
        }
        "licence-approve" => {
            approve(cx, scope, admin, &ids, body.get("seen"), &mut out).await?;
        }
        "licence-revoke" => {
            let desk = desk_sellers(scope).await?;
            if desk.is_empty() {
                return Ok(refuse(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({ "error": "desk_unresolved" }),
                ));
            }
            out.affected = revoke(cx, admin, &ids, desk).await?;
        }
        "unverify" => {
            out.affected = set_columns(
                cx,
                &ids,
                r#"verified = FALSE, "identityHold" = FALSE, "verificationNotes" = NULL"#,
            )
            .await?;
        }
        _ => {
            return Ok(refuse(
                StatusCode::BAD_REQUEST,
                json!({ "error": "bad_action" }),
            ));
        }
    }
    // '/', the teachers' page, each listing's page and the search index, whatever was changed.
    refresh_listing_surfaces(cx, ids, "admin.listings", true, true);
    Ok(Json(out).into_response())
}

/// `UPDATE "Listing" AS l SET "updatedAt" = now, <set>`, to be followed by the conditions. `set` is a constant of this file.
fn update(set: &str) -> QueryBuilder<Postgres> {
    let mut q = QueryBuilder::new(r#"UPDATE "Listing" AS l SET "updatedAt" = "#);
    q.push_bind(DbTime::now());
    q.push(", ").push(set);
    q
}

/// `id IN ids AND NOT_REMOVED`.
fn among(q: &mut QueryBuilder<Postgres>, ids: &[String]) {
    q.push(" WHERE l.id = ANY(")
        .push_bind(ids.to_vec())
        .push(") AND l.status <> ")
        .push_bind(LISTING_REMOVED);
}

async fn set_columns(cx: &Cx, ids: &[String], set: &str) -> Result<u64, Error> {
    let mut q = update(set);
    among(&mut q, ids);
    let done = q.build().execute(cx.db.one_write()).await;
    Ok(done.map_err(DbError::from)?.rows_affected())
}

async fn hide(cx: &Cx, ids: &[String]) -> Result<u64, Error> {
    let ids = ids.to_vec();
    let count = cx
        .db
        .transaction::<_, DbError, _>(move |tx| {
            Box::pin(async move {
                let mut q =
                    update(r#"status = 'hidden', verified = FALSE, "identityHold" = FALSE"#);
                among(&mut q, &ids);
                let count = q.build().execute(&mut **tx).await?.rows_affected();
                let mut q = update(r#""verificationNotes" = NULL"#);
                among(&mut q, &ids);
                q.push(r#" AND l."verificationNotes" = "#)
                    .push_bind(PHOTO_HELD_NOTE);
                q.build().execute(&mut **tx).await?;
                Ok(count)
            })
        })
        .await?;
    Ok(count)
}

async fn delete(cx: &Cx, admin: &str, ids: &[String], out: &mut Outcome) -> Result<(), Error> {
    // To the millisecond, as the column keeps it: the notices below look the rows up by it.
    let now = DbTime::now();
    let stamp = DbTime::from_millis(now.millis()).unwrap_or(now);
    let closed_by = removal_closed_by(admin);
    let options = TombstoneOptions {
        actor: RemovalActor::Admin {
            email: admin.to_owned(),
        },
        reason: RemovalReason::AdminRemoved,
        note: None,
        release_external_id: false,
        guard: None,
        scrub: None,
    };
    let (tx_cx, tx_ids, tx_closed) = (cx.clone(), ids.to_vec(), closed_by.clone());
    let (removed, resolved) = cx
        .db
        .transaction_with::<_, Error, _>(TxOptions::limit(LONG_TX), move |tx| {
            Box::pin(async move {
                let removed = tombstone_listings_tx(&tx_cx, tx, &tx_ids, &options).await?;
                if removed.is_empty() {
                    return Ok((removed, 0));
                }
                let gone: Vec<String> = removed.iter().map(|r| r.id.clone()).collect();
                let done = sqlx::query(
                    r#"UPDATE "Report" SET status = 'confirmed', "resolvedBy" = $1, "resolvedAt" = $2
                        WHERE "listingId" = ANY($3) AND status = 'open'"#,
                )
                .bind(&tx_closed)
                .bind(stamp)
                .bind(&gone)
                .execute(&mut **tx)
                .await
                .map_err(DbError::from)?;
                Ok((removed, done.rows_affected()))
            })
        })
        .await?;
    out.affected = removed.len() as u64;
    out.resolved = resolved;
    let mut by_brand: Vec<(&str, i32)> = Vec::new();
    for slug in removed.iter().filter_map(|r| r.brand_slug.as_deref()) {
        if slug.is_empty() {
            continue;
        }
        match by_brand.iter_mut().find(|(s, _)| *s == slug) {
            Some((_, n)) => *n += 1,
            None => by_brand.push((slug, 1)),
        }
    }
    for (slug, n) in by_brand {
        bump_brand_count(&cx.db, slug, -n).await;
    }
    if resolved > 0 {
        let gone: Vec<String> = removed.iter().map(|r| r.id.clone()).collect();
        let rows = sqlx::query_as::<_, (String, Option<Uuid>)>(
            r#"SELECT id, "reporterProfileId" FROM "Report"
                WHERE "listingId" = ANY($1) AND status = 'confirmed' AND "resolvedBy" = $2 AND "resolvedAt" = $3 ORDER BY id"#,
        )
        .bind(&gone)
        .bind(&closed_by)
        .bind(stamp)
        .fetch_all(&cx.db)
        .await;
        match rows {
            // A notice never fails: what goes wrong with one is logged there, and the rest still go.
            Ok(rows) => {
                for (report, reporter) in rows {
                    if let Some(reporter) = reporter {
                        notify(cx, reporter, &report, Notice::DecidedUpheldReporter).await;
                    }
                }
            }
            Err(error) => {
                tracing::error!(%error, op = "admin.listings.removeNotifyReporters", "reporters not told");
            }
        }
    }
    Ok(())
}

/// `status = 'active'` and `REACTIVATION_SALE_RESET`, plus `more`.
fn activation(more: &str) -> QueryBuilder<Postgres> {
    let reset: String = REACTIVATION_SALE_RESET
        .iter()
        .map(|column| format!(r#", "{column}" = NULL"#))
        .collect();
    update(&format!("status = 'active'{reset}{more}"))
}

/// `AND licenceClearedWhere(desk)`.
fn cleared(q: &mut QueryBuilder<Postgres>, desk: &[String]) {
    q.push(" AND (");
    push_licence_cleared(q, "l", desk);
    q.push(")");
}

async fn activate(
    cx: &Cx,
    scope: &EditionScope,
    ids: &[String],
    out: &mut Outcome,
) -> Result<(), Error> {
    let desk = desk_sellers(scope).await?;
    let blocked = licence_blocked_ids(&cx.db, scope, ids, Some(&desk))
        .await
        .map_err(|error| match error {
            LicenceError::Db(error) => Error::Db(error),
            other => Error::Other(format!("licence check: {other:?}")),
        })?;
    out.licence_check = blocked.len() as u64;
    let eligible: Vec<String> = ids
        .iter()
        .filter(|id| !blocked.contains(*id))
        .cloned()
        .collect();
    let (allowed, gated) = partition_by_identity_gate(cx, &eligible, DbTime::now()).await?;
    // Only what a write really activated loses its sale questions.
    let mut activated: Vec<String> = Vec::new();
    if !allowed.is_empty() {
        let mut q = activation("");
        among(&mut q, &allowed);
        cleared(&mut q, &desk);
        q.push(" RETURNING l.id");
        activated = q
            .build_query_scalar()
            .fetch_all(cx.db.one_write())
            .await
            .map_err(DbError::from)?;
        out.affected = activated.len() as u64;
    }
    if !gated.is_empty() {
        // The rows that are not parked first: a parked row is unverified and would match again.
        let mut q = activation("");
        among(&mut q, &gated);
        q.push(" AND (NOT l.verified OR l.status = 'active')");
        cleared(&mut q, &desk);
        q.push(r#" RETURNING l.id, l.verified, l."identityHold""#);
        let rest: Vec<(String, bool, bool)> = q
            .build_query_as()
            .fetch_all(cx.db.one_write())
            .await
            .map_err(DbError::from)?;
        let already = rest.iter().filter(|(_, v, hold)| !v && *hold).count() as u64;
        let rest_len = rest.len() as u64;
        activated.extend(rest.into_iter().map(|(id, _, _)| id));
        let mut q = activation(r#", verified = FALSE, "identityHold" = TRUE"#);
        q.push(" WHERE l.id = ANY(")
            .push_bind(gated.clone())
            .push(") AND l.verified AND l.status <> ALL(")
            .push_bind(vec!["active".to_owned(), LISTING_REMOVED.to_owned()])
            .push(")");
        cleared(&mut q, &desk);
        q.push(" RETURNING l.id");
        let parked: Vec<String> = q
            .build_query_scalar()
            .fetch_all(cx.db.one_write())
            .await
            .map_err(DbError::from)?;
        let released = if parked.is_empty() {
            0
        } else {
            settle_holds(cx, &parked, None).await as u64
        };
        out.held = (parked.len() as u64).saturating_sub(released);
        activated.extend(parked);
        out.already_held = already;
        out.affected += rest_len - already + released;
    }
    withdraw_sale_questions(&cx.db, &activated).await;
    Ok(())
}

/// What the approval decides on, as read; the stamp is written only over exactly this.
#[derive(Clone, sqlx::FromRow)]
struct ApprovalRow {
    id: String,
    seller_id: String,
    subcategory: Option<String>,
    attributes: Option<String>,
    method: Option<String>,
    verified: bool,
    updated_at: DbTime,
    notes: Option<String>,
    identity_hold: bool,
    category: String,
    trust_tier: String,
    enforcement: Option<String>,
    reports: i64,
}

async fn approve(
    cx: &Cx,
    scope: &EditionScope,
    admin: &str,
    ids: &[String],
    seen: Option<&Value>,
    out: &mut Outcome,
) -> Result<(), Error> {
    // Only the text values of a plain object count.
    let seen: HashMap<&str, &str> = seen
        .and_then(Value::as_object)
        .map(|seen| {
            seen.iter()
                .filter_map(|(id, stamp)| Some((id.as_str(), stamp.as_str()?)))
                .collect()
        })
        .unwrap_or_default();
    let desk = desk_sellers(scope).await?;
    let mut once = HashSet::new();
    let wanted: Vec<String> = ids.iter().filter(|id| once.insert(*id)).cloned().collect();
    let rows: Vec<ApprovalRow> = sqlx::query_as(
        r#"SELECT l.id, l."sellerId" AS seller_id, l."subcategorySlug" AS subcategory, l.attributes, l."verificationMethod" AS method,
                  l.verified, l."updatedAt" AS updated_at, l."verificationNotes" AS notes, l."identityHold" AS identity_hold,
                  c.slug AS category, s."trustTier" AS trust_tier, p."enforcementState" AS enforcement,
                  (SELECT count(*) FROM "Report" r WHERE r."listingId" = l.id AND r.status = ANY($3)) AS reports
             FROM "Listing" l JOIN "Category" c ON c.id = l."categoryId" JOIN "Seller" s ON s.id = l."sellerId"
             LEFT JOIN "Profile" p ON p.id = s."ownerId"
            WHERE l.id = ANY($1) AND l.status <> $2 ORDER BY l.id"#,
    )
    .bind(&wanted)
    .bind(LISTING_REMOVED)
    .bind(eno_trust::publish_listings::OPEN_CASE.map(str::to_owned).to_vec())
    .fetch_all(&cx.db)
    .await
    .map_err(DbError::from)?;
    out.stale = (wanted.len() - rows.len()) as u64;
    let mut to_stamp: Vec<(ApprovalRow, String)> = Vec::new();
    let mut already: Vec<ApprovalRow> = Vec::new();
    for r in rows {
        let sub = r.subcategory.as_deref();
        let v = r
            .attributes
            .as_ref()
            .and_then(|a| provider_licence_of(&Value::String(a.clone())));
        let v = v.filter(|v| {
            is_licence_check_slot(&r.category, sub)
                && !desk.contains(&r.seller_id)
                && !is_licence_whitelisted(Some(&r.seller_id), sub)
                && provider_licence_problems(Some(v), sub).is_empty()
        });
        let Some(v) = v else {
            out.invalid += 1;
            continue;
        };
        let stamp = licence_stamp_for(&r.seller_id, sub, &v);
        if seen.get(r.id.as_str()) != Some(&stamp.as_str()) {
            out.stale += 1;
        } else if r.method.as_deref() == Some(stamp.as_str()) {
            already.push(r);
        } else {
            to_stamp.push((r, stamp));
        }
    }
    let now = DbTime::now();
    let tried = to_stamp.len() as u64;
    let stamped: Vec<ApprovalRow> = if to_stamp.is_empty() {
        Vec::new()
    } else {
        let admin = admin.to_owned();
        cx.db
            .transaction_with::<_, DbError, _>(TxOptions::limit(LONG_TX), move |tx| {
                Box::pin(async move {
                    let mut done = Vec::new();
                    for (r, stamp) in to_stamp {
                        let count = sqlx::query(
                            r#"UPDATE "Listing" SET "verificationMethod" = $1, "verifiedAt" = $2, "verifiedBy" = NULL, "updatedAt" = $3
                                WHERE id = $4 AND status <> $5 AND "sellerId" = $6 AND "subcategorySlug" IS NOT DISTINCT FROM $7
                                  AND attributes IS NOT DISTINCT FROM $8 AND "verificationMethod" IS NOT DISTINCT FROM $9
                                  AND verified = $10 AND "updatedAt" = $11 AND "verificationNotes" IS NOT DISTINCT FROM $12"#,
                        )
                        .bind(&stamp)
                        .bind(now)
                        .bind(DbTime::now())
                        .bind(&r.id)
                        .bind(LISTING_REMOVED)
                        .bind(&r.seller_id)
                        .bind(&r.subcategory)
                        .bind(&r.attributes)
                        .bind(&r.method)
                        .bind(r.verified)
                        .bind(r.updated_at)
                        .bind(&r.notes)
                        .execute(&mut **tx)
                        .await?
                        .rows_affected();
                        if count != 1 {
                            continue;
                        }
                        let detail = json!({
                            "subcategory": r.subcategory,
                            "sellerId": r.seller_id,
                            "stamp": stamp.strip_prefix(LICENCE_STAMP_PREFIX).unwrap_or(&stamp),
                        });
                        append_audit(tx, audit(&admin, "listing.licence_approved", &r.id, &detail))
                            .await?;
                        done.push(r);
                    }
                    Ok(done)
                })
            })
            .await?
    };
    out.stale += tried - stamped.len() as u64;

    let approved: Vec<&ApprovalRow> = stamped.iter().chain(&already).collect();
    // A pure licence hold, and nothing else keeps it down.
    let publish: Vec<String> = approved
        .iter()
        .filter(|r| {
            !r.verified
                && r.notes.as_deref() == Some(LICENCE_HELD_NOTE)
                && r.reports == 0
                && !eno_trust::publish_listings::OWNER_PULLED
                    .contains(&r.enforcement.as_deref().unwrap_or(""))
                && r.trust_tier != "restricted"
        })
        .map(|r| r.id.clone())
        .collect();
    let parked_already = already
        .iter()
        .filter(|r| !r.verified && r.identity_hold && !publish.contains(&r.id))
        .count() as u64;
    let down = approved.iter().filter(|r| !r.verified).count() as u64;
    let mut still_held = down.saturating_sub(publish.len() as u64 + parked_already);
    out.approved = Some(approved.len() as u64);
    if !publish.is_empty() {
        let c = publish_listings(cx, scope, &publish, &desk, PublishMode::LicenceApprove).await?;
        out.affected = c.affected;
        out.held = c.held;
        out.already_held = c.already_held;
        out.stale += c.licence_check;
        still_held += (publish.len() as u64)
            .saturating_sub(c.affected + c.held + c.already_held + c.licence_check);
        if c.affected > 0 {
            let not_live: i64 = sqlx::query_scalar(
                r#"SELECT count(*) FROM "Listing" WHERE id = ANY($1) AND verified AND status <> ALL($2)"#,
            )
            .bind(&publish)
            .bind(vec!["active".to_owned(), LISTING_REMOVED.to_owned()])
            .fetch_one(&cx.db)
            .await
            .map_err(DbError::from)?;
            out.not_live = u64::try_from(not_live).unwrap_or(0);
        }
    }
    out.already_held += parked_already;
    out.still_held = still_held;
    Ok(())
}

fn audit<'a>(
    admin: &'a str,
    action: &'a str,
    listing: &'a str,
    detail: &'a Value,
) -> AuditInput<'a> {
    AuditInput {
        actor_type: ActorType::Admin,
        actor_id: Some(admin),
        actor_ip: None,
        action,
        subject_type: SubjectType::Listing,
        subject_id: listing,
        detail,
        legal_basis: Some(LegalBasisKey::EcommerceLaw),
    }
}

/// The row `id` as long as it is still what was read and nobody is exempt.
fn target(q: &mut QueryBuilder<Postgres>, id: &str, sub: &str, desk: &[String]) {
    q.push(" WHERE l.id = ")
        .push_bind(id.to_owned())
        .push(" AND l.status <> ")
        .push_bind(LISTING_REMOVED)
        .push(r#" AND l."subcategorySlug" = "#)
        .push_bind(sub.to_owned())
        .push(r#" AND l."sellerId" <> ALL("#)
        .push_bind(desk.to_vec())
        .push(") AND NOT (");
    push_licence_whitelist(q, "l");
    q.push(")");
}

async fn revoke(cx: &Cx, admin: &str, ids: &[String], desk: Vec<String>) -> Result<u64, Error> {
    let mut once = HashSet::new();
    let wanted: Vec<String> = ids.iter().filter(|id| once.insert(*id)).cloned().collect();
    let admin = admin.to_owned();
    let revoked = cx
        .db
        .transaction_with::<_, DbError, _>(TxOptions::limit(LONG_TX), move |tx| {
            Box::pin(async move {
                let mut q = QueryBuilder::<Postgres>::new(
                    r#"SELECT l.id, l."subcategorySlug" FROM "Listing" l JOIN "Category" c ON c.id = l."categoryId" WHERE l.id = ANY("#,
                );
                q.push_bind(wanted)
                    .push(") AND l.status <> ")
                    .push_bind(LISTING_REMOVED)
                    .push(" AND c.slug = ")
                    .push_bind(VISA_CATEGORY_SLUG)
                    .push(r#" AND l."subcategorySlug" = ANY("#)
                    .push_bind(LICENCE_CHECK_SUBCATEGORIES.map(str::to_owned).to_vec())
                    .push(r#") AND l."sellerId" <> ALL("#)
                    .push_bind(desk.clone())
                    .push(") AND NOT (");
                push_licence_whitelist(&mut q, "l");
                q.push(") ORDER BY l.id");
                let rows: Vec<(String, String)> = q.build_query_as().fetch_all(&mut **tx).await?;
                let marked = format!(
                    r#"{STAMP_CLEARED}, "verificationNotes" = '{LICENCE_HELD_NOTE}', verified = FALSE, "identityHold" = FALSE"#
                );
                let cleared = format!(
                    r#"{STAMP_CLEARED}, "verificationNotes" = NULL, verified = FALSE, "identityHold" = FALSE"#
                );
                let mut revoked = 0;
                for (id, sub) in rows {
                    // What the row was is decided by the write that takes it down; the first of three that matches wins.
                    let mut q = update(&marked);
                    target(&mut q, &id, &sub, &desk);
                    q.push(" AND l.verified AND l.status = 'active'");
                    let was_public = q.build().execute(&mut **tx).await?.rows_affected() == 1;
                    let mut count = u64::from(was_public);
                    if !was_public {
                        let mut q = update(&marked);
                        target(&mut q, &id, &sub, &desk);
                        q.push(r#" AND (l.verified OR l."identityHold" OR l."verificationNotes" = "#)
                            .push_bind(LICENCE_HELD_NOTE)
                            .push(")");
                        count = q.build().execute(&mut **tx).await?.rows_affected();
                    }
                    if count != 1 {
                        let mut q = update(&cleared);
                        target(&mut q, &id, &sub, &desk);
                        count = q.build().execute(&mut **tx).await?.rows_affected();
                    }
                    if count != 1 {
                        continue;
                    }
                    let detail = json!({ "subcategory": sub, "wasPublic": was_public });
                    append_audit(tx, audit(&admin, "listing.licence_revoked", &id, &detail)).await?;
                    revoked += 1;
                }
                Ok(revoked)
            })
        })
        .await?;
    Ok(revoked)
}

#[cfg(test)]
#[path = "listings_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "listings_gate_tests.rs"]
mod gate_tests;
