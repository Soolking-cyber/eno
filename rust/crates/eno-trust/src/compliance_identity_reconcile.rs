//! `src/lib/compliance/identity-reconcile.ts`; unit `shared:lib/compliance#1`, note `shared-lib_compliance-1.md`.
//!
//! The nightly look at everybody with an identity row: a document that lapsed at midnight changes a status without anybody doing anything.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use eno_base::compliance_account_state::VerificationStatus;
use eno_base::listing_removed::LISTING_REMOVED;
use eno_base::teachers_constants::IDENTITY_MARK_NOTICE_VERSION;
use eno_core::cx::{Cx, Error};
use eno_db::{Db, DbError, DbTime, Tx, TxOptions, sqlx};
use serde::{Serialize, Serializer};
use sqlx::PgExecutor;
use uuid::Uuid;

use crate::compliance_derive_verification::{VerificationRow, as_status, derive_verification};
use crate::compliance_identity_effects::{CardSync, IdentitySideEffects};
use crate::compliance_recompute_verification::recompute_verification;
use crate::teachers_identity_mark::{MarkInput, mark_state_for_card};
use crate::teachers_identity_mark_card::{clear_orphan_marks, mark_hidden, sync_mark_card_in};

/// The pass over the teachers' marks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MarksResult {
    pub checked: usize,
    pub changed: usize,
    pub purged: usize,
    pub failed: usize,
    /// Only in a dry run.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shown: Option<usize>,
    /// Only as the answer of [`reconcile_identity_marks`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dry_run: Option<bool>,
}

