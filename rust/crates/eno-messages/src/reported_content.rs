//! `src/lib/reported-content.ts`; unit `gap-lib#5`, note `gap-lib-5.md`.
//!
//! Reports on a review, a help comment or a help post. They are cases like every other report, but about the content and never about a
//! person or a shop.
//!
//! ⛔ `listingId`, `conversationId`, `targetProfileId` and `targetSellerId` of such a case stay NULL: each of them would hold back somebody's
//! account deletion, charge a shop for a stranger's words or take a listing down. What the case is about stands in its first system row,
//! whose body starts with the token of [`eno_base::reported_content_pointer`].

#![warn(unused, clippy::all, clippy::todo)]

use std::{
    borrow::Cow,
    fmt::Display,
    sync::{Arc, LazyLock},
};

use eno_base::{
    admin_macros::{Locale2, pick_locale},
    enforcement_machine::{ReporterStanding, reporter_standing},
    log::{ErrorInfo, log_error},
    report_refile::{REFILE_COOLDOWN_STATUSES, refile_suppressed},
    reported_content_pointer::{ContentKind, content_token, parse_content_pointer},
    trust_math::ReportSeverity,
};
use eno_bridge::{Pattern, Purge};
use eno_core::cx::{Cx, Error};
use eno_db::{Db, DbError, DbTime, LockKey, Tx, cuid, float15};
use eno_trust::{
    dispute::{self, Notice, WINDOW_MS},
    enforcement::{SyncOpts, sync_enforcement},
    trust::{recompute_trust, severity_for_reason},
};
use js_compat::text::{utf16_len, utf16_truncate};
use serde::Deserialize;
use serde_json::{Map, Value};
use uuid::Uuid;

/// The longest quoted text, in UTF-16 units.
const CLIP: usize = 600;
/// `PDP_PURGE_CAP`: above this many listings the whole listing route is refreshed once.
const PAGES_MAX: usize = 3000;
/// How many other cases are closed in one round, and how many rounds there are.
const SIBLING_PAGE: usize = 200;
const SIBLING_ROUNDS: usize = 10;

/// What the moderation inbox shows of a case. It is resolved in the Next app, which renders that page.
#[derive(Clone, Debug, PartialEq)]
pub struct ReportedContent {
    pub kind: ContentKind,
    pub id: String,
    pub description: String,
    pub href: Option<String>,
    pub present: bool,
    pub author_profile_id: Option<String>,
}

/// The id is that of the case.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContentReport {
    Created(String),
    /// The reporter's own open case about the same content.
    Duplicate(String),
    /// Rejected less than a day ago: accepted in silence, nothing is filed.
    Suppressed,
    NotFound,
    CannotReportSelf,
}

/// The decision of a moderator. It is saved in the transaction that takes the content down: both or neither.
#[derive(Clone, Copy, Debug)]
pub struct Decision<'a> {
    pub severity: ReportSeverity,
    pub resolved_by: &'a str,
    pub resolved_at: DbTime,
    /// None leaves the stored note, `Some(None)` clears it.
    pub decision_note: Option<Option<&'a str>>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TakeDown<'a> {
    /// Cases the caller decides itself.
    pub keep_open: &'a [String],
    /// For an open case. None: the content of a case decided earlier goes once more.
    pub decide: Option<Decision<'a>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TakenDown {
    pub removed: bool,
    /// Always false without [`TakeDown::decide`].
    pub decided: bool,
    /// How many listings of the shop's owner came back and wait for the identity check: `onHeld` in TypeScript.
    pub held: u64,
}

/// `s`, or its first [`CLIP`] units and `…`.
fn clip(s: &str) -> Cow<'_, str> {
    if utf16_len(s) > CLIP {
        Cow::Owned(utf16_truncate(s, CLIP) + "…")
    } else {
        Cow::Borrowed(s)
    }
}

/// ⛔ A review that is taken down is deleted: this row is then its only record.
fn review_pointer(id: &str, shop: &str, rating: i32, author: &str, text: &str) -> String {
    let (token, text) = (content_token(ContentKind::Review, id), clip(text));
    format!("{token} Review on “{shop}”, {rating}/5, by {author}: “{text}”")
}

