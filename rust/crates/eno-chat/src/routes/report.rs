//! `src/app/api/report/route.ts`; unit `area:report#1`, note `area-report-1.md`.
//!
//! `POST`: somebody reports a listing, the other side of a chat, a shop or, behind the gate `ugc-safety`, a review or a help text. A new case
//! answers 201 with its id, a second report on the same thing 200 with the id of the open one.
//!
//! ⛔ The two silent answers, `{"ok":true}` without an id (fifty open reports on a listing; a report of the same person rejected less than a
//! day ago), stay byte-identical: they must not tell which rule held, or that there is one to wait out.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    net::IpAddr,
    sync::{Arc, OnceLock},
};

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_base::{
    app_review_gates::{Gate, Gates},
    enforcement_machine::{ReporterStanding, reporter_standing},
    report_refile::{REFILE_COOLDOWN_STATUSES, refile_suppressed},
    reported_content_pointer::{ContentKind, is_content_id},
};
use eno_core::{
    cx::{Cx, Error},
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::{BoxFuture, Db, DbError, DbErrorKind, DbTime, cuid};
use eno_guard::{
    ApiError, ClientIp, Json, Limit, RateLimiter, code, error_text, exports, read_json_within,
};
use eno_messages::reported_content::{ContentReport, file_content_report};
use eno_session::admin::{Caller, PhoneCredit, Profile, put_set_cookies};
use eno_trust::{
    dispute::{Notice, ReportRef, WINDOW_MS, notify, respondent},
    trust::{record_phone_verified, severity_for_reason},
};
use js_compat::{
    text::{trim, utf16_truncate},
    value::{to_text, truthy},
};
use serde_json::{Value, json};
use uuid::Uuid;

pub(super) const PER_REPORTER: Limit = Limit {
    bucket: "report",
    max: 10,
    window_sec: 3600,
    strict: true,
};
/// As much as Next hands over.
pub(super) const MAX_BODY: usize = 10 << 20;

const REASONS: [&str; 7] = [
    "scam",
    "counterfeit",
    "sold",
    "wrong-info",
    "duplicate",
    "offensive",
    "other",
];
/// What the dialog offers for a review or a help text.
const CONTENT_REASONS: [&str; 3] = ["scam", "offensive", "other"];
const MAX_OPEN_PER_LISTING: i64 = 50;
/// In UTF-16 units.
const MAX_DETAIL: usize = 1000;

pub fn routes() -> Router<Cx> {
    let door = Arc::new(Door::default());
    let post = async move |State(cx): State<Cx>, request: Request| {
        let Some(caller) = door.caller(&cx, &request) else {
            return ApiError::auth_required().into_response();
        };
        let path = request.uri().path().to_owned();
        let done = file(&cx, &caller, request).await;
        answer(done, &caller, &path)
    };
    Router::new().route("/api/report", exports().post(post).done())
}

async fn file(cx: &Cx, caller: &Caller, request: Request) -> Result<Response, Stop> {
    let me = caller.profile().await?;
    let me = me.ok_or(ApiError::auth_required())?;
    // ⛔ Before the limit: who may not report at all must not read "try later".
    if reporter_standing(me.false_report_strikes) == ReporterStanding::Blocked {
        return Err(ApiError::new(code!("reporting_blocked"), StatusCode::FORBIDDEN).into());
    }
    let now = DbTime::now().millis();
    if me
        .report_cooldown_until
        .is_some_and(|until| until.millis() > now)
    {
        return Err(too_often(code!("report_cooldown")).into());
    }
    if !cx.db.check(&PER_REPORTER, &me.id.to_string()).await.allowed {
        return Err(too_often(code!("rate_limited")).into());
    }
    let body = read_json_within(request, MAX_BODY).await;
    let body = body.map_err(|_| INVALID_BODY)?;
    let said = Said::read(&body)?;
    // PostgreSQL does not store it.
    if said
        .detail
        .as_ref()
        .is_some_and(|detail| detail.contains('\0'))
    {
        return Err(INVALID_BODY);
    }
    let case = match target(&cx.db, said, &me).await? {
        Target::Case(case) => case,
        Target::ManyOpen => return Ok(accepted()),
        Target::None(said) => return about_content(cx, &body, &said, &me).await,
    };
    if case.person == Some(me.id) {
        return Err(cannot_report_self().into());
    }
    if let Some(open) = case.own_open(&cx.db).await? {
        return Ok(accepted_as(&open));
    }
    if refile_suppressed(&case.own_rejected(&cx.db).await?, DbTime::now().millis()) {
        return Ok(accepted());
    }
    // To its end, also when the visitor leaves: both sides must hear of a case that was saved.
    let own = cx.clone();
    cx.db
        .run_to_end(async move { open(&own, &case).await })
        .await
}

/// What the body says, as `x ? String(x).trim() : null` reads it. An id of white space only is `Some("")`: it names no target, but TypeScript
/// stores it.
struct Said {
    reason: &'static str,
    detail: Option<String>,
    conversation: Option<String>,
    listing: Option<String>,
    seller: Option<String>,
}

impl Said {
    fn read(body: &Value) -> Result<Self, Stop> {
        let text = |name: &str| {
            let value = body.get(name).filter(|value| truthy(Some(value)))?;
            Some(trim(&to_text(Some(value))).to_owned())
        };
        let reason = text("reason").unwrap_or_default();
        let reason = REASONS.into_iter().find(|known| *known == reason);
        Ok(Self {
            reason: reason.ok_or(INVALID_REASON)?,
            detail: text("detail").map(|detail| utf16_truncate(&detail, MAX_DETAIL)),
            conversation: text("conversationId"),
            listing: text("listingId"),
            seller: text("sellerId"),
        })
    }
}

const INVALID_BODY: Stop = Stop::Text(StatusCode::BAD_REQUEST, "Invalid body");
const INVALID_REASON: Stop = Stop::Text(StatusCode::BAD_REQUEST, "Invalid reason");
const NO_CONVERSATION: Stop = Stop::Text(StatusCode::NOT_FOUND, "Conversation not found");
const NO_LISTING: Stop = Stop::Text(StatusCode::NOT_FOUND, "Listing not found");
const NO_SELLER: Stop = Stop::Text(StatusCode::NOT_FOUND, "Seller not found");
const MISSING_TARGET: Stop = Stop::Text(StatusCode::BAD_REQUEST, "Missing target");

fn filled(id: Option<&str>) -> Option<&str> {
    id.filter(|id| !id.is_empty())
}

/// PostgreSQL takes no NUL in a text, so no row has such an id; NULL finds none either.
pub(super) fn storable(id: &str) -> Option<&str> {
    Some(id).filter(|id| !id.contains('\0'))
}

enum Target {
    Case(Case),
    /// Accepted in silence.
    ManyOpen,
    /// Neither a chat nor a listing nor a shop.
    None(Said),
}

/// The report as it will be stored.
#[derive(Debug)]
struct Case {
    reporter: Uuid,
    strikes: i32,
    reason: &'static str,
    detail: Option<String>,
    conversation: Option<String>,
    listing: Option<String>,
    /// The account reported, if the shop has one.
    person: Option<Uuid>,
    seller: Option<String>,
}

/// ⛔ Only the id of the most exact target is taken from the body. Whose it is, the tables say.
async fn target(db: &Db, said: Said, me: &Profile) -> Result<Target, Stop> {
    let mut case = Case {
        reporter: me.id,
        strikes: me.false_report_strikes,
        reason: said.reason,
        detail: said.detail.clone(),
        conversation: said.conversation.clone(),
        listing: said.listing.clone(),
        person: None,
        seller: None,
    };
    if let Some(id) = filled(said.conversation.as_deref()) {
        let chat = sqlx::query_as::<_, (Uuid, Option<Uuid>, String)>(
            r#"SELECT "buyerProfileId", "sellerProfileId", "sellerId" FROM "Conversation" WHERE id = $1"#,
        );
        let chat = chat.bind(storable(id)).fetch_optional(db).await?;
        let (buyer, seller, shop) = chat.ok_or(NO_CONVERSATION)?;
        // ⛔ Never the listing of the body: a report that is confirmed takes its listing down, and this one is about a person.
        case.listing = None;
        if buyer == me.id {
            (case.person, case.seller) = (seller, Some(shop));
        } else if seller == Some(me.id) {
            case.person = Some(buyer);
        } else {
            return Err(ApiError::new(code!("not_participant"), StatusCode::FORBIDDEN).into());
        }
    } else if let Some(id) = filled(said.listing.as_deref()) {
        let listing = sqlx::query_as::<_, (String, Option<Uuid>)>(
            r#"SELECT l."sellerId", s."ownerId" FROM "Listing" l LEFT JOIN "Seller" s ON s.id = l."sellerId" WHERE l.id = $1"#,
        );
        let listing = listing.bind(storable(id)).fetch_optional(db).await?;
        let (shop, owner) = listing.ok_or(NO_LISTING)?;
        (case.person, case.seller) = (owner, Some(shop));
        let open = sqlx::query_scalar::<_, i64>(
            r#"SELECT count(*) FROM "Report" WHERE "listingId" = $1 AND status = 'open'"#,
        );
        if open.bind(id).fetch_one(db).await? >= MAX_OPEN_PER_LISTING {
            return Ok(Target::ManyOpen);
        }
    } else if let Some(id) = filled(said.seller.as_deref()) {
        let owner = sqlx::query_scalar::<_, Option<Uuid>>(
            r#"SELECT "ownerId" FROM "Seller" WHERE id = $1"#,
        );
        let owner = owner.bind(storable(id)).fetch_optional(db).await?;
        case.person = owner.ok_or(NO_SELLER)?;
        case.seller = said.seller;
    } else {
        return Ok(Target::None(said));
    }
    Ok(Target::Case(case))
}

/// Which reports of `$1` are about the same thing, exactly as the unique indexes on open reports have it: the chat; or the listing; or the
/// shop itself, by its account or, without one, by its own id. A report on another listing of the shop is another thing.
macro_rules! own_about_the_same {
    ($select:literal, $status:literal, $order:literal) => {
        concat!(
            $select,
            r#" FROM "Report" WHERE "reporterProfileId" = $1 AND "conversationId" IS NOT DISTINCT FROM $2
              AND ($2 IS NOT NULL OR ("listingId" IS NOT DISTINCT FROM $3
              AND ($3 IS NOT NULL OR ("targetProfileId" IS NOT DISTINCT FROM $4
              AND ($4 IS NOT NULL OR "targetSellerId" = $5))))) AND "#,
            $status,
            $order
        )
    };
}

const OWN_OPEN: &str = own_about_the_same!("SELECT id", "status = 'open'", " ORDER BY id LIMIT 1");
const OWN_REJECTED: &str = own_about_the_same!(
    r#"SELECT "resolvedAt", "createdAt""#,
    "status = ANY($6)",
    r#" ORDER BY "createdAt" DESC, id DESC LIMIT 10"#
);

impl Case {
    async fn own_open(&self, db: &Db) -> Result<Option<String>, DbError> {
        let open = sqlx::query_scalar(OWN_OPEN)
            .bind(self.reporter)
            .bind(filled(self.conversation.as_deref()))
            .bind(filled(self.listing.as_deref()))
            .bind(self.person)
            .bind(&self.seller);
        Ok(open.fetch_optional(db).await?)
    }

    /// When they were settled and made. ⚠️ Not the confirmed ones: who was right may report again at once.
    async fn own_rejected(&self, db: &Db) -> Result<Vec<(Option<DbTime>, DbTime)>, DbError> {
        let rejected = sqlx::query_as(OWN_REJECTED)
            .bind(self.reporter)
            .bind(filled(self.conversation.as_deref()))
            .bind(filled(self.listing.as_deref()))
            .bind(self.person)
            .bind(&self.seller)
            .bind(REFILE_COOLDOWN_STATUSES);
        Ok(rejected.fetch_all(db).await?)
    }

    async fn save(&self, db: &Db) -> Result<String, DbError> {
        let (id, now) = (cuid(), DbTime::now());
        sqlx::query(
            r#"INSERT INTO "Report" (id, "listingId", "conversationId", "reporterProfileId", "targetProfileId", "targetSellerId",
                 reason, detail, severity, status, "evidenceUntil", "createdAt")
               VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, 'open', $10, $11)"#,
        )
        .bind(&id)
        .bind(&self.listing)
        .bind(&self.conversation)
        .bind(self.reporter)
        .bind(self.person)
        .bind(&self.seller)
        .bind(self.reason)
        .bind(&self.detail)
        .bind(severity_for_reason(self.reason).as_str())
        .bind(DbTime::from_millis(now.millis() + WINDOW_MS))
        .bind(now)
        .execute(db.one_write())
        .await?;
        Ok(id)
    }
}

