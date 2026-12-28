//! `src/lib/teachers/match-emails.ts`; unit `shared:lib/teachers#3`, note `shared-lib_teachers-3.md`.
//!
//! Which matches go out in the job-match emails: at most one email in three days to a teacher, at most five jobs in it, the best first,
//! and never visa wording. The plan the owner approves (`scripts/teachers-match.ts`, which stays TypeScript) applies the same rule.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::cmp::Reverse;
use std::collections::HashSet;
use std::fmt;

use eno_base::fold::fold;
use eno_base::review_seat_accounts::not_a_review_seats_listing_filter;
use eno_core::job_listing::has_visa_word;
use eno_db::sqlx::{self, Postgres, QueryBuilder};
use eno_db::{Db, DbError, DbTime};
use indexmap::IndexMap;
use js_compat::order::compare_utf16;
use js_compat::text::trim;
use js_compat::value::to_text;
use serde::Serialize;
use serde_json::Value;

use crate::emails_teacher_matches::TeacherMatchJob;
use crate::match_io::JUDGE_PROMPT_VERSION;
use crate::profile::AI_NOTICE_VERSION;

/// `MATCH_EMAIL_RULES.version`, in the plan and in the answer of the send, so that a send under another rule shows.
pub const MATCH_EMAIL_RULES_VERSION: &str = "teacher-match-emails/v2";
/// Teachers in one run.
pub const MAX_TEACHERS: usize = 300;
/// Jobs in one email.
pub const JOBS_PER_EMAIL: usize = 5;
const DAY_MS: i64 = 86_400_000;
/// No second email to a teacher before this.
pub const COOLDOWN_MS: i64 = 3 * DAY_MS;
/// An older match is never mailed.
pub const FRESH_MS: i64 = 14 * DAY_MS;
/// Rows read in one run; reaching it is reported, never silent.
pub const MAX_ROWS: usize = 5000;

