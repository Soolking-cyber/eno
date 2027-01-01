//! `src/app/api/account/export/route.ts`; unit `area:account#1`, note `area-account-1.md`.
//!
//! A copy of everything eno holds about the person who asks, as a file. No parameter names a person: it is always the own copy.
//!
//! ⛔ Never here: another person's account id (who bought is left out of a sale), the reason of a trust event that is an internal note, the
//! key to the mail settings, a token of a sign-in, a path in the private storage.
//!
//! ⛔ A part that cannot be read is `null` in the copy, as in TypeScript, so the person sees that it is missing. But a part that only this
//! service's login may not read fails the whole copy ([`or_null`]): otherwise a right that was forgotten would look like that for everybody.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_core::{
    cx::{Cx, Error},
    sign_in_record::{SignInExport, SignInLogEntry, SignInSession},
};
use eno_db::{Db, DbError, DbTime, Window, float15};
use eno_guard::{bare_500, error_text, only_get};
use eno_session::admin::{Caller, Profile};
use eno_teachers::{
    draft::teacher_draft_export,
    export::{identity_verification_export_of, teacher_export_of},
};
use eno_trust::trust::describe_trust_event;
use js_compat::json as js_json;
use serde::Serialize;
use serde_json::{Map, Value, json};
use sqlx::{Column, Row, TypeInfo, postgres::PgRow};
use time::OffsetDateTime;
use uuid::Uuid;

use super::account::Door;

const PATH: &str = "/api/account/export";

const NO_TABLE: &str = "42P01";
const NO_RIGHT: &str = "42501";
const NO_FUNCTION: &str = "42883";

// Every column of the row, in the order of `schema.prisma`: TypeScript gives a new one by itself, here somebody adds it, and
// `every_column_is_given` fails until then. `$1` is always the person.
const SHOP: &str = r#"SELECT id, "ownerId", "claimedAt", "avatarUrl", name, "avatarColor", rating, "reviewCount", verified, "verifiedSeller",
    "officialPartner", "bannerUrl", "bannerMobileUrl", "affiliateDiscountCode", "affiliateDiscountPercent", "trustScore", "trustTier",
    "memberSince", "responseRate", "responseTime", "responseMetricAt", location, bio, phone, "legalName", "legalAddress", "idNumber",
    "taxCode", "identityUpdatedAt", "taxCheckedAt", "taxRegisteredName", "taxActive", "verifiedIdentityHash", "verifiedAt",
    "verifiedUntil", "verifiedBy"
  FROM "Seller" WHERE "ownerId" = $1"#;
/// ⛔ Without `soldToProfileId`: who bought is not the seller's to have.
const LISTINGS: &str = r#"SELECT id, title, "titleVi", description, "descriptionVi", price, "priceUnit", currency, negotiable, "previousPrice",
    "affiliateUrl", "affiliateDiscountCode", "affiliateDiscountPercent", "priceDropAt", "lowestNotifiedPrice", "priceDropNotifiedAt",
    "urgentUntil", location, district, city, lat, lng, condition, images, video, "categoryId", "subcategorySlug", "listingType",
    "brandSlug", model, "sellerId", "sellerTrustScore", "rankScore", "rankTrustComponent", "rankDemandComponent", "rankRecencyComponent",
    "rankFormulaVersion", "rankComputedAt", "complianceStatus", "takenDownAt", "takedownOrderId", "externalId", "buildingKey", verified,
    "identityHold", "identityMarkNotice", "verificationMethod", "verifiedAt", "verifiedBy", "verificationNotes", "searchText",
    "facetTokens", status, "marketPosition", "availabilityConfirmedAt", "soldChannel", "soldPlatform", "soldAt", "salePrice",
    "saleConfirmedAt", "saleDeclinedAt", "saleBuyerHistory", "saleConfirmPromptedAt", "postedAt", views, "savedCount", featured,
    attributes, year, "mileageKm", "engineL", "engineCc", "areaM2", "salaryM", "contactCount", "createdAt", "updatedAt"
  FROM "Listing" WHERE "sellerId" = (SELECT id FROM "Seller" WHERE "ownerId" = $1) ORDER BY id"#;
