//! `src/lib/core/listings.ts`; unit `shared:lib/core#4`, note `shared-lib_core-4.md`.
//!
//! The write cores of a listing: no HTTP and no session. ⛔ The caller has checked that the listing is the caller's own.
//!
//! Call them inside `Db::run_to_end`: a visitor who leaves must not stop a write, its page refresh or what is started after it.
//!
//! ⚠️ Photos are not judged by the moderation that runs after a write: the photo library waits for P1 (only the words are read).
#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use axum::http::HeaderMap;
use eno_ai::{claude_first::AiEnv, gemini::GeminiClients, translate::Translator};
use eno_base::{
    compliance_account_state::identity_gate_enforced,
    enforcement_machine::{EnforcementState, blocks_posting, normalize_state},
    feed_text::cut_text,
    fold::build_search_text,
    home_rental_title::home_filed_as_goods,
    listing_condition::canonical_condition,
    listing_image::is_listing_image_url,
    listing_removed::LISTING_REMOVED,
    multi_facet::{SellerFacetPlace, TokenWrite, is_multi_facet_key, seller_facet_tokens},
    phone::contains_phone_number,
    posted_filter::POSTED_FACET_KEY,
    price_unit::price_unit_suffix,
    provider_licence::{
        PROVIDER_LICENCE_KEYS, Problem, ProviderLicence, provider_licence_from_input,
        provider_licence_of, provider_licence_problems, same_provider_licence,
        with_provider_licence, without_provider_licence,
    },
    publish_guard::{
        AngleOpts, PublishBlockCode, PublishBlocked, PublishInput, ReleasedCharge,
        assert_clean_contact_name, assert_clean_texts, assert_enough_angles, assert_publishable,
        is_one_photo_import, min_photos_for,
    },
    ranking_formula::{BrowseInput, browse_rank_score},
    review_seat_accounts::{REVIEW_SEAT_HELD_NOTE, is_review_seat_email},
    stale::can_bump,
    taxonomy::{
        DetailRowPlace, LICENCE_CHECK_SUBCATEGORIES, MoneyInput, SUBCATEGORY_FALLBACK,
        VISA_CATEGORY_SLUG, category_has_brand, detail_row_label, facets_for, filed_subcategory,
        is_licence_check_slot, is_postable_category, is_postable_subcategory,
        is_teacher_seeking_post, licence_check_hold, listing_money_for, offerless_type,
        pays_salary, range_facets_for, rental_period_of, resolve_listing_type, salary_m_from_price,
        salary_price_for, service_price_basis_applies, service_price_basis_of,
        service_price_basis_of_unit, stores_condition, subcategories_for, subcategory_matches_text,
        types_for, with_price_basis, without_inapplicable_price_basis,
    },
    teachers_constants::TEACHER_LISTING_TYPE,
    trade_loop::SaleFacts,
    video_filter::VIDEO_FACET_KEY,
};
use eno_core::{
    brand::{bump_brand_count, enrich_brand_logo_if_missing, resolve_brand},
    catalogue_seller::DeskScope,
    cx::{Config, Cx, Error},
    edition_scope::EditionScope,
    job_listing::{
        FieldKind, JobTextField, JobTextProblem, is_hiring_post, job_text_detail, job_text_problem,
    },
    listing_index::{reindex_listing, remove_from_index},
    meta_capi::{MetaIdentifiers, meta_user_data_from_headers, send_meta_capi_event},
    ranking::recompute_rank_score_for_listing,
    review_seat_listings::owner_is_review_seat,
    supabase_admin::{TEACHER_CVS_BUCKET, TEACHER_VIDEOS_BUCKET},
    syndicate::{SyndicateCx, SyndicationInput, syndicate_listing_if_public},
    teachers_revalidate::{district_pages_of, revalidate_teacher_pages},
    urgent::{URGENT_DURATION_MS, UrgentGate, activate_urgent_gate, urgent_quota_free},
};
use eno_db::{BoxFuture, DbError, DbTime, cuid, float15, sqlx};
use eno_photos::{PhotoError, Photos};
use eno_send::webhooks::{ListingEvent, dispatch_listing_event};
use eno_trust::{
    ai_guard::PhotoCheckLane,
    ai_moderation::{Pixels, moderate_listing_by_id},
    compliance_seller_publish_gate::{
        Decision, PublishError, assert_seller_may_publish, seller_publish_decision,
    },
    duplicate_guard::{DuplicateInput, find_duplicate_listing},
    image_provenance::index_and_check_provenance,
    licence_stamp::{
        LICENCE_HELD_NOTE, LicenceRow, licence_cleared, licence_held_mark, push_licence_cleared,
    },
    licence_whitelist::is_licence_whitelisted,
    listing_guard::{GuardListing, assert_listing_guard},
    listing_photo_pass::{PhotoPassOptions, photo_pass_by_id},
    listing_photo_refusal::{Screened, assert_no_refused_photos},
    listing_tombstone::{
        RemovalActor, RemovalGuard, RemovalReason, TombstoneOptions, tombstone_listings_tx,
    },
    media::{is_canonical_video_url, remove_listing_video_by_url},
    released_charge_gate::released_charge_gate,
    storage_purge::purge_storage_objects,
    storage_tombstones::{TombstoneReason, TombstoneRef, clear_tombstones, write_tombstones},
    trust::record_engagement,
};
use indexmap::IndexMap;
use js_compat::{
    json::{as_javascript, stringify},
    number,
    text::{nfc, trim, utf16_len},
    value::{to_number, to_text, truthy},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sqlx::{Postgres, QueryBuilder, Row};
use uuid::Uuid;

pub use crate::delete_hold_copy::DeleteHoldReason;
use crate::{
    apply_by::{apply_by_detail, apply_by_of, apply_by_problem, stored_apply_by},
    categories::scope_of,
    price_drop::{
        Badge, DropCurrent, DropNotify, PriceAudit, notify_price_drop, price_change_effects,
    },
    sale_loop::push_facts_unchanged,
    sale_withdraw::withdraw_sale_questions,
};

/// `IS_MARKETPLACE`: this service starts as no other edition.
const MARKETPLACE: bool = true;
const SERVICES: &str = "services";
/// The units an edit of a service may re-stamp.
const SERVICE_UNITS: [&str; 4] = ["", "VND", "VND/service", "VND/hour"];

const SHORT: Duration = Duration::from_secs(15);
/// The AI reads and the syndication of one listing, each call with its own limit inside.
const LONG: Duration = Duration::from_secs(180);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ListingUpdateErrorCode {
    #[serde(rename = "not_found")]
    NotFound,
    #[serde(rename = "title_too_short")]
    TitleTooShort,
    #[serde(rename = "no_phone_in_listing")]
    NoPhoneInListing,
    #[serde(rename = "invalid_price")]
    InvalidPrice,
    #[serde(rename = "urgent_quota")]
    UrgentQuota,
    #[serde(rename = "listing_changed")]
    ListingChanged,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ListingStatusErrorCode {
    #[serde(rename = "invalid_status")]
    InvalidStatus,
    #[serde(rename = "not_found")]
    NotFound,
    #[serde(rename = "account_held")]
    AccountHeld,
    #[serde(rename = "account_suspended")]
    AccountSuspended,
    #[serde(rename = "released_charge_listing_cap")]
    ReleasedChargeListingCap,
    #[serde(rename = "licence_check_required")]
    LicenceCheckRequired,
    #[serde(rename = "review_seat_listing")]
    ReviewSeatListing,
    #[serde(rename = "job_residence_wording")]
    JobResidenceWording,
    #[serde(rename = "job_discrimination")]
    JobDiscrimination,
    #[serde(rename = "job_candidate_fee")]
    JobCandidateFee,
    #[serde(rename = "job_adult_venue")]
    JobAdultVenue,
}

pub type DeleteHold = DeleteHoldReason;
pub type PublishDecision = Decision;
/// `expect`: the facts a sale was decided on; the write lands only while the row holds them.
pub type SaleFactsGuard = SaleFacts;

/// The trade loop's half of a sale, written with the status.
#[derive(Clone, Debug, Default)]
pub struct SalePatch {
    pub sale_price: Option<f64>,
    pub sale_confirmed_at: Option<DbTime>,
    pub sale_declined_at: Option<DbTime>,
    pub sale_buyer_history: Option<String>,
    pub sale_confirm_prompted_at: Option<DbTime>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum VideoField {
    Set(String),
    Clear,
    Ignore,
}

/// Only an address of our own bucket is kept; null and `''` clear; anything else, and nothing at all, leaves what is there.
#[must_use]
pub fn parse_video_field(v: Option<&Value>, config: &Config) -> VideoField {
    match v {
        Some(Value::Null) => VideoField::Clear,
        Some(Value::String(url)) if url.is_empty() => VideoField::Clear,
        Some(Value::String(url)) if is_canonical_video_url(url, config) => {
            VideoField::Set(url.clone())
        }
        _ => VideoField::Ignore,
    }
}

#[derive(Clone, Debug, Default)]
pub struct SoldMeta {
    pub channel: Option<String>,
    pub buyer_profile_id: Option<String>,
    pub platform: Option<String>,
    pub sale: Option<SalePatch>,
    pub expect: Option<SaleFactsGuard>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub code: u16,
    pub error: &'static str,
    pub detail: Option<String>,
}

fn refused<T>(code: u16, error: &'static str) -> Result<Result<T, Refusal>, Error> {
    Ok(Err(Refusal {
        code,
        error,
        detail: None,
    }))
}

fn refused_with<T>(
    code: u16,
    error: &'static str,
    detail: Option<String>,
) -> Result<Result<T, Refusal>, Error> {
    Ok(Err(Refusal {
        code,
        error,
        detail,
    }))
}

// ── Pure helpers ────────────────────────────────────────────────────────────────

fn is_licence_key(key: &str) -> bool {
    PROVIDER_LICENCE_KEYS.contains(&key)
}

/// `cutText(String(v).trim(), max)`
fn text_of(v: &Value, max: f64) -> String {
    cut_text(trim(&to_text(Some(v))), max)
}

/// The text of a field that JavaScript finds true, else `None`.
fn truthy_text(v: Option<&Value>, max: f64) -> Option<String> {
    v.filter(|v| truthy(Some(v))).map(|v| text_of(v, max))
}

/// The taxonomy facets of a body's bag as the JSON a row stores; `None` when nothing survives.
#[must_use]
pub fn sanitize_attributes(raw: Option<&Value>) -> Option<String> {
    let Some(Value::Object(_)) = raw else {
        return None;
    };
    let Some(Value::Object(bag)) = raw.cloned().map(as_javascript) else {
        return None;
    };
    let mut clean: IndexMap<String, Value> = IndexMap::new();
    for (key, value) in bag {
        // `posted` and `hasVideo` are filters only; the licence values and the multi-selects have writers of their own.
        // `__proto__` is what JavaScript drops silently.
        if key == POSTED_FACET_KEY
            || key == VIDEO_FACET_KEY
            || key == "__proto__"
            || is_licence_key(&key)
            || is_multi_facet_key(&key)
        {
            continue;
        }
        let Value::String(value) = value else {
            continue;
        };
        let plain = !key.is_empty() && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
        if !value.is_empty() && plain {
            clean.insert(key, Value::String(cut_text(&value, 40.0)));
        }
    }
    written(&clean)
}

/// The text of a bag, `None` for an empty one. A map of JSON values always writes.
fn written(bag: &IndexMap<String, Value>) -> Option<String> {
    if bag.is_empty() {
        return None;
    }
    stringify(bag).ok()
}

type Ranges = IndexMap<&'static str, Option<f64>>;

/// The range facets as their columns, clamped. `sparse` (an edit): an absent key is left out, null and `''` clear.
#[must_use]
pub fn clamp_range_facets(
    category_slug: &str,
    subcategory_slug: Option<&str>,
    body: &Map<String, Value>,
    sparse: bool,
) -> Ranges {
    let mut out = Ranges::new();
    for facet in range_facets_for(category_slug, subcategory_slug) {
        let Some(range) = &facet.range else {
            continue;
        };
        let column = range.column.as_str();
        let value = body.get(column);
        if sparse {
            match value {
                None => continue,
                Some(Value::Null) => {
                    out.insert(column, None);
                    continue;
                }
                Some(Value::String(s)) if s.is_empty() => {
                    out.insert(column, None);
                    continue;
                }
                Some(_) => {}
            }
        }
        let raw = value.map_or(f64::NAN, |v| to_number(Some(v)));
        if !raw.is_finite() {
            continue;
        }
        let clamped = raw.max(range.min).min(range.max);
        let kept = if column == "engineL" {
            number::round(clamped * 10.0) / 10.0
        } else {
            number::round(clamped)
        };
        out.insert(column, Some(kept));
    }
    out
}

/// A pin's latitude (limit 90) or longitude (180), else `None`.
#[must_use]
pub fn parse_geo_coord(raw: Option<&Value>, limit: f64) -> Option<f64> {
    let n = to_number(Some(raw?));
    (n.is_finite() && n >= -limit && n <= limit).then_some(n)
}

/// A stored `attributes` text as `jobTextFields` reads it: the entries of an object, of a list, or the letters of a text.
fn entries(attributes: Option<&str>) -> Vec<(String, Value)> {
    let parsed = attributes
        .filter(|text| !text.is_empty())
        .and_then(|text| js_compat::json::parse(text).ok());
    match parsed.map(as_javascript) {
        Some(Value::Object(map)) => map.into_iter().collect(),
        Some(Value::Array(items)) => (0_usize..)
            .zip(items)
            .map(|(i, v)| (i.to_string(), v))
            .collect(),
        Some(Value::String(text)) => (0_usize..)
            .zip(text.chars())
            .map(|(i, c)| (i.to_string(), Value::String(c.to_string())))
            .collect(),
        _ => Vec::new(),
    }
}

/// The values of the attributes that the content screen and the translations read: not the licence's two.
fn screened_values(attributes: Option<&str>) -> Vec<String> {
    entries(attributes)
        .into_iter()
        .filter(|(key, value)| !is_licence_key(key) && !value.is_null())
        .map(|(_, value)| to_text(Some(&value)))
        .collect()
}

/// The printed text of a hiring post. `None`: not sent, not screened.
#[derive(Clone, Copy, Default)]
struct JobTexts<'a> {
    title: Option<&'a str>,
    description: Option<&'a str>,
    attributes: Option<&'a str>,
    location: Option<&'a str>,
    district: Option<&'a str>,
    city: Option<&'a str>,
}

fn job_problem(texts: JobTexts<'_>, place: DetailRowPlace<'_>) -> Option<JobTextProblem> {
    fn field<'a>(name: &'a str, text: Option<&'a str>, kind: FieldKind) -> JobTextField<'a> {
        JobTextField {
            field: name.into(),
            text: text.map(Into::into),
            kind,
            key: None,
        }
    }
    let rows: Vec<(String, String, String)> = entries(texts.attributes)
        .into_iter()
        .filter(|(key, _)| !is_licence_key(key))
        .map(|(key, value)| {
            let shown = match &value {
                Value::Array(items) => items
                    .iter()
                    .map(|item| to_text(Some(item)))
                    .collect::<Vec<_>>()
                    .join(", "),
                other => to_text(Some(other)),
            };
            let line = format!("{}: {shown}", detail_row_label(&key, place).en);
            (format!("attributes.{key}"), line, key)
        })
        .collect();
    let mut fields = vec![
        field("title", texts.title, FieldKind::Line),
        field("description", texts.description, FieldKind::Rich),
    ];
    fields.extend(rows.iter().map(|(name, line, key)| JobTextField {
        key: Some(key),
        ..field(name, Some(line), FieldKind::Line)
    }));
    fields.push(field("district", texts.district, FieldKind::Line));
    fields.push(field("city", texts.city, FieldKind::Line));
    fields.push(field("location", texts.location, FieldKind::Line));
    job_text_problem(&fields)
}

fn job_refusal<T>(p: &JobTextProblem) -> Result<Result<T, Refusal>, Error> {
    refused_with(400, p.code.as_str(), Some(job_text_detail(p)))
}

fn desk_error(error: impl std::fmt::Display) -> Error {
    Error::Other(error.to_string())
}

async fn desk_ids(cx: &Cx) -> Result<Vec<String>, Error> {
    scope_of(cx)?.desk_seller_ids().await.map_err(desk_error)
}

/// `<field>:<reason>`
fn problem_detail(problem: &Problem) -> String {
    let reason = serde_json::to_value(problem.reason).ok();
    let reason = reason.as_ref().and_then(Value::as_str).unwrap_or_default();
    format!("{}:{reason}", problem.field)
}

/// `withDerivedAttributes`: `providerType` comes from the account, whatever a client sent.
async fn with_derived_attributes(
    cx: &Cx,
    attributes: Option<String>,
    seller_id: &str,
    category_slug: &str,
    subcategory_slug: Option<&str>,
) -> Result<Option<String>, Error> {
    let derived: Vec<_> = facets_for(category_slug, subcategory_slug)
        .into_iter()
        .filter(|f| f.derived == Some(true))
        .collect();
    if derived.is_empty() {
        return Ok(attributes);
    }
    let mut parsed: IndexMap<String, Value> = entries(attributes.as_deref()).into_iter().collect();
    if derived.iter().any(|f| f.key == "providerType") {
        let account: Option<Option<String>> = sqlx::query_scalar(
            r#"SELECT p."accountType" FROM "Seller" s LEFT JOIN "Profile" p ON p.id = s."ownerId" WHERE s.id = $1"#,
        )
        .bind(seller_id)
        .fetch_optional(&cx.db)
        .await
        .map_err(DbError::from)?;
        let kind = if account.flatten().as_deref() == Some("business") {
            "business"
        } else {
            "individual"
        };
        parsed.insert("providerType".to_owned(), Value::from(kind));
    }
    Ok(written(&parsed))
}

// ── Work after the answer ───────────────────────────────────────────────────────

fn spawn_reindex(cx: &Cx, id: &str) {
    let (task, id) = (cx.clone(), id.to_owned());
    cx.db.spawn_tracked("listings.reindex", SHORT, async move {
        reindex_listing(&task, &id).await;
    });
}

fn spawn_event(
    cx: &Cx,
    event: ListingEvent,
    id: &str,
    seller_id: Option<String>,
    extra: Option<Value>,
) {
    let (task, id) = (cx.clone(), id.to_owned());
    cx.db.spawn_tracked(event.as_str(), LONG, async move {
        dispatch_listing_event(&task, &event, &id, seller_id.as_deref(), extra.as_ref()).await;
    });
}

fn spawn_withdraw(cx: &Cx, id: &str) {
    let (db, ids) = (cx.db.clone(), vec![id.to_owned()]);
    cx.db
        .spawn_tracked("listings.withdrawSaleQuestions", SHORT, async move {
            withdraw_sale_questions(&db, &ids).await;
        });
}

fn spawn_brand_count(cx: &Cx, slug: String, delta: i32) {
    let db = cx.db.clone();
    cx.db
        .spawn_tracked("listings.brandCount", SHORT, async move {
            bump_brand_count(&db, &slug, delta).await;
        });
}

fn spawn_warm(cx: &Cx, texts: Vec<String>) {
    let task = cx.clone();
    cx.db
        .spawn_tracked("listings.warmTranslations", LONG, async move {
            let translator = Translator::shared(task.db.clone(), &task.config);
            translator.warm_translations(&texts).await;
        });
}

/// Without the photo process no photo can be shown to the model: it judges the words.
struct NoPhotos;

impl Pixels for NoPhotos {
    async fn thumbnail(&self, _: &[u8]) -> Result<Vec<u8>, PhotoError> {
        tracing::warn!("[ai-moderation] a photo was not judged: there is no photo process");
        Err(PhotoError::Unavailable("no photo process".to_owned()))
    }
}

async fn moderate(cx: &Cx, id: &str) {
    let clients = GeminiClients::new(AiEnv::new(cx.config.clone()));
    let ai = clients.get_gemini();
    // Nobody waits for this one, so it never takes the last free place.
    match Photos::installed().map(Photos::for_timers) {
        Some(photos) => moderate_listing_by_id(cx, ai, &photos, id).await,
        None => moderate_listing_by_id(cx, ai, &NoPhotos, id).await,
    }
}

/// The takedown checks, then the photo pass, which may release a photo-held row: a hold they write ends that first.
async fn checks(cx: &Cx, id: &str, images: bool, lane: PhotoCheckLane) {
    tokio::join!(moderate(cx, id), async {
        if images {
            index_and_check_provenance(cx, id).await;
        }
    });
    if images {
        photo_pass_by_id(cx, id, lane, &PhotoPassOptions::default()).await;
    }
}

fn lane(imported_or_sync: bool) -> PhotoCheckLane {
    if imported_or_sync {
        PhotoCheckLane::Sweep
    } else {
        PhotoCheckLane::Pass
    }
}

async fn purge(cx: &Cx, id: &str, home: bool) {
    let mut pages = eno_bridge::Purge::default();
    pages.path(&format!("/listings/{id}"));
    if home {
        pages.path("/");
    }
    cx.bridge.refresh(&cx.db, pages).await;
}

/// `purgeTeacherPages`: `row` is the profile's district when the caller has read it. It never fails.
async fn purge_teacher_pages(
    cx: &Cx,
    listing_id: &str,
    op: &str,
    row: Option<Option<(Option<String>, Option<String>)>>,
) {
    let row = match row {
        Some(row) => row,
        None => sqlx::query_as::<_, (Option<String>, Option<String>)>(
            r#"SELECT "currentDistrictKey", "currentDistrict" FROM "TeacherProfile" WHERE "listingId" = $1"#,
        )
        .bind(listing_id)
        .fetch_optional(&cx.db)
        .await
        .unwrap_or_else(|error| {
            tracing::error!(op, listing_id, error = %DbError::from(error), "teacherRow");
            None
        }),
    };
    let row = row
        .as_ref()
        .map(|(key, district)| (key.as_deref(), district.as_deref()));
    revalidate_teacher_pages(cx, None, &district_pages_of(row)).await;
}

// ── Gates of a move back to active ──────────────────────────────────────────────

/// What a revive has read of the row.
struct Revive {
    status: String,
    seller_id: String,
    listing_type: String,
    owner_id: Option<Uuid>,
    enforcement_state: Option<String>,
    owner_email: Option<String>,
    verified: bool,
    subcategory_slug: Option<String>,
    attributes: Option<String>,
    verification_method: Option<String>,
    category_slug: String,
    title: String,
    description: String,
    location: String,
    district: Option<String>,
    city: String,
}

const REVIVE_SELECT: &str = r#"SELECT l.status, l."sellerId", l."listingType", s."ownerId", p."enforcementState", p.email,
    l.verified, l."subcategorySlug", l.attributes, l."verificationMethod", c.slug AS "categorySlug", l.title, l.description,
    l.location, l.district, l.city, l."postedAt", l."sellerTrustScore", l.featured, l.views, l."contactCount"
    FROM "Listing" l JOIN "Seller" s ON s.id = l."sellerId" LEFT JOIN "Profile" p ON p.id = s."ownerId"
    JOIN "Category" c ON c.id = l."categoryId" WHERE l.id = $1"#;

impl Revive {
    fn of(row: &sqlx::postgres::PgRow) -> Result<Self, DbError> {
        Ok(Self {
            status: row.try_get("status")?,
            seller_id: row.try_get("sellerId")?,
            listing_type: row.try_get("listingType")?,
            owner_id: row.try_get("ownerId")?,
            enforcement_state: row.try_get("enforcementState")?,
            owner_email: row.try_get("email")?,
            verified: row.try_get("verified")?,
            subcategory_slug: row.try_get("subcategorySlug")?,
            attributes: row.try_get("attributes")?,
            verification_method: row.try_get("verificationMethod")?,
            category_slug: row.try_get("categorySlug")?,
            title: row.try_get("title")?,
            description: row.try_get("description")?,
            location: row.try_get("location")?,
            district: row.try_get("district")?,
            city: row.try_get("city")?,
        })
    }

    fn held(&self) -> Option<&'static str> {
        enforcement_refusal(self.enforcement_state.as_deref())
    }
}

fn enforcement_refusal(state: Option<&str>) -> Option<&'static str> {
    let state = normalize_state(state);
    blocks_posting(state).then_some(if state == EnforcementState::Suspended {
        "account_suspended"
    } else {
        "account_held"
    })
}