/// The visa words, and what a visa-sponsorship job hides behind: work permit, giấy phép lao động, thẻ tạm trú.
#[must_use]
pub fn is_visa_worded(text: &str) -> bool {
    if text.is_empty() {
        return false;
    }
    if has_visa_word(text) {
        return true;
    }
    let mut letters = fold(text);
    letters.retain(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    ["workpermit", "giaypheplaodong", "thetamtru"]
        .iter()
        .any(|word| letters.contains(word))
}

/// A waiting match with its job. Without `match_email_opt_in_at` it is never mailed.
#[derive(Clone, Debug, PartialEq, sqlx::FromRow)]
pub struct PendingMatchRow {
    pub id: String,
    pub score: i32,
    pub reasons: Value,
    pub created_at: DbTime,
    pub teacher_profile_id: Option<String>,
    /// The consent the teacher gave last.
    pub match_email_opt_in_at: Option<DbTime>,
    pub listing_id: String,
    pub title: String,
    pub city: Option<String>,
    pub affiliate_url: Option<String>,
    /// JSON as text.
    pub attributes: Option<String>,
}

fn before(now: DbTime, ms: i64) -> DbTime {
    DbTime::from_millis(now.millis() - ms).unwrap_or(now)
}

/// The teachers emailed within the cooldown. An unclear send keeps its claim, so it counts.
pub async fn load_cooling(db: &Db, now: DbTime) -> Result<HashSet<String>, DbError> {
    let ids: Vec<String> = sqlx::query_scalar(
        r#"SELECT DISTINCT "teacherProfileId" FROM public."TeacherJobMatch"
            WHERE "emailedAt" > $1 AND "teacherProfileId" IS NOT NULL"#,
    )
    .bind(before(now, COOLDOWN_MS))
    .fetch_all(db)
    .await?;
    Ok(ids.into_iter().collect())
}

/// `MAILABLE_TEACHER_WHERE`, for a `"TeacherProfile" t`: the switch is on under the notice in force, the profile and its listing are live.
pub fn push_mailable_teacher(q: &mut QueryBuilder<Postgres>) {
    q.push(r#"t."matchEmailOptIn" AND t.status = 'live' AND t."matchEmailNoticeVersion" = "#)
        .push_bind(AI_NOTICE_VERSION)
        .push(
            r#" AND EXISTS (SELECT 1 FROM public."Listing" tl
                 WHERE tl.id = t."listingId" AND tl.status = 'active' AND tl.verified)"#,
        );
}

/// `mailableMatchWhere`: the matches the rule may mail as of `now`, the start of the run, for a `"TeacherJobMatch" m`. It names no other
/// table outside its own subqueries, so it stands in a SELECT and in an UPDATE.
///
/// ⛔ The send claims its rows with the same condition and `consent_grant`, the consent the plan saw: a job or a profile pulled in between,
/// or a consent withdrawn and given again, is not mailed. That a match is no older than the consent is [`plan_match_emails`]'s to check.
pub fn push_mailable_where(
    q: &mut QueryBuilder<Postgres>,
    now: DbTime,
    consent_grant: Option<DbTime>,
) {
    q.push(r#"m.decision = 'match' AND m."emailedAt" IS NULL AND m."createdAt" > "#)
        .push_bind(before(now, FRESH_MS))
        .push(r#" AND m."modelVersions" #> '{prompt}' = to_jsonb("#)
        .push_bind(JUDGE_PROMPT_VERSION)
        .push(r#"::text) AND EXISTS (SELECT 1 FROM public."TeacherProfile" t WHERE t.id = m."teacherProfileId" AND "#);
    push_mailable_teacher(q);
    if let Some(grant) = consent_grant {
        q.push(r#" AND t."matchEmailOptInAt" = "#).push_bind(grant);
    }
    // TEACHING_JOB_WHERE of match-io.ts, and no job of a review seat. The alias is a good one; if it were not, nothing would be mailed.
    let no_seat = not_a_review_seats_listing_filter("l.").unwrap_or_else(|_| "FALSE".to_owned());
    q.push(
        r#") AND EXISTS (SELECT 1 FROM public."Listing" l JOIN public."Category" c ON c.id = l."categoryId"
             WHERE l.id = m."listingId" AND l.status = 'active' AND l.verified AND l."listingType" = 'job'
               AND l."subcategorySlug" = 'teaching' AND c.slug = 'jobs' AND "#,
    )
    .push(no_seat)
    .push(")");
}

/// Every match the rule may mail, the best first. ⛔ The teachers in their cooldown are left out here, before the limit: their rows would
/// otherwise fill the read and starve the others.
pub async fn load_pending_match_rows(
    db: &Db,
    now: DbTime,
    cooling: &HashSet<String>,
) -> Result<Vec<PendingMatchRow>, DbError> {
    let mut q = QueryBuilder::new(
        r#"SELECT m.id, m.score, m.reasons, m."createdAt" AS created_at, m."teacherProfileId" AS teacher_profile_id,
                  p."matchEmailOptInAt" AS match_email_opt_in_at, j.id AS listing_id, j.title, j.city,
                  j."affiliateUrl" AS affiliate_url, j.attributes
             FROM public."TeacherJobMatch" m
             JOIN public."TeacherProfile" p ON p.id = m."teacherProfileId"
             JOIN public."Listing" j ON j.id = m."listingId"
            WHERE "#,
    );
    push_mailable_where(&mut q, now, None);
    q.push(r#" AND m."teacherProfileId" <> ALL("#)
        .push_bind(cooling.iter().cloned().collect::<Vec<_>>())
        .push(r#") ORDER BY m.score DESC, m."createdAt" ASC, m.id ASC LIMIT "#)
        .push_bind(i64::try_from(MAX_ROWS).unwrap_or(i64::MAX));
    Ok(q.build_query_as().fetch_all(db).await?)
}

/// One email.
#[derive(Clone, Debug, PartialEq)]
pub struct TeacherMatches {
    pub teacher_profile_id: String,
    /// 1 to [`JOBS_PER_EMAIL`], the best first.
    pub matches: Vec<PendingMatchRow>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchEmailCounts {
    pub teachers: usize,
    pub jobs: usize,
    /// Teachers in their cooldown.
    pub cooling: usize,
    /// Matches dropped for visa wording.
    pub visa_dropped: usize,
    /// Matches judged before the teacher's consent, or without one.
    pub before_consent: usize,
    /// Teachers left for a later run.
    pub over_cap: usize,
    /// [`MAX_ROWS`] was reached.
    pub truncated: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MatchEmailPlan {
    /// In the order of sending.
    pub teachers: Vec<TeacherMatches>,
    pub counts: MatchEmailCounts,
}

/// The rule over rows that [`load_pending_match_rows`] read.
#[must_use]
pub fn plan_match_emails(
    mut rows: Vec<PendingMatchRow>,
    cooling: &HashSet<String>,
) -> MatchEmailPlan {
    let truncated = rows.len() >= MAX_ROWS;
    rows.sort_by(|a, b| {
        let key = |m: &PendingMatchRow| (Reverse(m.score), m.created_at.millis());
        key(a)
            .cmp(&key(b))
            .then_with(|| compare_utf16(&a.id, &b.id))
    });
    let mut by_teacher: IndexMap<String, Vec<PendingMatchRow>> = IndexMap::new();
    let (mut visa_dropped, mut before_consent) = (0, 0);
    for m in rows {
        let Some(teacher) = m.teacher_profile_id.clone().filter(|t| !t.is_empty()) else {
            continue;
        };
        if cooling.contains(&teacher) {
            continue;
        }
        let consent = m.match_email_opt_in_at.map(DbTime::millis);
        if consent.is_none_or(|consent| m.created_at.millis() < consent) {
            before_consent += 1;
            continue;
        }
        // ⛔ Before the limit of an email, or these would crowd out the clean ones for ever.
        let attributes = m.attributes.as_deref().unwrap_or_default();
        if is_visa_worded(&format!("{} {attributes}", m.title)) {
            visa_dropped += 1;
            continue;
        }
        let matches = by_teacher.entry(teacher).or_default();
        if matches.len() < JOBS_PER_EMAIL {
            matches.push(m);
        }
    }
    let over_cap = by_teacher.len().saturating_sub(MAX_TEACHERS);
    by_teacher.truncate(MAX_TEACHERS);
    let teachers: Vec<TeacherMatches> = by_teacher
        .into_iter()
        .map(|(teacher_profile_id, matches)| TeacherMatches {
            teacher_profile_id,
            matches,
        })
        .collect();
    let counts = MatchEmailCounts {
        teachers: teachers.len(),
        jobs: teachers.iter().map(|t| t.matches.len()).sum(),
        cooling: cooling.len(),
        visa_dropped,
        before_consent,
        over_cap,
        truncated,
    };
    MatchEmailPlan { teachers, counts }
}

/// The attributes of the job are the text `null`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NullAttributes;

impl fmt::Display for NullAttributes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the attributes of the job are null")
    }
}

impl std::error::Error for NullAttributes {}

/// One job as the email shows it. ⛔ The reasons and the pay are screened here too, never trusted from the judge.
pub fn match_email_job(
    m: &PendingMatchRow,
    origin: &str,
) -> Result<TeacherMatchJob, NullAttributes> {
    let attributes = m.attributes.as_deref().unwrap_or("{}");
    let attributes = js_compat::json::parse(attributes).ok();
    if attributes == Some(Value::Null) {
        return Err(NullAttributes);
    }
    let pay = attributes
        .as_ref()
        .and_then(|a| a.get("salaryText")?.as_str());
    let reasons = m.reasons.as_array().map_or(&[][..], Vec::as_slice);
    Ok(TeacherMatchJob {
        title: m.title.clone(),
        city: m.city.clone(),
        pay: pay.filter(|pay| !is_visa_worded(pay)).map(str::to_owned),
        url: format!("{origin}/listings/{}", m.listing_id),
        reasons: reasons
            .iter()
            .map(|r| to_text(Some(r)))
            .filter(|r| !trim(r).is_empty() && !is_visa_worded(r))
            .take(2)
            .collect(),
        apply_at_source: m.affiliate_url.as_ref().is_some_and(|url| !url.is_empty()),
    })
}

/// What a run did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunCounts {
    pub teachers: usize,
    pub sent: usize,
    pub failed: usize,
    pub unknown: usize,
    pub skipped: usize,
    /// Why it ended early.
    pub stopped: Option<String>,
    /// Teachers not reached.
    pub left: usize,
}

/// The answer of the cron route. ⛔ Always under 200 bytes, because `eno-cron.sh` prints no more and the sender reads that line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MatchEmailBody {
    pub ok: bool,
    pub rules: &'static str,
    pub teachers: usize,
    pub sent: usize,
    pub failed: usize,
    pub unknown: usize,
    pub skipped: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stopped: Option<String>,
    /// There with `stopped`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left: Option<usize>,
}

#[must_use]
pub fn match_email_result(o: RunCounts) -> MatchEmailBody {
    let stopped = o.stopped.filter(|why| !why.is_empty()).map(|why| {
        let plain = |c: &char| c.is_ascii_alphanumeric() || *c == '_';
        let why: String = why.chars().filter(plain).take(32).collect();
        if why.is_empty() {
            "stopped".to_owned()
        } else {
            why
        }
    });
    MatchEmailBody {
        ok: o.failed == 0 && o.unknown == 0 && stopped.is_none(),
        rules: MATCH_EMAIL_RULES_VERSION,
        teachers: o.teachers,
        sent: o.sent,
        failed: o.failed,
        unknown: o.unknown,
        skipped: o.skipped,
        left: stopped.is_some().then_some(o.left),
        stopped,
    }
}

#[cfg(test)]
#[path = "match_emails_tests.rs"]
mod tests;
