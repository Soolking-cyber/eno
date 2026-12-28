//! `src/lib/dispute.ts`; unit `shared:lib#10`, note `shared-lib-10.md`.
//!
//! Every report is a case: the reporter, the reported side and the review team write in one thread while the evidence window is open, then
//! the team decides. It is the complaint procedure the law asks for, not a chat: the team is always a party.
//!
//! ⛔ The reported side never learns who reported. The reporter sees the public name of the other side ([`counterparty_name`]). A row of
//! the team has no sender.

#![warn(unused, clippy::all, clippy::todo)]

use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
    time::Duration,
};

use eno_base::{
    log::{ErrorInfo, log_error},
    reported_content_pointer::{ContentKind, parse_content_pointer, strip_content_pointer},
    utils::mask_email_handle,
};
use eno_core::{
    cx::{Cx, Error},
    supabase_admin::{EVIDENCE_BUCKET, admin_storage},
};
use eno_db::{DbError, DbTime, LockKey, cuid};
use js_compat::{json, text::utf16_len};
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(test)]
use tests::stand_in::{clear_tombstones, send_push_to_profile};
use uuid::Uuid;

#[cfg(not(test))]
use crate::{push::send_push_to_profile, storage_tombstones::clear_tombstones};
use crate::{
    push::{PushDelivery, PushInput, PushText},
    storage_tombstones::TombstoneRef,
};

/// Both sides have 72 hours for their evidence.
pub const WINDOW_MS: i64 = 259_200_000;

/// The longest statement, in UTF-16 units. The routes hold it.
pub const BODY_MAX: usize = 2000;

pub const IMAGES_MAX: usize = 6;

/// How long a party's links to the pictures work. The team's page never signs again and asks for six hours.
pub const SIGNED_FOR_S: u32 = 3600;

const HOUR_MS: i64 = 3_600_000;
const PAGE: usize = 200;
const SIGN_LIMIT: Duration = Duration::from_secs(10);
const PUSH_LIMIT: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Reporter,
    Respondent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SenderRole {
    Reporter,
    Respondent,
    Admin,
    System,
}

impl SenderRole {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Reporter => "reporter",
            Self::Respondent => "respondent",
            Self::Admin => "admin",
            Self::System => "system",
        }
    }

    /// A role that nobody knows is shown as the system's.
    fn stored(role: &str) -> Self {
        [Self::Reporter, Self::Respondent, Self::Admin]
            .into_iter()
            .find(|known| known.as_str() == role)
            .unwrap_or(Self::System)
    }
}

impl From<Role> for SenderRole {
    fn from(role: Role) -> Self {
        match role {
            Role::Reporter => Self::Reporter,
            Role::Respondent => Self::Respondent,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    Evidence,
    Review,
    Decided,
}

/// Who reads the thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Audience {
    Party(Role),
    Admin,
}

/// A case as its two parties may read it. ⛔ Never `internalNote`, which is the team's.
#[derive(Clone, Debug, PartialEq, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct PartyReport {
    pub id: String,
    pub reason: String,
    pub detail: Option<String>,
    pub severity: Option<String>,
    pub status: String,
    pub reporter_profile_id: Option<Uuid>,
    pub target_profile_id: Option<Uuid>,
    pub target_seller_id: Option<String>,
    pub listing_id: Option<String>,
    pub conversation_id: Option<String>,
    pub evidence_until: Option<DbTime>,
    pub last_message_at: Option<DbTime>,
    pub decision_note: Option<String>,
    pub seller_response: Option<String>,
    pub seller_responded_at: Option<DbTime>,
    pub appeal_note: Option<String>,
    pub appeal_images: Option<String>,
    pub appealed_at: Option<DbTime>,
    pub resolved_by: Option<String>,
    pub resolved_at: Option<DbTime>,
    pub created_at: DbTime,
}

impl PartyReport {
    #[must_use]
    pub fn parties(&self) -> ReportRef<'_> {
        ReportRef {
            id: &self.id,
            reporter: self.reporter_profile_id,
            target: self.target_profile_id,
            target_seller: self.target_seller_id.as_deref(),
        }
    }
}

/// A case and who is in it.
#[derive(Clone, Copy, Debug)]
pub struct ReportRef<'a> {
    pub id: &'a str,
    pub reporter: Option<Uuid>,
    pub target: Option<Uuid>,
    pub target_seller: Option<&'a str>,
}