fn status_name<S: Serializer>(status: &VerificationStatus, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(status.as_str())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReconcilePreview {
    pub profile_id: Uuid,
    #[serde(serialize_with = "status_name")]
    pub derived: VerificationStatus,
    #[serde(serialize_with = "status_name")]
    pub cached: VerificationStatus,
    pub mismatch: bool,
    pub illegal: bool,
    pub teacher: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReconcileResult {
    pub checked: usize,
    pub recomputed: usize,
    pub changed: usize,
    pub failed: usize,
    pub illegal: usize,
    pub trust_moved: usize,
    pub purged: usize,
    pub marks: MarksResult,
    // The rest only in a dry run.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dry_run: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mismatched: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub teachers: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profiles: Option<Vec<ReconcilePreview>>,
}

/// Everybody one after another; one who fails does not stop the rest. `dry_run` writes nothing and says what would change.
pub async fn reconcile_identities(
    ctx: &Cx,
    fx: &dyn IdentitySideEffects,
    now: DbTime,
    dry_run: bool,
) -> Result<ReconcileResult, Error> {
    let ids: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT DISTINCT "profileId" FROM identity_verifications WHERE "profileId" IS NOT NULL ORDER BY 1"#,
    )
    .fetch_all(&ctx.db)
    .await
    .map_err(DbError::from)?;
    let mut out = ReconcileResult {
        checked: ids.len(),
        ..ReconcileResult::default()
    };
    if dry_run {
        let lines = preview(&ctx.db, &ids, now).await?;
        let count = |test: fn(&ReconcilePreview) -> bool| lines.iter().filter(|l| test(l)).count();
        out.illegal = count(|line| line.illegal);
        out.mismatched = Some(count(|line| line.mismatch));
        out.teachers = Some(count(|line| line.teacher));
        out.marks = mark_preview(&ctx.db, fx, now).await;
        out.failed = out.marks.failed;
        out.dry_run = Some(true);
        out.profiles = Some(lines);
        return Ok(out);
    }
    let mut handled = HashSet::new();
    for profile in ids {
        let done = match recompute_verification(ctx, fx, profile, now).await {
            Ok(done) => done,
            Err(error) => {
                out.failed += 1;
                tracing::error!(op = "identity.reconcile", %profile, %error, "identity reconcile");
                continue;
            }
        };
        let effects = done.effects.unwrap_or_default();
        out.recomputed += 1;
        out.changed += usize::from(done.changed);
        out.illegal += usize::from(done.illegal_transition.is_some());
        out.trust_moved += usize::from(effects.trust_moved);
        out.purged += usize::from(effects.purged);
        if done.effects.is_none() || effects.failed {
            out.failed += 1;
        } else {
            handled.insert(profile);
        }
    }
    out.marks = mark_pass(ctx, fx, &handled, now).await;
    out.failed += out.marks.failed;
    Ok(out)
}

/// The marks alone.
pub async fn reconcile_identity_marks(
    ctx: &Cx,
    fx: &dyn IdentitySideEffects,
    now: DbTime,
    dry_run: bool,
) -> MarksResult {
    if !dry_run {
        return mark_pass(ctx, fx, &HashSet::new(), now).await;
    }
    MarksResult {
        dry_run: Some(true),
        ..mark_preview(&ctx.db, fx, now).await
    }
}

/// A teacher whose card may be out of date.
#[derive(sqlx::FromRow)]
struct Marked {
    profile: Uuid,
    full_name: Option<String>,
    mark_on: bool,
    withdrawn_at: Option<DbTime>,
    holds_identity: bool,
    listing: Option<String>,
    status: Option<String>,
    notice: Option<String>,
}

impl Marked {
    fn input(&self) -> MarkInput {
        MarkInput {
            profile_id: self.profile,
            full_name: self.full_name.clone(),
            identity_mark_on: self.mark_on,
            identity_mark_withdrawn_at: self.withdrawn_at,
        }
    }

    fn hid_recently(&self, since: DbTime) -> bool {
        self.withdrawn_at
            .is_some_and(|at| at.millis() >= since.millis())
    }

    fn needs_a_refresh(&self, card: &CardSync, since: DbTime) -> bool {
        let shows = self.holds_identity && !card.hidden;
        card.changed || shows || self.hid_recently(since)
    }
}

/// A page that failed to refresh after a teacher hid the mark gets seven more nights.
fn recent_hide_since(now: DbTime) -> DbTime {
    DbTime::from_millis(now.millis() - 7 * 86_400_000).unwrap_or(now)
}

/// Through a function of the database (scripts/rust-login-timers-2.sql): the nightly job's login reads neither profiles nor identity checks.
async fn marked(ex: impl PgExecutor<'_>, now: DbTime) -> Result<Vec<Marked>, DbError> {
    let teachers = sqlx::query_as(
        "SELECT profile, full_name, mark_on, withdrawn_at, holds_identity, listing, status, notice FROM teachers_with_marks($1)",
    );
    Ok(teachers.bind(recent_hide_since(now)).fetch_all(ex).await?)
}

/// What a run now would count, with a word for every mark there is before and after it. Nothing of it stays.
#[derive(Debug, Serialize)]
pub struct MarksRehearsal {
    checked: usize,
    changed: usize,
    purged: usize,
    before: String,
    after: String,
}

/// [`reconcile_identity_marks`] in one transaction that is rolled back, without a page being refreshed.
///
/// # Errors
/// Any statement that fails, where the job itself would count it and go on.
pub async fn rehearse_identity_marks(db: &Db, now: DbTime) -> Result<MarksRehearsal, DbError> {
    let limit = TxOptions::limit(Duration::from_secs(60));
    db.rehearse(limit, move |tx| {
        Box::pin(async move {
            let before = marks_digest(tx).await?;
            let since = recent_hide_since(now);
            let (mut checked, mut changed, mut purged) = (0, 0, 0);
            for teacher in marked(&mut **tx, now).await? {
                checked += 1;
                let Some(card) = sync_mark_card_in(tx, teacher.profile, now).await? else {
                    continue;
                };
                let card = CardSync::from(card);
                changed += usize::from(card.changed);
                purged += usize::from(teacher.needs_a_refresh(&card, since));
            }
            let orphans = clear_orphan_marks(&mut **tx).await?.len();
            Ok(MarksRehearsal {
                checked,
                changed: changed + orphans,
                purged: purged + orphans,
                before,
                after: marks_digest(tx).await?,
            })
        })
    })
    .await
}

async fn marks_digest(tx: &mut Tx<'_>) -> Result<String, DbError> {
    let digest = sqlx::query_scalar("SELECT marks_digest()");
    Ok(digest.fetch_one(&mut **tx).await?)
}

fn log_mark(profile: Option<Uuid>, error: &dyn std::fmt::Display) {
    let profile = profile.map(|id| id.to_string());
    tracing::error!(op = "identity.reconcile.mark", profile, %error, "identity reconcile");
}

/// `handled`: the teachers the recompute has just looked after.
async fn mark_pass(
    ctx: &Cx,
    fx: &dyn IdentitySideEffects,
    handled: &HashSet<Uuid>,
    now: DbTime,
) -> MarksResult {
    let mut marks = MarksResult::default();
    let teachers = match marked(&ctx.db, now).await {
        Ok(teachers) => teachers,
        Err(error) => {
            log_mark(None, &error);
            marks.failed = 1;
            return marks;
        }
    };
    let since = recent_hide_since(now);
    for teacher in teachers.iter().filter(|t| !handled.contains(&t.profile)) {
        marks.checked += 1;
        let card = match fx.sync_card(teacher.profile, now).await {
            Ok(Some(card)) => card,
            Ok(None) => continue,
            Err(error) => {
                marks.failed += 1;
                log_mark(Some(teacher.profile), &error);
                continue;
            }
        };
        marks.changed += usize::from(card.changed);
        if teacher.needs_a_refresh(&card, since) {
            match fx.purge(ctx, Some(&card.listing_id), &card.districts).await {
                Ok(()) => marks.purged += 1,
                Err(error) => {
                    marks.failed += 1;
                    log_mark(Some(teacher.profile), &error);
                }
            }
        }
    }
    let orphans = fx.clear_orphans().await.unwrap_or_else(|error| {
        marks.failed += 1;
        log_mark(None, &error);
        Vec::new()
    });
    for listing in &orphans {
        marks.changed += 1;
        match fx.purge(ctx, Some(listing), &[]).await {
            Ok(()) => marks.purged += 1,
            Err(error) => {
                marks.failed += 1;
                log_mark(None, &error);
            }
        }
    }
    marks
}

async fn mark_preview(db: &Db, fx: &dyn IdentitySideEffects, now: DbTime) -> MarksResult {
    let mut marks = MarksResult {
        shown: Some(0),
        ..MarksResult::default()
    };
    let teachers = match marked(db, now).await {
        Ok(teachers) => teachers,
        Err(error) => {
            log_mark(None, &error);
            marks.failed = 1;
            return marks;
        }
    };
    let since = recent_hide_since(now);
    let mut shown = 0;
    for teacher in &teachers {
        marks.checked += 1;
        let input = teacher.input();
        let state = match mark_state_for_card(db, &input, now).await {
            Ok(state) => state,
            Err(error) => {
                marks.failed += 1;
                log_mark(Some(teacher.profile), &error);
                continue;
            }
        };
        if teacher.listing.is_none() {
            continue;
        }
        shown += usize::from(state.shown);
        let removed = teacher.status.as_deref() == Some(LISTING_REMOVED);
        let target = (state.shown && !removed).then_some(IDENTITY_MARK_NOTICE_VERSION);
        let changed = teacher.notice.as_deref() != target;
        marks.changed += usize::from(changed);
        let shows = teacher.holds_identity && !mark_hidden(&input);
        marks.purged += usize::from(changed || shows || teacher.hid_recently(since));
    }
    marks.shown = Some(shown);
    match fx.count_orphans().await {
        Ok(orphans) => {
            let orphans = usize::try_from(orphans).unwrap_or(usize::MAX);
            marks.changed += orphans;
            marks.purged += orphans;
        }
        Err(error) => {
            marks.failed += 1;
            log_mark(None, &error);
        }
    }
    marks
}

type RowCells = (
    Uuid,
    String,
    String,
    String,
    String,
    Option<DbTime>,
    Option<DbTime>,
    Option<String>,
);

async fn preview(db: &Db, ids: &[Uuid], now: DbTime) -> Result<Vec<ReconcilePreview>, DbError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows = sqlx::query_as::<_, RowCells>(
        r#"SELECT "profileId", id, tier, method, status, "decidedAt", "documentExpiresAt", "assuranceLevel" FROM identity_verifications
            WHERE "profileId" = ANY($1) ORDER BY id"#,
    )
    .bind(ids)
    .fetch_all(db);
    let cached = sqlx::query_as::<_, (Uuid, String)>(
        r#"SELECT id, "verificationStatus" FROM "Profile" WHERE id = ANY($1)"#,
    )
    .bind(ids)
    .fetch_all(db);
    let teachers = sqlx::query_scalar::<_, Uuid>(
        r#"SELECT "profileId" FROM "TeacherProfile" WHERE "profileId" = ANY($1)"#,
    )
    .bind(ids)
    .fetch_all(db);
    let (rows, cached, teachers) = tokio::try_join!(rows, cached, teachers)?;
    let mut of_profile: HashMap<Uuid, Vec<VerificationRow>> = HashMap::new();
    for cells in rows {
        let (profile, id, tier, method, status, decided_at, document_expires_at, assurance_level) =
            cells;
        of_profile
            .entry(profile)
            .or_default()
            .push(VerificationRow {
                id,
                tier,
                method,
                status,
                decided_at,
                document_expires_at,
                assurance_level,
            });
    }
    let cached: HashMap<Uuid, String> = cached.into_iter().collect();
    let teachers: HashSet<Uuid> = teachers.into_iter().collect();
    let line = |profile_id: &Uuid| {
        let rows = of_profile.get(profile_id).map(Vec::as_slice);
        let (derived, _) = derive_verification(rows.unwrap_or_default(), now);
        let cached = cached.get(profile_id).and_then(|status| as_status(status));
        let cached = cached.unwrap_or(VerificationStatus::Unverified);
        let mismatch = derived != cached;
        ReconcilePreview {
            profile_id: *profile_id,
            derived,
            cached,
            mismatch,
            illegal: mismatch && !cached.can_transition(derived),
            teacher: teachers.contains(profile_id),
        }
    };
    Ok(ids.iter().map(line).collect())
}

#[cfg(test)]
#[path = "compliance_identity_tests.rs"]
mod tests;