fn comment_pointer(id: &str, by: &str, title: &str, body: &str) -> String {
    let token = content_token(ContentKind::HelpComment, id);
    let (title, body) = (clip(title), clip(body));
    format!("{token} Help-centre comment by {by} on “{title}”: “{body}”")
}

fn post_pointer(id: &str, by: &str, title: &str, body: &str) -> String {
    let token = content_token(ContentKind::HelpPost, id);
    let (title, body) = (clip(title), clip(body));
    format!("{token} Help-centre post by {by}: “{title}” — “{body}”")
}

/// The name of the account, else the name on the text.
fn member<'a>(account: Option<&'a str>, written: Option<&'a str>) -> &'a str {
    let filled = |name: Option<&'a str>| name.filter(|name| !name.is_empty());
    filled(account).or(filled(written)).unwrap_or("a member")
}

/// Content that can be reported.
struct Described {
    author: Option<Uuid>,
    /// The body of the case's first row.
    pointer: String,
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct ReviewRow {
    rating: i32,
    text: String,
    author: String,
    author_profile_id: Option<Uuid>,
    shop: String,
}

const REVIEW: &str = r#"SELECT r.rating, r.text, r.author, r."authorProfileId", s.name AS shop
    FROM "Review" r JOIN "Seller" s ON s.id = r."sellerId" WHERE r.id = $1"#;

/// A help comment with the title of its post, or a help post.
#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct HelpRow {
    title: String,
    body: String,
    author_name: Option<String>,
    author_profile_id: Option<Uuid>,
    display_name: Option<String>,
}

/// The state of its post does not matter.
const COMMENT: &str = r#"SELECT p.title, c.body, c."authorName", c."authorProfileId", a."displayName"
    FROM "ForumComment" c JOIN "ForumPost" p ON p.id = c."postId" LEFT JOIN "Profile" a ON a.id = c."authorProfileId"
    WHERE c.id = $1 AND c.status = 'published'"#;

/// ⛔ Not the eno team's own answers: they are edited, not moderated. A locked post is public too.
const POST: &str = r#"SELECT p.title, p.body, p."authorName", p."authorProfileId", a."displayName"
    FROM "ForumPost" p LEFT JOIN "Profile" a ON a.id = p."authorProfileId"
    WHERE p.id = $1 AND p.status IN ('published', 'locked') AND NOT p.official"#;

/// `describeReportedContent`; None when it is gone or cannot be reported.
async fn describe(db: &Db, kind: ContentKind, id: &str) -> Result<Option<Described>, DbError> {
    let sql = match kind {
        ContentKind::Review => {
            let row = sqlx::query_as::<_, ReviewRow>(REVIEW).bind(id);
            let row = row.fetch_optional(db).await?;
            return Ok(row.map(|r| Described {
                author: r.author_profile_id,
                pointer: review_pointer(id, &r.shop, r.rating, &r.author, &r.text),
            }));
        }
        ContentKind::HelpComment => COMMENT,
        ContentKind::HelpPost => POST,
    };
    let row = sqlx::query_as::<_, HelpRow>(sql).bind(id);
    let row = row.fetch_optional(db).await?;
    Ok(row.map(|r| {
        let by = member(r.display_name.as_deref(), r.author_name.as_deref());
        let pointer = if kind == ContentKind::HelpPost {
            post_pointer(id, by, &r.title, &r.body)
        } else {
            comment_pointer(id, by, &r.title, &r.body)
        };
        Described {
            author: r.author_profile_id,
            pointer,
        }
    }))
}

/// Whether the case `r` is about the content whose token is the parameter.
macro_rules! about {
    ($token:literal) => {
        concat!(
            r#"EXISTS (SELECT 1 FROM "DisputeMessage" m WHERE m."reportId" = r.id AND m."senderRole" = 'system' AND starts_with(m.body, "#,
            $token,
            "))"
        )
    };
}

const OWN_OPEN: &str = concat!(
    r#"SELECT r.id FROM "Report" r WHERE r."reporterProfileId" = $1 AND r.status = 'open' AND "#,
    about!("$2"),
    r#" ORDER BY r."createdAt", r.id LIMIT 1"#
);