#[derive(Clone, Copy, Debug)]
pub struct NewMessage<'a> {
    /// None for the team and the system.
    pub sender: Option<Uuid>,
    pub role: SenderRole,
    pub body: &'a str,
    /// Paths in the private bucket; the first [`IMAGES_MAX`] are kept.
    pub images: &'a [String],
}

/// What one party has to say, once.
#[derive(Clone, Copy, Debug)]
pub struct Statement<'a> {
    pub sender: Uuid,
    pub role: Role,
    pub body: &'a str,
    pub images: &'a [String],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Written {
    pub id: String,
    pub created_at: DbTime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ItemKind {
    Message,
    System,
    Decision,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TimelineItem {
    pub id: String,
    pub kind: ItemKind,
    pub role: SenderRole,
    pub body: String,
    /// For a party instead of the body: the kind of content the case is about. The page has the words for it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub about: Option<ContentKind>,
    /// Links, ready to show.
    pub images: Vec<String>,
    pub at: DbTime,
}

fn filled(text: Option<&str>) -> Option<&str> {
    text.filter(|text| !text.is_empty())
}

async fn owner_of(cx: &Cx, seller: &str) -> Result<Option<Uuid>, DbError> {
    let owner =
        sqlx::query_scalar::<_, Option<Uuid>>(r#"SELECT "ownerId" FROM "Seller" WHERE id = $1"#);
    let owner = owner.bind(seller).fetch_optional(&cx.db).await?;
    Ok(owner.flatten())
}

/// `partyRoleFor`: the reported side is the reported account, or the owner of the reported shop.
async fn role_in(cx: &Cx, report: &ReportRef<'_>, me: Uuid) -> Result<Option<Role>, DbError> {
    if report.reporter == Some(me) {
        return Ok(Some(Role::Reporter));
    }
    if report.target == Some(me) {
        return Ok(Some(Role::Respondent));
    }
    let Some(seller) = filled(report.target_seller) else {
        return Ok(None);
    };
    let owner = owner_of(cx, seller).await?;
    Ok((owner == Some(me)).then_some(Role::Respondent))
}

/// `PARTY_SELECT`. ⛔ Without `internalNote`, which the login may not read either.
const PARTY_REPORT: &str = r#"SELECT id, reason, detail, severity, status, "reporterProfileId", "targetProfileId", "targetSellerId", "listingId",
    "conversationId", "evidenceUntil", "lastMessageAt", "decisionNote", "sellerResponse", "sellerRespondedAt",
    "appealNote", "appealImages", "appealedAt", "resolvedBy", "resolvedAt", "createdAt"
    FROM "Report" WHERE id = $1"#;

/// `loadDisputeForParty`. None for a case that is not there and for a stranger: the caller answers both alike.
///
/// # Errors
/// The database's.
pub async fn load_for_party(
    cx: &Cx,
    id: &str,
    me: Uuid,
) -> Result<Option<(PartyReport, Role)>, DbError> {
    let report = sqlx::query_as::<_, PartyReport>(PARTY_REPORT).bind(id);
    let Some(report) = report.fetch_optional(&cx.db).await? else {
        return Ok(None);
    };
    let role = role_in(cx, &report.parties(), me).await?;
    Ok(role.map(|role| (report, role)))
}

/// `disputeStage`
#[must_use]
pub fn stage(status: &str, until: Option<DbTime>, now: DbTime) -> Stage {
    if status != "open" {
        Stage::Decided
    } else if party_can_post(status, until, now) {
        Stage::Evidence
    } else {
        Stage::Review
    }
}

/// `partyCanPost`: the case and its window are open. The window does not bind the team.
#[must_use]
pub fn party_can_post(status: &str, until: Option<DbTime>, now: DbTime) -> bool {
    status == "open" && until.is_some_and(|until| until > now)
}

const HAS_SUBMITTED: &str = r#"SELECT EXISTS (SELECT 1 FROM "DisputeMessage" WHERE "reportId" = $1 AND "senderProfileId" = $2)"#;

/// `partyHasSubmitted`: each side writes exactly once.
///
/// # Errors
/// The database's.
pub async fn party_has_submitted(cx: &Cx, report: &str, me: Uuid) -> Result<bool, DbError> {
    let has = sqlx::query_scalar(HAS_SUBMITTED).bind(report).bind(me);
    Ok(has.fetch_one(&cx.db).await?)
}

/// `isEvidencePath`: a file of this case, in the one spelling `media` gives it: `disputes/<case>/<name>.<ending>`.
///
/// ⛔ `disputes/R/./x.webp` is the same file to the storage and another one to the clean-up, which would delete it under the statement.
#[must_use]
pub fn is_evidence_path(path: &str, report: &str) -> bool {
    if report.is_empty() || utf16_len(path) >= 300 {
        return false;
    }
    let file = path.strip_prefix("disputes/").and_then(|rest| {
        rest.strip_prefix(report)?
            .strip_prefix('/')?
            .split_once('.')
    });
    file.is_some_and(|(name, ending)| {
        let letter = |b: u8| b.is_ascii_alphanumeric();
        !name.is_empty()
            && name.bytes().all(|b| letter(b) || matches!(b, b'_' | b'-'))
            && (2..=5).contains(&ending.len())
            && ending.bytes().all(letter)
    })
}

/// The report as it was filed: without what the reporter added later, which only the reporter and the team may read. None when nothing was
/// written at filing. `detailForReportedSide` of `src/lib/report-detail.ts`, a file without a unit.
#[must_use]
pub fn detail_for_reported_side(detail: &str) -> Option<&str> {
    const WORD: &str = "[Update ";
    let addition = |(at, _): (usize, &str)| {
        let before = detail.get(..at)?;
        let filed = if at == 0 {
            before
        } else {
            before.strip_suffix("\n\n")?
        };
        let (stamp, rest) = detail.get(at + WORD.len()..)?.split_at_checked(16)?;
        let rest = rest.strip_prefix(']')?;
        (is_stamp(stamp) && (rest.is_empty() || rest.starts_with('\n'))).then_some(filed)
    };
    let filed = detail.match_indices(WORD).find_map(addition);
    filled(Some(filed.unwrap_or(detail)))
}

/// `2026-12-26 09:30`, whatever the digits.
fn is_stamp(s: &str) -> bool {
    let same = |(b, shape): (u8, u8)| match shape {
        b'0' => b.is_ascii_digit(),
        shape => b == shape,
    };
    s.bytes().zip(*b"0000-00-00 00:00").all(same)
}

/// The texts of a JSON list; anything else is none.
fn parse_images(raw: Option<&str>) -> Vec<String> {
    let Some(Ok(Value::Array(items))) = filled(raw).map(json::parse) else {
        return Vec::new();
    };
    let text = |item| match item {
        Value::String(text) => Some(text),
        _ => None,
    };
    items.into_iter().filter_map(text).collect()
}

/// A picture of the time before the private bucket.
fn is_public(image: &str) -> bool {
    image.starts_with("http")
}

/// Links to private files, in one call. A file without one is missing here, and the log says why.
async fn sign(cx: &Cx, paths: &[&str], ttl_s: u32) -> HashMap<String, String> {
    if paths.is_empty() {
        return HashMap::new();
    }
    let ask = async {
        let bucket = admin_storage(cx.storage.as_ref())?.bucket(EVIDENCE_BUCKET);
        Ok::<_, Error>(bucket.signed_urls(paths, ttl_s).await?)
    };
    let links = match tokio::time::timeout(SIGN_LIMIT, ask).await {
        Ok(Ok(links)) => links,
        Ok(Err(error)) => {
            tracing::error!(%error, "[dispute] sign urls");
            return HashMap::new();
        }
        Err(_) => {
            tracing::error!(limit = ?SIGN_LIMIT, "[dispute] sign urls: no answer");
            return HashMap::new();
        }
    };
    // The empty path is asked for, as in the TypeScript, but is no file.
    let signed = paths.iter().zip(links).filter(|(path, _)| !path.is_empty());
    let signed = signed.filter_map(|(path, link)| Some(((*path).to_owned(), link?)));
    signed.collect()
}

/// ⛔ A path that was not signed is left out and never shown.
fn linked(images: Vec<String>, signed: &HashMap<String, String>) -> Vec<String> {
    let link = |image: String| {
        if is_public(&image) {
            Some(image)
        } else {
            signed.get(&image).cloned()
        }
    };
    images.into_iter().filter_map(link).collect()
}

/// `signEvidenceUrls`: private paths as links; what is a link already stays.
pub async fn sign_evidence_urls(cx: &Cx, images: Vec<String>, ttl_s: u32) -> Vec<String> {
    let private = images.iter().map(String::as_str);
    let private: Vec<&str> = private.filter(|image| !is_public(image)).collect();
    let signed = sign(cx, &private, ttl_s).await;
    linked(images, &signed)
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Message {
    id: String,
    sender_role: String,
    body: String,
    images: Option<String>,
    created_at: DbTime,
}

impl Message {
    fn into_item(
        self,
        audience: Audience,
        images: Vec<String>,
        signed: &HashMap<String, String>,
    ) -> TimelineItem {
        let system = self.sender_role == "system";
        // ⛔ A party reads only which kind of content it is: the reported words may be what the site must not show.
        let pointer = parse_content_pointer(Some(&self.body)).filter(|_| system);
        let (body, about) = match (pointer, audience) {
            (None, _) => (self.body, None),
            (Some(_), Audience::Admin) => (strip_content_pointer(&self.body).to_owned(), None),
            (Some((kind, _)), Audience::Party(_)) => (String::new(), Some(kind)),
        };
        TimelineItem {
            id: self.id,
            kind: if system {
                ItemKind::System
            } else {
                ItemKind::Message
            },
            role: SenderRole::stored(&self.sender_role),
            body,
            about,
            images: linked(images, signed),
            at: self.created_at,
        }
    }
}

/// `disputeTimeline`: the whole case in the order of time. What older cases hold in columns of the report is shown as messages, and a
/// decided case has its decision, which is no row of the thread.
///
/// # Errors
/// The database's. Pictures that cannot be signed are left out.
pub async fn timeline(
    cx: &Cx,
    report: &PartyReport,
    ttl_s: u32,
    audience: Audience,
) -> Result<Vec<TimelineItem>, DbError> {
    let messages: Vec<Message> = sqlx::query_as(
        r#"SELECT id, "senderRole", body, images, "createdAt" FROM "DisputeMessage"
           WHERE "reportId" = $1 ORDER BY "createdAt", id"#,
    )
    .bind(&report.id)
    .fetch_all(&cx.db)
    .await?;

    let from_report = |what: &str, role, body: &str, images, at| TimelineItem {
        id: format!("{what}-{}", report.id),
        kind: ItemKind::Message,
        role,
        body: body.to_owned(),
        about: None,
        images,
        at,
    };
    let mut items = Vec::new();
    let detail = filled(report.detail.as_deref());
    let detail = match audience {
        Audience::Admin | Audience::Party(Role::Reporter) => detail,
        Audience::Party(Role::Respondent) => detail.and_then(detail_for_reported_side),
    };
    if let Some(detail) = detail {
        let at = report.created_at;
        items.push(from_report(
            "open",
            SenderRole::Reporter,
            detail,
            vec![],
            at,
        ));
    }
    if let (Some(said), Some(at)) = (
        filled(report.seller_response.as_deref()),
        report.seller_responded_at,
    ) {
        items.push(from_report(
            "resp",
            SenderRole::Respondent,
            said,
            vec![],
            at,
        ));
    }
    if let (Some(said), Some(at)) = (filled(report.appeal_note.as_deref()), report.appealed_at) {
        let images = parse_images(report.appeal_images.as_deref());
        items.push(from_report(
            "appeal",
            SenderRole::Respondent,
            said,
            images,
            at,
        ));
    }

    let images: Vec<Vec<String>> = messages
        .iter()
        .map(|message| parse_images(message.images.as_deref()))
        .collect();
    let mut seen = HashSet::new();
    let private = images.iter().flatten().map(String::as_str);
    let private: Vec<&str> = private
        .filter(|image| !is_public(image) && seen.insert(*image))
        .collect();
    let signed = sign(cx, &private, ttl_s).await;
    let shown = messages.into_iter().zip(images);
    items.extend(shown.map(|(message, images)| message.into_item(audience, images, &signed)));

    if let Some(at) = report.resolved_at.filter(|_| report.status != "open") {
        let note = report.decision_note.as_deref().unwrap_or_default();
        items.push(TimelineItem {
            kind: ItemKind::Decision,
            ..from_report("decision", SenderRole::System, note, vec![], at)
        });
    }
    // Stable: a decision stands after the message of the same moment.
    items.sort_by_key(|item| item.at);
    Ok(items)
}

/// What a person is told about a case, the keys of `DISPUTE_COPY`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Notice {
    OpenedReporter,
    OpenedRespondent,
    NewMessage,
    WindowExtended,
    WindowClosing,
    DecidedUpheldReporter,
    DecidedDismissedReporter,
    DecidedAbusiveReporter,
    DecidedClosedRespondent,
    WithdrawnRespondent,
}

#[derive(Debug, Deserialize)]
struct Words {
    title: Pair,
    body: Pair,
}

#[derive(Debug, Deserialize)]
struct Pair {
    en: String,
    vi: String,
}

static COPY: LazyLock<HashMap<Notice, Words>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contract/dispute-copy.json"))
        .inspect_err(|error| tracing::error!(%error, "dispute-copy.json"))
        .unwrap_or_default()
});