const SEARCHES: &str = r#"SELECT id, "profileId", label, params, notify, "lastNotifiedAt", "createdAt"
  FROM "SavedSearch" WHERE "profileId" = $1 ORDER BY id"#;
const NOTICES: &str = r#"SELECT id, "recipientId", type, title, body, "actorName", "conversationId", "listingId", url, read, "createdAt"
  FROM "Notification" WHERE "recipientId" = $1 ORDER BY id"#;
const REVIEWS: &str = r#"SELECT id, "sellerId", author, rating, text, "authorProfileId", "listingId", "conversationId", basis, "createdAt"
  FROM "Review" WHERE "authorProfileId" = $1 ORDER BY id"#;

// Of these rows only what is named.
const HANDLES: &str = r#"SELECT handle, CASE WHEN "profileId" IS NULL THEN 'shop' ELSE 'user' END AS kind, "createdAt"
  FROM "Handle" WHERE "profileId" = $1 OR "sellerId" = (SELECT id FROM "Seller" WHERE "ownerId" = $1) ORDER BY handle"#;
const TRUST: &str = r#"SELECT type, reason, delta AS points, "createdAt" FROM "TrustEvent" WHERE "subjectProfileId" = $1 ORDER BY id"#;
const AS_BUYER: &str = r#"SELECT id, "listingId", "createdAt" FROM "Conversation" WHERE "buyerProfileId" = $1 ORDER BY id"#;
const AS_SELLER: &str = r#"SELECT id, "listingId", "createdAt" FROM "Conversation" WHERE "sellerProfileId" = $1 ORDER BY id"#;
const MESSAGES: &str = r#"SELECT id, "conversationId", body, "createdAt" FROM "Message" WHERE "senderProfileId" = $1 ORDER BY id"#;
const HEARTS: &str = r#"SELECT "listingId", "createdAt" FROM "SavedListing" WHERE "profileId" = $1 ORDER BY "createdAt" DESC, "listingId""#;

const SCHOOL_VOTES: &str = r#"SELECT v.value, v."createdAt", v."updatedAt", s.slug AS "school.slug", s.name AS "school.name"
  FROM "SchoolVote" v JOIN "School" s ON s.id = v."schoolId" WHERE v."profileId" = $1 ORDER BY v."schoolId""#;
const SCHOOL_VOTE_LOG: &str = r#"SELECT v.value, v.at, s.slug AS "school.slug", s.name AS "school.name"
  FROM "SchoolVoteEvent" v JOIN "School" s ON s.id = v."schoolId" WHERE v."profileId" = $1 ORDER BY v.at, v.id"#;
const SCHOOL_REVIEWS: &str = r#"SELECT r.current, r.tenure, r."leftYear", r."showLeftYear", r.role, r.employment, r.district, r.pros, r.cons,
    r.advice, r."goodTags", r."badTags", r."payAmount", r."payCurrency", r."payPeriod", r.status, r."rejectReason", r."submittedAt",
    s.slug AS "school.slug", s.name AS "school.name"
  FROM "SchoolReview" r JOIN "School" s ON s.id = r."schoolId" WHERE r."profileId" = $1 ORDER BY r.id"#;
const HELPFUL_VOTES: &str = r#"SELECT "reviewId", value, "createdAt" FROM "SchoolReviewVote" WHERE "profileId" = $1 ORDER BY "reviewId""#;
const EMPLOYMENT: &str = r#"SELECT e.method, e.status, e."linkedinUrl", e."rejectReason", e."decidedAt", e."createdAt",
    s.slug AS "school.slug", s.name AS "school.name"
  FROM "SchoolEmployment" e JOIN "School" s ON s.id = e."schoolId" WHERE e."profileId" = $1 ORDER BY e.id"#;
const SCHOOL_REPORTS: &str = r#"SELECT r.kind, r.reason, r.detail, r."contactEmail", r.status, r."createdAt",
    s.slug AS "school.slug", s.name AS "school.name"
  FROM "SchoolReport" r JOIN "School" s ON s.id = r."schoolId" WHERE r."reporterProfileId" = $1 ORDER BY r.id"#;