const OWN_REJECTED: &str = concat!(
    r#"SELECT r."resolvedAt", r."createdAt" FROM "Report" r WHERE r."reporterProfileId" = $1 AND r.status = ANY($3) AND "#,
    about!("$2"),
    r#" ORDER BY r."createdAt" DESC, r.id DESC LIMIT 10"#
);

struct Filing {
    reporter: Uuid,
    token: String,
    reason: String,
    detail: Option<String>,
    pointer: String,
}

impl Filing {
    /// No unique index can cover a row without a target, so the lock is what keeps two taps from making two cases.
    async fn save(self, tx: &mut Tx<'_>) -> Result<ContentReport, DbError> {
        let key = format!("report-content:{}:{}", self.reporter, self.token);
        tx.lock(&LockKey::text(key)).await?;
        let open: Option<String> = sqlx::query_scalar(OWN_OPEN)
            .bind(self.reporter)
            .bind(&self.token)
            .fetch_optional(&mut **tx)
            .await?;
        if let Some(open) = open {
            return Ok(ContentReport::Duplicate(open));
        }
        let rejected: Vec<(Option<DbTime>, DbTime)> = sqlx::query_as(OWN_REJECTED)
            .bind(self.reporter)
            .bind(&self.token)
            .bind(REFILE_COOLDOWN_STATUSES)
            .fetch_all(&mut **tx)
            .await?;
        let now = DbTime::now();
        if refile_suppressed(&rejected, now.millis()) {
            return Ok(ContentReport::Suppressed);
        }
        let id = cuid();
        sqlx::query(
            r#"INSERT INTO "Report" (id, "reporterProfileId", reason, detail, severity, status, "evidenceUntil", "createdAt")
               VALUES ($1, $2, $3, $4, $5, 'open', $6, $7)"#,
        )
        .bind(&id)
        .bind(self.reporter)
        .bind(&self.reason)
        .bind(&self.detail)
        .bind(severity_for_reason(&self.reason).as_str())
        .bind(DbTime::from_millis(now.millis() + WINDOW_MS))
        .bind(now)
        .execute(&mut **tx)
        .await?;
        sqlx::query(
            r#"INSERT INTO "DisputeMessage" (id, "reportId", "senderRole", body, "createdAt") VALUES ($1, $2, 'system', $3, $4)"#,
        )
        .bind(cuid())
        .bind(&id)
        .bind(&self.pointer)
        .bind(now)
        .execute(&mut **tx)
        .await?;
        Ok(ContentReport::Created(id))
    }
}