async fn open(cx: &Cx, case: &Case) -> Result<Response, Stop> {
    let id = match case.save(&cx.db).await {
        Ok(id) => id,
        // Two taps at once: the other one's case is the answer.
        Err(error) if error.kind() == DbErrorKind::UniqueViolation => {
            return match case.own_open(&cx.db).await? {
                Some(open) => Ok(accepted_as(&open)),
                // Stored as it is, a blank chat id is the same "chat" for every report of this person.
                None if case.conversation.as_deref() == Some("") => Err(NO_CONVERSATION),
                None => Err(error.into()),
            };
        }
        // The listing has gone in between, or its id is blank.
        Err(error) if error.kind() == DbErrorKind::ForeignKeyViolation => return Err(NO_LISTING),
        Err(error) => return Err(error.into()),
    };
    if reporter_standing(case.strikes) == ReporterStanding::Prescreen {
        // Only the place in the queue: the case is filed either way.
        sqlx::query(r#"UPDATE "Report" SET "preScreen" = true WHERE id = $1"#)
            .bind(&id)
            .execute(cx.db.one_write())
            .await
            .ok();
    }
    notify(cx, case.reporter, &id, Notice::OpenedReporter).await;
    let saved = ReportRef {
        id: &id,
        reporter: Some(case.reporter),
        target: case.person,
        target_seller: case.seller.as_deref(),
    };
    let other = respondent(cx, &saved).await?;
    if let Some(other) = other.filter(|other| *other != case.reporter) {
        notify(cx, other, &id, Notice::OpenedRespondent).await;
    }
    Ok((StatusCode::CREATED, accepted_as(&id)).into_response())
}

/// The one review, help comment or help post that the body names.
fn content_target(body: &Value) -> Option<(ContentKind, &str)> {
    let named = [
        (ContentKind::Review, "reviewId"),
        (ContentKind::HelpComment, "commentId"),
        (ContentKind::HelpPost, "postId"),
    ];
    // `0` and `false` count as given.
    let given = named.into_iter().filter_map(|(kind, name)| {
        let id = body.get(name)?;
        (!id.is_null() && id.as_str() != Some("")).then_some((kind, id))
    });
    let given: Vec<_> = given.collect();
    let [(kind, id)] = given[..] else {
        return None;
    };
    let id = id.as_str().filter(|id| is_content_id(id))?;
    Some((kind, id))
}

/// A case about words, never about a person or a shop: `eno_messages::reported_content` says why.
async fn about_content(cx: &Cx, body: &Value, said: &Said, me: &Profile) -> Result<Response, Stop> {
    let gates = cx.config.get("NEXT_PUBLIC_APP_REVIEW_GATES");
    let on = Gates::parse(gates.unwrap_or_default()).on(Gate::UgcSafety);
    let content = content_target(body).filter(|_| on);
    let (kind, id) = content.ok_or(MISSING_TARGET)?;
    if !CONTENT_REASONS.contains(&said.reason) {
        return Err(INVALID_REASON);
    }
    let (strikes, detail) = (me.false_report_strikes, said.detail.as_deref());
    match file_content_report(cx, me.id, strikes, kind, id, said.reason, detail).await? {
        ContentReport::Created(id) => Ok((StatusCode::CREATED, accepted_as(&id)).into_response()),
        ContentReport::Duplicate(id) => Ok(accepted_as(&id)),
        ContentReport::Suppressed => Ok(accepted()),
        ContentReport::NotFound => {
            Err(ApiError::new(code!("not_found"), StatusCode::NOT_FOUND).into())
        }
        ContentReport::CannotReportSelf => Err(cannot_report_self().into()),
    }
}

const fn cannot_report_self() -> ApiError {
    ApiError::new(code!("cannot_report_self"), StatusCode::BAD_REQUEST)
}

/// Without a hint when to come again, as this route always answered.
const fn too_often(code: eno_guard::ErrorCode) -> ApiError {
    ApiError::new(code, StatusCode::TOO_MANY_REQUESTS)
}

fn accepted() -> Response {
    Json(json!({ "ok": true })).into_response()
}

fn accepted_as(case: &str) -> Response {
    Json(json!({ "ok": true, "id": case })).into_response()
}

// ── For the appeal as well ──

/// Why a request got no more than an error.
#[derive(Debug)]
pub(super) enum Stop {
    Said(ApiError),
    /// A text that is not one of the shared codes.
    Text(StatusCode, &'static str),
    /// For the log; the visitor reads `internal_error`.
    Failed(Error),
}

impl From<ApiError> for Stop {
    fn from(said: ApiError) -> Self {
        Self::Said(said)
    }
}

impl From<Error> for Stop {
    fn from(error: Error) -> Self {
        Self::Failed(error)
    }
}

impl From<DbError> for Stop {
    fn from(error: DbError) -> Self {
        Self::Failed(error.into())
    }
}

impl From<sqlx::Error> for Stop {
    fn from(error: sqlx::Error) -> Self {
        DbError::from(error).into()
    }
}

#[derive(Default)]
pub(super) struct Door {
    sign_in: OnceLock<Result<Option<SupabaseHttp>, String>>,
}

impl Door {
    /// None without a sign-in service: then nobody is signed in.
    pub(super) fn caller(&self, cx: &Cx, request: &Request) -> Option<Caller> {
        let sign_in = self.sign_in.get_or_init(|| SupabaseHttp::new(&cx.config));
        let Ok(Some(http)) = sign_in else {
            tracing::error!("no sign-in with these settings");
            return None;
        };
        let visitor = request.extensions().get::<ClientIp>();
        let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
        // No sign-in record here: until sign-in moves, only Next writes it.
        let caller = Caller::new(cx, http, request.headers(), visitor);
        Some(caller.with_credit(Arc::new(Credit(cx.db.clone()))))
    }
}

/// What a phone confirmed after the account was made adds to its trust.
struct Credit(Db);

impl PhoneCredit for Credit {
    fn record_phone_verified(&self, profile: Uuid) -> BoxFuture<'_, Result<(), Error>> {
        Box::pin(async move { record_phone_verified(&self.0, profile).await.map(drop) })
    }
}

pub(super) fn answer(done: Result<Response, Stop>, caller: &Caller, path: &str) -> Response {
    let mut answer = done.unwrap_or_else(|stop| match stop {
        Stop::Said(said) => said.into_response(),
        Stop::Text(status, text) => error_text(status, text),
        Stop::Failed(error) => {
            tracing::error!(%error, op = "route.unhandled", path, method = "POST");
            ApiError::internal().into_response()
        }
    });
    put_set_cookies(caller, answer.headers_mut());
    answer
}

#[cfg(test)]
#[path = "report_tests.rs"]
mod tests;
