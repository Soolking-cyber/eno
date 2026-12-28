//! What the queues of the admin pages read (`src/components/admin`); unit `gap-pages#4`, note `gap-pages-4.md`.
//!
//! Every answer here holds personal data: nothing of it is logged. The caller has checked that an admin asks.
//!
//! Not here: `ad-creatives.tsx` (`eno-ads` is no dependency of this crate) and the reads of the five person pages of the note.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::provider_licence::{
    Problem, ProviderLicence, is_enterprise_code_form, provider_licence_from_input,
    provider_licence_of, provider_licence_problems,
};
use eno_base::reported_content_pointer::{
    ContentKind, parse_content_pointer, strip_content_pointer,
};
use eno_base::service_deal::DealKind;
use eno_base::taxonomy::{LICENCE_CHECK_SUBCATEGORIES, VISA_CATEGORY_SLUG, attribute_bag};
use eno_core::edition_scope::{EditionScope, ScopeError};
use eno_db::Db;
use eno_db::DbError;
use eno_db::DbTime;
use eno_db::sqlx::{self, FromRow};
use eno_listings::service_deal_server::{LiveDeal, live_deals_for};
use eno_messages::admin_reports::{
    RawReport, Reporter, TargetInfo, report_context, report_target_key, target_context,
};
use eno_messages::reported_content::ReportedContent;
use eno_trust::licence_stamp::{
    LicenceRow, LicenceState, licence_grandfather_ends_at, licence_stamp_for, licence_state_of,
};
use indexmap::IndexMap;
use js_compat::json;
use serde::Serialize;
use serde_json::Value;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use uuid::Uuid;

const DAY_MS: f64 = 86_400_000.0;
/// The most licence rows one reading of the tab lists.
const LICENCE_LIMIT: usize = 500;
/// How long the two photo queues look back.
const PHOTO_DAYS: i64 = 180;
/// `PHOTO_HELD_NOTE`.
const PHOTO_HELD_NOTE: &str = "photo:held";

#[derive(Clone, Debug)]
pub struct PageCaller {
    pub viewer: Option<Uuid>,
    pub admin: Option<String>,
}

/// Why a queue could not be read. The page shows its own alert.
#[derive(Debug)]
pub enum QueueError {
    Db(DbError),
    Scope(ScopeError),
    /// An audit row whose `photos` is no list, or holds `null`: the TypeScript throws on it.
    BadAuditRow,
}

impl From<DbError> for QueueError {
    fn from(e: DbError) -> Self {
        Self::Db(e)
    }
}

impl From<sqlx::Error> for QueueError {
    fn from(e: sqlx::Error) -> Self {
        Self::Db(e.into())
    }
}

impl From<ScopeError> for QueueError {
    fn from(e: ScopeError) -> Self {
        Self::Scope(e)
    }
}

fn db_error(e: sqlx::Error) -> ScopeError {
    ScopeError::Db(Arc::new(e.into()))
}

// ---------------------------------------------------------------------------------------------------------------------
// Reported content
// ---------------------------------------------------------------------------------------------------------------------

type Pointer = (ContentKind, String, String);

/// For each report its first system row that names a review, a help comment or a help post.
async fn pointers_for(db: &Db, reports: &[String]) -> Result<HashMap<String, Pointer>, DbError> {
    let mut out = HashMap::new();
    if reports.is_empty() {
        return Ok(out);
    }
    let rows = sqlx::query_as::<_, (String, String)>(
        r#"SELECT "reportId", body FROM "DisputeMessage"
            WHERE "reportId" = ANY($1) AND "senderRole" = 'system' AND starts_with(body, '[[reported ')
            ORDER BY "createdAt" ASC, id ASC"#,
    )
    .bind(reports)
    .fetch_all(db)
    .await?;
    for (report, body) in rows {
        if out.contains_key(&report) {
            continue;
        }
        if let Some((kind, id)) = parse_content_pointer(Some(&body)) {
            out.insert(report, (kind, id, body));
        }
    }
    Ok(out)
}

