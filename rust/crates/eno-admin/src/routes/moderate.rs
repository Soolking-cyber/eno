//! `src/app/api/admin/moderate/route.ts`; unit `area:admin-moderate#1`, note `area-admin-moderate-1.md`.
//!
//! What a moderator decides: `POST {action, id, …}`, fifteen actions on a report or a listing. Almost none can be taken back: they charge
//! trust, take listings down and write to people.
//!
//! ⛔ A case is decided by an `UPDATE … WHERE "status" = 'open'`, and everything else follows only for the rows it changed. That is what keeps
//! a double click, or two moderators, from charging a seller twice.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    collections::HashSet,
    net::IpAddr,
    sync::{Arc, OnceLock},
    time::Duration,
};

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_base::{
    admin_macros::{appeal_notice, pick_locale},
    edition::EditionConfig,
    listing_removed::LISTING_REMOVED,
    review_seat_accounts::not_a_review_seats_listing_filter,
    service_deal::is_missing_relation,
    teachers_constants::{TEACHER_LISTING_TYPE, TEACHERS_CATEGORY_SLUG},
    trust_math::{DAY_MS, REPORT_CLOSED_BY_REMOVAL_PREFIX, ReportSeverity, removal_closed_by},
};
use eno_bridge::Purge;
use eno_core::{
    cx::{Cx, Error},
    edition_scope::EditionScope,
    listing_surfaces::refresh_listing_surfaces,
    review_seat_listings::review_seat_listing_ids,
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::{DbError, DbTime, TxOptions, cuid};
use eno_guard::{ApiError, ClientIp, ErrorCode, Json, code, error_text, exports, read_json_within};
use eno_listings::service_deal_server::admin_withdraw_deal;
use eno_messages::reported_content::{
    Decision, TakeDown, TakenDown, content_case_token, take_down_reported_content,
};
use eno_session::admin::Caller;
use eno_trust::{
    ai_guard::PhotoCheckLane,
    compliance_seller_publish_gate::{partition_by_identity_gate, settle_holds},
    dispute::{self, NewMessage, Notice, ReportRef, SenderRole, WINDOW_MS},
    dispute_window_row::window_extended_body,
    enforcement::{SyncOpts, forget_pulled_listings, sync_enforcement},
    licence_check::licence_blocked_ids,
    licence_stamp::push_licence_cleared,
    listing_photo_hold::{PHOTO_HELD_NOTE, not_photo_held_sql},
    listing_photo_hooks::photo_pass_soon,
    listing_tombstone::{RemovalActor, RemovalReason, TombstoneOptions, tombstone_listings_tx},
    trust::{
        ChargeTarget, EventKind, EventMeta, FALSE_REPORT_PENALTY, REPORT_COOLDOWN_DAYS, Recomputed,
        Why, apply_trust_event, charged_report_ids, land_report_charge, penalize_seller,
        recompute_trust, record_charge_reversals, settle_report_charges, severity_penalty,
        write_report_charge,
    },
};
use js_compat::{date, text, value};
use serde_json::{Value, json};
use sqlx::{Postgres, QueryBuilder};
use uuid::Uuid;

const PATH: &str = "/api/admin/moderate";
/// As much of a body as Next hands over: a longer one is no JSON.
const MAX_BODY: usize = 10 * 1024 * 1024;
/// These three in UTF-16 units, as `slice` counts.
const TEXT_MAX: usize = dispute::BODY_MAX;
const NOTE_MAX: usize = 2000;
const NOTE_LINE_MAX: usize = 500;
const DISMISS_AT_ONCE: usize = 200;
const CONFIRM_AT_ONCE: usize = 100;
/// The scores of all listings of a shop without an account are written in it.
const CHARGE_LIMIT: Duration = Duration::from_secs(30);

type Answer = Result<Response, Error>;

pub fn routes() -> Router<Cx> {
    let auth = Arc::new(OnceLock::new());
    let post = async move |State(cx): State<Cx>, request: Request| gate(cx, &auth, request).await;
    Router::new().route(PATH, exports().post(post).done())
}

/// Admins only, by the cookies, before the body is read.
async fn gate(
    cx: Cx,
    auth: &OnceLock<Result<Option<SupabaseHttp>, String>>,
    request: Request,
) -> Response {
    let Ok(Some(http)) = auth.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
        return unhandled(&"no sign-in with these settings");
    };
    let visitor = request.extensions().get::<ClientIp>();
    let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
    let caller = Caller::new(&cx, http, request.headers(), visitor);
    let mut answer = match caller.admin().await {
        None => ApiError::not_admin().into_response(),
        Some(admin) => match read_json_within(request, MAX_BODY).await {
            Err(_) => error_text(StatusCode::BAD_REQUEST, "Invalid body"),
            Ok(body) => {
                let desk = Desk::new(cx.clone(), admin, body);
                // A visitor who leaves now has still decided.
                let ruled = cx.db.run_to_end(desk.act()).await;
                ruled.unwrap_or_else(|error| unhandled(&error))
            }
        },
    };
    eno_session::admin::put_set_cookies(&caller, answer.headers_mut());
    answer
}

fn unhandled(error: &dyn std::fmt::Display) -> Response {
    tracing::error!(%error, op = "route.unhandled", path = PATH);
    ApiError::internal().into_response()
}

fn not_found() -> Response {
    error_text(StatusCode::NOT_FOUND, "Not found")
}

fn conflict(code: ErrorCode) -> Response {
    ApiError::new(code, StatusCode::CONFLICT).into_response()
}

/// It names what is still public, for the moderator to take down by hand. ⚠️ Never a bare 500: the case is closed, so a retry says ok.
fn takedown_failed(mut more: Value) -> Response {
    let mut body = json!({ "error": "takedown_failed" });
    if let (Some(body), Some(more)) = (body.as_object_mut(), more.as_object_mut()) {
        body.append(more);
    }
    (StatusCode::INTERNAL_SERVER_ERROR, Json(body)).into_response()
}