struct Licence {
    desk: Vec<String>,
    /// Whether the write carries the licence guard.
    guard: bool,
}

/// The gates of a sold or hidden row going back on, in the TypeScript's order.
async fn revive_gates(
    cx: &Cx,
    row: &Revive,
    decision: Option<Decision>,
) -> Result<Result<Licence, Refusal>, Error> {
    if is_review_seat_email(row.owner_email.as_deref()) {
        return refused(403, "review_seat_listing");
    }
    if identity_gate_enforced(cx.config.get("IDENTITY_GATE_ENFORCED")) {
        let decision = match decision {
            Some(decision) => decision,
            None => seller_publish_decision(cx, row.owner_id, false, None).await?,
        };
        if let Decision::Refused(code) = decision {
            return refused(403, code.as_str());
        }
    }
    let cap = released_charge_gate(&cx.db, row.owner_id, &row.seller_id).await?;
    if cap.is_some_and(|cap| cap.remaining <= 0) {
        return refused(403, "released_charge_listing_cap");
    }
    let sub = row.subcategory_slug.as_deref();
    let mut licence = Licence {
        desk: Vec::new(),
        guard: row.verified,
    };
    if row.verified && sub.is_some() && is_licence_check_slot(&row.category_slug, sub) {
        licence.desk = desk_ids(cx).await?;
        licence.guard = true;
        let facts = LicenceRow {
            category_slug: &row.category_slug,
            subcategory_slug: sub,
            seller_id: &row.seller_id,
            attributes: row.attributes.as_deref(),
            verification_method: row.verification_method.as_deref(),
        };
        if !licence_cleared(&facts, licence.desk.contains(&row.seller_id)) {
            return refused(409, "licence_check_required");
        }
    }
    let hiring = !row.category_slug.is_empty()
        && is_hiring_post(Some(&row.category_slug), Some(&row.listing_type));
    if hiring {
        let texts = JobTexts {
            title: Some(&row.title),
            description: Some(&row.description),
            attributes: row.attributes.as_deref(),
            location: Some(&row.location),
            district: row.district.as_deref(),
            city: Some(&row.city),
        };
        let place = DetailRowPlace {
            category_slug: &row.category_slug,
            subcategory_slug: sub,
            listing_type: Some(&row.listing_type),
        };
        if let Some(problem) = job_problem(texts, place) {
            return job_refusal(&problem);
        }
    }
    Ok(Ok(licence))
}

/// `REACTIVATION_SALE_RESET` and the verdict a hidden row kept.
const SALE_RESET: &str = r#", "soldAt" = NULL, "soldChannel" = NULL, "soldToProfileId" = NULL, "soldPlatform" = NULL,
    "salePrice" = NULL, "saleConfirmedAt" = NULL, "saleDeclinedAt" = NULL, "saleBuyerHistory" = NULL,
    "saleConfirmPromptedAt" = NULL, "marketPosition" = NULL"#;

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Prior {
    status: String,
    sold_at: Option<DbTime>,
    updated_at: DbTime,
    listing_type: String,
}

