//! `src/app/api/admin/enforcement/route.ts`; unit `area:admin-enforcement#1`, note `area-admin-enforcement-1.md`.
//!
//! Admin › Moderation, the enforcement desk. `GET` is its queue, or with `?charges=<action>` the severe charges an overturn can choose from.
//! `POST {action, …}` lifts, overturns, releases, sets a state by hand, and closes appeals and silent flags.
//!
//! ⛔ A scam hold is derived from the ledger, so a plain lift, or a state below `held` set by hand, is refused while it stands: the nightly
//! sync would undo it after the seller was told that all is back. [`eno_trust::scam_hold`] has the ways out that last.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    collections::{HashMap, HashSet},
    net::IpAddr,
    sync::{Arc, OnceLock},
};

use axum::{
    Router,
    extract::{Request, State},
    http::{Method, StatusCode},
    response::{IntoResponse, Response},
};
use eno_base::{
    enforcement_machine::{
        ENFORCEMENT_STATES, EnforcementDecision, EnforcementState, FLAG_REASONS,
        enforcement_reason::{ADMIN_MANUAL, SCAM_HOLD},
    },
    trust_math::DAY_MS,
};
use eno_core::{
    cx::{Cx, Error},
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::{Db, DbError, DbTime, sqlx};
use eno_guard::{ApiError, ClientIp, Json, code, error_text, exports, read_json_within};
use eno_session::admin::{Caller, put_set_cookies};
use eno_trust::{
    enforcement::{
        Applied, ApplyCtx, EnfError, LiftTo, apply_enforcement, dismiss_flag, lift_action,
        uphold_appeal,
    },
    scam_hold::{
        Ruling, ScamHoldRefusal, overturn_scam_hold, profile_has_scam_hold, release_scam_hold,
        scam_charges_for_action,
    },
};
use js_compat::{json, text, url::Query, value};
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

/// As much of a body as Next hands over: a longer one is no JSON.
const MAX_BODY: usize = 10 * 1024 * 1024;
const PATH: &str = "/api/admin/enforcement";
const HOUR_MS: i64 = 3_600_000;
/// A report the seller has not answered for this long goes to the front.
const SLA_HOURS: i64 = 72;
/// Far above what any account has. ⛔ More is refused and never cut: a part of a selection must not be applied.
const OVERTURN_MAX_REPORTS: usize = 100;
/// In UTF-16 units, as `slice` counts.
const NOTE_MAX: usize = 1000;

type Auth = Arc<OnceLock<Result<Option<SupabaseHttp>, String>>>;

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let of_get = auth.clone();
    let get = async move |State(cx): State<Cx>, request: Request| gate(cx, &of_get, request).await;
    let post = async move |State(cx): State<Cx>, request: Request| gate(cx, &auth, request).await;
    Router::new().route(PATH, exports().get(get).post(post).done())
}

/// Admins only, on both methods, and before the body is read.
async fn gate(cx: Cx, auth: &Auth, request: Request) -> Response {
    let Ok(Some(http)) = auth.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
        return unhandled(&"no sign-in with these settings");
    };
    let visitor = request.extensions().get::<ClientIp>();
    let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
    let caller = Caller::new(&cx, http, request.headers(), visitor);
    let mut answer = match caller.admin().await {
        None => ApiError::not_admin().into_response(),
        Some(admin) if request.method() == Method::POST => rule(cx, admin, request).await,
        Some(_) => show(&cx.db, request.uri().query().unwrap_or_default()).await,
    };
    put_set_cookies(&caller, answer.headers_mut());
    answer
}

fn unhandled(error: &dyn std::fmt::Display) -> Response {
    tracing::error!(%error, op = "route.unhandled", path = PATH);
    ApiError::internal().into_response()
}

fn not_active() -> Response {
    ApiError::new(code!("not_active"), StatusCode::CONFLICT).into_response()
}

// ---- GET