fn failed(error: sqlx::Error) -> Error {
    DbError::from(error).into()
}

fn filled(text: Option<&str>) -> Option<&str> {
    text.filter(|text| !text.is_empty())
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Case {
    id: String,
    status: String,
    reporter_profile_id: Option<Uuid>,
    target_profile_id: Option<Uuid>,
    target_seller_id: Option<String>,
    listing_id: Option<String>,
    conversation_id: Option<String>,
    severity: Option<String>,
    evidence_until: Option<DbTime>,
    appealed_at: Option<DbTime>,
    resolved_by: Option<String>,
}

macro_rules! with_case {
    ($before:literal, $after:literal) => {
        concat!(
            $before,
            r#" "id", "status", "reporterProfileId", "targetProfileId", "targetSellerId", "listingId", "conversationId", "severity",
                "evidenceUntil", "appealedAt", "resolvedBy" "#,
            $after
        )
    };
}

impl Case {
    fn seller(&self) -> Option<&str> {
        filled(self.target_seller_id.as_deref())
    }

    fn listing(&self) -> Option<&str> {
        filled(self.listing_id.as_deref())
    }

    /// A report on a review or on a text of the help centre names nobody and nothing: no other kind is filed like that.
    fn is_about_content(&self) -> bool {
        self.target_profile_id.is_none()
            && self.seller().is_none()
            && self.listing().is_none()
            && filled(self.conversation_id.as_deref()).is_none()
    }

    fn parties(&self) -> ReportRef<'_> {
        ReportRef {
            id: &self.id,
            reporter: self.reporter_profile_id,
            target: self.target_profile_id,
            target_seller: self.target_seller_id.as_deref(),
        }
    }

    fn charge_target(&self) -> ChargeTarget {
        ChargeTarget {
            id: self.id.clone(),
            target_profile_id: self.target_profile_id,
            target_seller_id: self.target_seller_id.clone(),
        }
    }
}

/// Which open reports a dismissal is for.
enum Scope {
    Account(Uuid),
    Shop(String),
    Listing(String),
    /// Those whose first row starts with this token.
    Content(String),
    Reports(Vec<String>),
}