/// `notifyDispute`: the bell, and a push after the answer, in the language of the one who gets it. What a case does never fails because of
/// it: the log has the error.
pub async fn notify(cx: &Cx, to: Uuid, report: &str, notice: Notice) {
    if let Err(error) = tell(cx, to, report, notice).await {
        tracing::error!(%error, ?notice, "[dispute] notify");
    }
}

async fn tell(cx: &Cx, to: Uuid, report: &str, notice: Notice) -> Result<(), DbError> {
    let Some(Words { title, body }) = COPY.get(&notice) else {
        return Ok(());
    };
    let locale =
        sqlx::query_scalar::<_, Option<String>>(r#"SELECT locale FROM "Profile" WHERE id = $1"#);
    let locale = locale.bind(to).fetch_optional(&cx.db).await?.flatten();
    // `pickLocale`
    let (title, body) = if locale.as_deref() == Some("vi") {
        (&title.vi, &body.vi)
    } else {
        (&title.en, &body.en)
    };
    let url = format!("/disputes/{report}");
    sqlx::query(
        r#"INSERT INTO "Notification" (id, "recipientId", type, title, body, "actorName", url, read, "createdAt")
           VALUES ($1, $2, 'dispute', $3, $4, 'eno.vn moderation', $5, false, $6)"#,
    )
    .bind(cuid())
    .bind(to)
    .bind(title)
    .bind(body)
    .bind(&url)
    .bind(DbTime::now())
    .execute(cx.db.one_write())
    .await?;

    let push = PushInput {
        title: PushText::Plain(title.clone()),
        body: Some(PushText::Plain(body.clone())),
        url: Some(url),
        tag: Some(format!("dispute-{report}")),
        badge: None,
        silent: None,
        ring: None,
    };
    let ctx = cx.clone();
    cx.db.spawn_tracked("dispute push", PUSH_LIMIT, async move {
        if let Err(error) = send_push_to_profile(&ctx, to, push, &PushDelivery::default()).await {
            tracing::error!(%error, "[dispute] push");
        }
    });
    Ok(())
}

/// `respondentProfileId`: who can be told on the reported side. None for a shop without an owner: the case goes on without its word.
///
/// # Errors
/// The database's.
pub async fn respondent(cx: &Cx, report: &ReportRef<'_>) -> Result<Option<Uuid>, DbError> {
    match (report.target, filled(report.target_seller)) {
        (Some(target), _) => Ok(Some(target)),
        (None, Some(seller)) => owner_of(cx, seller).await,
        (None, None) => Ok(None),
    }
}

/// Tells the other side of a new message; both sides when it is the team's. Never its sender.
async fn notify_others(
    cx: &Cx,
    report: &ReportRef<'_>,
    role: SenderRole,
    sender: Option<Uuid>,
) -> Result<(), DbError> {
    let respondent = respondent(cx, report).await?;
    let (first, second) = match role {
        SenderRole::Reporter => (respondent, None),
        SenderRole::Respondent => (report.reporter, None),
        SenderRole::Admin | SenderRole::System => (report.reporter, respondent),
    };
    let second = second.filter(|_| second != first);
    for to in [first, second].into_iter().flatten() {
        if sender != Some(to) {
            notify(cx, to, report.id, Notice::NewMessage).await;
        }
    }
    Ok(())
}

/// The first [`IMAGES_MAX`] as the column holds them; NULL for none.
fn images_column(images: &[String]) -> Result<Option<String>, sqlx::Error> {
    let kept: Vec<&String> = images.iter().take(IMAGES_MAX).collect();
    if kept.is_empty() {
        return Ok(None);
    }
    let column = json::stringify(&kept).map_err(|error| sqlx::Error::Encode(error.into()))?;
    Ok(Some(column))
}

const INSERT: &str = r#"INSERT INTO "DisputeMessage" (id, "reportId", "senderProfileId", "senderRole", body, images, "createdAt")
    VALUES ($1, $2, $3, $4, $5, $6, $7)"#;
const TOUCH: &str = r#"UPDATE "Report" SET "lastMessageAt" = $2 WHERE id = $1"#;

/// `logError(e, { op })`
fn log_failure(error: &dyn std::fmt::Display, op: &str) {
    let error = ErrorInfo {
        name: None,
        message: error.to_string(),
        stack: None,
    };
    let op = ("op".to_owned(), Value::String(op.to_owned()));
    log_error(error, [op].into_iter().collect());
}

/// `addDisputeMessage`: a row of the thread, the case moves up in the lists, and the others are told unless `tell_others` is false (when
/// the event has a notice of its own).
///
/// # Errors
/// The database's. ⚠️ The message may be stored all the same: finding the reported side's account to tell it can fail afterwards.
pub async fn add_message(
    cx: &Cx,
    report: &ReportRef<'_>,
    message: &NewMessage<'_>,
    tell_others: bool,
) -> Result<Written, DbError> {
    let written = Written {
        id: cuid(),
        created_at: DbTime::now(),
    };
    sqlx::query(INSERT)
        .bind(&written.id)
        .bind(report.id)
        .bind(message.sender)
        .bind(message.role.as_str())
        .bind(message.body)
        .bind(images_column(message.images)?)
        .bind(written.created_at)
        .execute(cx.db.one_write())
        .await?;
    let touch = sqlx::query(TOUCH).bind(report.id).bind(written.created_at);
    match touch.execute(cx.db.one_write()).await {
        Ok(done) if done.rows_affected() > 0 => {}
        Ok(_) => log_failure(&"the report is gone", "dispute.touchLastMessage"),
        Err(error) => log_failure(&DbError::from(error), "dispute.touchLastMessage"),
    }
    if tell_others {
        notify_others(cx, report, message.role, message.sender).await?;
    }
    Ok(written)
}

/// `addPartyStatementOnce`: a party's one statement. None when it has written before; of two at the same moment one is kept.
///
/// # Errors
/// The database's, and then nothing is stored. What comes after the statement (the clean-up list, the notice) only reaches the log.
pub async fn add_party_statement_once(
    cx: &Cx,
    report: &ReportRef<'_>,
    statement: &Statement<'_>,
) -> Result<Option<Written>, DbError> {
    let Statement {
        sender,
        role,
        body,
        images,
    } = *statement;
    let role = SenderRole::from(role);
    // ⛔ The words of the TypeScript, so that the two apps wait for each other.
    let lock = LockKey::text(format!("dispute-stmt:{}:{sender}", report.id));
    let (id, body, column) = (
        report.id.to_owned(),
        body.to_owned(),
        images_column(images)?,
    );
    let written = cx.db.transaction(move |tx| {
        Box::pin(async move {
            tx.lock(&lock).await?;
            let has = sqlx::query_scalar(HAS_SUBMITTED).bind(&id).bind(sender);
            let has: bool = has.fetch_one(&mut **tx).await?;
            if has {
                return Ok(None);
            }
            let written = Written {
                id: cuid(),
                created_at: DbTime::now(),
            };
            sqlx::query(INSERT)
                .bind(&written.id)
                .bind(&id)
                .bind(sender)
                .bind(role.as_str())
                .bind(body)
                .bind(column)
                .bind(written.created_at)
                .execute(&mut **tx)
                .await?;
            // The new row holds its report: it is there.
            sqlx::query(TOUCH)
                .bind(&id)
                .bind(written.created_at)
                .execute(&mut **tx)
                .await?;
            Ok::<_, DbError>(Some(written))
        })
    });
    let Some(written) = written.await? else {
        return Ok(None);
    };
    // The statement holds its pictures now: they leave the list of files to delete. If that fails, the sweep sees that they are in use.
    let claimed = images.iter().take(IMAGES_MAX).map(|path| TombstoneRef {
        bucket: EVIDENCE_BUCKET.to_owned(),
        path: path.clone(),
    });
    let claimed: Vec<TombstoneRef> = claimed.collect();
    if !claimed.is_empty()
        && let Err(error) = clear_tombstones(cx, &claimed).await
    {
        log_failure(&error, "dispute.evidence.claim");
    }
    if let Err(error) = notify_others(cx, report, role, Some(sender)).await {
        log_failure(&error, "dispute.statement.notify");
    }
    Ok(Some(written))
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Closing {
    id: String,
    target_profile_id: Option<Uuid>,
    target_seller_id: Option<String>,
    seller_responded_at: Option<DbTime>,
    appealed_at: Option<DbTime>,
}

fn moved(time: DbTime, by_ms: i64) -> DbTime {
    DbTime::from_millis(time.millis() + by_ms).unwrap_or(time)
}

/// `sweepDisputeWindows`, every day: a reported side that has said nothing hears that its window closes within 24 hours. Returns how many
/// were told. Whoever had any notice about the case in the last 20 hours is left alone, so a second run tells nobody twice.
///
/// # Errors
/// The database's; the cases after it are not looked at.
pub async fn sweep_windows(cx: &Cx, now: DbTime) -> Result<u32, DbError> {
    let mut told = 0;
    // ⚠️ `id > last` and no OFFSET: a case that is decided meanwhile leaves the list, and an offset would then skip another.
    let mut last: Option<String> = None;
    loop {
        let cases: Vec<Closing> = sqlx::query_as(
            r#"SELECT id, "targetProfileId", "targetSellerId", "sellerRespondedAt", "appealedAt" FROM "Report"
               WHERE status = 'open' AND "evidenceUntil" > $1 AND "evidenceUntil" < $2 AND ($3::text IS NULL OR id > $3)
               ORDER BY id LIMIT $4"#,
        )
        .bind(now)
        .bind(moved(now, 24 * HOUR_MS))
        .bind(&last)
        .bind(PAGE as i64)
        .fetch_all(&cx.db)
        .await?;
        for case in &cases {
            told += u32::from(nudge(cx, case, now).await?);
        }
        if cases.len() < PAGE {
            return Ok(told);
        }
        last = cases.into_iter().next_back().map(|case| case.id);
    }
}

async fn nudge(cx: &Cx, case: &Closing, now: DbTime) -> Result<bool, DbError> {
    // A reply or an appeal from the time before the threads is a word too.
    if case.seller_responded_at.is_some() || case.appealed_at.is_some() {
        return Ok(false);
    }
    let parties = ReportRef {
        id: &case.id,
        reporter: None,
        target: case.target_profile_id,
        target_seller: case.target_seller_id.as_deref(),
    };
    let Some(to) = respondent(cx, &parties).await? else {
        return Ok(false);
    };
    let recent = async {
        let recent = sqlx::query_scalar(
            r#"SELECT EXISTS (SELECT 1 FROM "Notification"
                              WHERE "recipientId" = $1 AND type = 'dispute' AND url = $2 AND "createdAt" > $3)"#,
        );
        let recent = recent
            .bind(to)
            .bind(format!("/disputes/{}", case.id))
            .bind(moved(now, -20 * HOUR_MS));
        Ok::<bool, DbError>(recent.fetch_one(&cx.db).await?)
    };
    let (spoke, recent) = tokio::try_join!(party_has_submitted(cx, &case.id, to), recent)?;
    if spoke || recent {
        return Ok(false);
    }
    notify(cx, to, &case.id, Notice::WindowClosing).await;
    Ok(true)
}

/// `counterpartyName`: the reported side as the reporter saw it, the shop or the person. ⛔ The reporter is never named to the other side.
///
/// # Errors
/// The database's.
pub async fn counterparty_name(
    cx: &Cx,
    target_seller: Option<&str>,
    target: Option<Uuid>,
) -> Result<Option<String>, DbError> {
    if let Some(seller) = filled(target_seller) {
        let name = sqlx::query_scalar::<_, String>(r#"SELECT name FROM "Seller" WHERE id = $1"#);
        let name = name.bind(seller).fetch_optional(&cx.db).await?;
        if let Some(name) = name.filter(|name| !name.is_empty()) {
            return Ok(Some(name));
        }
    }
    let Some(target) = target else {
        return Ok(None);
    };
    let person = sqlx::query_as::<_, (Option<String>, Option<String>)>(
        r#"SELECT "displayName", email FROM "Profile" WHERE id = $1"#,
    );
    let person = person.bind(target).fetch_optional(&cx.db).await?;
    let (name, email) = person.unwrap_or_default();
    Ok(name
        .filter(|name| !name.is_empty())
        .or_else(|| mask_email_handle(email.as_deref())))
}

#[cfg(test)]
#[path = "dispute_tests.rs"]
mod tests;