async fn show(db: &Db, query: &str) -> Response {
    let query = Query::parse(query);
    let charges_of = text::trim(query.get("charges").unwrap_or_default());
    if !charges_of.is_empty() {
        return match scam_charges_for_action(db, charges_of).await {
            Ok(Some(charges)) => Json(json!({ "charges": charges })).into_response(),
            Ok(None) => not_active(),
            Err(error) => unhandled(&error),
        };
    }
    let buyer_waiting = match buyers_waiting(db).await {
        Ok(waiting) => waiting,
        Err(error) => return unhandled(&error),
    };
    match queue(db, buyer_waiting).await {
        Ok(queue) => Json(queue).into_response(),
        Err(error) => {
            tracing::error!(%error, "[admin/enforcement] queue load failed");
            ApiError::new(code!("queue_failed"), StatusCode::INTERNAL_SERVER_ERROR).into_response()
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Queue {
    actions: Vec<Item>,
    flags: Vec<Item>,
    appeals: Vec<Item>,
    buyer_waiting: Vec<Waiting>,
}

#[derive(sqlx::FromRow, Serialize)]
#[sqlx(rename_all = "camelCase")]
#[serde(rename_all = "camelCase")]
struct Waiting {
    id: String,
    reason: String,
    detail: Option<String>,
    created_at: DbTime,
    listing_id: Option<String>,
    conversation_id: Option<String>,
    reporter_profile_id: Option<Uuid>,
    target_profile_id: Option<Uuid>,
    target_seller_id: Option<String>,
    #[sqlx(skip)]
    waiting_hours: i64,
}

/// The buyer who has waited longest first. Reports of people whose reports were false before do not jump the queue.
async fn buyers_waiting(db: &Db) -> Result<Vec<Waiting>, DbError> {
    let now = DbTime::now().millis();
    let mut waiting: Vec<Waiting> = sqlx::query_as(
        r#"SELECT "id", "reason", "detail", "createdAt", "listingId", "conversationId", "reporterProfileId", "targetProfileId", "targetSellerId"
           FROM "Report" WHERE "status" = 'open' AND "sellerRespondedAt" IS NULL AND "createdAt" < $1
           ORDER BY "createdAt", "id" LIMIT 100"#,
    )
    .bind(DbTime::from_millis(now - SLA_HOURS * HOUR_MS))
    .fetch_all(db)
    .await?;
    if waiting.is_empty() {
        return Ok(waiting);
    }
    let ids: Vec<&str> = waiting.iter().map(|r| r.id.as_str()).collect();
    let screened: Result<Vec<String>, _> = sqlx::query_scalar(
        r#"SELECT "id" FROM "Report" WHERE "id" = ANY($1) AND "preScreen" ORDER BY "id""#,
    )
    .bind(ids)
    .fetch_all(db)
    .await;
    let screened: HashSet<String> = match screened {
        Ok(ids) => ids.into_iter().collect(),
        Err(error) => {
            let error = DbError::from(error);
            tracing::warn!(%error, "[admin/enforcement] nobody knows which reports were screened");
            HashSet::new()
        }
    };
    waiting.retain(|report| !screened.contains(&report.id));
    for report in &mut waiting {
        report.waiting_hours = (now - report.created_at.millis()).div_euclid(HOUR_MS);
    }
    Ok(waiting)
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct ActionRow {
    id: String,
    profile_id: Uuid,
    state: String,
    reason: String,
    admin_note: Option<String>,
    trigger_report_id: Option<String>,
    decided_by: String,
    status: String,
    expires_at: Option<DbTime>,
    pulled_listing_ids: Option<String>,
    appeal_text: Option<String>,
    appealed_at: Option<DbTime>,
    appeal_outcome: Option<String>,
    created_at: DbTime,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    id: String,
    profile_id: Uuid,
    state: String,
    reason: String,
    admin_note: Option<String>,
    trigger_report_id: Option<String>,
    decided_by: String,
    status: String,
    expires_at: Option<DbTime>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pulled_count: Option<Value>,
    appeal_text: Option<String>,
    appealed_at: Option<DbTime>,
    appeal_outcome: Option<String>,
    created_at: DbTime,
    profile: Option<Person>,
}

#[derive(sqlx::FromRow, Clone, Serialize)]
#[sqlx(rename_all = "camelCase")]
#[serde(rename_all = "camelCase")]
struct Person {
    display_name: Option<String>,
    email: Option<String>,
    trust_score: i32,
    trust_tier: String,
}

#[derive(sqlx::FromRow)]
struct PersonRow {
    id: Uuid,
    #[sqlx(flatten)]
    person: Person,
}

/// `JSON.parse(list).length`: only lists are written, but the column takes any text. `None` is `undefined`, which leaves the name out.
fn pulled_count(list: Option<&str>) -> Option<Value> {
    match json::parse(list.unwrap_or_default()) {
        Ok(Value::Array(ids)) => Some(ids.len().into()),
        Ok(Value::String(text)) => Some(text::utf16_len(&text).into()),
        Ok(Value::Object(map)) => map.get("length").cloned(),
        Ok(Value::Bool(_) | Value::Number(_)) => None,
        Ok(Value::Null) | Err(_) => Some(0.into()),
    }
}

impl ActionRow {
    fn item(self, people: &HashMap<Uuid, Person>) -> Item {
        Item {
            profile: people.get(&self.profile_id).cloned(),
            pulled_count: pulled_count(self.pulled_listing_ids.as_deref()),
            id: self.id,
            profile_id: self.profile_id,
            state: self.state,
            reason: self.reason,
            admin_note: self.admin_note,
            trigger_report_id: self.trigger_report_id,
            decided_by: self.decided_by,
            status: self.status,
            expires_at: self.expires_at,
            appeal_text: self.appeal_text,
            appealed_at: self.appealed_at,
            appeal_outcome: self.appeal_outcome,
            created_at: self.created_at,
        }
    }
}

macro_rules! actions {
    ($rest:literal) => {
        sqlx::query_as::<_, ActionRow>(concat!(
            r#"SELECT "id", "profileId", "state", "reason", "adminNote", "triggerReportId", "decidedBy", "status", "expiresAt",
                 "pulledListingIds", "appealText", "appealedAt", "appealOutcome", "createdAt" FROM "EnforcementAction" WHERE "#,
            $rest,
            " LIMIT 100"
        ))
    };
}

async fn queue(db: &Db, buyer_waiting: Vec<Waiting>) -> Result<Queue, DbError> {
    let actions = actions!(
        r#""status" = 'active' AND "reason" <> ALL($1) ORDER BY "createdAt" DESC, "id" DESC"#
    );
    // Silent notes, to dismiss or to act on.
    let flags = actions!(
        r#""status" = 'active' AND "reason" = ANY($1) ORDER BY "createdAt" DESC, "id" DESC"#
    );
    // Of ended actions too: an appeal that events have answered still deserves a person's word.
    let appeals = actions!(
        r#""appealedAt" IS NOT NULL AND "appealResolvedAt" IS NULL ORDER BY "appealedAt", "id""#
    );
    let (actions, flags, appeals) = tokio::try_join!(
        actions.bind(FLAG_REASONS).fetch_all(db),
        flags.bind(FLAG_REASONS).fetch_all(db),
        appeals.fetch_all(db),
    )?;
    let ids: HashSet<Uuid> = [&actions, &flags, &appeals]
        .into_iter()
        .flatten()
        .map(|action| action.profile_id)
        .collect();
    let people: Vec<PersonRow> = if ids.is_empty() {
        Vec::new()
    } else {
        sqlx::query_as(
            r#"SELECT "id", "displayName", "email", "trustScore", "trustTier" FROM "Profile" WHERE "id" = ANY($1) ORDER BY "id""#,
        )
        .bind(ids.into_iter().collect::<Vec<_>>())
        .fetch_all(db)
        .await?
    };
    let people: HashMap<Uuid, Person> = people.into_iter().map(|p| (p.id, p.person)).collect();
    let items = |rows: Vec<ActionRow>| rows.into_iter().map(|row| row.item(&people)).collect();
    Ok(Queue {
        actions: items(actions),
        flags: items(flags),
        appeals: items(appeals),
        buyer_waiting,
    })
}

// ---- POST

async fn rule(cx: Cx, admin: String, request: Request) -> Response {
    let Ok(body) = read_json_within(request, MAX_BODY).await else {
        return error_text(StatusCode::BAD_REQUEST, "Invalid body");
    };
    // A visitor who leaves now has still ruled.
    let own = cx.clone();
    let ruled = cx
        .db
        .run_to_end(async move { act(&own, &admin, &body).await });
    ruled.await.unwrap_or_else(|error: Error| unhandled(&error))
}

/// `String(value || '')`
fn word(body: &Value, name: &str) -> String {
    let value = body.get(name);
    if value::truthy(value) {
        value::to_text(value)
    } else {
        String::new()
    }
}

fn trimmed(body: &Value, name: &str) -> String {
    text::trim(&word(body, name)).to_owned()
}

/// `reportIds`, whatever the action. An element that is no text refuses them all.
fn named_reports(body: &Value) -> Result<Vec<String>, Response> {
    let bad = StatusCode::BAD_REQUEST;
    let ids = match body.get("reportIds") {
        None => return Ok(Vec::new()),
        Some(Value::Array(ids)) => ids
            .iter()
            .map(|id| id.as_str().map(str::to_owned))
            .collect(),
        Some(_) => None,
    };
    let Some(ids): Option<Vec<String>> = ids else {
        return Err(ApiError::new(code!("invalid_input"), bad).into_response());
    };
    if ids.len() > OVERTURN_MAX_REPORTS {
        let refusal = json!({ "error": "too_many_rows", "max": OVERTURN_MAX_REPORTS });
        return Err((bad, Json(refusal)).into_response());
    }
    Ok(ids)
}

/// `{ "ok": true, … }`. `held`: listings that came back and wait for the seller's identity, named only when there are any.
#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Done {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    applied: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    state: Option<EnforcementState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    charges: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    remaining: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    held: Option<u64>,
}

impl Done {
    fn new(parked: u64) -> Self {
        Self {
            ok: true,
            held: (parked > 0).then_some(parked),
            ..Self::default()
        }
    }
}

impl IntoResponse for Done {
    fn into_response(self) -> Response {
        Json(self).into_response()
    }
}

fn ruling(ruling: Ruling) -> Response {
    match ruling {
        Ok(outcome) => Done {
            state: Some(outcome.state),
            charges: Some(outcome.charges),
            remaining: outcome.remaining,
            ..Done::new(outcome.parked)
        }
        .into_response(),
        Err(refusal) => {
            let status = match refusal {
                ScamHoldRefusal::PlanRequired { .. } | ScamHoldRefusal::InvalidInput => {
                    StatusCode::BAD_REQUEST
                }
                _ => StatusCode::CONFLICT,
            };
            (status, Json(refusal)).into_response()
        }
    }
}

fn use_release() -> Response {
    ApiError::new(code!("scam_hold_use_release"), StatusCode::CONFLICT).into_response()
}

async fn act(cx: &Cx, admin: &str, body: &Value) -> Result<Response, Error> {
    let reports = match named_reports(body) {
        Ok(reports) => reports,
        Err(refusal) => return Ok(refusal),
    };
    let action = word(body, "action");
    let known = [
        "lift",
        "overturn",
        "overturn_scam",
        "release_scam_hold",
        "uphold_appeal",
        "dismiss_flag",
    ];
    if action == "set-state" {
        return set_state(cx, admin, body).await;
    }
    if !known.contains(&action.as_str()) {
        return Ok(error_text(StatusCode::BAD_REQUEST, "Unknown action"));
    }
    let id = trimmed(body, "id");
    if id.is_empty() {
        return Ok(error_text(StatusCode::BAD_REQUEST, "Missing id"));
    }
    let closed = |closed: bool, refusal: ApiError| {
        if closed {
            Done::new(0).into_response()
        } else {
            refusal.into_response()
        }
    };
    let conflict = StatusCode::CONFLICT;
    Ok(match action.as_str() {
        "lift" => end(cx, &id, LiftTo::Lifted, admin, &reports).await?,
        "overturn" => end(cx, &id, LiftTo::Overturned, admin, &reports).await?,
        "overturn_scam" => ruling(overturn_scam_hold(cx, &id, admin, &reports).await?),
        "release_scam_hold" => {
            let plan = body.get("plan").filter(|plan| !plan.is_null());
            let plan = plan.map_or_else(String::new, |plan| value::to_text(Some(plan)));
            ruling(release_scam_hold(cx, &id, admin, &plan, DbTime::now()).await?)
        }
        "uphold_appeal" => {
            let refusal = ApiError::new(code!("no_pending_appeal"), conflict);
            closed(uphold_appeal(cx, &id).await, refusal)
        }
        // ⛔ Not a lift, which would put a suspended account back in good standing.
        _ => {
            let refusal = ApiError::new(code!("not_a_flag"), conflict);
            closed(dismiss_flag(&cx.db, &id).await, refusal)
        }
    })
}

/// Ends an action. One that a scam charge holds is refused, whichever row was clicked, except that the overturn of the hold itself overturns
/// its reports.
async fn end(
    cx: &Cx,
    id: &str,
    to: LiftTo,
    admin: &str,
    reports: &[String],
) -> Result<Response, Error> {
    // Postgres refuses the character, so no action has such an id.
    if id.contains('\0') {
        return Ok(not_active());
    }
    let target: Option<(Uuid, String, String)> = sqlx::query_as(
        r#"SELECT "profileId", "reason", "status" FROM "EnforcementAction" WHERE "id" = $1"#,
    )
    .bind(id)
    .fetch_optional(&cx.db)
    .await
    .map_err(DbError::from)?;
    let Some((profile, reason, status)) = target else {
        return Ok(not_active());
    };
    if to == LiftTo::Overturned && status == "active" && reason == SCAM_HOLD {
        return Ok(ruling(overturn_scam_hold(cx, id, admin, reports).await?));
    }
    if profile_has_scam_hold(&cx.db, profile).await? {
        return Ok(use_release());
    }
    let Applied { changed, parked } = lift_action(cx, id, to).await?;
    Ok(if changed {
        Done::new(parked).into_response()
    } else {
        not_active()
    })
}

/// A person's decision, which the system never softens. From a silent flag it answers that flag too.
async fn set_state(cx: &Cx, admin: &str, body: &Value) -> Result<Response, Error> {
    let bad_request = || ApiError::bad_request().into_response();
    let not_found = || error_text(StatusCode::NOT_FOUND, "Not found");
    let profile = trimmed(body, "profileId");
    let state = word(body, "state");
    let state = ENFORCEMENT_STATES.into_iter().find(|s| s.as_str() == state);
    let (false, Some(state)) = (profile.is_empty(), state) else {
        return Ok(bad_request());
    };
    if profile.contains('\0') {
        return Ok(not_found());
    }
    // Postgres reads the id: what is no uuid is an error of the database, as today, and not a missing person.
    let profile: Option<Uuid> =
        sqlx::query_scalar(r#"SELECT "id" FROM "Profile" WHERE "id" = $1::text::uuid"#)
            .bind(profile)
            .fetch_optional(&cx.db)
            .await
            .map_err(DbError::from)?;
    let Some(profile) = profile else {
        return Ok(not_found());
    };
    // A lift by another name.
    if state < EnforcementState::Held && profile_has_scam_hold(&cx.db, profile).await? {
        return Ok(use_release());
    }
    let reason = Some(trimmed(body, "reason")).filter(|reason| !reason.is_empty());
    let note = text::utf16_truncate(&trimmed(body, "note"), NOTE_MAX);
    let next = EnforcementDecision {
        state,
        reason: reason.unwrap_or_else(|| ADMIN_MANUAL.to_owned()),
        expires_at: expiry(value::to_number(body.get("days")), DbTime::now().millis()),
    };
    let ctx = ApplyCtx {
        decided_by: admin,
        admin_note: Some(note.as_str()).filter(|note| !note.is_empty()),
        ..ApplyCtx::default()
    };
    let Applied { changed, parked } = match apply_enforcement(cx, profile, &next, ctx).await {
        // A NUL in the reason or the note, which Postgres refuses. ⚠️ Not asked before: a state the account has already
        // writes neither, and good standing keeps no action.
        Err(EnfError::Failed(Error::Db(error))) if error.sqlstate().as_deref() == Some("22021") => {
            return Ok(bad_request());
        }
        done => done.map_err(Error::from)?,
    };
    let flag = trimmed(body, "flagId");
    if !flag.is_empty() {
        dismiss_flag(&cx.db, &flag).await;
    }
    Ok(Done {
        applied: Some(changed),
        ..Done::new(parked)
    }
    .into_response())
}

/// Parts of a day count, and what is no positive number is no end. A moment that no date reaches is refused where it is written.
fn expiry(days: f64, now: i64) -> Option<i64> {
    (days.is_finite() && days > 0.0).then_some((now as f64 + days * DAY_MS as f64) as i64)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
#[path = "enforcement_tests.rs"]
mod tests;