impl Scope {
    fn push_to(self, q: &mut QueryBuilder<Postgres>) {
        match self {
            Self::Account(id) => q.push(r#""targetProfileId" = "#).push_bind(id),
            Self::Shop(id) => q.push(r#""targetSellerId" = "#).push_bind(id),
            Self::Listing(id) => q.push(r#""listingId" = "#).push_bind(id),
            Self::Content(token) => q
                .push(r#""id" IN (SELECT m."reportId" FROM "DisputeMessage" m WHERE m."senderRole" = 'system' AND starts_with(m."body", "#)
                .push_bind(token)
                .push("))"),
            Self::Reports(ids) => q.push(r#""id" = ANY("#).push_bind(ids).push(")"),
        };
    }
}

/// One request of one moderator.
struct Desk {
    cx: Cx,
    admin: String,
    body: Value,
    /// The word on the decision that both sides read.
    note: Option<String>,
    /// Listings that came back with a milder state of their seller and wait for the seller's identity.
    held: u64,
    /// A charge is saved, but the score or the state it leads to is not: the seller's other listings are not judged by it yet.
    score_pending: bool,
}

impl Desk {
    fn new(cx: Cx, admin: String, body: Value) -> Self {
        let mut desk = Self {
            cx,
            admin,
            body,
            note: None,
            held: 0,
            score_pending: false,
        };
        let note = text::utf16_truncate(text::trim(&desk.said("decisionNote")), TEXT_MAX);
        desk.note = Some(note).filter(|note| !note.is_empty());
        desk
    }

    /// `String(value ?? '')`
    fn said(&self, name: &str) -> String {
        match self.body.get(name) {
            None | Some(Value::Null) => String::new(),
            said => value::to_text(said),
        }
    }

    /// `String(value || '')`
    fn word(&self, name: &str) -> String {
        let said = self.body.get(name);
        if value::truthy(said) {
            value::to_text(said)
        } else {
            String::new()
        }
    }

    /// `held` and `scorePending` come last, and only when there is something to say.
    fn done(&self, mut body: Value) -> Response {
        if let Some(body) = body.as_object_mut() {
            if self.held > 0 {
                body.insert("held".to_owned(), self.held.into());
            }
            if self.score_pending {
                body.insert("scorePending".to_owned(), true.into());
            }
        }
        Json(body).into_response()
    }

    async fn act(self) -> Answer {
        let action = self.word("action");
        let id = text::trim(&self.word("id")).to_owned();
        match action.as_str() {
            "bulk-dismiss" => return self.bulk_dismiss().await,
            "bulk-confirm" => return self.bulk_confirm().await,
            _ if id.is_empty() => return Ok(error_text(StatusCode::BAD_REQUEST, "Missing id")),
            "set-note" => return Ok(self.set_note(&id).await),
            "append-note" => return Ok(self.append_note(&id).await),
            "dispute-message" if self.message().is_empty() => {
                let refusal = ApiError::new(code!("empty"), StatusCode::BAD_REQUEST);
                return Ok(refusal.into_response());
            }
            "approve" | "reject" | "unpublish" | "dismiss-target" | "confirm-report"
            | "dismiss-report" | "abusive-report" | "extend-window" | "dispute-message"
            | "remediated" | "withdraw-deal" => {}
            _ => return Ok(error_text(StatusCode::BAD_REQUEST, "Unknown action")),
        }
        // Postgres refuses the character, so nothing has such an id.
        if id.contains('\0') {
            return Ok(not_found());
        }
        match action.as_str() {
            "approve" => return self.approve(id).await,
            "reject" => return self.reject(id).await,
            "unpublish" => return self.unpublish(&id).await,
            _ => {}
        }
        let Some(case) = self.cases(&[&id]).await?.pop() else {
            return Ok(not_found());
        };
        match action.as_str() {
            "dismiss-target" => self.dismiss_target(case).await,
            "confirm-report" => self.confirm_report(case).await,
            "dismiss-report" => self.close(&case, "dismissed").await,
            "abusive-report" => self.close(&case, "abusive").await,
            "extend-window" => self.extend_window(&case).await,
            "dispute-message" => self.write_to_both(&case).await,
            "remediated" => self.remediated(&case).await,
            _ => self.withdraw_deal(&case).await,
        }
    }

    // ---- the parts

    async fn cases(&self, ids: &[&str]) -> Result<Vec<Case>, Error> {
        let cases = sqlx::query_as(with_case!(
            "SELECT",
            r#"FROM "Report" WHERE "id" = ANY($1) ORDER BY "id""#
        ));
        cases.bind(ids).fetch_all(&self.cx.db).await.map_err(failed)
    }

    async fn tell(&self, who: Option<Uuid>, report: &str, notice: Notice) {
        if let Some(who) = who {
            dispute::notify(&self.cx, who, report, notice).await;
        }
    }

    async fn tell_respondent(&self, case: &Case, notice: Notice) -> Result<(), Error> {
        let respondent = dispute::respondent(&self.cx, &case.parties()).await?;
        self.tell(respondent, &case.id, notice).await;
        Ok(())
    }

    /// The bell of the one it was decided against, with the way to an appeal. Without a push.
    async fn tell_actioned(&self, target: Uuid, report: &str) -> Result<(), Error> {
        let locale: Option<Option<String>> =
            sqlx::query_scalar(r#"SELECT "locale" FROM "Profile" WHERE "id" = $1"#)
                .bind(target)
                .fetch_optional(&self.cx.db)
                .await
                .map_err(failed)?;
        let (title, body) = appeal_notice(pick_locale(locale.flatten().as_deref()));
        let written = sqlx::query(
            r#"INSERT INTO "Notification" ("id", "recipientId", "type", "title", "body", "actorName", "url", "read", "createdAt")
               VALUES ($1, $2, 'dispute', $3, $4, 'eno.vn moderation', $5, FALSE, $6)"#,
        )
        .bind(cuid())
        .bind(target)
        .bind(title)
        .bind(body)
        .bind(format!("/disputes/{report}"))
        .bind(DbTime::now())
        .execute(self.cx.db.one_write())
        .await;
        if let Err(error) = written.map_err(DbError::from) {
            tracing::error!(%error, op = "moderate.appealNotice", report);
        }
        Ok(())
    }

    /// Brings an account to the state its new score asks for. False: that failed.
    async fn sync(&mut self, account: Uuid, score: &Recomputed, trigger: Option<&str>) -> bool {
        let opts = SyncOpts {
            persisted_score: Some(score.score),
            trigger_report_id: trigger,
            ..SyncOpts::default()
        };
        let synced = sync_enforcement(&self.cx, account, &score.breakdown, opts).await;
        self.held += synced.parked;
        synced.ok
    }

    async fn judge_anew(&mut self, account: Uuid, uncapped: bool) -> Result<(), Error> {
        if let Some(score) = recompute_trust(&self.cx.db, account, uncapped).await? {
            self.sync(account, &score, None).await;
        }
        Ok(())
    }

    /// Reports that were appealed and are now no violation: what they charged goes back. The decision is saved, and the nightly pass gives
    /// back what fails here, so it only reaches the log.
    async fn settle_appeals(&mut self, reports: &[String]) {
        if let Err(error) = settle_report_charges(&self.cx, reports, &mut self.held).await {
            tracing::error!(%error, op = "moderate.settleAppealCharge");
        }
    }

    /// The pages of a listing that went down or up. The home page shows listings, and the teachers' page names every profile, for hours.
    async fn purge(&self, listing: &str, teacher: bool) {
        let mut pages = Purge::default();
        pages.listing(listing);
        pages.path("/");
        if teacher {
            pages.category(TEACHERS_CATEGORY_SLUG);
        }
        self.cx.bridge.refresh(&self.cx.db, pages).await;
    }

    /// Takes a listing off the site; one that is not there is an error. `drop_mark`: also the mark of a licence or photo check, whose end
    /// would publish it again.
    async fn take_down(&self, listing: &str, drop_mark: bool) -> Result<(), DbError> {
        let kind: String = sqlx::query_scalar(
            r#"UPDATE "Listing" SET "verified" = FALSE, "identityHold" = FALSE, "updatedAt" = $2,
                 "verificationNotes" = CASE WHEN $3 THEN NULL ELSE "verificationNotes" END
               WHERE "id" = $1 RETURNING "listingType""#,
        )
        .bind(listing)
        .bind(DbTime::now())
        .bind(drop_mark)
        .fetch_one(self.cx.db.one_write())
        .await?;
        self.purge(listing, kind == TEACHER_LISTING_TYPE).await;
        Ok(())
    }

    /// The same for a report that is confirmed already. False: the listing is still public.
    async fn take_reported_down(&self, report: &str, listing: &str) -> bool {
        let done = self.take_down(listing, false).await;
        if let Err(error) = &done {
            tracing::error!(%error, op = "moderate.unverifyListing", report, listing);
        }
        done.is_ok()
    }

    // ---- notes of the team

    async fn set_note(&self, id: &str) -> Response {
        let note = text::utf16_truncate(&self.said("note"), NOTE_MAX);
        let saved = sqlx::query(r#"UPDATE "Report" SET "internalNote" = $2 WHERE "id" = $1"#)
            .bind(id)
            .bind(filled(Some(&note)))
            .execute(self.cx.db.one_write())
            .await;
        if let Err(error) = saved.map_err(DbError::from) {
            tracing::error!(%error, op = "moderate.internalNote");
        }
        self.done(json!({ "ok": true }))
    }

    /// In one statement: the page may show an older note than the one that is stored.
    async fn append_note(&self, id: &str) -> Response {
        let line = text::utf16_truncate(&self.said("note"), NOTE_LINE_MAX);
        if !line.is_empty() {
            let saved = sqlx::query(
                r#"UPDATE "Report" SET "internalNote" = left(coalesce("internalNote" || E'\n', '') || $2, 2000) WHERE "id" = $1"#,
            )
            .bind(id)
            .bind(line)
            .execute(self.cx.db.one_write())
            .await;
            if let Err(error) = saved.map_err(DbError::from) {
                tracing::error!(%error, op = "moderate.appendInternalNote");
            }
        }
        self.done(json!({ "ok": true }))
    }

    // ---- many at once

    /// `body.ids`. An id with a NUL stays: it counts as one that was skipped.
    fn ids(&self, most: usize) -> Result<Vec<String>, Response> {
        let ids = self.body.get("ids").and_then(Value::as_array);
        let ids = ids.into_iter().flatten().take(most);
        let ids: Vec<String> = ids.map(|id| value::to_text(Some(id))).collect();
        if ids.is_empty() {
            return Err(error_text(StatusCode::BAD_REQUEST, "No ids"));
        }
        Ok(ids)
    }

    /// Every open report about the same account, shop, listing or text.
    async fn dismiss_target(self, case: Case) -> Answer {
        let scope = if let Some(account) = case.target_profile_id {
            Scope::Account(account)
        } else if let Some(shop) = case.seller() {
            Scope::Shop(shop.to_owned())
        } else if let Some(listing) = case.listing() {
            Scope::Listing(listing.to_owned())
        } else if let Some(token) = content_case_token(&self.cx.db, &case.id).await? {
            Scope::Content(token)
        } else {
            Scope::Reports(vec![case.id])
        };
        self.dismiss(scope).await
    }

    async fn bulk_dismiss(self) -> Answer {
        match self.ids(DISMISS_AT_ONCE) {
            Err(refusal) => Ok(refusal),
            Ok(mut ids) => {
                ids.retain(|id| !id.contains('\0'));
                self.dismiss(Scope::Reports(ids)).await
            }
        }
    }

    async fn dismiss(mut self, scope: Scope) -> Answer {
        let mut q =
            QueryBuilder::new(r#"UPDATE "Report" SET "status" = 'dismissed', "resolvedAt" = "#);
        q.push_bind(DbTime::now()).push(r#", "resolvedBy" = "#);
        q.push_bind(self.admin.clone());
        q.push(r#" WHERE "status" = 'open' AND "#);
        scope.push_to(&mut q);
        q.push(with_case!(" RETURNING", ""));
        let mut closed: Vec<Case> = q
            .build_query_as()
            .fetch_all(self.cx.db.one_write())
            .await
            .map_err(failed)?;
        closed.sort_by(|a, b| a.id.cmp(&b.id));

        // Each reporter hears it; the reported side once, however many reports there were.
        let mut asked = HashSet::new();
        let mut told = HashSet::new();
        for case in &closed {
            let reporter = case.reporter_profile_id;
            self.tell(reporter, &case.id, Notice::DecidedDismissedReporter)
                .await;
            let target = (
                case.target_profile_id,
                case.seller().filter(|_| case.target_profile_id.is_none()),
            );
            if target == (None, None) || !asked.insert(target) {
                continue;
            }
            let respondent = dispute::respondent(&self.cx, &case.parties()).await?;
            if respondent.is_some_and(|who| told.insert(who)) {
                self.tell(respondent, &case.id, Notice::DecidedClosedRespondent)
                    .await;
            }
        }
        let ids: Vec<String> = closed.iter().map(|case| case.id.clone()).collect();
        self.settle_appeals(&ids).await;
        Ok(self.done(json!({ "ok": true, "dismissed": closed.len() })))
    }

    async fn bulk_confirm(mut self) -> Answer {
        let ids = match self.ids(CONFIRM_AT_ONCE) {
            Err(refusal) => return Ok(refusal),
            Ok(ids) => ids,
        };
        let severity = value::to_text(self.body.get("severity"));
        let severity = ReportSeverity::parse(&severity).unwrap_or(ReportSeverity::Moderate);
        let real: Vec<String> = ids
            .iter()
            .filter(|id| !id.contains('\0'))
            .cloned()
            .collect();
        let cases = self
            .cases(&real.iter().map(String::as_str).collect::<Vec<_>>())
            .await?;
        let appealed: Vec<ChargeTarget> = cases
            .iter()
            .filter(|case| case.appealed_at.is_some())
            .map(Case::charge_target)
            .collect();
        let charged = charged_report_ids(&self.cx.db, &appealed).await?;
        let mut confirmed = 0;
        let mut still_public: Vec<&str> = Vec::new();
        // Nothing was saved for these: the text is up and the case is open.
        let mut content_still_up: Vec<&str> = Vec::new();
        for case in &cases {
            if case.is_about_content() {
                let decide = Decision {
                    severity,
                    resolved_by: &self.admin,
                    resolved_at: DbTime::now(),
                    decision_note: None,
                };
                let how = TakeDown {
                    // They are decided here, not closed behind this loop's back.
                    keep_open: &real,
                    decide: Some(decide),
                };
                match self.take_content_down(&case.id, how).await {
                    Err(()) => {
                        content_still_up.push(&case.id);
                        continue;
                    }
                    Ok(Some(done)) => {
                        self.held += done.held;
                        if done.decided {
                            self.tell_upheld(case).await;
                            confirmed += 1;
                        }
                        continue;
                    }
                    Ok(None) => {}
                }
            }
            let charge = case.appealed_at.is_none() || charged.contains(&case.id);
            if !self.confirm(case, severity.as_str(), None, charge).await? {
                continue;
            }
            if let Some(listing) = case.listing()
                && !self.take_reported_down(&case.id, listing).await
            {
                still_public.push(listing);
            }
            if let Some(target) = case.target_profile_id {
                self.tell_actioned(target, &case.id).await?;
            }
            self.tell_upheld(case).await;
            confirmed += 1;
        }
        let skipped = ids.len() - confirmed;
        if still_public.is_empty() && content_still_up.is_empty() {
            let done = json!({ "ok": true, "confirmed": confirmed, "skipped": skipped });
            return Ok(self.done(done));
        }
        let mut more =
            json!({ "confirmed": confirmed, "skipped": skipped, "stillPublic": still_public });
        if !content_still_up.is_empty() {
            more["contentStillUp"] = json!(content_still_up);
        }
        Ok(takedown_failed(more))
    }

    // ---- one report is right

    async fn tell_upheld(&self, case: &Case) {
        let reporter = case.reporter_profile_id;
        self.tell(reporter, &case.id, Notice::DecidedUpheldReporter)
            .await;
    }

    /// `Ok(None)`: the case is not about content. `Err`: nothing was saved, and the log says why.
    async fn take_content_down(
        &self,
        report: &str,
        how: TakeDown<'_>,
    ) -> Result<Option<TakenDown>, ()> {
        take_down_reported_content(&self.cx, report, &self.admin, how)
            .await
            .map_err(|error| tracing::error!(%error, op = "moderate.takeDownContent", report))
    }

    /// Confirms an open case and charges the seller, both or neither. False: it was not open any more, and nothing was done. `note`: `None`
    /// leaves the stored one. What follows from a charge that is saved is worked out again every night, so a failure there stops nothing.
    async fn confirm(
        &mut self,
        case: &Case,
        severity: &str,
        note: Option<Option<String>>,
        charge: bool,
    ) -> Result<bool, Error> {
        let weight = ReportSeverity::parse(severity).map(severity_penalty);
        let target = case.charge_target();
        let (admin, severity) = (self.admin.clone(), severity.to_owned());
        let saved = self
            .cx
            .db
            .transaction_with::<_, Error, _>(TxOptions::limit(CHARGE_LIMIT), move |tx| {
                Box::pin(async move {
                    let done = sqlx::query(
                        r#"UPDATE "Report" SET "status" = 'confirmed', "severity" = $2, "resolvedBy" = $3, "resolvedAt" = $4,
                             "decisionNote" = CASE WHEN $5 THEN $6 ELSE "decisionNote" END
                           WHERE "id" = $1 AND "status" = 'open'"#,
                    )
                    .bind(&target.id)
                    .bind(severity)
                    .bind(admin)
                    .bind(DbTime::now())
                    .bind(note.is_some())
                    .bind(note.flatten())
                    .execute(&mut **tx)
                    .await
                    .map_err(failed)?;
                    if done.rows_affected() == 0 {
                        return Ok(None);
                    }
                    if !charge {
                        return Ok(Some(None));
                    }
                    let delta = -weight.unwrap_or_default();
                    let charge = write_report_charge(tx, &target, delta).await?;
                    if weight.is_none() && charge.is_some() {
                        // No route stores another word. The case stays open.
                        return Err(Error::Other("a severity without a weight".to_owned()));
                    }
                    Ok(Some(charge))
                })
            })
            .await?;
        let Some(charge) = saved else {
            return Ok(false);
        };
        let Some(charge) = charge else {
            return Ok(true);
        };
        match land_report_charge(&self.cx.db, &charge).await {
            Ok(Some(score)) => {
                if let Some(target) = case.target_profile_id
                    && !self.sync(target, &score, Some(&case.id)).await
                {
                    self.score_pending = true;
                }
            }
            Ok(None) => {}
            Err(error) => {
                tracing::error!(%error, op = "moderate.landCharge", report = case.id);
                self.score_pending = true;
            }
        }
        Ok(true)
    }

    async fn confirm_report(mut self, case: Case) -> Answer {
        if let Some(refusal) = self.unsavable_note() {
            return Ok(refusal);
        }
        let severity = match ReportSeverity::parse(&self.word("severity")) {
            Some(severity) => severity.as_str(),
            None => filled(case.severity.as_deref()).unwrap_or("moderate"),
        };
        // ⛔ An appeal that is turned down never makes the first charge. A case that ended with its listing's removal charged nothing, and
        // contesting it must not cost what it did not cost before. Asked before the decision: if this fails, the case is still open.
        let charge = case.appealed_at.is_none()
            || charged_report_ids(&self.cx.db, &[case.charge_target()])
                .await?
                .contains(&case.id);
        let content = case.is_about_content();
        let still_up = || Ok(takedown_failed(json!({ "reportId": case.id })));
        if content && case.status == "open" {
            // ⛔ The text goes in the same transaction as the decision, so there is no state between them.
            let decide = Decision {
                severity: ReportSeverity::parse(severity).unwrap_or(ReportSeverity::Moderate),
                resolved_by: &self.admin,
                resolved_at: DbTime::now(),
                decision_note: Some(self.note.as_deref()),
            };
            let how = TakeDown {
                keep_open: &[],
                decide: Some(decide),
            };
            match self.take_content_down(&case.id, how).await {
                Err(()) => return still_up(),
                Ok(Some(done)) => {
                    self.held += done.held;
                    if done.decided {
                        self.tell_upheld(&case).await;
                    }
                    return Ok(self.done(json!({ "ok": true })));
                }
                Ok(None) => {}
            }
        }
        let note = Some(self.note.clone());
        if !self.confirm(&case, severity, note, charge).await? {
            if content && case.status == "confirmed" {
                // Once more, in case the text came back.
                match self.take_content_down(&case.id, TakeDown::default()).await {
                    Err(()) => return still_up(),
                    Ok(done) if done.is_some_and(|done| done.removed) => {
                        self.tell_upheld(&case).await;
                    }
                    Ok(_) => {}
                }
            }
            return Ok(Json(json!({ "ok": true })).into_response());
        }
        let mut still_public = None;
        if let Some(listing) = case.listing() {
            if !self.take_reported_down(&case.id, listing).await {
                still_public = Some(listing);
            }
            // ⛔ After the new state, which may be a hold that has just hidden this very listing: the end of a hold must not publish it.
            if let Err(error) = forget_pulled_listings(&self.cx.db, &[Some(listing)]).await {
                tracing::error!(%error, op = "moderate.forgetPulledListing", report = case.id, listing);
            }
        }
        if let Some(target) = case.target_profile_id {
            self.tell_actioned(target, &case.id).await?;
        }
        self.tell_upheld(&case).await;
        Ok(match still_public {
            Some(listing) => takedown_failed(json!({ "listingId": listing })),
            None => self.done(json!({ "ok": true })),
        })
    }

    // ---- one report is not

    /// A NUL in the decision's note, which Postgres refuses.
    fn unsavable_note(&self) -> Option<Response> {
        let nul = self.note.as_ref().is_some_and(|note| note.contains('\0'));
        nul.then(|| ApiError::bad_request().into_response())
    }

    async fn close(mut self, case: &Case, status: &'static str) -> Answer {
        if let Some(refusal) = self.unsavable_note() {
            return Ok(refusal);
        }
        let closed = sqlx::query(
            r#"UPDATE "Report" SET "status" = $2, "resolvedBy" = $3, "resolvedAt" = $4, "decisionNote" = $5 WHERE "id" = $1 AND "status" = 'open'"#,
        )
        .bind(&case.id)
        .bind(status)
        .bind(&self.admin)
        .bind(DbTime::now())
        .bind(&self.note)
        .execute(self.cx.db.one_write())
        .await
        .map_err(failed)?;
        if closed.rows_affected() == 0 {
            return Ok(self.done(json!({ "ok": true })));
        }
        self.settle_appeals(std::slice::from_ref(&case.id)).await;
        let abusive = status == "abusive";
        let notice = if abusive {
            Notice::DecidedAbusiveReporter
        } else {
            Notice::DecidedDismissedReporter
        };
        self.tell(case.reporter_profile_id, &case.id, notice).await;
        self.tell_respondent(case, Notice::DecidedClosedRespondent)
            .await?;
        if let Some(reporter) = case.reporter_profile_id.filter(|_| abusive) {
            self.punish(reporter, &case.id).await?;
            // The decision stands without it, and the nightly pass reads the same ledger.
            if let Err(error) = self.take_back_reports_of(reporter, &case.id).await {
                tracing::error!(%error, "[moderate] abusive-reporter purge failed");
            }
        }
        Ok(self.done(json!({ "ok": true })))
    }

    /// For a report that was made up: a strike, two weeks without reports, and points.
    async fn punish(&self, reporter: Uuid, report: &str) -> Result<(), Error> {
        let now = DbTime::now();
        let until = DbTime::from_millis(now.millis() + REPORT_COOLDOWN_DAYS * DAY_MS);
        let struck: Uuid = sqlx::query_scalar(
            r#"UPDATE "Profile" SET "falseReportStrikes" = "falseReportStrikes" + 1, "reportCooldownUntil" = $2, "updatedAt" = $3
               WHERE "id" = $1 RETURNING "id""#,
        )
        .bind(reporter)
        .bind(until)
        .bind(now)
        .fetch_one(self.cx.db.one_write())
        .await
        .map_err(failed)?;
        let meta = EventMeta {
            reason: Some(&format!("false_report:{report}")),
            actor_id: None,
            report_id: Some(report),
        };
        let kind = EventKind::ManualAdjust;
        apply_trust_event(&self.cx.db, struck, kind, -FALSE_REPORT_PENALTY, meta).await?;
        Ok(())
    }

    /// The reporter's other reports that were confirmed are overturned, and everybody they charged gets the points back at once. Also those
    /// that are open again by an appeal: their charge counts until it is decided.
    async fn take_back_reports_of(&mut self, reporter: Uuid, but: &str) -> Result<(), Error> {
        let db = self.cx.db.clone();
        let cases: Vec<Case> = sqlx::query_as(with_case!(
            "SELECT",
            r#"FROM "Report" WHERE "reporterProfileId" = $1 AND "id" <> $2
                 AND ("status" = 'confirmed' OR ("status" = 'open' AND "appealedAt" IS NOT NULL)) ORDER BY "id" LIMIT 200"#
        ))
        .bind(reporter)
        .bind(but)
        .fetch_all(&db)
        .await
        .map_err(failed)?;
        if cases.is_empty() {
            return Ok(());
        }
        let ids: Vec<&str> = cases.iter().map(|case| case.id.as_str()).collect();
        sqlx::query(
            r#"UPDATE "Report" SET "status" = 'overturned', "resolvedBy" = $2, "resolvedAt" = $3 WHERE "id" = ANY($1)"#,
        )
        .bind(ids)
        .bind(&self.admin)
        .bind(DbTime::now())
        .execute(db.one_write())
        .await
        .map_err(failed)?;
        // In the ledger too: a report goes with its listing, and its charge would count again.
        let targets: Vec<ChargeTarget> = cases.iter().map(Case::charge_target).collect();
        db.transaction::<_, DbError, _>(move |tx| {
            Box::pin(async move { record_charge_reversals(tx, &targets, Why::Overturned).await })
        })
        .await?;

        let mut accounts = HashSet::new();
        for account in cases.iter().filter_map(|case| case.target_profile_id) {
            if accounts.insert(account) {
                self.judge_anew(account, true).await?;
            }
        }
        for case in cases.iter().filter(|case| case.target_profile_id.is_none()) {
            let Some(shop) = case.seller() else { continue };
            // ⛔ A case that ended with its listing's removal charged nothing: there is nothing to give back.
            let closed_by = case.resolved_by.as_deref().unwrap_or_default();
            if closed_by.starts_with(REPORT_CLOSED_BY_REMOVAL_PREFIX) {
                continue;
            }
            let owner: Option<Option<Uuid>> =
                sqlx::query_scalar(r#"SELECT "ownerId" FROM "Seller" WHERE "id" = $1"#)
                    .bind(shop)
                    .fetch_optional(&db)
                    .await
                    .map_err(failed)?;
            match owner {
                None => {}
                // Somebody has claimed the shop since.
                Some(Some(owner)) => self.judge_anew(owner, true).await?,
                Some(None) => {
                    let severity = case.severity.as_deref().and_then(ReportSeverity::parse);
                    let points = severity_penalty(severity.unwrap_or(ReportSeverity::Moderate));
                    let reason = format!("overturned:{}", case.id);
                    penalize_seller(&db, shop, points, Some(&reason), None).await?;
                }
            }
        }
        Ok(())
    }

    // ---- a listing

    async fn approve(mut self, id: String) -> Answer {
        let listing: Option<(bool, Option<String>)> = sqlx::query_as(
            r#"SELECT "verified", "verificationNotes" FROM "Listing" WHERE "id" = $1"#,
        )
        .bind(&id)
        .fetch_optional(&self.cx.db)
        .await
        .map_err(failed)?;
        let Some((public, mark)) = listing else {
            return Ok(not_found());
        };
        if mark.as_deref() == Some(PHOTO_HELD_NOTE) {
            return Ok(conflict(code!("photo_check_required")));
        }
        let env = |name: &str| self.cx.config.get(name).map(str::to_owned);
        let config = EditionConfig::from_env(env).map_err(Error::Other)?;
        let scope = EditionScope::new(self.cx.db.clone(), &config);
        let other = |error: &dyn std::fmt::Display| Error::Other(error.to_string());
        let desk = scope.desk_seller_ids().await.map_err(|e| other(&e))?;
        let ids = [id];
        let unchecked = async || {
            let blocked = licence_blocked_ids(&self.cx.db, &scope, &ids, Some(&desk)).await;
            blocked
                .map(|blocked| !blocked.is_empty())
                .map_err(|e| other(&e))
        };
        if unchecked().await? {
            return Ok(conflict(code!("licence_check_required")));
        }
        if !review_seat_listing_ids(&self.cx.db, &ids).await?.is_empty() {
            return Ok(conflict(code!("review_seat_listing")));
        }
        // What is public already is not hidden by an approval.
        let (_, gated) = partition_by_identity_gate(&self.cx, &ids, DbTime::now()).await?;
        let mut held = !gated.is_empty() && !public;

        // ⛔ The conditions once more in the write, because an edit may have come in between, and the reports only close with it.
        let mut q = QueryBuilder::new(r#"UPDATE "Listing" l SET "updatedAt" = "#);
        q.push_bind(DbTime::now()).push(if held {
            r#", "verified" = FALSE, "identityHold" = TRUE"#
        } else {
            r#", "verified" = TRUE, "identityHold" = FALSE, "verificationNotes" = NULL"#
        });
        q.push(r#" WHERE l."id" = "#).push_bind(ids[0].clone());
        q.push(r#" AND l."status" <> "#).push_bind(LISTING_REMOVED);
        q.push(" AND ");
        push_licence_cleared(&mut q, "l", &desk);
        for guard in [
            not_a_review_seats_listing_filter("l."),
            not_photo_held_sql("l."),
        ] {
            q.push(" AND ").push(guard.map_err(|e| other(&e))?);
        }
        let (admin, listing) = (self.admin.clone(), ids[0].clone());
        let closed = self
            .cx
            .db
            .transaction::<_, DbError, _>(move |tx| {
                Box::pin(async move {
                    if q.build().execute(&mut **tx).await?.rows_affected() == 0 {
                        return Ok(None);
                    }
                    let closed: Vec<(String, bool)> = sqlx::query_as(
                        r#"UPDATE "Report" SET "status" = 'dismissed', "resolvedBy" = $2, "resolvedAt" = $3
                           WHERE "listingId" = $1 AND "status" = 'open' RETURNING "id", "appealedAt" IS NOT NULL"#,
                    )
                    .bind(listing)
                    .bind(admin)
                    .bind(DbTime::now())
                    .fetch_all(&mut **tx)
                    .await?;
                    Ok(Some(closed))
                })
            })
            .await?;
        let Some(closed) = closed else {
            return Ok(if unchecked().await? {
                conflict(code!("licence_check_required"))
            } else {
                not_found()
            });
        };
        let appealed = closed.into_iter().filter(|(_, appealed)| *appealed);
        let appealed: Vec<String> = appealed.map(|(report, _)| report).collect();
        self.settle_appeals(&appealed).await;
        // The owner may have been verified in between.
        if held && settle_holds(&self.cx, &ids, None).await > 0 {
            held = false;
        }
        photo_pass_soon(&self.cx, ids.to_vec(), PhotoCheckLane::Pass);
        self.purge(&ids[0], false).await;
        // Not what the appeals gave back.
        Ok(Json(if held {
            json!({ "ok": true, "held": 1 })
        } else {
            json!({ "ok": true })
        })
        .into_response())
    }

    /// The listing stays as a removed one: the law asks for its content for a year, and its cases hang on it. They close with it, and nobody is
    /// charged: that is what confirming a report is for.
    async fn reject(self, id: String) -> Answer {
        let kind: Option<String> =
            sqlx::query_scalar(r#"SELECT "listingType" FROM "Listing" WHERE "id" = $1"#)
                .bind(&id)
                .fetch_optional(&self.cx.db)
                .await
                .map_err(failed)?;
        let Some(kind) = kind else {
            return Ok(not_found());
        };
        if let Some(refusal) = self.unsavable_note() {
            return Ok(refusal);
        }
        let options = TombstoneOptions {
            actor: RemovalActor::Moderator {
                email: self.admin.clone(),
            },
            reason: RemovalReason::ModerationRejected,
            note: self.note.clone(),
            release_external_id: false,
            guard: None,
            scrub: None,
        };
        let (cx, ids) = (self.cx.clone(), vec![id]);
        let (listing, closed_by) = (ids.clone(), removal_closed_by(&self.admin));
        let (removed, mut closed) = self
            .cx
            .db
            .transaction::<_, Error, _>(move |tx| {
                Box::pin(async move {
                    let removed = tombstone_listings_tx(&cx, tx, &listing, &options).await?;
                    // Also when it had been removed before.
                    let closed: Vec<(String, Option<Uuid>)> = sqlx::query_as(
                        r#"UPDATE "Report" SET "status" = 'confirmed', "resolvedBy" = $2, "resolvedAt" = $3,
                             "decisionNote" = coalesce($4, "decisionNote")
                           WHERE "listingId" = ANY($1) AND "status" = 'open' RETURNING "id", "reporterProfileId""#,
                    )
                    .bind(&listing)
                    .bind(closed_by)
                    .bind(DbTime::now())
                    .bind(&options.note)
                    .fetch_all(&mut **tx)
                    .await
                    .map_err(failed)?;
                    Ok((removed.len(), closed))
                })
            })
            .await?;
        let teacher = kind == TEACHER_LISTING_TYPE;
        refresh_listing_surfaces(&self.cx, ids, "moderate.reject", true, teacher);
        closed.sort();
        for (report, reporter) in &closed {
            self.tell(*reporter, report, Notice::DecidedUpheldReporter)
                .await;
        }
        let done = json!({ "ok": true, "removed": removed, "resolved": closed.len() });
        Ok(self.done(done))
    }

    async fn unpublish(self, id: &str) -> Answer {
        self.take_down(id, true).await?;
        Ok(self.done(json!({ "ok": true })))
    }

    // ---- an open case

    /// 72 hours more for both sides, from now or from the end that was set.
    async fn extend_window(self, case: &Case) -> Answer {
        if case.status != "open" {
            return Ok(conflict(code!("already_resolved")));
        }
        let now = DbTime::now();
        let from = case.evidence_until.map_or(now, |end| end.max(now));
        let until = DbTime::from_millis(from.millis() + WINDOW_MS)
            .ok_or_else(|| Error::Other("an end that no date reaches".to_owned()))?;
        let _: String = sqlx::query_scalar(
            r#"UPDATE "Report" SET "evidenceUntil" = $2 WHERE "id" = $1 RETURNING "id""#,
        )
        .bind(&case.id)
        .bind(until)
        .fetch_one(self.cx.db.one_write())
        .await
        .map_err(failed)?;
        let row = NewMessage {
            sender: None,
            role: SenderRole::System,
            body: &window_extended_body(until),
            images: &[],
        };
        // Without its notice: the one below says more.
        if let Err(error) = dispute::add_message(&self.cx, &case.parties(), &row, false).await {
            tracing::error!(%error, op = "moderate.extendWindowMessage");
        }
        self.tell(case.reporter_profile_id, &case.id, Notice::WindowExtended)
            .await;
        self.tell_respondent(case, Notice::WindowExtended).await?;
        Ok(self.done(json!({ "ok": true, "evidenceUntil": until })))
    }

    fn message(&self) -> String {
        text::utf16_truncate(text::trim(&self.said("message")), TEXT_MAX)
    }

    /// ⛔ The row says that the team wrote it, never who.
    async fn write_to_both(self, case: &Case) -> Answer {
        let body = self.message();
        if body.contains('\0') {
            return Ok(ApiError::bad_request().into_response());
        }
        let row = NewMessage {
            sender: None,
            role: SenderRole::Admin,
            body: &body,
            images: &[],
        };
        let written = dispute::add_message(&self.cx, &case.parties(), &row, true).await?;
        Ok(self.done(json!({ "ok": true, "id": written.id })))
    }

    /// The seller has put it right: the report stays and weighs half.
    async fn remediated(mut self, case: &Case) -> Answer {
        if case.status != "confirmed" {
            let refusal = ApiError::new(code!("not_confirmed"), StatusCode::BAD_REQUEST);
            return Ok(refusal.into_response());
        }
        let marked = sqlx::query(
            r#"UPDATE "Report" SET "remediatedAt" = $2 WHERE "id" = $1 AND "remediatedAt" IS NULL"#,
        )
        .bind(&case.id)
        .bind(DbTime::now())
        .execute(self.cx.db.one_write())
        .await
        .map_err(failed)?;
        let marked = marked.rows_affected() > 0;
        if let Some(target) = case.target_profile_id.filter(|_| marked) {
            self.judge_anew(target, false).await?;
        }
        Ok(self.done(json!({ "ok": true, "remediated": marked })))
    }

    /// Takes back the seller's word that a deal was done. ⛔ Only of the chat the report was filed from: a chat the body names is not looked at.
    async fn withdraw_deal(self, case: &Case) -> Answer {
        if case.status != "open" {
            return Ok(conflict(code!("already_resolved")));
        }
        // The confirmation on the moderator's screen: a newer one is not touched.
        let seen = self.body.get("confirmedAt").and_then(Value::as_str);
        let seen = seen.and_then(|seen| date::parse(seen).ok());
        let seen = seen.filter(|at| at.is_finite());
        let seen = seen.and_then(|at| DbTime::from_millis(at as i64));
        let (Some(chat), Some(seen)) = (filled(case.conversation_id.as_deref()), seen) else {
            return Ok(conflict(code!("not_confirmed")));
        };
        let done = admin_withdraw_deal(&self.cx.db, chat, &self.admin, &case.id, seen).await;
        Ok(match done {
            Ok(Ok(())) => self.done(json!({ "ok": true })),
            Ok(Err(refusal)) => (
                StatusCode::CONFLICT,
                Json(json!({ "error": refusal.as_str() })),
            )
                .into_response(),
            Err(error) if is_missing_relation(&error) => {
                let code = code!("migration_pending");
                ApiError::new(code, StatusCode::SERVICE_UNAVAILABLE).into_response()
            }
            Err(error) => return Err(error.into()),
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
#[path = "moderate_tests.rs"]
mod tests;