/// `setStatusCore`: `active`, `sold` or `hidden`. `decision`: a batch has asked the identity gate once already.
///
/// # Errors
/// The database, the desks, or a gate that could not be asked.
pub async fn set_status(
    cx: &Cx,
    id: &str,
    status: &str,
    meta: Option<SoldMeta>,
    decision: Option<PublishDecision>,
) -> Result<Result<String, Refusal>, Error> {
    if !["active", "sold", "hidden"].contains(&status) {
        return refused(400, "invalid_status");
    }
    let mut listing_type: Option<String> = None;
    let mut read_status: Option<String> = None;
    let mut licence = Licence {
        desk: Vec::new(),
        guard: false,
    };
    if status == "active" {
        let row = sqlx::query(REVIVE_SELECT)
            .bind(id)
            .fetch_optional(&cx.db)
            .await
            .map_err(DbError::from)?;
        let row = row.as_ref().map(Revive::of).transpose()?;
        if let Some(row) = &row {
            listing_type = Some(row.listing_type.clone());
            read_status = Some(row.status.clone());
            if row.status == LISTING_REMOVED {
                return refused(404, "not_found");
            }
            if row.status != "active" {
                if let Some(held) = row.held() {
                    return refused(403, held);
                }
                licence = match revive_gates(cx, row, decision).await? {
                    Ok(licence) => licence,
                    Err(refusal) => return Ok(Err(refusal)),
                };
            }
        }
    }
    let prior: Option<Prior> = if status == "active" {
        None
    } else {
        sqlx::query_as(
            r#"SELECT status, "soldAt", "updatedAt", "listingType" FROM "Listing" WHERE id = $1"#,
        )
        .bind(id)
        .fetch_optional(&cx.db)
        .await
        .map_err(DbError::from)?
    };
    if let Some(prior) = &prior {
        listing_type = Some(prior.listing_type.clone());
        if prior.status == LISTING_REMOVED {
            return refused(404, "not_found");
        }
    }
    let teacher = listing_type.as_deref() == Some(TEACHER_LISTING_TYPE);
    if status == "sold" && teacher {
        return refused(400, "invalid_status");
    }
    let was_sold = prior.as_ref().filter(|prior| prior.status == "sold");
    if status == "sold" && was_sold.is_some() && meta.is_none() {
        // Nothing to write, but a re-send repairs a row whose purge or index failed.
        purge(cx, id, false).await;
        spawn_reindex(cx, id);
        return Ok(Ok(status.to_owned()));
    }

    let now = DbTime::now();
    // updatedAt: the next push but one.
    let mut q: QueryBuilder<Postgres> = QueryBuilder::new(r#"UPDATE "Listing" AS l SET status = "#);
    q.push_bind(status.to_owned());
    q.push(r#", "updatedAt" = "#).push_bind(now);
    if status == "active" {
        q.push(r#", "availabilityConfirmedAt" = "#).push_bind(now);
        q.push(SALE_RESET);
    } else if status == "sold" {
        match &meta {
            None => {
                let sold_at = prior.as_ref().and_then(|p| p.sold_at).unwrap_or(now);
                q.push(r#", "soldAt" = "#).push_bind(sold_at);
            }
            Some(meta) => {
                let sold_at = match was_sold {
                    Some(was) => was.sold_at.unwrap_or(was.updated_at),
                    None => prior.as_ref().and_then(|p| p.sold_at).unwrap_or(now),
                };
                let external = meta.channel.as_deref() == Some("external");
                let buyer = meta.buyer_profile_id.as_deref();
                let channel = if external {
                    Some("external")
                } else {
                    buyer.filter(|b| !b.is_empty()).map(|_| "eno")
                };
                q.push(r#", "soldAt" = "#).push_bind(sold_at);
                q.push(r#", "soldChannel" = "#).push_bind(channel);
                q.push(r#", "soldToProfileId" = "#)
                    .push_bind(buyer.filter(|_| !external).map(str::to_owned))
                    .push("::uuid");
                q.push(r#", "soldPlatform" = "#)
                    .push_bind(meta.platform.clone().filter(|_| external));
                if let Some(sale) = &meta.sale {
                    q.push(r#", "salePrice" = "#).push_bind(sale.sale_price);
                    q.push(r#", "saleConfirmedAt" = "#)
                        .push_bind(sale.sale_confirmed_at);
                    q.push(r#", "saleDeclinedAt" = "#)
                        .push_bind(sale.sale_declined_at);
                    q.push(r#", "saleBuyerHistory" = "#)
                        .push_bind(sale.sale_buyer_history.clone());
                    q.push(r#", "saleConfirmPromptedAt" = "#)
                        .push_bind(sale.sale_confirm_prompted_at);
                }
            }
        }
    } else if let Some(was) = was_sold.filter(|was| was.sold_at.is_none()) {
        // The write restamps `updatedAt`, the only time there is of this sale.
        q.push(r#", "soldAt" = "#).push_bind(was.updated_at);
    }

    q.push(" WHERE l.id = ").push_bind(id.to_owned());
    q.push(" AND l.status <> ").push_bind(LISTING_REMOVED);
    let expect = meta.as_ref().and_then(|m| m.expect.as_ref());
    match expect {
        Some(facts) => push_facts_unchanged(&mut q, facts),
        None if status == "active" => {
            if let Some(read) = read_status.as_deref().filter(|s| !s.is_empty()) {
                q.push(" AND l.status = ").push_bind(read.to_owned());
            }
        }
        None => {}
    }
    let revive = status == "active"
        && read_status
            .as_deref()
            .is_some_and(|read| !read.is_empty() && read != "active");
    if revive && licence.guard {
        q.push(" AND ");
        push_licence_cleared(&mut q, "l", &licence.desk);
    }
    let written = q
        .build()
        .execute(cx.db.one_write())
        .await
        .map_err(DbError::from)?;
    if written.rows_affected() == 0 {
        return refused(404, "not_found");
    }

    if revive {
        spawn_withdraw(cx, id);
    }
    // The home page only for a live listing that is taken down; a teacher's own purge covers it.
    let home =
        !teacher && prior.as_ref().is_some_and(|p| p.status == "active") && status != "active";
    purge(cx, id, home).await;
    spawn_reindex(cx, id);
    if status == "active" {
        let (db, id) = (cx.db.clone(), id.to_owned());
        cx.db.spawn_tracked("ranking.recompute", SHORT, async move {
            recompute_rank_score_for_listing(&db, &id).await;
        });
    }
    spawn_event(
        cx,
        ListingEvent::StatusChanged,
        id,
        None,
        Some(json!({ "status": status })),
    );
    if teacher && status != "sold" {
        let shown = if status == "active" { "live" } else { "hidden" };
        sqlx::query(
            r#"UPDATE "TeacherProfile" SET status = $2, "updatedAt" = $3 WHERE "listingId" = $1 AND status IN ('live', 'hidden')"#,
        )
        .bind(id)
        .bind(shown)
        .bind(DbTime::now())
        .execute(cx.db.one_write())
        .await
        .map_err(DbError::from)?;
        purge_teacher_pages(cx, id, "listings.status", None).await;
    }
    Ok(Ok(status.to_owned()))
}

/// `confirmCore`, "still available": the answer says whether the listing was bumped. `profile_id`: the owner, who earns the day.
///
/// # Errors
/// The database, the desks, or a gate that could not be asked.
pub async fn confirm(cx: &Cx, id: &str, profile_id: Uuid) -> Result<Result<bool, Refusal>, Error> {
    let now = DbTime::now();
    let found = sqlx::query(REVIVE_SELECT)
        .bind(id)
        .fetch_optional(&cx.db)
        .await
        .map_err(DbError::from)?;
    let Some(found) = found else {
        return refused(404, "not_found");
    };
    let row = Revive::of(&found)?;
    if row.status == LISTING_REMOVED {
        return refused(404, "not_found");
    }
    // Held or suspended: every confirm, not only a revive.
    if let Some(held) = row.held() {
        return refused(403, held);
    }
    let inactive = row.status != "active";
    let licence = if inactive {
        match revive_gates(cx, &row, None).await? {
            Ok(licence) => licence,
            Err(refusal) => return Ok(Err(refusal)),
        }
    } else {
        Licence {
            desk: Vec::new(),
            guard: false,
        }
    };
    let posted: DbTime = found.try_get("postedAt").map_err(DbError::from)?;
    let bump = can_bump(posted.millis(), now.millis());

    // updatedAt: the push right below.
    let mut q: QueryBuilder<Postgres> = QueryBuilder::new(
        r#"UPDATE "Listing" AS l SET status = 'active', "availabilityConfirmedAt" = "#,
    );
    q.push_bind(now);
    q.push(r#", "updatedAt" = "#).push_bind(now);
    if inactive {
        q.push(SALE_RESET);
    }
    if bump {
        let input = BrowseInput {
            trust: f64::from(
                found
                    .try_get::<i32, _>("sellerTrustScore")
                    .map_err(DbError::from)?,
            ),
            posted_ms: now.millis(),
            featured: found.try_get("featured").map_err(DbError::from)?,
            views: found.try_get("views").map_err(DbError::from)?,
            contacts: found.try_get("contactCount").map_err(DbError::from)?,
        };
        q.push(r#", "postedAt" = "#).push_bind(now);
        q.push(r#", "rankScore" = "#)
            .push_bind(browse_rank_score(&input, now.millis()));
    }
    q.push(" WHERE l.id = ").push_bind(id.to_owned());
    q.push(" AND l.status <> ").push_bind(LISTING_REMOVED);
    q.push(" AND l.status = ").push_bind(row.status.clone());
    if inactive && licence.guard {
        q.push(" AND ");
        push_licence_cleared(&mut q, "l", &licence.desk);
    }
    let written = q
        .build()
        .execute(cx.db.one_write())
        .await
        .map_err(DbError::from)?;
    if written.rows_affected() == 0 {
        return refused(404, "not_found");
    }
    if inactive {
        spawn_withdraw(cx, id);
        purge(cx, id, false).await;
        spawn_reindex(cx, id);
        spawn_event(
            cx,
            ListingEvent::StatusChanged,
            id,
            None,
            Some(json!({ "status": "active" })),
        );
    }
    let db = cx.db.clone();
    cx.db
        .spawn_tracked("listings.recordEngagement", SHORT, async move {
            if let Err(error) = record_engagement(&db, profile_id).await {
                tracing::error!(op = "listings.recordEngagement", %error);
            }
        });
    Ok(Ok(bump))
}

// ── Edit ────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug)]
pub struct UpdateOpts {
    /// False for a sync row: the pass strips a refused photo, the row does not fail.
    pub photo_refusal: bool,
    /// The post wizard: a hiring post's save must carry its "Apply by" day.
    pub require_apply_by: bool,
}

impl Default for UpdateOpts {
    fn default() -> Self {
        Self {
            photo_refusal: true,
            require_apply_by: false,
        }
    }
}

/// `held`: waits for the licence check. `unpublished`: a review seat's row that is not public.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Saved {
    pub held: bool,
    pub unpublished: bool,
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Current {
    title: String,
    description: String,
    district: Option<String>,
    location: String,
    city: String,
    brand_slug: Option<String>,
    model: Option<String>,
    subcategory_slug: Option<String>,
    verified: bool,
    images: String,
    video: Option<String>,
    condition: Option<String>,
    year: Option<i32>,
    listing_type: String,
    title_vi: Option<String>,
    description_vi: Option<String>,
    external_id: Option<String>,
    price: f64,
    created_at: DbTime,
    seller_id: String,
    previous_price: Option<f64>,
    price_drop_at: Option<DbTime>,
    lowest_notified_price: Option<f64>,
    price_drop_notified_at: Option<DbTime>,
    urgent_until: Option<DbTime>,
    negotiable: bool,
    salary_m: Option<i32>,
    affiliate_url: Option<String>,
    price_unit: String,
    attributes: Option<String>,
    facet_tokens: Option<String>,
    owner_email: Option<String>,
    category_slug: String,
    category_name: String,
    category_name_vi: String,
    status: String,
    verification_method: Option<String>,
    verification_notes: Option<String>,
    identity_hold: bool,
}

const CURRENT_SELECT: &str = r#"SELECT l.title, l.description, l.district, l.location, l.city, l."brandSlug", l.model,
    l."subcategorySlug", l.verified, l.images, l.video, l.condition, l.year, l."listingType", l."titleVi", l."descriptionVi",
    l."externalId", l.price, l."createdAt", l."sellerId", l."previousPrice", l."priceDropAt", l."lowestNotifiedPrice",
    l."priceDropNotifiedAt", l."urgentUntil", l.negotiable, l."salaryM", l."affiliateUrl", l."priceUnit", l.attributes,
    l."facetTokens", p.email AS "ownerEmail", c.slug AS "categorySlug", c.name AS "categoryName", c."nameVi" AS "categoryNameVi",
    l.status, l."verificationMethod", l."verificationNotes", l."identityHold"
    FROM "Listing" l JOIN "Seller" s ON s.id = l."sellerId" LEFT JOIN "Profile" p ON p.id = s."ownerId"
    JOIN "Category" c ON c.id = l."categoryId" WHERE l.id = $1"#;

/// What an edit writes: `data` of the TypeScript. An outer `None` is a column that stays.
#[derive(Default)]
struct Data {
    title: Option<String>,
    title_vi_null: bool,
    description: Option<String>,
    description_vi_null: bool,
    price: Option<f64>,
    market_position_null: bool,
    district: Option<Option<String>>,
    location: Option<String>,
    condition: Option<Option<String>>,
    negotiable: Option<bool>,
    urgent_until: Option<DbTime>,
    images: Option<String>,
    video: Option<Option<String>>,
    subcategory: Option<Option<String>>,
    listing_type: Option<String>,
    attributes: Option<Option<String>>,
    facet_tokens: Option<Option<String>>,
    city: Option<String>,
    lat: Option<Option<f64>>,
    lng: Option<Option<f64>>,
    brand: Option<Option<String>>,
    model: Option<Option<String>>,
    ranges: Ranges,
    price_unit: Option<String>,
    previous_price: Option<Option<f64>>,
    price_drop_at: Option<Option<DbTime>>,
    notified: Option<(f64, DbTime)>,
    verified: Option<bool>,
    stamp_cleared: bool,
    verification_notes: Option<Option<String>>,
    search_text: Option<String>,
}

impl Data {
    fn subcategory_after<'a>(&'a self, current: &'a Current) -> Option<&'a str> {
        match &self.subcategory {
            Some(sub) => sub.as_deref(),
            None => current.subcategory_slug.as_deref(),
        }
    }

    fn attributes_after<'a>(&'a self, current: &'a Current) -> Option<&'a str> {
        match &self.attributes {
            Some(attributes) => attributes.as_deref(),
            None => current.attributes.as_deref(),
        }
    }

    fn is_empty(&self) -> bool {
        let Self {
            title,
            title_vi_null,
            description,
            description_vi_null,
            price,
            market_position_null,
            district,
            location,
            condition,
            negotiable,
            urgent_until,
            images,
            video,
            subcategory,
            listing_type,
            attributes,
            facet_tokens,
            city,
            lat,
            lng,
            brand,
            model,
            ranges,
            price_unit,
            previous_price,
            price_drop_at,
            notified,
            verified,
            stamp_cleared,
            verification_notes,
            search_text,
        } = self;
        title.is_none()
            && !title_vi_null
            && description.is_none()
            && !description_vi_null
            && price.is_none()
            && !market_position_null
            && district.is_none()
            && location.is_none()
            && condition.is_none()
            && negotiable.is_none()
            && urgent_until.is_none()
            && images.is_none()
            && video.is_none()
            && subcategory.is_none()
            && listing_type.is_none()
            && attributes.is_none()
            && facet_tokens.is_none()
            && city.is_none()
            && lat.is_none()
            && lng.is_none()
            && brand.is_none()
            && model.is_none()
            && ranges.is_empty()
            && price_unit.is_none()
            && previous_price.is_none()
            && price_drop_at.is_none()
            && notified.is_none()
            && verified.is_none()
            && !stamp_cleared
            && verification_notes.is_none()
            && search_text.is_none()
    }

    /// The SET list, after `"updatedAt"`.
    fn push(&self, q: &mut QueryBuilder<Postgres>) {
        macro_rules! set {
            ($column:literal, $value:expr) => {
                if let Some(value) = $value {
                    q.push(concat!(", \"", $column, "\" = ")).push_bind(value);
                }
            };
        }
        set!("title", self.title.clone());
        if self.title_vi_null {
            q.push(r#", "titleVi" = NULL"#);
        }
        set!("description", self.description.clone());
        if self.description_vi_null {
            q.push(r#", "descriptionVi" = NULL"#);
        }
        set!("price", self.price);
        if self.market_position_null {
            q.push(r#", "marketPosition" = NULL"#);
        }
        set!("district", self.district.clone());
        set!("location", self.location.clone());
        set!("condition", self.condition.clone());
        set!("negotiable", self.negotiable);
        set!("urgentUntil", self.urgent_until);
        set!("images", self.images.clone());
        set!("video", self.video.clone());
        set!("subcategorySlug", self.subcategory.clone());
        set!("listingType", self.listing_type.clone());
        set!("attributes", self.attributes.clone());
        set!("facetTokens", self.facet_tokens.clone());
        set!("city", self.city.clone());
        set!("lat", self.lat);
        set!("lng", self.lng);
        set!("brandSlug", self.brand.clone());
        set!("model", self.model.clone());
        for (column, value) in &self.ranges {
            // The names are the taxonomy's own.
            q.push(format!(", \"{column}\" = "));
            push_range(q, column, *value);
        }
        set!("priceUnit", self.price_unit.clone());
        set!("previousPrice", self.previous_price);
        set!("priceDropAt", self.price_drop_at);
        if let Some((to, at)) = self.notified {
            q.push(r#", "lowestNotifiedPrice" = "#).push_bind(to);
            q.push(r#", "priceDropNotifiedAt" = "#).push_bind(at);
        }
        set!("verified", self.verified);
        if self.stamp_cleared {
            q.push(r#", "verificationMethod" = NULL, "verifiedAt" = NULL, "verifiedBy" = NULL"#);
        }
        set!("verificationNotes", self.verification_notes.clone());
        set!("searchText", self.search_text.clone());
    }
}

/// Clamped to the facet's range, so the whole columns hold it.
#[allow(clippy::cast_possible_truncation)]
fn whole(value: f64) -> i32 {
    value as i32
}

fn push_range(q: &mut QueryBuilder<Postgres>, column: &str, value: Option<f64>) {
    if matches!(column, "engineL" | "areaM2") {
        q.push_bind(value);
    } else {
        q.push_bind(value.map(whole));
    }
}

fn filed(category: &str, title: &str, description: &str) -> Option<String> {
    filed_subcategory(category, None, title, description, MARKETPLACE)
}

/// The words a comparison reads: CRLF as LF, trimmed, cut at the column's cap (UTF-16 units, a pair may be split).
fn comparable(v: &str, cap: usize) -> Vec<u16> {
    trim(&v.replace("\r\n", "\n"))
        .encode_utf16()
        .take(cap)
        .collect()
}

/// As the wizard's text input sends a value back: NFC, no line breaks.
fn as_typed(v: &str) -> String {
    trim(&nfc(v).replace(['\r', '\n'], "")).to_owned()
}

fn publish_refusal<T>(error: PublishBlocked, detail: bool) -> Result<Result<T, Refusal>, Error> {
    refused_with(
        400,
        error.code.as_str(),
        error.detail.filter(|d| detail && !d.is_empty()),
    )
}

/// The URLs of our own storage among a body's pictures, eight at most.
fn listing_images(images: &[Value], config: &Config) -> Vec<String> {
    let host = config
        .get("NEXT_PUBLIC_SUPABASE_URL")
        .unwrap_or_default()
        .trim_end_matches('/');
    images
        .iter()
        .filter(|url| is_listing_image_url(url, host))
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .take(8)
        .collect()
}

/// `updateListingCore`: only the keys that are there are touched.
///
/// # Errors
/// The database, the desks, storage that does not answer, or stored photos that are no JSON (when they must be counted).
pub async fn update(
    cx: &Cx,
    id: &str,
    body: &Map<String, Value>,
    opts: UpdateOpts,
) -> Result<Result<Saved, Refusal>, Error> {
    let current: Option<Current> = sqlx::query_as(CURRENT_SELECT)
        .bind(id)
        .fetch_optional(&cx.db)
        .await
        .map_err(DbError::from)?;
    let Some(mut current) = current else {
        return refused(404, "not_found");
    };
    current.price = float15(current.price);
    current.previous_price = current.previous_price.map(float15);
    current.lowest_notified_price = current.lowest_notified_price.map(float15);
    if current.status == LISTING_REMOVED {
        return refused(404, "not_found");
    }
    let category = current.category_slug.as_str();
    // A teacher's profile is edited through the teacher form only.
    if !is_postable_category(Some(category)) || current.listing_type == TEACHER_LISTING_TYPE {
        return refused(404, "not_found");
    }
    let mut data = Data::default();
    let now = DbTime::now();
    let get = |key: &str| body.get(key);

    let types = types_for(category);
    let allowed_type = |t: &str| types.iter().any(|known| known.as_str() == t);
    let requested = get("listingType").map(|v| trim(&to_text(Some(v))).to_owned());
    let next_type = requested
        .as_deref()
        .filter(|t| allowed_type(t))
        .unwrap_or(&current.listing_type)
        .to_owned();
    let salary_paid = pays_salary(Some(&next_type));
    let no_offers = offerless_type(Some(&next_type));
    let type_changed = next_type != current.listing_type;
    let trimmed_sub = |v: &Value| truthy(Some(v)).then(|| trim(&to_text(Some(v))).to_owned());
    let picked: Option<Option<String>> = get("subcategorySlug").map(trimmed_sub);
    let next_sub = match &picked {
        Some(sub) => sub.clone(),
        None => current.subcategory_slug.clone(),
    };
    if is_teacher_seeking_post(category, Some(&next_type), next_sub.as_deref())
        && !is_teacher_seeking_post(
            category,
            Some(&current.listing_type),
            current.subcategory_slug.as_deref(),
        )
    {
        return refused(400, "teacher_profile_instead");
    }
    // Only a job posted here and paid by the month takes its price from the salary.
    let derives = salary_paid
        && current.affiliate_url.is_none()
        && (type_changed || current.price_unit == "VND/month");

    let title = get("title").map(|v| text_of(v, 140.0));
    let description = get("description").map(|v| text_of(v, 5000.0));
    let contact_name = get("contactName").map(|v| text_of(v, 80.0));

    if let (Some(title), Some(raw)) = (&title, get("title")) {
        if utf16_len(title) < 3 {
            return refused(400, "title_too_short");
        }
        // An unchanged title over the cap is not cut again.
        let uncut = as_typed(&to_text(Some(raw)));
        let stored = as_typed(&current.title);
        if utf16_len(&uncut) <= 140 || uncut != stored {
            data.title = Some(title.clone());
            data.title_vi_null = as_typed(title) != stored;
        }
    }
    if let Some(description) = &description {
        data.description = Some(description.clone());
        data.description_vi_null =
            comparable(description, 5000) != comparable(&current.description, 5000);
    }
    if [&title, &description, &contact_name]
        .iter()
        .any(|t| contains_phone_number(t.as_deref().unwrap_or_default()))
    {
        return refused(400, "no_phone_in_listing");
    }

    if let Some(raw) = get("price").filter(|_| !salary_paid) {
        let price = to_number(Some(raw));
        if !price.is_finite() || !(0.0..=1e12).contains(&price) {
            return refused(400, "invalid_price");
        }
        data.price = Some(price);
        data.market_position_null = true;
    }
    if let Some(v) = get("district") {
        let district = truthy_text(Some(v), 80.0);
        let shown = district.clone().filter(|d| !d.is_empty());
        data.location = Some(shown.unwrap_or_else(|| current.location.clone()));
        data.district = Some(district);
    }
    let conditions = stores_condition(Some(category));
    if let Some(v) = get("condition") {
        data.condition = Some(
            (truthy(Some(v)) && conditions)
                .then(|| cut_text(&canonical_condition(&to_text(Some(v))), 60.0)),
        );
    }
    if !conditions && current.condition.is_some() {
        data.condition = Some(None);
    }
    if let Some(v) = get("negotiable") {
        data.negotiable = Some(category != SERVICES && !no_offers && truthy(Some(v)));
    }
    let urgent_now = current.urgent_until.is_some_and(|until| until > now);
    if let Some(v) = get("urgent") {
        if *v == Value::Bool(true) || v.as_str() == Some("true") {
            let gate =
                activate_urgent_gate(&cx.db, id, &current.seller_id, current.urgent_until, now)
                    .await?;
            match gate {
                UrgentGate::Quota => return refused(409, "urgent_quota"),
                UrgentGate::Activate { until } => {
                    data.urgent_until = Some(until);
                    if !no_offers {
                        data.negotiable = Some(true);
                    }
                }
                // A running one is not renewed, and one that cools down does not fail the edit.
                UrgentGate::AlreadyActive | UrgentGate::Cooldown => {}
            }
        } else if urgent_now {
            data.urgent_until = Some(now);
        }
    }
    // A fixed price ends the urgent run; a job was never negotiable, so its run stays.
    if !no_offers && data.negotiable == Some(false) && data.urgent_until.is_none() && urgent_now {
        data.urgent_until = Some(now);
    }
    if no_offers && current.negotiable {
        data.negotiable = Some(false);
    }

    let in_category = |sub: &str| subcategories_for(category).iter().any(|s| s.slug == sub);
    let subcategory_edit: Option<Option<String>> = picked.filter(|sub| match sub.as_deref() {
        None => true,
        Some(sub) => {
            current.subcategory_slug.as_deref() == Some(sub)
                || (is_postable_subcategory(category, Some(sub), MARKETPLACE) && in_category(sub))
        }
    });
    let subcategory_next = match &subcategory_edit {
        Some(sub) => sub.clone(),
        None => current.subcategory_slug.clone(),
    };
    let filed_now = current
        .subcategory_slug
        .clone()
        .or_else(|| filed(category, &current.title, &current.description));
    let title_next = get("title")
        .and_then(Value::as_str)
        .unwrap_or(&current.title);
    let filed_next = subcategory_next.or_else(|| {
        let description = get("description")
            .and_then(Value::as_str)
            .unwrap_or(&current.description);
        filed(category, title_next, description)
    });
    let angles = AngleOpts {
        imported: is_one_photo_import(current.external_id.as_deref()),
        subcategory_slug: filed_next.as_deref(),
        title: Some(title_next),
    };
    let new_images = get("images").and_then(Value::as_array);
    // A move to a shelf that asks for more photos is held to them without `images`.
    if new_images.is_none()
        && (filed_next != filed_now || title_next != current.title)
        && min_photos_for(Some(category), filed_next.as_deref(), Some(title_next))
            > min_photos_for(Some(category), filed_now.as_deref(), Some(&current.title))
    {
        let stored = Some(current.images.as_str()).filter(|s| !s.is_empty());
        let stored = js_compat::json::parse(stored.unwrap_or("[]"))?;
        let stored: Vec<String> = stored
            .as_array()
            .map(|items| items.iter().map(|v| to_text(Some(v))).collect())
            .unwrap_or_default();
        if let Err(error) = assert_enough_angles(&stored, Some(category), angles) {
            return publish_refusal(error, false);
        }
    }
    if let Some(sent) = new_images {
        let images = listing_images(sent, &cx.config);
        if let Err(error) = assert_enough_angles(&images, Some(category), angles) {
            return publish_refusal(error, true);
        }
        if opts.photo_refusal {
            let screened = Screened {
                category,
                subcategory: current.subcategory_slug.as_deref(),
                seller_id: &current.seller_id,
                listing_id: Some(id),
                existing: Some(&current.images),
            };
            if let Err(error) = assert_no_refused_photos(cx, &images, &screened).await {
                return publish_refusal(error, true);
            }
        }
        data.images = Some(stringify(&images)?);
    }
    // The old clip goes only after the write.
    let mut evict: Option<String> = None;
    if let Some(v) = get("video") {
        let old = current.video.clone().filter(|url| !url.is_empty());
        match parse_video_field(Some(v), &cx.config) {
            VideoField::Clear => {
                data.video = Some(None);
                evict = old;
            }
            VideoField::Set(url) => {
                evict = old.filter(|old| *old != url);
                data.video = Some(Some(url));
            }
            VideoField::Ignore => {}
        }
    }

    if subcategory_edit.is_some() {
        data.subcategory = subcategory_edit;
    }
    // Words that name a licence aisle file the row there, by the title only.
    if category == VISA_CATEGORY_SLUG
        && !is_licence_check_slot(category, data.subcategory_after(&current))
    {
        let title = data.title.as_deref().unwrap_or(&current.title);
        let aisle = LICENCE_CHECK_SUBCATEGORIES
            .into_iter()
            .find(|a| in_category(a) && subcategory_matches_text(category, a, title));
        if let Some(aisle) = aisle {
            data.subcategory = Some(Some(aisle.to_owned()));
        }
    }
    // A Wanted ad is never in a licence aisle.
    let catch_all = SUBCATEGORY_FALLBACK
        .iter()
        .find(|(c, _)| *c == category)
        .map(|(_, sub)| *sub);
    if let Some(catch_all) = catch_all
        && next_type == "wanted"
        && is_licence_check_slot(category, data.subcategory_after(&current))
    {
        data.subcategory = Some(Some(catch_all.to_owned()));
    }
    data.listing_type = requested.filter(|t| allowed_type(t));
    if let Some(sent) = get("attributes") {
        let sub = data.subcategory_after(&current).map(str::to_owned);
        let clean = without_inapplicable_price_basis(
            sanitize_attributes(Some(sent)).as_deref(),
            category,
            sub.as_deref(),
        );
        data.attributes = Some(
            with_derived_attributes(cx, clean, &current.seller_id, category, sub.as_deref())
                .await?,
        );
    }
    let tokens = seller_facet_tokens(
        current.facet_tokens.as_deref(),
        get("attributes"),
        SellerFacetPlace {
            category_slug: category,
            subcategory_slug: data.subcategory_after(&current),
            listing_type: Some(&next_type),
        },
        Some(SellerFacetPlace {
            category_slug: category,
            subcategory_slug: current.subcategory_slug.as_deref(),
            listing_type: Some(&current.listing_type),
        }),
    );
    data.facet_tokens = match tokens {
        TokenWrite::Keep => None,
        TokenWrite::Null => Some(None),
        TokenWrite::Set(tokens) => Some(Some(tokens)),
    };
    data.city = truthy_text(get("city"), 80.0);
    data.lat = get("lat").map(|v| parse_geo_coord(Some(v), 90.0));
    data.lng = get("lng").map(|v| parse_geo_coord(Some(v), 180.0));

    let mut brand_change: Option<(Option<String>, Option<String>)> = None;
    if let Some(v) = get("brand").filter(|_| category_has_brand(Some(category))) {
        let raw = if truthy(Some(v)) {
            to_text(Some(v))
        } else {
            String::new()
        };
        let next = if trim(&raw).is_empty() {
            None
        } else {
            resolve_brand(&cx.db, &raw).await.ok().flatten()
        };
        if next != current.brand_slug {
            if next.is_none() {
                data.model = Some(None);
            }
            data.brand = Some(next.clone());
            brand_change = Some((current.brand_slug.clone(), next));
        }
    }
    if let Some(v) = get("model").filter(|_| category_has_brand(Some(category))) {
        // `??`: a brand this edit cleared falls back to the old one.
        let brand = data
            .brand
            .clone()
            .flatten()
            .or_else(|| current.brand_slug.clone());
        data.model = Some(if brand.is_some_and(|b| !b.is_empty()) {
            truthy_text(Some(v), 60.0).filter(|m| !m.is_empty())
        } else {
            None
        });
    }
    data.ranges = clamp_range_facets(category, current.subcategory_slug.as_deref(), body, true);
    // A `price` of a job without `salaryM` states the monthly salary.
    if let Some(price) = get("price")
        && derives
        && !data.ranges.contains_key("salaryM")
    {
        data.ranges
            .insert("salaryM", salary_m_from_price(price, category));
    }
    // The unit follows the intent across the job and the rent boundary, and a rent's period when it moves.
    if type_changed && !salary_paid && pays_salary(Some(&current.listing_type)) {
        data.ranges.insert("salaryM", None);
        if urgent_now && data.urgent_until.is_none() {
            data.urgent_until = Some(now);
        }
    }
    let as_value = |text: Option<&str>| text.map_or(Value::Null, Value::from);
    let period = rental_period_of(&as_value(data.attributes_after(&current)));
    let period_moved = next_type == "rent"
        && data.attributes.is_some()
        && period != rental_period_of(&as_value(current.attributes.as_deref()));
    let rent_crossed = (next_type == "rent") != (current.listing_type == "rent");
    let job_crossed = type_changed && salary_paid != pays_salary(Some(&current.listing_type));
    if job_crossed || rent_crossed || period_moved {
        data.price_unit = Some(
            listing_money_for(MoneyInput {
                category_slug: category,
                subcategory_slug: current.subcategory_slug.as_deref(),
                listing_type: Some(&next_type),
                rental_period: period,
                price_basis: None,
            })
            .price_unit,
        );
    }
    // A service's unit is stamped again on every edit, and its `priceBasis` answer mirrors it.
    if category == SERVICES
        && matches!(next_type.as_str(), "service" | "wanted")
        && SERVICE_UNITS.contains(&current.price_unit.as_str())
    {
        let sub = data.subcategory_after(&current).map(str::to_owned);
        let sent_basis = data
            .attributes
            .as_ref()
            .and_then(|a| service_price_basis_of(&as_value(a.as_deref())));
        let basis =
            sent_basis.unwrap_or_else(|| service_price_basis_of_unit(Some(&current.price_unit)));
        let unit = listing_money_for(MoneyInput {
            category_slug: category,
            subcategory_slug: sub.as_deref(),
            listing_type: Some(&next_type),
            rental_period: None,
            price_basis: Some(basis),
        })
        .price_unit;
        if unit != *data.price_unit.as_ref().unwrap_or(&current.price_unit) {
            data.price_unit = Some(unit.clone());
        }
        let attributes = data.attributes_after(&current).map(str::to_owned);
        let asked = service_price_basis_applies(category, sub.as_deref())
            .then(|| service_price_basis_of_unit(Some(&unit)));
        let mirrored = with_price_basis(&as_value(attributes.as_deref()), asked);
        if mirrored != attributes {
            data.attributes = Some(mirrored);
        }
    }
    // A job's price is its salary.
    if derives && (data.ranges.contains_key("salaryM") || get("price").is_some() || type_changed) {
        let salary = match data.ranges.get("salaryM") {
            Some(salary) => *salary,
            None => current.salary_m.map(f64::from),
        };
        let derived = salary_price_for(salary);
        #[allow(clippy::float_cmp)]
        if derived != current.price {
            data.price = Some(derived);
            data.market_position_null = true;
        }
    }

    // ⛔ The licence check, after every block that writes attributes.
    let was_aisle = is_licence_check_slot(category, current.subcategory_slug.as_deref());
    let licence_sub = data.subcategory_after(&current).map(str::to_owned);
    let in_aisle = is_licence_check_slot(category, licence_sub.as_deref());
    let mut licence_held = false;
    if was_aisle || in_aisle {
        let base = data.attributes_after(&current).map(str::to_owned);
        if !in_aisle {
            let stripped = without_provider_licence(&as_value(base.as_deref()));
            if stripped != base {
                data.attributes = Some(stripped);
            }
            data.stamp_cleared = true;
            data.verification_notes = Some(None);
            // A live row the check had not cleared does not stay live on its way out.
            if current.verified {
                let desk = desk_ids(cx).await?.contains(&current.seller_id)
                    || is_licence_whitelisted(
                        Some(&current.seller_id),
                        current.subcategory_slug.as_deref(),
                    );
                let facts = LicenceRow {
                    category_slug: category,
                    subcategory_slug: current.subcategory_slug.as_deref(),
                    seller_id: &current.seller_id,
                    attributes: current.attributes.as_deref(),
                    verification_method: current.verification_method.as_deref(),
                };
                if !licence_cleared(&facts, desk) {
                    data.verified = Some(false);
                    licence_held = true;
                }
            }
        } else {
            let desk = desk_ids(cx).await?.contains(&current.seller_id)
                || is_licence_whitelisted(Some(&current.seller_id), licence_sub.as_deref());
            let stored = provider_licence_of(&as_value(current.attributes.as_deref()));
            let sent = get("attributes").and_then(provider_licence_from_input);
            let moved = licence_sub != current.subcategory_slug;
            let next: Option<ProviderLicence> = match sent {
                Some(sent) => {
                    (!sent.legal_name.is_empty() || !sent.licence_no.is_empty()).then_some(sent)
                }
                None => stored.clone(),
            };
            let both = next
                .as_ref()
                .is_some_and(|n| !n.legal_name.is_empty() && !n.licence_no.is_empty());
            if !desk && (get("attributes").is_some() || moved) && !both {
                return refused(400, "provider_licence_required");
            }
            let changed = moved || !same_provider_licence(next.as_ref(), stored.as_ref());
            // Screened only when changed: what was approved is not judged again on every title fix.
            if let Some(next) = next.as_ref().filter(|_| changed)
                && let Some(problem) = provider_licence_problems(Some(next), licence_sub.as_deref())
                    .into_iter()
                    .next()
            {
                return refused_with(
                    400,
                    "provider_licence_invalid",
                    Some(problem_detail(&problem)),
                );
            }
            if data.attributes.is_some() || get("attributes").is_some() {
                data.attributes = Some(with_provider_licence(
                    &as_value(base.as_deref()),
                    next.as_ref(),
                ));
            }
            if changed {
                data.stamp_cleared = true;
                data.verification_notes = Some(None);
            }
            let attributes = data.attributes_after(&current);
            let method = current.verification_method.as_deref().filter(|_| !changed);
            let facts = LicenceRow {
                category_slug: category,
                subcategory_slug: licence_sub.as_deref(),
                seller_id: &current.seller_id,
                attributes,
                verification_method: method,
            };
            licence_held = !licence_cleared(&facts, desk);
            if licence_held && (!data.is_empty() || current.verified) {
                data.verified = Some(false);
                let mark = licence_held_mark(
                    current.verified,
                    current.identity_hold,
                    current.verification_notes.as_deref(),
                );
                data.verification_notes = Some(mark.map(str::to_owned));
            }
        }
    }

    let seat = is_review_seat_email(current.owner_email.as_deref());
    let public = matches!(current.status.as_str(), "active" | "sold")
        && data.verified.unwrap_or(current.verified);
    let saved = Saved {
        held: !seat && licence_held,
        unpublished: seat && !public,
    };
    if data.is_empty() {
        return Ok(Ok(saved));
    }

    // The content screen, over every text this edit writes.
    let attribute_texts = screened_values(data.attributes.as_ref().and_then(Option::as_deref));
    if let Err(error) = assert_clean_contact_name(contact_name.as_deref()) {
        return publish_refusal(error, false);
    }
    let brand_text = get("brand").map(|v| {
        if v.is_null() {
            String::new()
        } else {
            to_text(Some(v))
        }
    });
    let mut texts: Vec<Option<&str>> = vec![
        title.as_deref(),
        description.as_deref(),
        data.district.as_ref().and_then(Option::as_deref),
        data.condition.as_ref().and_then(Option::as_deref),
        data.model.as_ref().and_then(Option::as_deref),
        data.city.as_deref(),
        brand_text.as_deref(),
    ];
    texts.extend(attribute_texts.iter().map(|t| Some(t.as_str())));
    if let Err(error) = assert_clean_texts(&texts) {
        return publish_refusal(error, false);
    }
    let hiring = is_hiring_post(Some(category), Some(&next_type));
    let was_hiring = is_hiring_post(Some(category), Some(&current.listing_type));
    if hiring {
        // An edit that turns the post into a hiring one screens all the text it will carry.
        let all = !was_hiring;
        let texts = JobTexts {
            title: title.as_deref().or_else(|| all.then_some(&current.title)),
            description: description
                .as_deref()
                .or_else(|| all.then_some(&current.description)),
            attributes: match &data.attributes {
                Some(attributes) => attributes.as_deref(),
                None => current.attributes.as_deref().filter(|_| all),
            },
            location: data
                .location
                .as_deref()
                .or_else(|| all.then_some(&current.location)),
            district: match &data.district {
                Some(district) => district.as_deref(),
                None => current.district.as_deref().filter(|_| all),
            },
            city: data
                .city
                .as_deref()
                .or_else(|| all.then_some(&current.city)),
        };
        let place = DetailRowPlace {
            category_slug: category,
            subcategory_slug: data.subcategory_after(&current),
            listing_type: Some(&next_type),
        };
        if let Some(problem) = job_problem(texts, place) {
            return job_refusal(&problem);
        }
    }
    if hiring && current.affiliate_url.is_none() {
        let required = opts.require_apply_by;
        let sent = get("attributes");
        if sent.is_some() || (required && !was_hiring) {
            let stored = stored_apply_by(current.attributes.as_deref());
            let day = match sent {
                Some(sent) => apply_by_of(Some(sent)),
                None => stored.as_ref(),
            };
            let unchanged = stored.as_ref().filter(|_| !required);
            if let Some(code) = apply_by_problem(day, now.millis(), required, unchanged) {
                return refused_with(400, code.as_str(), Some(apply_by_detail(now.millis())));
            }
        }
    }

    // The search blob, of what the row will hold (`??`: a cleared district, brand or model falls back to the old one).
    {
        let district = data
            .district
            .clone()
            .flatten()
            .or_else(|| current.district.clone());
        let brand = data
            .brand
            .clone()
            .flatten()
            .or_else(|| current.brand_slug.clone());
        let model = data
            .model
            .clone()
            .flatten()
            .or_else(|| current.model.clone());
        let title_vi = current.title_vi.as_deref().filter(|_| !data.title_vi_null);
        let description_vi = current
            .description_vi
            .as_deref()
            .filter(|_| !data.description_vi_null);
        data.search_text = Some(build_search_text(&[
            Some(data.title.as_deref().unwrap_or(&current.title)),
            title_vi,
            Some(data.description.as_deref().unwrap_or(&current.description)),
            description_vi,
            district.as_deref(),
            Some(&current.category_name),
            Some(&current.category_name_vi),
            brand.as_deref(),
            model.as_deref(),
        ]));
    }
    // A move to another price band voids the "Good price" verdict.
    let moved = |next: &Option<Option<String>>, old: &Option<String>| {
        next.as_ref().is_some_and(|next| next != old)
    };
    if moved(&data.subcategory, &current.subcategory_slug)
        || moved(&data.brand, &current.brand_slug)
        || moved(&data.model, &current.model)
        || moved(&data.condition, &current.condition)
        || data
            .ranges
            .get("year")
            .is_some_and(|year| year.map(whole) != current.year)
        || data
            .listing_type
            .as_ref()
            .is_some_and(|t| *t != current.listing_type)
    {
        data.market_position_null = true;
    }

    let unit_changed = data.price_unit.as_deref().is_some_and(|unit| {
        price_unit_suffix(Some(unit)) != price_unit_suffix(Some(&current.price_unit))
    });
    if ((salary_paid && data.price.is_some()) || unit_changed)
        && (current.previous_price.is_some() || current.price_drop_at.is_some())
    {
        data.previous_price = Some(None);
        data.price_drop_at = Some(None);
    }
    let mut notify: Option<DropNotify> = None;
    let mut audit: Option<PriceAudit> = None;
    #[allow(clippy::float_cmp)]
    if let Some(price) = data.price.filter(|p| !salary_paid && *p != current.price) {
        let drop = DropCurrent {
            id: id.to_owned(),
            price: current.price,
            created_at: current.created_at,
            previous_price: current.previous_price,
            price_drop_at: current.price_drop_at,
            lowest_notified_price: current.lowest_notified_price,
            price_drop_notified_at: current.price_drop_notified_at,
        };
        let effects = price_change_effects(&cx.db, &drop, price).await?;
        // A change of unit is recorded but is no drop.
        if !unit_changed {
            match effects.badge {
                Badge::Keep => {}
                Badge::Clear => {
                    data.previous_price = Some(None);
                    data.price_drop_at = Some(None);
                }
                Badge::Set { previous_price, at } => {
                    data.previous_price = Some(Some(previous_price));
                    data.price_drop_at = Some(Some(at));
                    data.notified = effects.notify.as_ref().map(|n| (n.to, at));
                }
            }
            notify = effects.notify;
        }
        audit = Some(effects.audit);
    }

    // ⛔ The listing guard, when the words, the price or the intent change.
    #[allow(clippy::float_cmp)]
    let guard_changed = title.as_ref().is_some_and(|t| *t != current.title)
        || description
            .as_ref()
            .is_some_and(|d| *d != current.description)
        || data.price.is_some_and(|p| p != current.price)
        || data
            .listing_type
            .as_ref()
            .is_some_and(|t| *t != current.listing_type);
    if guard_changed {
        let listing = GuardListing {
            seller_id: current.seller_id.clone(),
            category: category.to_owned(),
            subcategory: data.subcategory_after(&current).map(str::to_owned),
            listing_type: data
                .listing_type
                .clone()
                .unwrap_or_else(|| current.listing_type.clone()),
            title: title.clone().unwrap_or_else(|| current.title.clone()),
            description: Some(
                description
                    .clone()
                    .unwrap_or_else(|| current.description.clone()),
            ),
            price: data.price.unwrap_or(current.price),
            district: match &data.district {
                Some(district) => district.clone(),
                None => current.district.clone(),
            },
            home_filed_before: Some(home_filed_as_goods(
                category,
                &current.listing_type,
                &current.title,
                None,
            )),
        };
        if let Err(error) = assert_listing_guard(cx, &listing).await {
            return publish_refusal(error, false);
        }
    }

    // ⛔ Never over a tombstone; an aisle row also only on the licence facts that were read.
    let cas = was_aisle || in_aisle;
    let mut q: QueryBuilder<Postgres> =
        QueryBuilder::new(r#"UPDATE "Listing" AS l SET "updatedAt" = "#);
    q.push_bind(DbTime::now());
    data.push(&mut q);
    q.push(" WHERE l.id = ").push_bind(id.to_owned());
    q.push(" AND l.status <> ").push_bind(LISTING_REMOVED);
    if cas {
        q.push(r#" AND l."verificationMethod" IS NOT DISTINCT FROM "#)
            .push_bind(current.verification_method.clone());
        q.push(" AND l.attributes IS NOT DISTINCT FROM ")
            .push_bind(current.attributes.clone());
        q.push(r#" AND l."subcategorySlug" IS NOT DISTINCT FROM "#)
            .push_bind(current.subcategory_slug.clone());
        if data.verification_notes.is_some() {
            q.push(" AND l.verified = ").push_bind(current.verified);
            q.push(r#" AND l."identityHold" = "#)
                .push_bind(current.identity_hold);
            q.push(r#" AND l."verificationNotes" IS NOT DISTINCT FROM "#)
                .push_bind(current.verification_notes.clone());
        }
    }
    let landed = write_edit(cx, q, audit).await?;
    if !landed {
        if cas {
            let still: Option<String> =
                sqlx::query_scalar(r#"SELECT status FROM "Listing" WHERE id = $1"#)
                    .bind(id)
                    .fetch_optional(&cx.db)
                    .await
                    .map_err(DbError::from)?;
            if still.is_some_and(|status| status != LISTING_REMOVED) {
                return refused(409, "listing_changed");
            }
        }
        return refused(404, "not_found");
    }

    after_edit(
        cx,
        id,
        &current,
        &data,
        opts,
        Edited {
            notify,
            evict,
            brand_change,
            cas,
        },
    )
    .await?;
    Ok(Ok(saved))
}

/// The write, with the price history in one transaction when there is one. False: no row matched.
async fn write_edit(
    cx: &Cx,
    mut q: QueryBuilder<Postgres>,
    audit: Option<PriceAudit>,
) -> Result<bool, Error> {
    let Some(audit) = audit else {
        let written = q
            .build()
            .execute(cx.db.one_write())
            .await
            .map_err(DbError::from)?;
        return Ok(written.rows_affected() > 0);
    };
    cx.db
        .transaction(move |tx| -> BoxFuture<'_, Result<bool, Error>> {
            Box::pin(async move {
                let written = q
                    .build()
                    .execute(&mut **tx)
                    .await
                    .map_err(DbError::from)?;
                if written.rows_affected() == 0 {
                    return Ok(false);
                }
                sqlx::query(
                    r#"INSERT INTO "PriceChange" (id, "listingId", "oldPrice", "newPrice", "createdAt") VALUES ($1, $2, $3, $4, $5)"#,
                )
                .bind(cuid())
                .bind(&audit.listing_id)
                .bind(audit.old_price)
                .bind(audit.new_price)
                .bind(DbTime::now())
                .execute(&mut **tx)
                .await
                .map_err(DbError::from)?;
                Ok(true)
            })
        })
        .await
}

struct Edited {
    notify: Option<DropNotify>,
    evict: Option<String>,
    brand_change: Option<(Option<String>, Option<String>)>,
    cas: bool,
}

/// `removeVideoIfOrphaned`: only when no listing names the clip any more. Next's `video-gc` takes a clip that this login may not delete.
async fn remove_video_if_orphaned(cx: &Cx, url: &str) {
    let named: Result<i64, _> =
        sqlx::query_scalar(r#"SELECT count(*) FROM "Listing" WHERE video = $1"#)
            .bind(url)
            .fetch_one(&cx.db)
            .await;
    match named {
        Ok(0) => {
            if !remove_listing_video_by_url(cx.storage.as_ref(), Some(url)).await {
                tracing::info!("[listings] an old clip is left to the nightly clean-up");
            }
        }
        Ok(_) => {}
        Err(error) => {
            tracing::error!(error = %DbError::from(error), "[listings] video eviction check");
        }
    }
}

async fn after_edit(
    cx: &Cx,
    id: &str,
    current: &Current,
    data: &Data,
    opts: UpdateOpts,
    edited: Edited,
) -> Result<(), Error> {
    if let Some(notify) = edited.notify {
        let scope: EditionScope = scope_of(cx)?;
        let task = cx.clone();
        cx.db.spawn_tracked("listings.priceDrop", LONG, async move {
            notify_price_drop(&task, &scope, notify).await;
        });
    }
    if let Some(url) = edited.evict {
        let task = cx.clone();
        cx.db
            .spawn_tracked("listings.evictVideo", SHORT, async move {
                remove_video_if_orphaned(&task, &url).await;
            });
    }
    if let Some((from, to)) = edited.brand_change {
        if let Some(from) = from.filter(|s| !s.is_empty()) {
            spawn_brand_count(cx, from, -1);
        }
        if let Some(to) = to.filter(|s| !s.is_empty()) {
            spawn_brand_count(cx, to, 1);
        }
    }
    // An aisle edit can hold the listing: the home page's lanes must drop it too.
    purge(cx, id, edited.cas).await;
    spawn_reindex(cx, id);
    spawn_event(cx, ListingEvent::Updated, id, None, None);

    let warm: Vec<String> = [
        (data.title.as_ref(), &current.title),
        (data.description.as_ref(), &current.description),
        (data.location.as_ref(), &current.location),
    ]
    .into_iter()
    .filter_map(|(next, old)| {
        next.filter(|next| *next != old && !next.is_empty())
            .cloned()
    })
    .collect();
    if !warm.is_empty() {
        spawn_warm(cx, warm);
    }
    // Moderation again when the photos or the words changed, then the photo pass.
    if data.images.is_some() || data.title.is_some() || data.description.is_some() {
        let images = data.images.is_some();
        let lane = lane(!opts.photo_refusal);
        let (task, id) = (cx.clone(), id.to_owned());
        cx.db.spawn_tracked("listings.checks", LONG, async move {
            checks(&task, &id, images, lane).await;
        });
    }
    Ok(())
}

// ── Create ──────────────────────────────────────────────────────────────────────

/// The storefront a listing is made for, as the caller has resolved it.
#[derive(Clone, Debug)]
pub struct CreateSeller {
    pub id: String,
    pub trust_tier: String,
    pub trust_score: i32,
    pub phone: Option<String>,
    /// Identity belongs to the owner, not the storefront.
    pub owner_id: Option<Uuid>,
}

#[derive(Clone, Debug)]
pub struct CreateCategory {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub name_vi: String,
}

/// What an import from Facebook has besides a post: the Vietnamese, and its mark.
#[derive(Clone, Debug, Default)]
pub struct Imported {
    pub title_vi: Option<String>,
    pub description_vi: Option<String>,
    /// `fb:<id>`, the `externalId`. ⛔ [`create`] writes it in its INSERT: the photo check that it starts must never see an import without
    /// it, or the import counts as the original of its photos and hides the real owner's later post.
    pub external_id: Option<String>,
}

#[derive(Clone)]
pub struct CreateInput {
    pub seller: CreateSeller,
    /// True only for a signed-out post through the web route.
    pub guest_create: bool,
    pub category: CreateCategory,
    /// Validated by the caller; stored as given, like the price.
    pub title: String,
    pub price: f64,
    pub body: Map<String, Value>,
    pub headers: HeaderMap,
    /// The visitor's address as the guard layer found it.
    pub client_ip: String,
    pub imported: Option<Imported>,
    /// The post wizard: a hiring post must carry its "Apply by" day.
    pub require_apply_by: bool,
}

/// Names no one.
impl std::fmt::Debug for CreateInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CreateInput")
    }
}

/// `PublishBlockedError`, or what went wrong.
#[derive(Debug)]
pub enum CreateError {
    Blocked(PublishBlocked),
    Failed(Error),
}

impl From<PublishBlocked> for CreateError {
    fn from(error: PublishBlocked) -> Self {
        Self::Blocked(error)
    }
}

impl From<PublishBlockCode> for CreateError {
    fn from(code: PublishBlockCode) -> Self {
        Self::Blocked(code.into())
    }
}

impl From<Error> for CreateError {
    fn from(error: Error) -> Self {
        Self::Failed(error)
    }
}

impl From<DbError> for CreateError {
    fn from(error: DbError) -> Self {
        Self::Failed(error.into())
    }
}

/// `held`: unpublished for the licence check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Created {
    pub id: String,
    pub verified: bool,
    pub held: bool,
}

fn blocked(code: PublishBlockCode, detail: String) -> CreateError {
    CreateError::Blocked(PublishBlocked::with(code, detail))
}

/// A number as JavaScript writes it into JSON.
#[allow(clippy::cast_possible_truncation)]
fn json_number(n: f64) -> Value {
    if n.fract() == 0.0 && n.abs() < 9e15 {
        Value::from(n as i64)
    } else {
        Value::from(n)
    }
}

/// `createListingCore`: build the listing, store it, and start what follows.
///
/// # Errors
/// [`CreateError::Blocked`] for every refusal; else the database, the desks or storage.
pub async fn create(cx: &Cx, input: CreateInput) -> Result<Created, CreateError> {
    let CreateInput {
        seller,
        guest_create,
        category,
        title,
        price,
        body,
        headers,
        client_ip,
        imported,
        require_apply_by,
    } = input;
    let slug = category.slug.as_str();
    let get = |key: &str| body.get(key);
    let true_of = |key: &str| body.get(key).filter(|v| truthy(Some(v)));
    if !is_postable_category(Some(slug)) {
        return Err(PublishBlockCode::CategoryNotPostable.into());
    }
    let images = get("images")
        .and_then(Value::as_array)
        .map(|sent| listing_images(sent, &cx.config))
        .unwrap_or_default();
    let video = match parse_video_field(get("video"), &cx.config) {
        VideoField::Set(url) => Some(url),
        VideoField::Clear | VideoField::Ignore => None,
    };
    let district = truthy_text(get("district"), 80.0);
    let city = truthy_text(get("city"), 80.0).unwrap_or_else(|| "Ho Chi Minh City".to_owned());
    let location = truthy_text(get("location"), 120.0).unwrap_or_else(|| {
        let district = district.clone().filter(|d| !d.is_empty());
        district.unwrap_or_else(|| city.clone())
    });
    let lat = parse_geo_coord(get("lat"), 90.0);
    let lng = parse_geo_coord(get("lng"), 180.0);

    let raw_description = true_of("description").map_or_else(String::new, |v| to_text(Some(v)));
    let description = cut_text(trim(&raw_description), 5000.0);
    // The contact name first and on its own: it is fixed in Settings, not in the listing.
    assert_clean_contact_name(truthy_text(get("contactName"), 80.0).as_deref())?;
    let fixed_price_only = slug == SERVICES;
    match assert_seller_may_publish(cx, seller.owner_id, guest_create, None).await {
        Ok(()) => {}
        Err(PublishError::Blocked(error)) => return Err(error.into()),
        Err(PublishError::Db(error)) => return Err(error.into()),
    }
    let released = released_charge_gate(&cx.db, seller.owner_id, &seller.id)
        .await?
        .map(|gate| ReleasedCharge {
            waives_restricted: gate.waives_restricted,
            remaining: gate.remaining,
        });
    let cut_vi = |text: Option<&str>, max: f64| {
        text.filter(|t| !t.is_empty())
            .map(|t| cut_text(trim(t), max))
            .filter(|t| !t.is_empty())
    };
    let title_vi = cut_vi(imported.as_ref().and_then(|i| i.title_vi.as_deref()), 140.0);
    let description_vi = cut_vi(
        imported.as_ref().and_then(|i| i.description_vi.as_deref()),
        5000.0,
    );
    let picked_text = true_of("subcategorySlug").map_or_else(String::new, |v| to_text(Some(v)));
    let picked_text = trim(&picked_text);
    let filed_for_photos = filed_subcategory(
        slug,
        Some(picked_text).filter(|s| !s.is_empty()),
        &title,
        &raw_description,
        MARKETPLACE,
    );
    assert_publishable(&PublishInput {
        trust_tier: Some(&seller.trust_tier),
        verification_status: None,
        released_charge: released,
        images: &images,
        texts: &[
            Some(&title),
            Some(&description),
            title_vi.as_deref(),
            description_vi.as_deref(),
        ],
        category_slug: Some(slug),
        subcategory_slug: filed_for_photos.as_deref(),
        lat,
        lng,
        district: district.as_deref(),
        imported: imported.is_some(),
    })?;

    let requested = get("listingType").cloned().unwrap_or(Value::Null);
    let listing_type = resolve_listing_type(slug, &requested).as_str();
    let salary_paid = pays_salary(Some(listing_type));
    let subs: Vec<&str> = subcategories_for(slug)
        .iter()
        .map(|s| s.slug.as_str())
        .filter(|s| is_postable_subcategory(slug, Some(s), MARKETPLACE))
        .collect();
    let mut subcategory = if subs.contains(&picked_text) {
        Some(picked_text.to_owned())
    } else {
        filed(slug, &title, &raw_description)
    };
    // A title that names a licence aisle is filed there, whatever was picked.
    if slug == VISA_CATEGORY_SLUG && !is_licence_check_slot(slug, subcategory.as_deref()) {
        let aisle = LICENCE_CHECK_SUBCATEGORIES
            .into_iter()
            .find(|a| subs.contains(a) && subcategory_matches_text(slug, a, &title));
        if let Some(aisle) = aisle {
            subcategory = Some(aisle.to_owned());
        }
    }
    if listing_type == "wanted" && is_licence_check_slot(slug, subcategory.as_deref()) {
        let catch_all = SUBCATEGORY_FALLBACK
            .iter()
            .find(|(c, _)| *c == slug)
            .map(|(_, sub)| *sub);
        subcategory = subs
            .iter()
            .find(|s| Some(**s) == catch_all)
            .map(|s| (*s).to_owned());
    }
    let sub = subcategory.as_deref();
    let mut licence_hold = false;
    let mut provider: Option<ProviderLicence> = None;
    if is_licence_check_slot(slug, sub) {
        let desk = desk_ids(cx).await?.contains(&seller.id)
            || is_licence_whitelisted(Some(&seller.id), sub);
        licence_hold = licence_check_hold(slug, sub, desk);
        let stated = get("attributes")
            .and_then(provider_licence_from_input)
            .unwrap_or_default();
        let both = !stated.legal_name.is_empty() && !stated.licence_no.is_empty();
        if licence_hold && !both {
            return Err(PublishBlockCode::ProviderLicenceRequired.into());
        }
        if (!stated.legal_name.is_empty() || !stated.licence_no.is_empty())
            && let Some(problem) = provider_licence_problems(Some(&stated), sub)
                .into_iter()
                .next()
        {
            return Err(blocked(
                PublishBlockCode::ProviderLicenceInvalid,
                problem_detail(&problem),
            ));
        }
        provider = Some(stated);
    }
    if is_teacher_seeking_post(slug, Some(listing_type), sub) {
        return Err(PublishBlockCode::TeacherProfileInstead.into());
    }
    let hiring = is_hiring_post(Some(slug), Some(listing_type));
    if hiring {
        let now = DbTime::now().millis();
        let day = apply_by_of(get("attributes"));
        if let Some(code) = apply_by_problem(day, now, require_apply_by, None) {
            let code = if code.as_str() == "apply_by_required" {
                PublishBlockCode::ApplyByRequired
            } else {
                PublishBlockCode::ApplyByInvalid
            };
            return Err(blocked(code, apply_by_detail(now)));
        }
    }
    if imported.is_none() {
        let screened = Screened {
            category: slug,
            subcategory: sub,
            seller_id: &seller.id,
            listing_id: None,
            existing: None,
        };
        assert_no_refused_photos(cx, &images, &screened).await?;
    }
    let as_value = |text: Option<&str>| text.map_or(Value::Null, Value::from);
    let clean = without_inapplicable_price_basis(
        sanitize_attributes(get("attributes")).as_deref(),
        slug,
        sub,
    );
    let clean_value = as_value(clean.as_deref());
    let money = listing_money_for(MoneyInput {
        category_slug: slug,
        subcategory_slug: sub,
        listing_type: Some(listing_type),
        rental_period: rental_period_of(&clean_value),
        price_basis: service_price_basis_of(&clean_value),
    });
    let priced =
        if matches!(listing_type, "service" | "wanted") && service_price_basis_applies(slug, sub) {
            with_price_basis(
                &clean_value,
                Some(service_price_basis_of_unit(Some(&money.price_unit))),
            )
        } else {
            clean
        };
    let derived = with_derived_attributes(cx, priced, &seller.id, slug, sub).await?;
    let attributes = match &provider {
        Some(p) => {
            let both = !p.legal_name.is_empty() && !p.licence_no.is_empty();
            with_provider_licence(&as_value(derived.as_deref()), both.then_some(p))
        }
        None => derived,
    };
    let place = SellerFacetPlace {
        category_slug: slug,
        subcategory_slug: sub,
        listing_type: Some(listing_type),
    };
    let facet_tokens = match seller_facet_tokens(None, get("attributes"), place, None) {
        TokenWrite::Set(tokens) if !tokens.is_empty() => Some(tokens),
        _ => None,
    };
    let mut ranges = clamp_range_facets(slug, sub, &body, false);
    if salary_paid
        && !ranges.contains_key("salaryM")
        && let Some(sent) = get("price")
        && let Some(salary) = salary_m_from_price(sent, slug)
    {
        ranges.insert("salaryM", Some(salary));
    }
    let stored_price = if salary_paid {
        salary_price_for(ranges.get("salaryM").copied().flatten())
    } else {
        price
    };
    let mut brand: Option<String> = None;
    if let Some(raw) = true_of("brand").filter(|_| category_has_brand(Some(slug))) {
        brand = resolve_brand(&cx.db, &to_text(Some(raw)))
            .await
            .ok()
            .flatten()
            .filter(|s| !s.is_empty());
    }
    let model = brand
        .as_ref()
        .and_then(|_| truthy_text(get("model"), 60.0))
        .filter(|m| !m.is_empty());
    let wants_urgent =
        get("urgent").is_some_and(|v| *v == Value::Bool(true) || v.as_str() == Some("true"));
    let urgent = wants_urgent && urgent_quota_free(&cx.db, &seller.id, None, DbTime::now()).await?;

    let condition = true_of("condition")
        .filter(|_| stores_condition(Some(slug)))
        .map(|v| cut_text(&canonical_condition(&to_text(Some(v))), 60.0));
    let brand_text = true_of("brand").map(|v| to_text(Some(v)));
    let attribute_texts = screened_values(attributes.as_deref());
    let mut texts: Vec<Option<&str>> = vec![
        district.as_deref(),
        condition.as_deref(),
        model.as_deref(),
        Some(&city),
        Some(&location),
        brand_text.as_deref(),
    ];
    texts.extend(attribute_texts.iter().map(|t| Some(t.as_str())));
    assert_clean_texts(&texts)?;
    if hiring {
        let texts = JobTexts {
            title: Some(&title),
            description: Some(&description),
            attributes: attributes.as_deref(),
            location: Some(&location),
            district: district.as_deref(),
            city: Some(&city),
        };
        let at = DetailRowPlace {
            category_slug: slug,
            subcategory_slug: sub,
            listing_type: Some(listing_type),
        };
        if let Some(problem) = job_problem(texts, at) {
            return Err(blocked(problem.code, job_text_detail(&problem)));
        }
    }
    let search_text = build_search_text(&[
        Some(&title),
        title_vi.as_deref(),
        Some(&raw_description),
        description_vi.as_deref(),
        district.as_deref(),
        Some(&category.name),
        Some(&category.name_vi),
        brand.as_deref(),
        model.as_deref(),
    ]);
    // Only the category's own facets tell two variants apart.
    let own: Vec<String> = facets_for(slug, sub).into_iter().map(|f| f.key).collect();
    let facets: Option<IndexMap<String, String>> = attributes.as_deref().map(|text| {
        entries(Some(text))
            .into_iter()
            .filter(|(key, _)| !is_licence_key(key) && own.contains(key))
            .map(|(key, value)| (key, to_text(Some(&value))))
            .collect()
    });
    let desks = DeskScope::new(scope_of(cx)?);
    let again = DuplicateInput {
        seller_id: &seller.id,
        category_id: &category.id,
        title: &title,
        search_text: &search_text,
        price: stored_price,
        images: &images,
        attributes: facets.as_ref(),
        exclude_id: None,
    };
    if let Some(duplicate) = find_duplicate_listing(&cx.db, &desks, again).await {
        return Err(blocked(PublishBlockCode::DuplicateListing, duplicate.id));
    }
    // Last, so that a post refused for anything else costs no AI call.
    let guarded = GuardListing {
        seller_id: seller.id.clone(),
        category: slug.to_owned(),
        subcategory: subcategory.clone(),
        listing_type: listing_type.to_owned(),
        title: title.clone(),
        description: Some(description.clone()),
        price: stored_price,
        district: district.clone(),
        home_filed_before: None,
    };
    assert_listing_guard(cx, &guarded).await?;
    // ⛔ A review seat's listing is never public.
    let seat = owner_is_review_seat(&cx.db, seller.owner_id).await?;

    let now = DbTime::now();
    let id = cuid();
    let negotiable = if fixed_price_only || offerless_type(Some(listing_type)) {
        false
    } else {
        urgent || truthy(get("negotiable"))
    };
    let urgent_until = (urgent && !fixed_price_only)
        .then(|| DbTime::from_millis(now.millis() + URGENT_DURATION_MS).unwrap_or(now));
    let rank = browse_rank_score(
        &BrowseInput {
            trust: f64::from(seller.trust_score),
            posted_ms: now.millis(),
            featured: false,
            views: 0,
            contacts: 0,
        },
        now.millis(),
    );
    let (verified, notes) = if seat {
        (false, Some(REVIEW_SEAT_HELD_NOTE))
    } else if licence_hold {
        (false, Some(LICENCE_HELD_NOTE))
    } else {
        (true, None)
    };
    // Before the row is written: a caller takes an error to mean that there is no listing.
    let scope = scope_of(cx)?;
    let images_text = stringify(&images).map_err(Error::from)?;
    let range = |column: &str| ranges.get(column).copied().flatten();
    sqlx::query(
        r#"INSERT INTO "Listing" (id, title, description, "titleVi", "descriptionVi", price, "priceUnit", currency, negotiable,
            "urgentUntil", location, district, city, lat, lng, condition, images, video, "searchText", "categoryId",
            "subcategorySlug", "listingType", attributes, "facetTokens", year, "mileageKm", "engineL", "engineCc", "areaM2",
            "salaryM", "brandSlug", model, "sellerId", "sellerTrustScore", "rankScore", verified, "verificationNotes",
            "externalId", "createdAt", "postedAt", "updatedAt")
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $19, $20, $21, $22, $23,
            $24, $25, $26, $27, $28, $29, $30, $31, $32, $33, $34, $35, $36, $37, $38, $39, $39, $39)"#,
    )
    .bind(&id)
    .bind(&title)
    .bind(&description)
    .bind(&title_vi)
    .bind(&description_vi)
    .bind(stored_price)
    .bind(&money.price_unit)
    .bind(money.currency)
    .bind(negotiable)
    .bind(urgent_until)
    .bind(&location)
    .bind(&district)
    .bind(&city)
    .bind(lat)
    .bind(lng)
    .bind(&condition)
    .bind(&images_text)
    .bind(&video)
    .bind(&search_text)
    .bind(&category.id)
    .bind(&subcategory)
    .bind(listing_type)
    .bind(&attributes)
    .bind(&facet_tokens)
    .bind(range("year").map(whole))
    .bind(range("mileageKm").map(whole))
    .bind(range("engineL"))
    .bind(range("engineCc").map(whole))
    .bind(range("areaM2"))
    .bind(range("salaryM").map(whole))
    .bind(&brand)
    .bind(&model)
    .bind(&seller.id)
    .bind(seller.trust_score)
    .bind(rank)
    .bind(verified)
    .bind(notes)
    .bind(imported.as_ref().and_then(|i| i.external_id.as_deref()))
    .bind(now)
    .execute(cx.db.one_write())
    .await
    .map_err(DbError::from)?;

    if let Some(brand) = brand {
        let task = cx.clone();
        cx.db.spawn_tracked("listings.brand", LONG, async move {
            bump_brand_count(&task.db, &brand, 1).await;
            if let Err(error) =
                enrich_brand_logo_if_missing(&task.db, &task.fetch, &brand, false).await
            {
                tracing::error!(op = "listings.enrichBrandLogoIfMissing", %error);
            }
        });
    }
    // One task: syndication waits for the checks, so that a held listing is not posted.
    let post = SyndicationInput {
        id: id.clone(),
        title: title.clone(),
        price: stored_price,
        currency: money.currency.to_owned(),
        listing_type: Some(listing_type.to_owned()),
        price_unit: Some(money.price_unit.clone()),
        location: location.clone(),
        district: district.clone(),
        image: images.first().cloned(),
        category_name: category.name.clone(),
    };
    let task = cx.clone();
    let lane = lane(imported.is_some());
    cx.db.spawn_tracked("listings.publish", LONG, async move {
        checks(&task, &post.id, true, lane).await;
        syndicate_listing_if_public(&SyndicateCx::new(&task, scope), post).await;
    });
    let mut warm = vec![title, description, location];
    warm.extend(attribute_texts);
    warm.retain(|t| !t.is_empty());
    spawn_warm(cx, warm);

    let referer = headers
        .get("referer")
        .and_then(|v| v.to_str().ok())
        .filter(|v| !v.is_empty())
        .map(str::to_owned);
    let who = MetaIdentifiers {
        phone: seller.phone.clone(),
        external_id: Some(seller.id.clone()),
        ..MetaIdentifiers::default()
    };
    // A broken Meta cookie loses the event, nothing else.
    if let Ok(user) = meta_user_data_from_headers(&headers, &client_ip, who) {
        let mut custom = Map::new();
        custom.insert("content_ids".to_owned(), json!([id]));
        custom.insert("content_type".to_owned(), json!("product"));
        custom.insert("content_category".to_owned(), json!(category.name));
        let value = if salary_paid { 0.0 } else { stored_price };
        custom.insert("value".to_owned(), json_number(value));
        custom.insert("currency".to_owned(), json!("VND"));
        let task = cx.clone();
        cx.db.spawn_tracked("listings.metaLead", SHORT, async move {
            send_meta_capi_event(
                &task,
                "Lead",
                None,
                referer.as_deref(),
                Some(&user),
                Some(custom),
            )
            .await;
        });
    }
    spawn_reindex(cx, &id);
    spawn_event(cx, ListingEvent::Created, &id, Some(seller.id), None);
    Ok(Created {
        id,
        verified: !seat && !licence_hold,
        held: !seat && licence_hold,
    })
}

// ── Delete ──────────────────────────────────────────────────────────────────────

/// What a seller's delete did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeleteResult {
    Deleted,
    /// Under investigation: hidden, not deleted.
    Hidden(DeleteHoldReason),
    NotFound,
    /// The hide was refused; `set_status`'s own answer.
    Refused(Refusal),
}

/// `DELETE_HOLD_MESSAGE`, for the API and MCP callers.
#[must_use]
pub const fn delete_hold_message(r: DeleteHold) -> &'static str {
    match r {
        DeleteHoldReason::AccountSuspended | DeleteHoldReason::AccountHeld => {
            "The listing was hidden, not deleted: this account is under review. It can be deleted once the review is over."
        }
        DeleteHoldReason::OpenReport => {
            "The listing was hidden, not deleted: a report about it or this shop is still open. It can be deleted once the report is resolved."
        }
    }
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Gone {
    brand_slug: Option<String>,
    seller_id: String,
    status: String,
    listing_type: String,
    owner_id: Option<Uuid>,
    profile_id: Option<String>,
    current_district_key: Option<String>,
    current_district: Option<String>,
}

/// A held or suspended owner, or an open report about the listing, the shop or its owner.
async fn delete_hold(
    cx: &Cx,
    id: &str,
    seller_id: &str,
    owner: Option<Uuid>,
) -> Result<Option<DeleteHoldReason>, Error> {
    let state = async {
        let Some(owner) = owner else {
            return Ok(None);
        };
        let state: Option<String> =
            sqlx::query_scalar(r#"SELECT "enforcementState" FROM "Profile" WHERE id = $1"#)
                .bind(owner)
                .fetch_optional(&cx.db)
                .await?;
        Ok::<_, sqlx::Error>(state)
    };
    let reports = sqlx::query_scalar::<_, i64>(
        r#"SELECT count(*) FROM "Report" WHERE status = 'open'
           AND ("listingId" = $1 OR "targetSellerId" = $2 OR ($3::uuid IS NOT NULL AND "targetProfileId" = $3))"#,
    )
    .bind(id)
    .bind(seller_id)
    .bind(owner)
    .fetch_one(&cx.db);
    let (state, reports) = tokio::join!(state, reports);
    Ok(
        match enforcement_refusal(state.map_err(DbError::from)?.as_deref()) {
            Some("account_suspended") => Some(DeleteHoldReason::AccountSuspended),
            Some(_) => Some(DeleteHoldReason::AccountHeld),
            None => (reports.map_err(DbError::from)? > 0).then_some(DeleteHoldReason::OpenReport),
        },
    )
}

async fn hide_instead(
    cx: &Cx,
    id: &str,
    status: &str,
    reason: DeleteHoldReason,
) -> Result<DeleteResult, Error> {
    if status != "hidden"
        && let Err(refusal) = set_status(cx, id, "hidden", None, None).await?
    {
        return Ok(DeleteResult::Refused(refusal));
    }
    // updatedAt: stays, as in TypeScript, which writes this raw. The listing is hidden already: a failure is only logged.
    let cleared = sqlx::query(
        r#"UPDATE "Listing" SET "identityMarkNotice" = NULL WHERE id = $1 AND "identityMarkNotice" IS NOT NULL"#,
    )
    .bind(id)
    .execute(cx.db.one_write())
    .await;
    if let Err(error) = cleared {
        tracing::error!(op = "listings.delete.identityMark", listing_id = id, error = %DbError::from(error));
    }
    Ok(DeleteResult::Hidden(reason))
}

/// `deleteListingCore`: a tombstone, or a hide while the listing is under investigation. ⛔ A teacher's listing is their
/// profile: its tombstone is scrubbed and the profile goes with it.
///
/// # Errors
/// The database or storage.
pub async fn delete(cx: &Cx, id: &str) -> Result<DeleteResult, Error> {
    let gone: Option<Gone> = sqlx::query_as(
        r#"SELECT l."brandSlug", l."sellerId", l.status, l."listingType", s."ownerId", t.id AS "profileId",
             t."currentDistrictKey", t."currentDistrict"
           FROM "Listing" l JOIN "Seller" s ON s.id = l."sellerId" LEFT JOIN "TeacherProfile" t ON t."listingId" = l.id
           WHERE l.id = $1"#,
    )
    .bind(id)
    .fetch_optional(&cx.db)
    .await
    .map_err(DbError::from)?;
    let Some(gone) = gone.filter(|g| g.status != LISTING_REMOVED) else {
        return Ok(DeleteResult::NotFound);
    };
    if let Some(reason) = delete_hold(cx, id, &gone.seller_id, gone.owner_id).await? {
        return hide_instead(cx, id, &gone.status, reason).await;
    }
    let personal = gone.listing_type == TEACHER_LISTING_TYPE || gone.profile_id.is_some();
    let options = TombstoneOptions {
        actor: RemovalActor::Seller {
            profile_id: gone.owner_id.map(|owner| owner.to_string()),
            seller_id: gone.seller_id.clone(),
        },
        reason: RemovalReason::SellerDeleted,
        note: None,
        release_external_id: true,
        guard: Some(RemovalGuard::NoOpenReport),
        scrub: personal.then_some(TombstoneReason::TeacherProfileDeleted),
    };
    let (task, listing, profile) = (cx.clone(), id.to_owned(), gone.profile_id.clone());
    // `None`: nothing was removed, and nothing is written.
    let removed: Option<Vec<String>> = cx
        .db
        .transaction(move |tx| -> BoxFuture<'_, Result<Option<Vec<String>>, Error>> {
            Box::pin(async move {
                let rows = tombstone_listings_tx(&task, tx, &[listing], &options).await?;
                let Some(row) = rows.into_iter().next() else {
                    return Ok(None);
                };
                if let Some(profile) = profile {
                    // Read inside the transaction: a CV replaced a moment ago must not escape.
                    let private: Option<(Option<String>, Option<String>)> = sqlx::query_as(
                        r#"SELECT "cvPath", "videoPath" FROM "TeacherPrivate" WHERE "teacherProfileId" = $1"#,
                    )
                    .bind(&profile)
                    .fetch_optional(&mut **tx)
                    .await
                    .map_err(DbError::from)?;
                    let (cv, video) = private.unwrap_or_default();
                    let refs: Vec<TombstoneRef> = [
                        (TEACHER_CVS_BUCKET, cv),
                        (TEACHER_VIDEOS_BUCKET, video),
                    ]
                    .into_iter()
                    .filter_map(|(bucket, path)| {
                        let path = path.filter(|p| !p.is_empty())?;
                        Some(TombstoneRef {
                            bucket: bucket.to_owned(),
                            path,
                        })
                    })
                    .collect();
                    if !refs.is_empty() {
                        write_tombstones(
                            &task,
                            tx,
                            &refs,
                            &TombstoneReason::TeacherProfileDeleted,
                            DbTime::now(),
                            &Value::Null,
                        )
                        .await?;
                    }
                    sqlx::query(r#"DELETE FROM "TeacherProfile" WHERE id = $1"#)
                        .bind(&profile)
                        .execute(&mut **tx)
                        .await
                        .map_err(DbError::from)?;
                }
                Ok(Some(row.scrubbed_media.unwrap_or_default()))
            })
        })
        .await?;
    let Some(media) = removed else {
        // Gone meanwhile, or an open report landed after the check.
        let still: Option<String> =
            sqlx::query_scalar(r#"SELECT status FROM "Listing" WHERE id = $1"#)
                .bind(id)
                .fetch_optional(&cx.db)
                .await
                .map_err(DbError::from)?;
        return match still.filter(|s| s != LISTING_REMOVED) {
            None => Ok(DeleteResult::NotFound),
            Some(status) => hide_instead(cx, id, &status, DeleteHoldReason::OpenReport).await,
        };
    };
    if let Some(brand) = gone.brand_slug.clone().filter(|b| !b.is_empty()) {
        spawn_brand_count(cx, brand, -1);
    }
    if !media.is_empty() {
        let task = cx.clone();
        cx.db
            .spawn_tracked("listings.deleteScrubbedMedia", LONG, async move {
                if let Err(error) = purge_scrubbed(&task, &media).await {
                    tracing::error!(op = "listings.deleteScrubbedMedia", %error);
                }
            });
    }
    purge(cx, id, !personal).await;
    if personal {
        let row = gone
            .profile_id
            .is_some()
            .then_some((gone.current_district_key, gone.current_district));
        purge_teacher_pages(cx, id, "listings.delete", Some(row)).await;
    }
    let (task, listing) = (cx.clone(), id.to_owned());
    cx.db
        .spawn_tracked("listings.removeFromIndex", SHORT, async move {
            remove_from_index(&task, &listing).await;
        });
    spawn_event(cx, ListingEvent::Deleted, id, Some(gone.seller_id), None);
    Ok(DeleteResult::Deleted)
}

/// The fast path; what it does not settle, the tombstones let the nightly sweep finish.
async fn purge_scrubbed(cx: &Cx, media: &[String]) -> Result<(), Error> {
    let purged = purge_storage_objects(cx, media).await?;
    let settled = purged.get("settled").cloned().unwrap_or_else(|| json!([]));
    let settled: Vec<TombstoneRef> = serde_json::from_value(settled)?;
    if !settled.is_empty() {
        clear_tombstones(cx, &settled).await?;
    }
    Ok(())
}

// ── The answers in TypeScript's shape, for callers that pass them on ─────────────

fn refusal_json(refusal: &Refusal) -> Value {
    let mut answer = json!({ "ok": false, "code": refusal.code, "error": refusal.error });
    if let (Some(detail), Some(map)) = (&refusal.detail, answer.as_object_mut()) {
        map.insert("detail".to_owned(), Value::from(detail.as_str()));
    }
    answer
}

fn saved_json(saved: Saved) -> Value {
    let mut answer = Map::new();
    answer.insert("ok".to_owned(), Value::Bool(true));
    if saved.held {
        answer.insert("held".to_owned(), Value::Bool(true));
    }
    if saved.unpublished {
        answer.insert("unpublished".to_owned(), Value::Bool(true));
    }
    Value::Object(answer)
}

fn deleted_json(result: &DeleteResult) -> Value {
    match result {
        DeleteResult::Deleted => json!({ "ok": true, "deleted": true }),
        DeleteResult::Hidden(reason) => {
            json!({ "ok": true, "deleted": false, "hidden": true, "reason": reason })
        }
        DeleteResult::NotFound => json!({ "ok": false, "code": 404, "error": "not_found" }),
        DeleteResult::Refused(refusal) => refusal_json(refusal),
    }
}

/// `deleteListingCore` with its answer as JSON.
///
/// # Errors
/// As [`delete`].
pub async fn delete_listing_core(cx: &Cx, listing_id: &str) -> Result<Value, Error> {
    Ok(deleted_json(&delete(cx, listing_id).await?))
}

/// `updateListingCore(id, body)` with no options and its answer as JSON.
///
/// # Errors
/// As [`update`].
pub async fn update_listing_core(cx: &Cx, listing_id: &str, body: &Value) -> Result<Value, Error> {
    let empty = Map::new();
    let body = body.as_object().unwrap_or(&empty);
    Ok(
        match update(cx, listing_id, body, UpdateOpts::default()).await? {
            Ok(saved) => saved_json(saved),
            Err(refusal) => refusal_json(&refusal),
        },
    )
}

#[cfg(test)]
#[path = "listings_tests.rs"]
mod tests;