/// `reportedContentFor`: what each content case is about, as it stands now.
pub async fn reported_content_for(
    db: &Db,
    reports: &[String],
) -> Result<HashMap<String, ReportedContent>, DbError> {
    let pointers = pointers_for(db, reports).await?;
    if pointers.is_empty() {
        return Ok(HashMap::new());
    }
    let ids = |kind: ContentKind| -> Vec<String> {
        let set: HashSet<&String> = pointers
            .values()
            .filter(|p| p.0 == kind)
            .map(|p| &p.1)
            .collect();
        set.into_iter().cloned().collect()
    };
    let review_ids = ids(ContentKind::Review);
    let comment_ids = ids(ContentKind::HelpComment);
    let post_ids = ids(ContentKind::HelpPost);
    // id, then the seller (review) or the post (comment), the status, the author.
    type Row = (String, String, String, Option<String>);
    let read = |sql: &'static str, ids: Vec<String>| async move {
        if ids.is_empty() {
            return Ok::<_, sqlx::Error>(HashMap::new());
        }
        let rows = sqlx::query_as::<_, Row>(sql)
            .bind(&ids)
            .fetch_all(db)
            .await?;
        Ok(rows
            .into_iter()
            .map(|r| (r.0.clone(), r))
            .collect::<HashMap<_, _>>())
    };
    let (reviews, comments, posts) = tokio::try_join!(
        read(
            r#"SELECT id, "sellerId", '', "authorProfileId"::text FROM "Review" WHERE id = ANY($1)"#,
            review_ids
        ),
        read(
            r#"SELECT id, "postId", status, "authorProfileId"::text FROM "ForumComment" WHERE id = ANY($1)"#,
            comment_ids
        ),
        read(
            r#"SELECT id, id, status, "authorProfileId"::text FROM "ForumPost" WHERE id = ANY($1)"#,
            post_ids
        ),
    )?;
    let mut out = HashMap::new();
    for (report, (kind, id, body)) in pointers {
        let (row, prefix) = match kind {
            ContentKind::Review => (reviews.get(&id), "/sellers/"),
            ContentKind::HelpComment => (comments.get(&id), "/help/"),
            ContentKind::HelpPost => (posts.get(&id), "/help/"),
        };
        let present = row.is_some_and(|r| match kind {
            ContentKind::Review => true,
            ContentKind::HelpComment => r.2 == "published",
            ContentKind::HelpPost => r.2 == "published" || r.2 == "locked",
        });
        let content = ReportedContent {
            kind,
            description: strip_content_pointer(&body).to_owned(),
            href: row.map(|r| format!("{prefix}{}", r.1)),
            present,
            author_profile_id: row.and_then(|r| r.3.clone()),
            id,
        };
        out.insert(report, content);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------------------------------
// Reports tab (`sections/reports-inbox.tsx`)
// ---------------------------------------------------------------------------------------------------------------------

/// One `Report` row as the two report tabs read it.
#[derive(Clone, Debug, FromRow)]
#[sqlx(rename_all = "camelCase")]
pub struct ReportRow {
    pub id: String,
    pub reason: String,
    pub detail: Option<String>,
    pub severity: Option<String>,
    pub status: String,
    pub created_at: DbTime,
    pub resolved_by: Option<String>,
    pub resolved_at: Option<DbTime>,
    pub internal_note: Option<String>,
    pub appeal_note: Option<String>,
    pub appeal_images: Option<String>,
    pub appealed_at: Option<DbTime>,
    pub seller_response: Option<String>,
    pub seller_responded_at: Option<DbTime>,
    pub reporter_profile_id: Option<Uuid>,
    pub listing_id: Option<String>,
    pub conversation_id: Option<String>,
    pub target_seller_id: Option<String>,
    pub target_profile_id: Option<Uuid>,
    pub evidence_until: Option<DbTime>,
    pub last_message_at: Option<DbTime>,
    pub message_count: i64,
}

macro_rules! report_select {
    ($tail:literal) => {
        concat!(
            r#"SELECT r.id, r.reason, r.detail, r.severity, r.status, r."createdAt", r."resolvedBy", r."resolvedAt",
               r."internalNote", r."appealNote", r."appealImages", r."appealedAt", r."sellerResponse", r."sellerRespondedAt",
               r."reporterProfileId", r."listingId", r."conversationId", r."targetSellerId", r."targetProfileId",
               r."evidenceUntil", r."lastMessageAt",
               (SELECT count(*) FROM "DisputeMessage" m WHERE m."reportId" = r.id) AS "messageCount"
             FROM "Report" r "#,
            $tail
        )
    };
}

fn raw_report(r: &ReportRow) -> RawReport {
    RawReport {
        id: r.id.clone(),
        reporter_profile_id: r.reporter_profile_id,
        listing_id: r.listing_id.clone(),
        conversation_id: r.conversation_id.clone(),
        target_seller_id: r.target_seller_id.clone(),
        target_profile_id: r.target_profile_id,
    }
}

/// Everything the ranking reads besides the rows. The maps go by report id, but `reporter_by_id` and `live_deals`.
#[derive(Clone, Debug, Default)]
pub struct CaseContext {
    pub reporter_by_id: HashMap<Uuid, Reporter>,
    pub convo_by_report_id: HashMap<String, String>,
    pub target_by_report_id: HashMap<String, TargetInfo>,
    /// `reportTargetKey` of each report that is no content case.
    pub target_key_by_report_id: HashMap<String, String>,
    pub content_by_report_id: HashMap<String, ReportedContent>,
    pub pre_screened: HashSet<String>,
    /// By conversation id.
    pub live_deals: HashMap<String, LiveDeal>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Bucket {
    Critical,
    High,
    Standard,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaseReporter {
    pub id: Uuid,
    pub name: String,
    pub email: Option<String>,
    pub trust_score: i32,
    pub strikes: i32,
    pub seller_id: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CaseListing {
    pub id: String,
    pub title: String,
    pub price: Value,
    pub currency: String,
    pub image: Option<String>,
    pub category: String,
    pub location: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaseTarget {
    pub kind: String,
    pub name: String,
    pub trust_score: Option<i32>,
    pub trust_tier: Option<String>,
    pub seller_id: Option<String>,
    pub profile_id: Option<Uuid>,
    pub is_guest: bool,
    pub listing: Option<CaseListing>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaseContent {
    pub kind: ContentKind,
    pub id: String,
    pub description: String,
    pub href: Option<String>,
    pub present: bool,
    pub author_profile_id: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CaseAppeal {
    pub note: Option<String>,
    /// Stored JSON, its elements unchecked.
    pub images: Vec<Value>,
    pub at: DbTime,
}

#[derive(Clone, Debug, Serialize)]
pub struct CaseResolution {
    pub status: String,
    pub by: Option<String>,
    pub at: Option<DbTime>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaseDeal {
    pub kind: String,
    pub confirmed_at: DbTime,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModCase {
    pub id: String,
    pub reason: String,
    pub detail: Option<String>,
    pub severity: Option<String>,
    pub created_at: DbTime,
    pub age_days: i64,
    pub bucket: Bucket,
    /// Written as JavaScript writes a number (`2`, not `2.0`).
    #[serde(serialize_with = "js_number")]
    pub priority: f64,
    pub pre_screen: bool,
    pub reporter: Option<CaseReporter>,
    pub conversation_id: Option<String>,
    pub community_count: usize,
    pub target: Option<CaseTarget>,
    pub content: Option<CaseContent>,
    pub internal_note: Option<String>,
    pub seller_response: Option<String>,
    pub seller_responded_at: Option<DbTime>,
    pub appeal: Option<CaseAppeal>,
    pub resolution: Option<CaseResolution>,
    pub deal_confirmation: Option<CaseDeal>,
}

fn number_value(n: f64) -> Value {
    json::parse(&js_compat::number::to_string(n)).unwrap_or(Value::Null)
}

// serde's signature.
#[allow(clippy::trivially_copy_pass_by_ref)]
fn js_number<S: serde::Serializer>(n: &f64, s: S) -> Result<S::Ok, S::Error> {
    number_value(*n).serialize(s)
}

#[derive(Clone, Debug, Serialize)]
pub struct ReportsQueue {
    pub cases: Vec<ModCase>,
    pub resolved: Vec<ModCase>,
}

/// How much one reporter's word weighs.
pub fn credibility(r: Option<&Reporter>) -> f64 {
    match r {
        None => 0.6,
        Some(r) if r.strikes > 0 => 0.4,
        Some(r) if r.trust_score >= 110 => 1.4,
        Some(r) if r.trust_score >= 85 => 1.2,
        Some(_) => 1.0,
    }
}

/// The key under which open reports pile up.
fn pile_key(id: &str, ctx: &CaseContext) -> String {
    match ctx.content_by_report_id.get(id) {
        Some(c) => format!("content:{}:{}", c.kind.as_str(), c.id),
        None => ctx
            .target_key_by_report_id
            .get(id)
            .cloned()
            .unwrap_or_default(),
    }
}

fn deal_name(kind: DealKind) -> &'static str {
    match kind {
        DealKind::Rental => "rental",
        DealKind::Lesson => "lesson",
        DealKind::Service => "service",
        DealKind::Purchase => "purchase",
    }
}

fn content_label(kind: ContentKind) -> &'static str {
    match kind {
        ContentKind::Review => "Reported review",
        ContentKind::HelpComment => "Reported help-centre reply",
        ContentKind::HelpPost => "Reported help-centre post",
    }
}

/// The word a kind is written as.
fn word(kind: &impl Serialize) -> String {
    match serde_json::to_value(kind) {
        Ok(Value::String(word)) => word,
        _ => String::new(),
    }
}

fn case_target(t: &TargetInfo) -> CaseTarget {
    CaseTarget {
        kind: word(&t.kind),
        name: t.name.clone(),
        trust_score: t.trust_score,
        trust_tier: t.trust_tier.clone(),
        seller_id: t.seller_id.clone(),
        profile_id: t.profile_id,
        is_guest: t.is_guest,
        listing: t.listing.as_ref().map(|l| CaseListing {
            id: l.id.clone(),
            title: l.title.clone(),
            price: number_value(l.price),
            currency: l.currency.clone(),
            image: l.image.clone(),
            category: l.category.clone(),
            location: l.location.clone(),
        }),
    }
}

/// `appealImages` as the page reads it: bad JSON or no list is an empty one.
fn appeal_images(stored: Option<&str>) -> Vec<Value> {
    match stored.and_then(|s| json::parse(s).ok()) {
        Some(Value::Array(list)) => list,
        _ => Vec::new(),
    }
}

fn build_case(
    r: &ReportRow,
    ctx: &CaseContext,
    open_by_key: &HashMap<String, usize>,
    resolved: bool,
    now: DbTime,
) -> ModCase {
    let reporter = r
        .reporter_profile_id
        .and_then(|id| ctx.reporter_by_id.get(&id));
    let content = ctx.content_by_report_id.get(&r.id);
    let target = match content {
        Some(c) => Some(CaseTarget {
            kind: "content".to_owned(),
            name: content_label(c.kind).to_owned(),
            trust_score: None,
            trust_tier: None,
            seller_id: None,
            profile_id: None,
            is_guest: false,
            listing: None,
        }),
        None => ctx.target_by_report_id.get(&r.id).map(case_target),
    };
    let community = if resolved {
        1
    } else {
        open_by_key.get(&pile_key(&r.id, ctx)).copied().unwrap_or(1)
    };
    let (weight, severe) = match r.severity.as_deref() {
        Some("severe") => (3.0, true),
        Some("minor") => (1.0, false),
        _ => (2.0, false),
    };
    let cred = credibility(reporter);
    #[allow(clippy::cast_precision_loss)]
    let age_days = (now.millis() - r.created_at.millis()) as f64 / DAY_MS;
    let is_appeal = !resolved && r.appealed_at.is_some();
    #[allow(clippy::cast_precision_loss)]
    let pile = 1.0 + 0.5 * (community as f64 - 1.0);
    let priority = weight * cred * pile
        + if age_days > 2.0 { 1.0 } else { 0.0 }
        + if is_appeal { 5.0 } else { 0.0 };
    let bucket = if is_appeal || community >= 3 || (severe && cred >= 1.2) || priority >= 5.0 {
        Bucket::Critical
    } else if priority >= 2.8 {
        Bucket::High
    } else {
        Bucket::Standard
    };
    let deal = (!resolved)
        .then_some(r.conversation_id.as_ref())
        .flatten()
        .and_then(|c| ctx.live_deals.get(c));
    #[allow(clippy::cast_possible_truncation)]
    let age_days = age_days.floor() as i64;
    ModCase {
        id: r.id.clone(),
        reason: r.reason.clone(),
        detail: r.detail.clone(),
        severity: r.severity.clone(),
        created_at: r.created_at,
        age_days,
        bucket,
        priority,
        pre_screen: ctx.pre_screened.contains(&r.id),
        reporter: reporter.map(|p| CaseReporter {
            id: p.id,
            name: p.name.clone(),
            email: p.email.clone(),
            trust_score: p.trust_score,
            strikes: p.strikes,
            seller_id: p.seller_id.clone(),
        }),
        conversation_id: ctx.convo_by_report_id.get(&r.id).cloned(),
        community_count: community,
        target,
        content: content.map(|c| CaseContent {
            kind: c.kind,
            id: c.id.clone(),
            description: c.description.clone(),
            href: c.href.clone(),
            present: c.present,
            author_profile_id: c.author_profile_id.clone(),
        }),
        internal_note: r.internal_note.clone(),
        seller_response: r.seller_response.clone(),
        seller_responded_at: r.seller_responded_at,
        appeal: r.appealed_at.map(|at| CaseAppeal {
            note: r.appeal_note.clone(),
            images: appeal_images(r.appeal_images.as_deref()),
            at,
        }),
        resolution: resolved.then(|| CaseResolution {
            status: r.status.clone(),
            by: r.resolved_by.clone(),
            at: r.resolved_at,
        }),
        deal_confirmation: deal.map(|d| CaseDeal {
            kind: deal_name(d.kind).to_owned(),
            confirmed_at: d.confirmed_at,
        }),
    }
}

/// The open cases, most urgent first; a pre-screened one sinks below every bucket.
pub fn rank_cases(open: &[ReportRow], ctx: &CaseContext, now: DbTime) -> Vec<ModCase> {
    let mut by_key: HashMap<String, usize> = HashMap::new();
    for r in open {
        *by_key.entry(pile_key(&r.id, ctx)).or_default() += 1;
    }
    let mut cases: Vec<ModCase> = open
        .iter()
        .map(|r| build_case(r, ctx, &by_key, false, now))
        .collect();
    cases.sort_by(|a, b| {
        a.pre_screen
            .cmp(&b.pre_screen)
            .then(a.bucket.cmp(&b.bucket))
            .then(
                b.priority
                    .partial_cmp(&a.priority)
                    .unwrap_or(Ordering::Equal),
            )
            .then(b.created_at.millis().cmp(&a.created_at.millis()))
            .then_with(|| b.id.cmp(&a.id))
    });
    cases
}

/// The Reports tab of `/admin/moderation`.
pub async fn admin_reports(db: &Db, now: DbTime) -> Result<ReportsQueue, QueueError> {
    let (open, decided) = tokio::try_join!(
        sqlx::query_as::<_, ReportRow>(report_select!(
            r#"WHERE r.status = 'open' ORDER BY r."createdAt" DESC, r.id DESC LIMIT 500"#
        ))
        .fetch_all(db),
        sqlx::query_as::<_, ReportRow>(report_select!(
            r#"WHERE r.status <> 'open' ORDER BY r."resolvedAt" DESC NULLS FIRST, r.id DESC LIMIT 60"#
        ))
        .fetch_all(db),
    )?;
    // Before its migration there is no column, and nothing is screened.
    let pre_screened: HashSet<String> = sqlx::query_scalar::<_, String>(
        r#"SELECT id FROM "Report" WHERE status = 'open' AND "preScreen" = true LIMIT 500"#,
    )
    .fetch_all(db)
    .await
    .map(|ids| ids.into_iter().collect())
    .unwrap_or_default();

    let raw: Vec<RawReport> = open.iter().chain(&decided).map(raw_report).collect();
    let ids: Vec<String> = raw.iter().map(|r| r.id.clone()).collect();
    let chats: Vec<String> = open
        .iter()
        .filter_map(|r| r.conversation_id.clone())
        .filter(|c| !c.is_empty())
        .collect();
    let (reporters, targets, contents, live_deals) = tokio::join!(
        report_context(db, &raw),
        target_context(db, &raw),
        reported_content_for(db, &ids),
        live_deals_for(db, &chats),
    );
    let reporters = reporters?;
    let ctx = CaseContext {
        reporter_by_id: reporters.reporter_by_id,
        convo_by_report_id: reporters.convo_by_report_id,
        target_by_report_id: targets?,
        target_key_by_report_id: raw
            .iter()
            .map(|r| (r.id.clone(), report_target_key(r)))
            .collect(),
        content_by_report_id: contents?,
        pre_screened,
        live_deals,
    };
    let none = HashMap::new();
    Ok(ReportsQueue {
        cases: rank_cases(&open, &ctx, now),
        resolved: decided
            .iter()
            .map(|r| build_case(r, &ctx, &none, true, now))
            .collect(),
    })
}

// ---------------------------------------------------------------------------------------------------------------------
// Disputes tab (`sections/disputes-list.tsx`)
// ---------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DisputeReporter {
    pub name: String,
    pub trust_score: i32,
    pub strikes: i32,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DisputeTarget {
    pub name: String,
    pub trust_score: Option<i32>,
    pub is_guest: bool,
    pub listing_title: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DisputeCase {
    pub id: String,
    pub reason: String,
    pub status: String,
    /// `disputeStage`: `evidence`, `review` or `decided`.
    pub stage: &'static str,
    pub evidence_until: Option<DbTime>,
    pub resolved_by: Option<String>,
    pub appealed_at: Option<DbTime>,
    pub last_activity_at: DbTime,
    pub message_count: i64,
    pub reporter: Option<DisputeReporter>,
    pub target: Option<DisputeTarget>,
}

#[derive(Clone, Debug, Serialize)]
pub struct DisputesQueue {
    pub open: Vec<DisputeCase>,
    pub closed: Vec<DisputeCase>,
}

fn last_activity(r: &ReportRow) -> DbTime {
    r.last_message_at.unwrap_or(r.created_at)
}

/// From the newest rows: the open ones by the end of their evidence time (none: last), then the latest activity; the
/// first 40 others as they came.
fn split_disputes(rows: &[ReportRow]) -> (Vec<&ReportRow>, Vec<&ReportRow>) {
    let mut open: Vec<&ReportRow> = rows.iter().filter(|r| r.status == "open").collect();
    let until = |r: &ReportRow| r.evidence_until.map_or(i64::MAX, DbTime::millis);
    open.sort_by(|a, b| {
        until(a)
            .cmp(&until(b))
            .then(last_activity(b).millis().cmp(&last_activity(a).millis()))
    });
    let closed = rows
        .iter()
        .filter(|r| r.status != "open")
        .take(40)
        .collect();
    (open, closed)
}

fn stage_of(r: &ReportRow, now: DbTime) -> &'static str {
    if r.status != "open" {
        "decided"
    } else if r.evidence_until.is_some_and(|t| t.millis() > now.millis()) {
        "evidence"
    } else {
        "review"
    }
}

/// The Disputes tab. It does not look at content cases: their target reads as the account context has it.
pub async fn admin_disputes(db: &Db, now: DbTime) -> Result<DisputesQueue, QueueError> {
    let rows = sqlx::query_as::<_, ReportRow>(report_select!(
        r#"ORDER BY r."createdAt" DESC, r.id DESC LIMIT 200"#
    ))
    .fetch_all(db)
    .await?;
    let raw: Vec<RawReport> = rows.iter().map(raw_report).collect();
    let (reporters, targets) = tokio::join!(report_context(db, &raw), target_context(db, &raw));
    let (reporters, targets) = (reporters?.reporter_by_id, targets?);
    let case = |r: &ReportRow| DisputeCase {
        id: r.id.clone(),
        reason: r.reason.clone(),
        status: r.status.clone(),
        stage: stage_of(r, now),
        evidence_until: r.evidence_until,
        resolved_by: r.resolved_by.clone(),
        appealed_at: r.appealed_at,
        last_activity_at: last_activity(r),
        message_count: r.message_count,
        reporter: r
            .reporter_profile_id
            .and_then(|id| reporters.get(&id))
            .map(|p| DisputeReporter {
                name: p.name.clone(),
                trust_score: p.trust_score,
                strikes: p.strikes,
            }),
        target: targets.get(&r.id).map(|t| DisputeTarget {
            name: t.name.clone(),
            trust_score: t.trust_score,
            is_guest: t.is_guest,
            listing_title: t.listing.as_ref().map(|l| l.title.clone()),
        }),
    };
    let (open, closed) = split_disputes(&rows);
    Ok(DisputesQueue {
        open: open.into_iter().map(case).collect(),
        closed: closed.into_iter().map(case).collect(),
    })
}

// ---------------------------------------------------------------------------------------------------------------------
// Feedback and publish funnel (`sections/feedback-inbox.tsx`, `sections/funnel-report.tsx`)
// ---------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct FeedbackItem {
    pub id: String,
    pub kind: String,
    pub message: String,
    pub email: Option<String>,
    pub url: Option<String>,
    pub status: String,
    pub created_at: DbTime,
}

/// The Feedback tab: up to 300 rows, shop sign-ups left to Partners. A failed read is an empty list, as in TypeScript.
pub async fn admin_feedback(db: &Db) -> Vec<FeedbackItem> {
    sqlx::query_as::<_, FeedbackItem>(
        r#"SELECT id, kind, message, email, url, status, "createdAt" FROM "Feedback"
            WHERE kind <> $1 ORDER BY status ASC, "createdAt" DESC, id DESC LIMIT 300"#,
    )
    .bind(eno_base::partner_leads::PARTNER_LEAD_KIND)
    .fetch_all(db)
    .await
    .unwrap_or_default()
}

#[derive(Clone, Debug, Serialize, FromRow)]
pub struct FunnelRow {
    pub outcome: String,
    pub total: i32,
}

/// Taps of Publish by outcome, today and the 29 UTC days before. An error is "could not read", not an empty counter.
pub async fn admin_publish_funnel(db: &Db) -> Result<Vec<FunnelRow>, DbError> {
    Ok(sqlx::query_as::<_, FunnelRow>(
        "SELECT outcome, sum(count)::int AS total FROM publish_funnel
          WHERE day >= (now() AT TIME ZONE 'utc')::date - $1::int
          GROUP BY outcome ORDER BY total DESC, outcome",
    )
    .bind(29_i32)
    .fetch_all(db)
    .await?)
}

// ---------------------------------------------------------------------------------------------------------------------
// Licence checks (`licence-checks.tsx`)
// ---------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Pending,
    Missing,
    Unpublished,
    Live,
    Grandfathered,
    Breach,
}

/// The section a row is listed in; `None` for a row the tab never lists.
pub fn licence_section_of(s: LicenceState, verified: bool, status: &str) -> Option<Section> {
    match s {
        LicenceState::Pending if !verified => Some(Section::Pending),
        LicenceState::Missing if !verified => Some(Section::Missing),
        LicenceState::Pending | LicenceState::Missing => Some(Section::Breach),
        LicenceState::Approved if verified && status == "active" => Some(Section::Live),
        LicenceState::Approved => Some(Section::Unpublished),
        LicenceState::Grandfathered => Some(Section::Grandfathered),
        LicenceState::NotAisle | LicenceState::Exempt => None,
    }
}

/// The overview tile's numbers. `waiting` = pending + missing + grandfathered, live or not.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LicenceQueueCounts {
    pub waiting: u32,
    pub pending: u32,
    pub missing: u32,
    pub grandfathered: u32,
    pub breach: u32,
    pub desk_unresolved: bool,
}

/// One listing of either licence aisle.
#[derive(Clone, Debug, Default, FromRow)]
#[sqlx(rename_all = "camelCase", default)]
pub struct AisleRow {
    pub id: String,
    pub title: String,
    pub status: String,
    pub verified: bool,
    pub identity_hold: bool,
    pub images: String,
    pub description: String,
    pub attributes: Option<String>,
    pub verification_method: Option<String>,
    pub verified_at: Option<DbTime>,
    pub subcategory_slug: Option<String>,
    pub seller_id: String,
    pub category_slug: String,
    pub seller_name: String,
    pub official_partner: bool,
    pub owner_id: Option<String>,
    pub owner_email: Option<String>,
    pub owner_account_type: Option<String>,
    pub owner_enforcement_state: Option<String>,
    pub open_reports: i64,
    pub confirmed_reports: i64,
}

fn state_of(r: &AisleRow, now_ms: f64) -> LicenceState {
    let row = LicenceRow {
        category_slug: &r.category_slug,
        subcategory_slug: r.subcategory_slug.as_deref(),
        seller_id: &r.seller_id,
        attributes: r.attributes.as_deref(),
        verification_method: r.verification_method.as_deref(),
    };
    licence_state_of(&row, r.verified, false, now_ms)
}

/// Every non-desk row of the two aisles that is no tombstone, reading only what the classification needs.
async fn count_rows(db: &Db, desk: &[String]) -> Result<Vec<AisleRow>, sqlx::Error> {
    sqlx::query_as::<_, AisleRow>(
        r#"SELECT l."sellerId", l."subcategorySlug", l.attributes, l."verificationMethod", l.verified, l.status,
                  c.slug AS "categorySlug"
             FROM "Listing" l JOIN "Category" c ON c.id = l."categoryId"
            WHERE l.status <> 'removed' AND c.slug = $1 AND l."subcategorySlug" = ANY($2) AND l."sellerId" <> ALL($3)"#,
    )
    .bind(VISA_CATEGORY_SLUG)
    .bind(&LICENCE_CHECK_SUBCATEGORIES[..])
    .bind(desk)
    .fetch_all(db)
    .await
}

fn count_states(rows: &[AisleRow], desk_unresolved: bool, now_ms: f64) -> LicenceQueueCounts {
    let mut counts = LicenceQueueCounts {
        desk_unresolved,
        ..LicenceQueueCounts::default()
    };
    for r in rows {
        let state = state_of(r, now_ms);
        match state {
            LicenceState::Pending => counts.pending += 1,
            LicenceState::Missing => counts.missing += 1,
            LicenceState::Grandfathered => counts.grandfathered += 1,
            _ => {}
        }
        if licence_section_of(state, r.verified, &r.status) == Some(Section::Breach) {
            counts.breach += 1;
        }
    }
    counts.waiting = counts.pending + counts.missing + counts.grandfathered;
    counts
}

/// `licenceQueueCounts`, uncapped.
pub async fn licence_queue_counts(
    db: &Db,
    scope: &EditionScope,
    now_ms: f64,
) -> Result<LicenceQueueCounts, ScopeError> {
    let desk = scope.desk_seller_ids().await?;
    let rows = count_rows(db, &desk).await.map_err(db_error)?;
    Ok(count_states(&rows, desk.is_empty(), now_ms))
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LicenceOwner {
    pub id: String,
    pub email: Option<String>,
    pub account_type: Option<String>,
    pub enforcement_state: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LicenceSeller {
    pub name: String,
    pub official_partner: bool,
    pub owner: Option<LicenceOwner>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LicenceListing {
    pub id: String,
    pub title: String,
    pub status: String,
    pub verified: bool,
    pub identity_hold: bool,
    pub image: Option<String>,
    pub excerpt: String,
    pub verified_at: Option<DbTime>,
    pub subcategory_slug: Option<String>,
    pub open_reports: i64,
    pub confirmed_reports: i64,
    pub seller: LicenceSeller,
}

/// Rows an admin decides on together. `values` and `stamp` are what is approved, byte for byte.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LicenceGroup {
    pub values: ProviderLicence,
    pub stamp: Option<String>,
    pub problems: Vec<Problem>,
    pub enterprise_code: bool,
    pub rows: Vec<LicenceListing>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Sections {
    pub pending: Vec<LicenceGroup>,
    pub missing: Vec<LicenceGroup>,
    pub unpublished: Vec<LicenceGroup>,
    pub live: Vec<LicenceGroup>,
    pub grandfathered: Vec<LicenceGroup>,
    pub breach: Vec<LicenceGroup>,
}

/// The first stored picture, when it is a text.
fn first_image(images: &str) -> Option<String> {
    match json::parse(images) {
        Ok(Value::Array(list)) => list.first().and_then(Value::as_str).map(str::to_owned),
        _ => None,
    }
}

/// The first 400 code points of the trimmed text.
fn excerpt(text: &str) -> String {
    let trimmed = text.trim_matches(js_compat::text::is_space);
    match trimmed.char_indices().nth(400) {
        Some((at, _)) => {
            let head = trimmed.get(..at).unwrap_or(trimmed);
            format!("{}…", head.trim_end_matches(js_compat::text::is_space))
        }
        None => trimmed.to_owned(),
    }
}

fn licence_listing(r: &AisleRow) -> LicenceListing {
    LicenceListing {
        id: r.id.clone(),
        title: r.title.clone(),
        status: r.status.clone(),
        verified: r.verified,
        identity_hold: r.identity_hold,
        image: first_image(&r.images),
        excerpt: excerpt(&r.description),
        verified_at: r.verified_at,
        subcategory_slug: r.subcategory_slug.clone(),
        open_reports: r.open_reports,
        confirmed_reports: r.confirmed_reports,
        seller: LicenceSeller {
            name: r.seller_name.clone(),
            official_partner: r.official_partner,
            owner: r.owner_id.clone().map(|id| LicenceOwner {
                id,
                email: r.owner_email.clone(),
                account_type: r.owner_account_type.clone(),
                enforcement_state: r.owner_enforcement_state.clone(),
            }),
        },
    }
}

/// `groupLicenceRows`: waiting and approved rows by stamp, the rest by seller, aisle and values, in the rows' order.
pub fn group_licence_rows(rows: &[AisleRow], now_ms: f64) -> Sections {
    let mut sections: [IndexMap<String, LicenceGroup>; 6] = Default::default();
    for r in rows {
        let state = state_of(r, now_ms);
        let Some(section) = licence_section_of(state, r.verified, &r.status) else {
            continue;
        };
        let stored = r.attributes.clone().map_or(Value::Null, Value::String);
        let full = matches!(state, LicenceState::Pending | LicenceState::Approved)
            .then(|| provider_licence_of(&stored))
            .flatten();
        let values = full
            .clone()
            .or_else(|| {
                let bag = attribute_bag(&stored)
                    .map_or(Value::Null, |b| Value::Object(b.into_iter().collect()));
                provider_licence_from_input(&bag)
            })
            .unwrap_or_else(|| ProviderLicence {
                legal_name: String::new(),
                licence_no: String::new(),
            });
        // An approved row's stamp is its verificationMethod; a waiting row's is computed.
        let stamp = if state == LicenceState::Approved {
            r.verification_method.clone()
        } else {
            full.as_ref()
                .map(|v| licence_stamp_for(&r.seller_id, r.subcategory_slug.as_deref(), v))
        };
        let key = stamp.clone().unwrap_or_else(|| {
            [
                "values",
                &r.seller_id,
                r.subcategory_slug.as_deref().unwrap_or(""),
                &values.legal_name,
                &values.licence_no,
            ]
            .join("\u{0}")
        });
        let slot = match section {
            Section::Pending => 0,
            Section::Missing => 1,
            Section::Unpublished => 2,
            Section::Live => 3,
            Section::Grandfathered => 4,
            Section::Breach => 5,
        };
        let Some(map) = sections.get_mut(slot) else {
            continue;
        };
        let group = map.entry(key).or_insert_with(|| LicenceGroup {
            problems: if state == LicenceState::Missing {
                provider_licence_problems(Some(&values), r.subcategory_slug.as_deref())
            } else {
                Vec::new()
            },
            enterprise_code: is_enterprise_code_form(&Value::String(values.licence_no.clone())),
            values: values.clone(),
            stamp,
            rows: Vec::new(),
        });
        group.rows.push(licence_listing(r));
    }
    let [pending, missing, unpublished, live, grandfathered, breach] =
        sections.map(|m| m.into_values().collect());
    Sections {
        pending,
        missing,
        unpublished,
        live,
        grandfathered,
        breach,
    }
}

/// What `licenceGrandfatherProblem` said. Always nothing: `eno_trust::licence_check` leaves that check out, because its seller is on the
/// whitelist, and TypeScript asks it only before the window's end, which has passed.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Grandfather {
    pub problem: Option<String>,
    pub failed: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LicenceChecks {
    pub now: DbTime,
    pub window_open: bool,
    pub desk_unresolved: bool,
    pub grandfather: Grandfather,
    pub capped: bool,
    pub breach: usize,
    pub sections: Sections,
}

/// The Licence checks tab.
pub async fn admin_licence_checks(
    db: &Db,
    scope: &EditionScope,
    now: DbTime,
) -> Result<LicenceChecks, QueueError> {
    #[allow(clippy::cast_precision_loss)]
    let now_ms = now.millis() as f64;
    let window_open = now.millis() < licence_grandfather_ends_at();
    let desk = scope.desk_seller_ids().await?;
    // Unverified rows first, so the cap drops live ones first; one past it shows that something was cut.
    let mut rows = sqlx::query_as::<_, AisleRow>(
        r#"SELECT l.id, l.title, l.status, l.verified, l."identityHold", l.images, l.description, l.attributes,
                  l."verificationMethod", l."verifiedAt", l."subcategorySlug", l."sellerId", c.slug AS "categorySlug",
                  s.name AS "sellerName", s."officialPartner", p.id::text AS "ownerId", p.email AS "ownerEmail",
                  p."accountType" AS "ownerAccountType", p."enforcementState" AS "ownerEnforcementState",
                  (SELECT count(*) FROM "Report" r WHERE r."listingId" = l.id AND r.status = 'open') AS "openReports",
                  (SELECT count(*) FROM "Report" r WHERE r."listingId" = l.id AND r.status = 'confirmed') AS "confirmedReports"
             FROM "Listing" l
             JOIN "Category" c ON c.id = l."categoryId"
             JOIN "Seller" s ON s.id = l."sellerId"
             LEFT JOIN "Profile" p ON p.id = s."ownerId"
            WHERE l.status <> 'removed' AND c.slug = $1 AND l."subcategorySlug" = ANY($2) AND l."sellerId" <> ALL($3)
            ORDER BY l.verified ASC, l."createdAt" DESC, l.id DESC LIMIT $4"#,
    )
    .bind(VISA_CATEGORY_SLUG)
    .bind(&LICENCE_CHECK_SUBCATEGORIES[..])
    .bind(&desk)
    .bind(i64::try_from(LICENCE_LIMIT + 1).unwrap_or(i64::MAX))
    .fetch_all(db)
    .await?;
    let capped = rows.len() > LICENCE_LIMIT;
    rows.truncate(LICENCE_LIMIT);
    let sections = group_licence_rows(&rows, now_ms);
    let breach = if capped {
        count_states(&count_rows(db, &desk).await?, desk.is_empty(), now_ms).breach as usize
    } else {
        sections.breach.iter().map(|g| g.rows.len()).sum()
    };
    Ok(LicenceChecks {
        now,
        window_open,
        desk_unresolved: desk.is_empty(),
        grandfather: Grandfather::default(),
        capped,
        breach,
        sections,
    })
}

// ---------------------------------------------------------------------------------------------------------------------
// Photo checks (`listing-photo-checks.tsx`, `teacher-photo-checks.tsx`)
// ---------------------------------------------------------------------------------------------------------------------

/// One card: a (subject, photo) pair with its latest record.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoCheck {
    pub subject_id: String,
    pub key: String,
    pub action: String,
    /// The rule of a listing photo, the reason of a teacher's.
    pub reason: String,
    pub at: DbTime,
    pub approved: bool,
    /// The listing's title, or the teacher's name.
    pub name: Option<String>,
    pub listing_id: Option<String>,
    /// The photo is on the listing now, or is the teacher's current one.
    pub current: bool,
    pub still_held: bool,
    pub subject_exists: bool,
}

#[derive(Clone, Debug)]
struct AuditRow {
    action: String,
    at: DbTime,
    subject: String,
    detail: Value,
}

async fn audit_rows(
    db: &Db,
    actions: &[&str],
    subject_type: &str,
    now: DbTime,
) -> Result<Vec<AuditRow>, DbError> {
    let since = DbTime::from_millis(now.millis() - PHOTO_DAYS * 86_400_000).unwrap_or(now);
    let rows = sqlx::query_as::<_, (String, DbTime, String, String)>(
        r#"SELECT action, "occurredAt", "subjectId", detail::text FROM compliance_audit
            WHERE action = ANY($1) AND "subjectType" = $2 AND "occurredAt" >= $3
            ORDER BY "occurredAt" DESC, id DESC LIMIT 200"#,
    )
    .bind(actions)
    .bind(subject_type)
    .bind(since)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(action, at, subject, detail)| AuditRow {
            action,
            at,
            subject,
            detail: json::parse(&detail).unwrap_or(Value::Null),
        })
        .collect())
}

/// `String(value)` of a stored JSON value.
fn js_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "null".to_owned(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n
            .as_f64()
            .map_or_else(|| n.to_string(), js_compat::number::to_string),
        Value::Array(list) => list
            .iter()
            .map(|e| match e {
                Value::Null => String::new(),
                other => js_string(other),
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_owned(),
    }
}

/// The `subject:key` pairs an admin has approved, with no limit in time.
async fn approved_pairs(
    db: &Db,
    action: &str,
    subject_type: &str,
    subjects: &[String],
) -> Result<HashSet<String>, DbError> {
    let rows = sqlx::query_as::<_, (String, String)>(
        r#"SELECT "subjectId", detail::text FROM compliance_audit
            WHERE action = $1 AND "subjectType" = $2 AND "subjectId" = ANY($3)"#,
    )
    .bind(action)
    .bind(subject_type)
    .bind(subjects)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(subject, detail)| {
            let detail = json::parse(&detail).unwrap_or(Value::Null);
            let key = match detail.get("key") {
                None | Some(Value::Null) => String::new(),
                Some(k) => js_string(k),
            };
            format!("{subject}:{key}")
        })
        .collect())
}

/// The photos one `held` or `stripped` record names: (key, rule).
fn listing_photos(action: &str, detail: &Value) -> Result<Vec<(String, String)>, QueueError> {
    let list: &[Value] = if action == "listing.photo.held" {
        match detail.get("photos") {
            None | Some(Value::Null) => &[],
            Some(Value::Array(list)) => list,
            Some(_) => return Err(QueueError::BadAuditRow),
        }
    } else {
        // `strippedPhotosOf`: nothing unless both lists are there.
        match (detail.get("before"), detail.get("removed")) {
            (Some(Value::Array(_)), Some(Value::Array(removed))) => removed,
            _ => &[],
        }
    };
    let stripped = action != "listing.photo.held";
    let mut out = Vec::new();
    for p in list {
        if stripped {
            // Only whole entries count: a url, a key and a whole number `i`.
            let whole = p.get("url").is_some_and(Value::is_string)
                && p.get("i")
                    .and_then(Value::as_f64)
                    .is_some_and(|i| i.fract() == 0.0);
            if !whole {
                continue;
            }
        } else if p.is_null() {
            return Err(QueueError::BadAuditRow);
        }
        let Some(key) = p.get("key").and_then(Value::as_str) else {
            continue;
        };
        let rule = match p.get("rule") {
            None | Some(Value::Null) => String::new(),
            Some(rule) => js_string(rule),
        };
        out.push((key.to_owned(), rule));
    }
    Ok(out)
}

fn ends_with_key(url: &str, key: &str) -> bool {
    url.strip_suffix(key)
        .is_some_and(|head| head.ends_with('/'))
}

/// The Listing photos queue of `/admin/catalogue`.
pub async fn admin_listing_photo_checks(
    db: &Db,
    now: DbTime,
) -> Result<Vec<PhotoCheck>, QueueError> {
    let actions = ["listing.photo.held", "listing.photo.stripped"];
    let rows = audit_rows(db, &actions, "listing", now).await?;
    let mut items = Vec::new();
    for r in &rows {
        for (key, rule) in listing_photos(&r.action, &r.detail)? {
            items.push((r, key, rule));
        }
    }
    let ids: Vec<String> = {
        let set: HashSet<&String> = items.iter().map(|i| &i.0.subject).collect();
        set.into_iter().cloned().collect()
    };
    let (approved, listings) = tokio::join!(
        approved_pairs(db, "listing.photo.override", "listing", &ids),
        sqlx::query_as::<_, (String, String, String, Option<String>)>(
            r#"SELECT id, title, images, "verificationNotes" FROM "Listing" WHERE id = ANY($1)"#,
        )
        .bind(&ids)
        .fetch_all(db),
    );
    let approved = approved?;
    let listings: HashMap<String, (String, String, Option<String>)> = listings?
        .into_iter()
        .map(|(id, title, images, notes)| (id, (title, images, notes)))
        .collect();
    let mut seen = HashSet::new();
    Ok(items
        .into_iter()
        .filter(|(r, key, _)| seen.insert(format!("{}:{key}", r.subject)))
        .map(|(r, key, rule)| {
            let l = listings.get(&r.subject);
            let current = l.is_some_and(|l| match json::parse(&l.1) {
                Ok(Value::Array(urls)) => urls
                    .iter()
                    .filter_map(Value::as_str)
                    .any(|u| ends_with_key(u, &key)),
                _ => false,
            });
            PhotoCheck {
                approved: approved.contains(&format!("{}:{key}", r.subject)),
                subject_id: r.subject.clone(),
                action: r.action.clone(),
                reason: rule,
                at: r.at,
                name: l.map(|l| l.0.clone()),
                listing_id: Some(r.subject.clone()),
                current,
                still_held: l.is_some_and(|l| l.2.as_deref() == Some(PHOTO_HELD_NOTE)),
                subject_exists: l.is_some(),
                key,
            }
        })
        .collect())
}

/// The Teacher photos queue of `/admin/catalogue`.
pub async fn admin_teacher_photo_checks(
    db: &Db,
    now: DbTime,
) -> Result<Vec<PhotoCheck>, QueueError> {
    let actions = ["teacher.photo.refused", "teacher.photo.ask"];
    let rows = audit_rows(db, &actions, "profile", now).await?;
    let items: Vec<(&AuditRow, &str)> = rows
        .iter()
        .filter_map(|r| Some((r, r.detail.get("key")?.as_str()?)))
        .collect();
    let ids: Vec<String> = {
        let set: HashSet<&String> = items.iter().map(|i| &i.0.subject).collect();
        set.into_iter().cloned().collect()
    };
    // The audit's subject is text; an id that is no uuid names no teacher.
    let (approved, teachers) = tokio::join!(
        approved_pairs(db, "teacher.photo.override", "profile", &ids),
        sqlx::query_as::<_, (String, String, Option<String>, Option<String>)>(
            r#"SELECT "profileId"::text, "fullName", "listingId", "photoUrl" FROM "TeacherProfile"
                WHERE "profileId" = ANY($1)"#,
        )
        .bind(
            ids.iter()
                .filter_map(|id| Uuid::parse_str(id).ok())
                .collect::<Vec<_>>()
        )
        .fetch_all(db),
    );
    let approved = approved?;
    let teachers: HashMap<String, (String, Option<String>, Option<String>)> = teachers?
        .into_iter()
        .map(|(id, name, listing, photo)| (id, (name, listing, photo)))
        .collect();
    let mut seen = HashSet::new();
    Ok(items
        .into_iter()
        .filter(|(r, key)| seen.insert(format!("{}:{key}", r.subject)))
        .map(|(r, key)| {
            let t = teachers.get(&r.subject);
            PhotoCheck {
                subject_id: r.subject.clone(),
                key: key.to_owned(),
                action: r.action.clone(),
                reason: r
                    .detail
                    .get("reason")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                at: r.at,
                approved: approved.contains(&format!("{}:{key}", r.subject)),
                name: t.map(|t| t.0.clone()),
                listing_id: t.and_then(|t| t.1.clone()),
                current: t
                    .and_then(|t| t.2.as_deref())
                    .is_some_and(|u| ends_with_key(u, key)),
                still_held: false,
                subject_exists: t.is_some(),
            }
        })
        .collect())
}

#[cfg(test)]
#[path = "admin_queues_tests.rs"]
mod tests;