/// The school that a suggestion became is named only while everybody can see it.
const SUGGESTIONS: &str = r#"SELECT g.name, g.kind, g.website, g.districts, g.note, g.status, g."rejectReason", g."createdAt",
    s.slug AS "school.slug", s.name AS "school.name"
  FROM "SchoolSuggestion" g LEFT JOIN "School" s ON s.id = g."schoolId" AND s.status = 'active' WHERE g."profileId" = $1 ORDER BY g.id"#;

/// The numbers a school saw: whose page and when, never the number again.
const NUMBERS_SEEN: &str = r#"SELECT z."revealedAt", t."listingId" AS "teacherListingId"
  FROM "TeacherZaloReveal" z LEFT JOIN "TeacherProfile" t ON t.id = z."teacherProfileId"
  WHERE z."viewerProfileId" = $1 ORDER BY z."revealedAt" DESC, z.id"#;
// The login reads neither the auth server's tables nor the record of sign-ins: scripts/rust-login-account.sql. `$2` is the session.
const SIGN_IN_METHODS: &str = r#"SELECT provider, "linkedAt", "lastSignInAt", shared FROM public.own_sign_in_methods($1, $2)"#;
const SIGN_INS: &str = "SELECT signed_in_at, first_seen_at, ip, signed_out_at, sign_out_ip, ended_seen_at FROM public.own_sign_ins($1, $2)";
const SIGN_IN_LOG: &str = "SELECT action, at FROM public.own_sign_in_log($1, $2)";
const CONSENTS: &str = r#"SELECT action, "occurredAt" AS at, detail FROM compliance_audit
  WHERE "actorId" = $1::text AND action IN ('teacher.import.consent', 'teacher.import.result', 'teacher.bio.consent', 'teacher.bio.result',
    'teacher.optins.default', 'saved.price_alerts.on', 'saved.price_alerts.off')
  ORDER BY "occurredAt", id"#;
const DEALS: &str = r#"SELECT "conversationId", "listingId", kind, "confirmedAt", "revokedAt", "declinedAt", "confirmCount", "reviewId",
    "createdAt", CASE WHEN "buyerProfileId" = $1 THEN 'buyer' ELSE 'seller' END AS role
  FROM "DealConfirmation" WHERE "buyerProfileId" = $1 OR "sellerProfileId" = $1 ORDER BY "createdAt", id"#;
/// What a moderator took back counts as an event of the shop, without a name. The id is `MODERATION_ACTOR_ID`.
const DEAL_EVENTS: &str = r#"SELECT "conversationId", "listingId", action, "createdAt", "actorProfileId" = $1 AS "byYou",
    "actorProfileId" = '00000000-0000-0000-0000-00000000a0d1' AS "byModeration", "buyerProfileId" = $1 AS "youWereTheBuyer"
  FROM "DealConfirmationEvent"
  WHERE "actorProfileId" = $1 OR "buyerProfileId" = $1
     OR ("sellerId" = (SELECT id FROM "Seller" WHERE "ownerId" = $1) AND action = 'admin_withdraw')
  ORDER BY "createdAt", id"#;

type Fields = Map<String, Value>;

pub fn routes() -> Router<Cx> {
    let door = Arc::new(Door::new(PATH));
    let get = async move |State(cx): State<Cx>, request: Request| {
        let Some(caller) = door.caller(&cx, &request) else {
            return bare_500();
        };
        let done = answer(&cx.db, &caller).await;
        door.answer(&caller, done)
    };
    Router::new().route(PATH, only_get(get))
}