/// `fileContentReport`. The caller has checked who reports, the shape of `id`, the reason and the limits; `strikes` only puts the case of
/// somebody who reported falsely twice at the end of the queue.
///
/// # Errors
/// The database's; then nothing was filed.
pub async fn file_content_report(
    app: &Cx,
    reporter: Uuid,
    strikes: i32,
    kind: ContentKind,
    id: &str,
    reason: &str,
    detail: Option<&str>,
) -> Result<ContentReport, DbError> {
    let Some(content) = describe(&app.db, kind, id).await? else {
        return Ok(ContentReport::NotFound);
    };
    if content.author == Some(reporter) {
        return Ok(ContentReport::CannotReportSelf);
    }
    let filing = Filing {
        reporter,
        token: content_token(kind, id),
        reason: reason.to_owned(),
        detail: detail.map(str::to_owned),
        pointer: content.pointer,
    };
    let cx = app.clone();
    let work = async move {
        let saved = cx.db.transaction(move |tx| Box::pin(filing.save(tx)));
        let saved: ContentReport = saved.await?;
        if let ContentReport::Created(case) = &saved {
            if reporter_standing(strikes) == ReporterStanding::Prescreen {
                // Only the place in the queue: the case is filed either way.
                sqlx::query(r#"UPDATE "Report" SET "preScreen" = true WHERE id = $1"#)
                    .bind(case)
                    .execute(cx.db.one_write())
                    .await
                    .ok();
            }
            // ⛔ Nobody else: such a case has no other side.
            dispute::notify(&cx, reporter, case, Notice::OpenedReporter).await;
        }
        Ok(saved)
    };
    app.db.run_to_end(work).await
}

/// `pointersFor` of one case: the first of its system rows that is a pointer.
async fn pointer_of(db: &Db, report: &str) -> Result<Option<(ContentKind, String)>, DbError> {
    let bodies: Vec<String> = sqlx::query_scalar(
        r#"SELECT body FROM "DisputeMessage" WHERE "reportId" = $1 AND "senderRole" = 'system' AND starts_with(body, '[[reported ')
           ORDER BY "createdAt", id"#,
    )
    .bind(report)
    .fetch_all(db)
    .await?;
    Ok(bodies
        .iter()
        .find_map(|body| parse_content_pointer(Some(body))))
}

/// `contentCaseWhere`: the start of the system row that every case about the same content has. None: not a case about content.
///
/// # Errors
/// The database's.
pub async fn content_case_token(db: &Db, report: &str) -> Result<Option<String>, DbError> {
    let pointer = pointer_of(db, report).await?;
    Ok(pointer.map(|(kind, id)| content_token(kind, &id)))
}

/// What a removed review leaves in the log of the moderators. ⛔ TypeScript reads it too: [`removed_review_conversation_needle`] in it keeps
/// the same buyer from reviewing the same deal again.
#[must_use]
pub fn review_removal_note(
    review: &str,
    conversation: Option<&str>,
    report: &str,
    admin: &str,
) -> String {
    let conversation = conversation.unwrap_or("-");
    format!("review:{review} conversation:{conversation} report:{report} by {admin}")
}

/// With the space behind it, so that `c1` is not found in `c12`.
#[must_use]
pub fn removed_review_conversation_needle(conversation: &str) -> String {
    format!("conversation:{conversation} ")
}

#[derive(Deserialize)]
struct Words {
    en: String,
    vi: String,
}

impl Words {
    fn get(&self, locale: Locale2) -> &str {
        match locale {
            Locale2::En => &self.en,
            Locale2::Vi => &self.vi,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Titles {
    review: Words,
    help_comment: Words,
    help_post: Words,
}

/// `REMOVED_NOTICE` and `REMOVED_BODY`
#[derive(Deserialize)]
struct Removed {
    titles: Titles,
    body: Words,
}

/// An error only if the file cannot be read; a test says it can.
static REMOVED: LazyLock<Result<Removed, serde_json::Error>> =
    LazyLock::new(|| serde_json::from_str(include_str!("../../../contract/reported-content.json")));

/// `logError(e, { op, reportId })`
fn log_failure(error: &dyn Display, op: &str, report: Option<&str>) {
    let error = ErrorInfo {
        name: None,
        message: error.to_string(),
        stack: None,
    };
    let field = |name: &str, text: &str| (name.to_owned(), Value::from(text));
    let context = [("op", Some(op)), ("reportId", report)];
    let context = context
        .into_iter()
        .filter_map(|(name, text)| Some(field(name, text?)));
    log_error(error, context.collect::<Map<_, _>>());
}

/// The bell of the author, without a push. It never fails the removal.
async fn notice_author(cx: &Cx, author: Option<Uuid>, kind: ContentKind) {
    let Some(author) = author else { return };
    if let Err(error) = tell_author(cx, author, kind).await {
        log_failure(&error, "reported-content.notice", None);
    }
}

async fn tell_author(cx: &Cx, author: Uuid, kind: ContentKind) -> Result<(), Error> {
    let texts = REMOVED.as_ref();
    let Removed { titles, body } = texts.map_err(|error| Error::Other(error.to_string()))?;
    let title = match kind {
        ContentKind::Review => &titles.review,
        ContentKind::HelpComment => &titles.help_comment,
        ContentKind::HelpPost => &titles.help_post,
    };
    let locale = sqlx::query_scalar(r#"SELECT locale FROM "Profile" WHERE id = $1"#).bind(author);
    let locale: Option<Option<String>> =
        locale.fetch_optional(&cx.db).await.map_err(DbError::from)?;
    let locale = pick_locale(locale.flatten().as_deref());
    sqlx::query(
        r#"INSERT INTO "Notification" (id, "recipientId", type, title, body, "actorName", url, read, "createdAt")
           VALUES ($1, $2, 'system', $3, $4, 'eno moderation', '/help', false, $5)"#,
    )
    .bind(cuid())
    .bind(author)
    .bind(title.get(locale))
    .bind(body.get(locale))
    .bind(DbTime::now())
    .execute(cx.db.one_write())
    .await
    .map_err(DbError::from)?;
    Ok(())
}

struct OwnDecision {
    severity: ReportSeverity,
    resolved_by: String,
    resolved_at: DbTime,
    note: Option<Option<String>>,
}

/// A case whose content is taken down.
struct Case {
    report: String,
    kind: ContentKind,
    content: String,
    admin: String,
    decide: Option<OwnDecision>,
}

/// How the transaction of a removal ended. `gone`: what it took down, if anything.
struct Outcome<T> {
    decided: bool,
    gone: Option<T>,
}

impl Case {
    /// The decision, inside the removal's transaction. False: somebody else decided meanwhile, and nothing may be removed.
    async fn claim(&self, tx: &mut Tx<'_>) -> Result<bool, DbError> {
        let Some(decision) = &self.decide else {
            return Ok(true);
        };
        let done = sqlx::query(
            r#"UPDATE "Report" SET status = 'confirmed', severity = $2, "resolvedBy" = $3, "resolvedAt" = $4,
                   "decisionNote" = CASE WHEN $5 THEN $6 ELSE "decisionNote" END
               WHERE id = $1 AND status = 'open'"#,
        )
        .bind(&self.report)
        .bind(decision.severity.as_str())
        .bind(&decision.resolved_by)
        .bind(decision.resolved_at)
        .bind(decision.note.is_some())
        .bind(decision.note.as_ref().and_then(Option::as_deref))
        .execute(&mut **tx)
        .await?;
        Ok(done.rows_affected() == 1)
    }

    /// The end of a transaction that got its claim.
    fn ended<T>(&self, gone: Option<T>) -> Outcome<T> {
        Outcome {
            decided: self.decide.is_some(),
            gone,
        }
    }

    /// The content was gone before: the case still gets its decision.
    async fn decide_alone(self: Arc<Self>, db: &Db) -> Result<TakenDown, DbError> {
        let decided = self.decide.is_some()
            && db
                .transaction(move |tx| Box::pin(async move { self.claim(tx).await }))
                .await?;
        Ok(TakenDown {
            decided,
            ..TakenDown::default()
        })
    }

    async fn remove(self: Arc<Self>, cx: &Cx) -> Result<TakenDown, DbError> {
        match self.kind {
            ContentKind::Review => self.remove_review(cx).await,
            ContentKind::HelpComment => self.remove_comment(cx).await,
            ContentKind::HelpPost => self.remove_post(cx).await,
        }
    }

    /// A review has no status: its row goes, and its text stays in the pointer row.
    async fn remove_review(self: Arc<Self>, cx: &Cx) -> Result<TakenDown, DbError> {
        let row: Option<ReviewFacts> = sqlx::query_as(
            r#"SELECT r."sellerId", r."authorProfileId", r."conversationId", s."ownerId"
               FROM "Review" r JOIN "Seller" s ON s.id = r."sellerId" WHERE r.id = $1"#,
        )
        .bind(&self.content)
        .fetch_optional(&cx.db)
        .await?;
        let Some(review) = row else {
            return self.decide_alone(&cx.db).await;
        };
        let (author, owner) = (review.author_profile_id, review.owner_id);
        let case = Arc::clone(&self);
        let end = cx
            .db
            .transaction(move |tx| Box::pin(async move { case.delete_review(tx, &review).await }))
            .await?;
        let mut done = TakenDown {
            decided: end.decided,
            ..TakenDown::default()
        };
        let Some(pages) = end.gone else {
            return Ok(done);
        };
        done.removed = true;
        cx.bridge.refresh(&cx.db, pages).await;
        if let Some(owner) = owner {
            // The nightly run computes it again, so a failure costs a day at most.
            match self.trust_again(cx, owner).await {
                Ok(held) => done.held = held,
                Err(error) => log_failure(
                    &error,
                    "reported-content.reviewTrust",
                    Some(self.report.as_str()),
                ),
            }
        }
        notice_author(cx, author, self.kind).await;
        Ok(done)
    }

    async fn trust_again(&self, cx: &Cx, owner: Uuid) -> Result<u64, Error> {
        let Some(new) = recompute_trust(&cx.db, owner, false).await? else {
            return Ok(0);
        };
        let opts = SyncOpts {
            persisted_score: Some(new.score),
            ..SyncOpts::default()
        };
        let synced = sync_enforcement(cx, owner, &new.breakdown, opts).await;
        Ok(synced.parked)
    }

    /// The pages to refresh are read here and not after the commit: once the review is gone a second try could not find its shop.
    async fn delete_review(
        &self,
        tx: &mut Tx<'_>,
        review: &ReviewFacts,
    ) -> Result<Outcome<Purge>, DbError> {
        if !self.claim(tx).await? {
            return Ok(Outcome {
                decided: false,
                gone: None,
            });
        }
        let gone = sqlx::query(r#"DELETE FROM "Review" WHERE id = $1"#).bind(&self.content);
        if gone.execute(&mut **tx).await?.rows_affected() == 0 {
            return Ok(self.ended(None));
        }
        // `starReviewsWhere`: a review from a chat does not count. A shop without reviews has the 5 of a new one.
        let (stars, reviews): (Option<f64>, i32) = sqlx::query_as(
            r#"SELECT avg(rating)::float8, count(*)::int4 FROM "Review" WHERE "sellerId" = $1 AND basis IS DISTINCT FROM 'chat'"#,
        )
        .bind(&review.seller_id)
        .fetch_one(&mut **tx)
        .await?;
        let rated =
            sqlx::query(r#"UPDATE "Seller" SET rating = $2, "reviewCount" = $3 WHERE id = $1"#)
                .bind(&review.seller_id)
                // The average reaches TypeScript with 15 digits, and that is what it stores.
                .bind(stars.map_or(5.0, float15))
                .bind(reviews);
        if rated.execute(&mut **tx).await?.rows_affected() == 0 {
            return Err(sqlx::Error::RowNotFound.into());
        }
        // The table wants a target, and a review without an account has none.
        if let Some(author) = review.author_profile_id {
            let deal = review.conversation_id.as_deref();
            let note = review_removal_note(&self.content, deal, &self.report, &self.admin);
            self.log_removal(tx, Some(author), "review", &note).await?;
        }
        // Ids only, of every edition: a page that is not there costs nothing.
        let listings: Vec<String> =
            sqlx::query_scalar(r#"SELECT id FROM "Listing" WHERE "sellerId" = $1 LIMIT $2"#)
                .bind(&review.seller_id)
                .bind(i64::try_from(PAGES_MAX + 1).unwrap_or(i64::MAX))
                .fetch_all(&mut **tx)
                .await?;
        Ok(self.ended(Some(listing_pages(&listings))))
    }

    /// A row of `ForumModerationAction`, the one log of the moderators.
    async fn log_removal(
        &self,
        tx: &mut Tx<'_>,
        author: Option<Uuid>,
        reason: &str,
        note: &str,
    ) -> Result<(), DbError> {
        let content = |kind| (self.kind == kind).then_some(self.content.as_str());
        sqlx::query(
            r#"INSERT INTO "ForumModerationAction" (id, "targetProfileId", "postId", "commentId", action, reason, note, "createdAt")
               VALUES ($1, $2, $3, $4, 'remove', $5, $6, $7)"#,
        )
        .bind(cuid())
        .bind(author)
        .bind(content(ContentKind::HelpPost))
        .bind(content(ContentKind::HelpComment))
        .bind(reason)
        .bind(note)
        .bind(DbTime::now())
        .execute(&mut **tx)
        .await?;
        Ok(())
    }

    fn help_note(&self) -> String {
        format!("report:{} by {}", self.report, self.admin)
    }

    async fn remove_comment(self: Arc<Self>, cx: &Cx) -> Result<TakenDown, DbError> {
        let row: Option<(String, Option<String>, Option<Uuid>)> = sqlx::query_as(
            r#"SELECT "postId", "parentId", "authorProfileId" FROM "ForumComment" WHERE id = $1"#,
        )
        .bind(&self.content)
        .fetch_optional(&cx.db)
        .await?;
        let Some((post, parent, author)) = row else {
            return self.decide_alone(&cx.db).await;
        };
        let case = Arc::clone(&self);
        let hide = cx.db.transaction(move |tx| {
            Box::pin(async move {
                case.hide_comment(tx, &post, parent.as_deref(), author)
                    .await
            })
        });
        let end: Outcome<()> = hide.await?;
        self.help_removed(cx, &end, author).await
    }

    async fn hide_comment(
        &self,
        tx: &mut Tx<'_>,
        post: &str,
        parent: Option<&str>,
        author: Option<Uuid>,
    ) -> Result<Outcome<()>, DbError> {
        if !self.claim(tx).await? {
            return Ok(Outcome {
                decided: false,
                gone: None,
            });
        }
        let hidden = sqlx::query(
            r#"UPDATE "ForumComment" SET status = 'removed', "updatedAt" = $2 WHERE id = $1 AND status = 'published'"#,
        )
        .bind(&self.content)
        .bind(DbTime::now());
        if hidden.execute(&mut **tx).await?.rows_affected() == 0 {
            return Ok(self.ended(None));
        }
        sqlx::query(
            r#"UPDATE "ForumPost" SET "commentCount" = "commentCount" - 1, "updatedAt" = $2 WHERE id = $1 AND "commentCount" > 0"#,
        )
        .bind(post)
        .bind(DbTime::now())
        .execute(&mut **tx)
        .await?;
        if let Some(parent) = parent.filter(|parent| !parent.is_empty()) {
            sqlx::query(
                r#"UPDATE "ForumComment" SET "replyCount" = "replyCount" - 1, "updatedAt" = $2 WHERE id = $1 AND "replyCount" > 0"#,
            )
            .bind(parent)
            .bind(DbTime::now())
            .execute(&mut **tx)
            .await?;
        }
        self.log_removal(tx, author, "report", &self.help_note())
            .await?;
        Ok(self.ended(Some(())))
    }

    async fn remove_post(self: Arc<Self>, cx: &Cx) -> Result<TakenDown, DbError> {
        let row = sqlx::query_scalar(r#"SELECT "authorProfileId" FROM "ForumPost" WHERE id = $1"#);
        let row: Option<Option<Uuid>> = row.bind(&self.content).fetch_optional(&cx.db).await?;
        let Some(author) = row else {
            return self.decide_alone(&cx.db).await;
        };
        let case = Arc::clone(&self);
        let hide = cx
            .db
            .transaction(move |tx| Box::pin(async move { case.hide_post(tx, author).await }));
        let end: Outcome<()> = hide.await?;
        self.help_removed(cx, &end, author).await
    }

    async fn hide_post(
        &self,
        tx: &mut Tx<'_>,
        author: Option<Uuid>,
    ) -> Result<Outcome<()>, DbError> {
        if !self.claim(tx).await? {
            return Ok(Outcome {
                decided: false,
                gone: None,
            });
        }
        let hidden = sqlx::query(
            r#"UPDATE "ForumPost" SET status = 'removed', "updatedAt" = $2 WHERE id = $1 AND status IN ('published', 'locked')"#,
        )
        .bind(&self.content)
        .bind(DbTime::now());
        if hidden.execute(&mut **tx).await?.rows_affected() == 0 {
            return Ok(self.ended(None));
        }
        self.log_removal(tx, author, "report", &self.help_note())
            .await?;
        Ok(self.ended(Some(())))
    }

    /// The pages of the help centre are never cached: only the author hears of it.
    async fn help_removed(
        &self,
        cx: &Cx,
        end: &Outcome<()>,
        author: Option<Uuid>,
    ) -> Result<TakenDown, DbError> {
        let removed = end.gone.is_some();
        if removed {
            notice_author(cx, author, self.kind).await;
        }
        Ok(TakenDown {
            removed,
            decided: end.decided,
            held: 0,
        })
    }

    /// The other open cases about the same content end with it, as upheld, and their reporters hear so. Each changes only while it is
    /// open: one that somebody else dismisses meanwhile stays dismissed, and its reporter is told nothing.
    async fn close_siblings(&self, cx: &Cx, keep_open: Vec<String>) -> Result<(), DbError> {
        let mut not = keep_open;
        not.push(self.report.clone());
        let token = content_token(self.kind, &self.content);
        for _ in 0..SIBLING_ROUNDS {
            let siblings: Vec<(String, Option<Uuid>)> = sqlx::query_as(SIBLINGS)
                .bind(&token)
                .bind(&not)
                .bind(i64::try_from(SIBLING_PAGE).unwrap_or(i64::MAX))
                .fetch_all(&cx.db)
                .await?;
            for (id, reporter) in &siblings {
                let closed = sqlx::query(
                    r#"UPDATE "Report" SET status = 'confirmed', "resolvedBy" = $2, "resolvedAt" = $3 WHERE id = $1 AND status = 'open'"#,
                )
                .bind(id)
                .bind(&self.admin)
                .bind(DbTime::now())
                .execute(cx.db.one_write())
                .await?;
                if let Some(reporter) = reporter.filter(|_| closed.rows_affected() > 0) {
                    dispute::notify(cx, reporter, id, Notice::DecidedUpheldReporter).await;
                }
            }
            if siblings.len() < SIBLING_PAGE {
                break;
            }
        }
        Ok(())
    }
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct ReviewFacts {
    seller_id: String,
    author_profile_id: Option<Uuid>,
    conversation_id: Option<String>,
    owner_id: Option<Uuid>,
}

/// Closed cases leave this list, so the next round asks for the same page.
const SIBLINGS: &str = concat!(
    r#"SELECT r.id, r."reporterProfileId" FROM "Report" r WHERE r.status = 'open' AND r.id <> ALL($2) AND "#,
    about!("$1"),
    r#" ORDER BY r."createdAt", r.id LIMIT $3"#
);

/// The listing pages show the shop's best reviews and are kept for 30 days.
fn listing_pages(ids: &[String]) -> Purge {
    let mut pages = Purge::default();
    if ids.len() > PAGES_MAX {
        pages.pattern(Pattern::Listings);
    } else {
        for id in ids {
            pages.listing(id);
        }
    }
    pages
}

/// `takeDownReportedContent`: the content of a case goes, with the decision if there is one, and the other cases about it end too. None
/// when the case is not about content.
///
/// With [`TakeDown::decide`] a case that is no longer open is left alone, and content that is already gone still gets its decision.
///
/// # Errors
/// The database's; then neither the decision nor the removal was saved. What comes after them never fails the call.
pub async fn take_down_reported_content(
    app: &Cx,
    report: &str,
    admin: &str,
    o: TakeDown<'_>,
) -> Result<Option<TakenDown>, DbError> {
    let Some((kind, content)) = pointer_of(&app.db, report).await? else {
        return Ok(None);
    };
    let case = Arc::new(Case {
        report: report.to_owned(),
        kind,
        content,
        admin: admin.to_owned(),
        decide: o.decide.map(|decision| OwnDecision {
            severity: decision.severity,
            resolved_by: decision.resolved_by.to_owned(),
            resolved_at: decision.resolved_at,
            note: decision.decision_note.map(|note| note.map(str::to_owned)),
        }),
    });
    let (cx, keep_open) = (app.clone(), o.keep_open.to_vec());
    let work = async move {
        let done = Arc::clone(&case).remove(&cx).await?;
        if case.decide.is_none() || done.decided {
            // They stay in the queue, and the next decision about the content tries again.
            if let Err(error) = case.close_siblings(&cx, keep_open).await {
                log_failure(
                    &error,
                    "reported-content.closeSiblings",
                    Some(case.report.as_str()),
                );
            }
        }
        Ok::<_, DbError>(Some(done))
    };
    app.db.run_to_end(work).await
}

#[cfg(test)]
#[path = "reported_content_tests.rs"]
mod tests;