async fn answer(db: &Db, caller: &Caller) -> Result<Response, Error> {
    let Some(profile) = caller.profile().await? else {
        return Ok(error_text(StatusCode::UNAUTHORIZED, "Unauthorized"));
    };
    // Dozens of reads without a limit of their own: none while the limiter is down.
    let id = profile.id.to_string();
    let gate = db.rate_limit_strict("account-export", &id, 5, Window::hours(1));
    if !gate.await.success {
        let text = "Too many requests — try again later";
        return Ok(error_text(StatusCode::TOO_MANY_REQUESTS, text));
    }
    // The auth server has said yes to it with the person.
    let session = caller.session_id().await;
    let copy = js_json::stringify_pretty(&copy_of(db, &profile, session).await?)?;
    let name = format!(r#"attachment; filename="eno-data-export-{id}.json""#);
    let name = HeaderValue::from_str(&name).map_err(|error| Error::Other(error.to_string()))?;
    let head = [
        (
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        ),
        (header::CONTENT_DISPOSITION, name),
        (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
    ];
    Ok((head, copy).into_response())
}

/// One read after the other: a copy is rare, and the pool is everybody's.
async fn copy_of(db: &Db, profile: &Profile, session: Option<Uuid>) -> Result<Value, Error> {
    let me = profile.id;
    let mut shop = rows(db, SHOP, me).await?;
    let handles = rows(db, HANDLES, me).await?;
    let mut listings = rows(db, LISTINGS, me).await?;
    for listing in &mut listings {
        if let Some(history) = listing.get_mut("saleBuyerHistory") {
            *history = without_buyer_ids(history);
        }
    }
    let searches = rows(db, SEARCHES, me).await?;
    let notices = rows(db, NOTICES, me).await?;
    let reviews = rows(db, REVIEWS, me).await?;
    let trust = rows(db, TRUST, me).await?.into_iter().map(trust_event);
    let trust: Vec<Value> = trust.collect();
    let as_buyer = rows(db, AS_BUYER, me).await?;
    let as_seller = rows(db, AS_SELLER, me).await?;
    let messages = rows(db, MESSAGES, me).await?;
    let hearts = match rows(db, HEARTS, me).await {
        Err(error) if error.sqlstate().as_deref() == Some(NO_TABLE) => None,
        hearts => Some(hearts?),
    };
    let schools = json!({
        "votes": rows(db, SCHOOL_VOTES, me).await?,
        "voteLog": rows(db, SCHOOL_VOTE_LOG, me).await?,
        "reviews": rows(db, SCHOOL_REVIEWS, me).await?,
        "helpfulVotes": rows(db, HELPFUL_VOTES, me).await?,
        "proofsOfEmployment": rows(db, EMPLOYMENT, me).await?,
        "reportsFiled": rows(db, SCHOOL_REPORTS, me).await?,
        "suggestions": suggestions(rows(db, SUGGESTIONS, me).await?),
    });
    let teacher = value(&teacher_export_of(db, me).await?)?;
    let draft = value(&teacher_draft_export(db, me).await?)?;
    let numbers = rows(db, NUMBERS_SEEN, me).await?;
    let methods = or_null("signInMethods", sign_in_methods(db, me, session).await)?;
    let methods = methods.map(|rows| rows.into_iter().map(without_tokens).collect::<Vec<_>>());
    let sign_ins = sign_ins(db, me, session).await?;
    let consents = or_null("consentRecords", rows(db, CONSENTS, me).await)?;
    let checks = identity_verification_export_of(db, me).await;
    let checks = or_null("identityVerifications", checks)?;
    let deals = or_null("serviceDeals", rows(db, DEALS, me).await)?;
    let events = or_null("serviceDeals", rows(db, DEAL_EVENTS, me).await)?;
    Ok(json!({
        "exportedAt": DbTime::now(),
        "note": "Your eno.vn personal data. Trust/enforcement internals are summarized, not itemized.",
        "account": account(profile),
        "handles": handles,
        "trustSummary": {
            "score": profile.trust_score, "tier": profile.trust_tier, "positiveInteractions": profile.positive_interactions,
        },
        "storefront": shop.pop(),
        "listings": listings,
        "savedSearches": searches,
        "savedListings": hearts,
        "notifications": notices,
        "reviewsWritten": reviews,
        "trustEvents": trust,
        "conversations": { "asBuyer": as_buyer, "asSeller": as_seller },
        "messagesSent": messages,
        "teacherProfile": teacher,
        "teacherProfileDraft": draft,
        "teacherZaloNumbersSeen": numbers,
        "signInMethods": methods,
        "signIns": value(&sign_ins)?,
        "consentRecords": consents,
        "identityVerifications": value(&checks)?,
        "serviceDeals": { "confirmations": deals, "events": events },
        "schools": schools,
    }))
}

fn value(part: &impl Serialize) -> Result<Value, Error> {
    Ok(serde_json::to_value(part)?)
}

async fn rows(db: &Db, sql: &'static str, me: Uuid) -> Result<Vec<Fields>, DbError> {
    let rows = sqlx::query(sql).bind(me).fetch_all(db).await?;
    all_fields(&rows)
}

fn all_fields(rows: &[PgRow]) -> Result<Vec<Fields>, DbError> {
    let rows = rows.iter().map(fields).collect::<Result<_, _>>();
    Ok(rows?)
}

async fn sign_in_methods(db: &Db, me: Uuid, session: Option<Uuid>) -> Result<Vec<Fields>, DbError> {
    let methods = sqlx::query(SIGN_IN_METHODS).bind(me).bind(session);
    all_fields(&methods.fetch_all(db).await?)
}

/// `signInExportOf`: no sessions before the table is there, and no log where it cannot be read.
async fn sign_ins(db: &Db, me: Uuid, session: Option<Uuid>) -> Result<Option<SignInExport>, Error> {
    let sessions = sqlx::query_as(SIGN_INS).bind(me).bind(session);
    let sessions: Result<Vec<SignInSession>, DbError> =
        sessions.fetch_all(db).await.map_err(DbError::from);
    let sessions = match sessions {
        Err(error) if error.sqlstate().as_deref() == Some(NO_TABLE) => Vec::new(),
        sessions => match or_null("signIns", sessions)? {
            Some(sessions) => sessions,
            None => return Ok(None),
        },
    };
    let log = sqlx::query_as(SIGN_IN_LOG).bind(me).bind(session);
    let log: Result<Vec<SignInLogEntry>, DbError> = log.fetch_all(db).await.map_err(DbError::from);
    let log = or_null("signIns", log)?;
    Ok(Some(SignInExport { sessions, log }))
}

/// A row as Prisma gives it. `school.slug` stands in an object of its own.
fn fields(row: &PgRow) -> Result<Fields, sqlx::Error> {
    let mut out = Fields::new();
    for column in row.columns() {
        let value = cell(row, column.ordinal(), column.type_info().name())?;
        match column.name().split_once('.') {
            None => {
                out.insert(column.name().to_owned(), value);
            }
            Some((outer, inner)) => {
                let outer = out.entry(outer).or_insert_with(|| json!({}));
                if let Some(outer) = outer.as_object_mut() {
                    outer.insert(inner.to_owned(), value);
                }
            }
        }
    }
    Ok(out)
}

fn cell(row: &PgRow, at: usize, kind: &str) -> Result<Value, sqlx::Error> {
    Ok(match kind {
        "TEXT" => json!(row.try_get::<Option<String>, _>(at)?),
        "BOOL" => json!(row.try_get::<Option<bool>, _>(at)?),
        "INT4" => json!(row.try_get::<Option<i32>, _>(at)?),
        "FLOAT8" => json!(row.try_get::<Option<f64>, _>(at)?.map(float15)),
        "TIMESTAMP" => json!(row.try_get::<Option<DbTime>, _>(at)?),
        "TIMESTAMPTZ" => {
            let time = row.try_get::<Option<OffsetDateTime>, _>(at)?;
            json!(time.map(DbTime::from))
        }
        "UUID" => json!(row.try_get::<Option<Uuid>, _>(at)?),
        // Prisma reads a list that is NULL as an empty one.
        "TEXT[]" => json!(
            row.try_get::<Option<Vec<String>>, _>(at)?
                .unwrap_or_default()
        ),
        "JSONB" => {
            let stored = row.try_get::<Option<Value>, _>(at)?;
            js_json::as_javascript(stored.unwrap_or_default())
        }
        other => {
            let kind = format!("a column of the type {other}");
            return Err(sqlx::Error::Decode(kind.into()));
        }
    })
}

/// `.catch(() => null)`, but for a right or a function that this service's login lacks.
fn or_null<T>(part: &str, read: Result<T, DbError>) -> Result<Option<T>, Error> {
    match read {
        Ok(read) => Ok(Some(read)),
        Err(error) if matches!(error.sqlstate().as_deref(), Some(NO_RIGHT | NO_FUNCTION)) => {
            Err(error.into())
        }
        Err(error) => {
            tracing::warn!(op = "account-export", part, %error, "a part of a copy is missing");
            Ok(None)
        }
    }
}

/// Everything of the row but the key to the mail settings and how eno weighs the account, which `trustSummary` sums up.
fn account(profile: &Profile) -> Value {
    json!({
        "id": profile.id,
        "email": profile.email,
        "displayName": profile.display_name,
        "avatarUrl": profile.avatar_url,
        "avatarColor": profile.avatar_color,
        "phone": profile.phone,
        "locale": profile.locale,
        "accountType": profile.account_type,
        "businessName": profile.business_name,
        "reportCooldownUntil": profile.report_cooldown_until,
        "enforcementUntil": profile.enforcement_until,
        "goodStandingSince": profile.good_standing_since,
        "dailyReminderOptIn": profile.daily_reminder_opt_in,
        "availabilitySkips": profile.availability_skips,
        "weeklyDigestOptIn": profile.weekly_digest_opt_in,
        "attrSource": profile.attr_source,
        "attrMedium": profile.attr_medium,
        "attrCampaign": profile.attr_campaign,
        "attrReferrer": profile.attr_referrer,
        "attrLandingAt": profile.attr_landing_at,
        "tosAcceptedAt": profile.tos_accepted_at,
        "tosVersion": profile.tos_version,
        "lastSeenAt": profile.last_seen_at,
        "createdAt": profile.created_at,
        "updatedAt": profile.updated_at,
        "verificationStatus": profile.verification_status,
        "verificationTier": profile.verification_tier,
        "verificationMethod": profile.verification_method,
        "verifiedAt": profile.verified_at,
        "documentExpiresAt": profile.document_expires_at,
        "complianceFlag": profile.compliance_flag,
        "complianceFlaggedAt": profile.compliance_flagged_at,
        "sellingIntentAt": profile.selling_intent_at,
        "verificationPromptCount": profile.verification_prompt_count,
        "lastVerificationPromptAt": profile.last_verification_prompt_at,
        "verificationNudgeOptOut": profile.verification_nudge_opt_out,
    })
}

/// `withoutBuyerIds`: who was asked is taken out of each entry. What is no list is `null`.
fn without_buyer_ids(history: &Value) -> Value {
    let history = history.as_str().filter(|text| !text.is_empty());
    let Some(Ok(Value::Array(entries))) = history.map(js_json::parse) else {
        return Value::Null;
    };
    let entry = |entry: Value| match entry {
        Value::Object(mut entry) => {
            entry.shift_remove("i");
            Value::Object(entry)
        }
        // `{ ...list }`
        Value::Array(items) => {
            let items = items.into_iter().enumerate();
            Value::Object(items.map(|(at, item)| (at.to_string(), item)).collect())
        }
        _ => Value::Null,
    };
    let entries: Vec<Value> = entries.into_iter().map(entry).collect();
    js_json::stringify(&entries).map_or(Value::Null, Value::String)
}

/// ⛔ In words: the reason of a row can be a note of the team.
fn trust_event(row: Fields) -> Value {
    let text = |name: &str| row.get(name).and_then(Value::as_str);
    json!({
        "event": describe_trust_event(text("type").unwrap_or_default(), text("reason")),
        "points": row.get("points"),
        "createdAt": row.get("createdAt"),
    })
}

fn suggestions(mut rows: Vec<Fields>) -> Vec<Fields> {
    for row in &mut rows {
        if let Some(school) = row
            .get_mut("school")
            .filter(|school| school["slug"].is_null())
        {
            *school = Value::Null;
        }
    }
    rows
}

/// What a sign-in provider shared, without whatever is named after a token or a secret.
fn without_tokens(mut row: Fields) -> Fields {
    if let Some(shared) = row.get_mut("shared") {
        let Value::Object(mut kept) = shared.take() else {
            *shared = json!({});
            return row;
        };
        kept.retain(|name, _| {
            let name = name.to_ascii_lowercase();
            !name.contains("token") && !name.contains("secret")
        });
        *shared = Value::Object(kept);
    }
    row
}

#[cfg(test)]
#[path = "export_tests.rs"]
mod tests;
