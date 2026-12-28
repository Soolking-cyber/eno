//! `src/lib/classroom/feedback.ts`; unit `shared:lib/classroom#2`, note `shared-lib_classroom-2.md`.
//!
//! Builds the report of one ended session: the words to practise from the speech scores, the model's report, the seat's "Working on" list
//! and the draft of the next plan, written in one transaction. A teacher's plan is never touched. A failure counts as an attempt; after
//! [`MAX_ATTEMPTS`] the session is marked failed and the admin page lists it.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{BTreeMap, HashSet};
use std::time::Duration;

use eno_ai::claude_first::{Ai, AiEnv};
use eno_ai::gemini::GeminiClients;
use eno_core::cx::Cx;
use eno_db::{Db, DbError, DbTime, LockKey, Tx, cuid};
use futures_util::future::BoxFuture;
use indexmap::IndexMap;
use js_compat::{number, text};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::costs::{CostInput, estimate_cost_micro_usd};
use crate::feedback_ai::{
    DraftError, Exchange, FeedbackDraft, FeedbackInput, FlaggedWord, draft_feedback,
};
use crate::focus::{merge_focus, parse_focus_items, working_on_lines};
use crate::limits::AgeBand;
use crate::plans::{PlanFocus, parse_focus};
use crate::quiet_error::quiet_error;
use crate::safety::alert_safety_team;

/// The report waits this long after the end for a turn still being answered and for the last pronunciation score. Longer than the 120 s
/// after which the sweep marks a lost turn failed: a slow turn is in the report, a lost one is left out.
pub const SETTLE_MS: i64 = 150_000;
pub const MAX_ATTEMPTS: i32 = 3;
/// A word scored below this is one to practise.
pub const PRACTISE_BELOW: f64 = 80.0;
/// Below this a sound of a word counts as weak.
const WEAK_SOUND: f64 = 60.0;
/// One builder at a time; a builder that died frees the session after this.
const LOCK_TTL: Duration = Duration::from_secs(180);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildOutcome {
    Ready,
    Waiting,
    Pending,
    Failed,
    Skipped,
}

/// What the build needs from outside the database.
trait Outside: Clone + Send + Sync + 'static {
    fn ai(&self) -> Option<Ai>;
    /// Tells a person that a session was flagged. Never fails.
    fn alert<'a>(&'a self, session_id: &'a str) -> BoxFuture<'a, ()>;
}

impl Outside for Cx {
    fn ai(&self) -> Option<Ai> {
        GeminiClients::new(AiEnv::new(self.config.clone()))
            .get_gemini_vertex()
            .cloned()
    }

    fn alert<'a>(&'a self, session_id: &'a str) -> BoxFuture<'a, ()> {
        Box::pin(alert_safety_team(self, session_id))
    }
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct SessionRow {
    status: String,
    feedback_status: String,
    feedback_attempts: i32,
    started_at: DbTime,
    ended_at: Option<DbTime>,
    plan_id: Option<String>,
    plan_snapshot: Value,
    mode: String,
    used_seconds: i32,
    learner_speech_ms: i32,
    avatar_chars: i32,
    /// `None` for a teacher's test.
    enrollment_id: Option<String>,
    focus_items: Option<Value>,
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct TurnRow {
    seq: i32,
    status: String,
    learner_text: Option<String>,
    reply_text: String,
    support_text: Option<String>,
    expect_text: Option<String>,
    heard_as: Value,
    pron: Option<Value>,
    assess_status: String,
    flag: Option<String>,
    ai_calls: i32,
    learner_ms: i32,
}

/// `ClassroomTurn.pron` of a scored turn, as far as the report reads it.
#[derive(Clone, Debug, Default, Deserialize)]
struct Pron {
    #[serde(default)]
    accuracy: Value,
    #[serde(default)]
    fluency: Value,
    #[serde(default)]
    words: Option<Vec<PronWord>>,
}

#[derive(Clone, Debug, Deserialize)]
struct PronWord {
    word: String,
    score: f64,
    #[serde(default)]
    phonemes: Option<Vec<Phoneme>>,
}

#[derive(Clone, Debug, Deserialize)]
struct Phoneme {
    p: String,
    score: f64,
}

/// `None` where nothing was scored. A stored score of another shape is an error of the read, as TypeScript throws on it.
fn pron_of(assess_status: &str, pron: Option<&Value>) -> Result<Option<Pron>, DbError> {
    match pron {
        Some(pron) if assess_status == "done" && pron.is_object() => Pron::deserialize(pron)
            .map(Some)
            .map_err(|error| sqlx::Error::Decode(error.into()).into()),
        _ => Ok(None),
    }
}

#[derive(Clone, Debug, PartialEq)]
struct WordScore {
    word: String,
    score: f64,
    reliable: bool,
    count: u32,
    phonemes: Option<String>,
}

/// The words to practise, worst first, at most ten. A word of a repeat-after-me turn is `reliable`: its sentence was known. A score keeps
/// its own label and sounds: a reliable one replaces the others, and within one kind the lowest wins.
fn words_to_practise(turns: &[(i32, Pron)], was_drill: impl Fn(i32) -> bool) -> Vec<WordScore> {
    let mut by: IndexMap<String, WordScore> = IndexMap::new();
    for (seq, pron) in turns {
        let reliable = was_drill(*seq);
        for w in pron.words.iter().flatten() {
            let mut word = text::to_lower_case(&w.word);
            word.retain(|c| c.is_ascii_lowercase() || c == '\'');
            if word.is_empty() || w.score >= PRACTISE_BELOW {
                continue;
            }
            let weak = w.phonemes.iter().flatten();
            let weak: Vec<&str> = weak
                .filter(|p| p.score < WEAK_SOUND)
                .map(|p| p.p.as_str())
                .collect();
            let now = WordScore {
                word: word.clone(),
                score: w.score,
                reliable,
                count: 1,
                phonemes: Some(weak.join(" ")).filter(|sounds| !sounds.is_empty()),
            };
            match by.get_mut(&word) {
                None => {
                    by.insert(word, now);
                }
                Some(before) => {
                    let count = before.count + 1;
                    let better = (reliable && !before.reliable)
                        || (reliable == before.reliable && w.score < before.score);
                    if better {
                        *before = now;
                    }
                    before.count = count;
                }
            }
        }
    }
    let mut words: Vec<WordScore> = by.into_values().collect();
    words.sort_by(|a, b| {
        b.reliable
            .cmp(&a.reliable)
            .then(a.score.total_cmp(&b.score))
    });
    words.truncate(10);
    words
}

/// The mean pronunciation and fluency over the scored turns: the speech scorer's, never the model's.
fn session_scores(turns: &[(i32, Pron)]) -> (Option<f64>, Option<f64>) {
    let mean = |of: fn(&Pron) -> &Value| {
        let scores: Vec<f64> = turns.iter().filter_map(|(_, p)| of(p).as_f64()).collect();
        let sum: f64 = scores.iter().sum();
        (!scores.is_empty()).then(|| number::round(sum / scores.len() as f64))
    };
    (mean(|p| &p.accuracy), mean(|p| &p.fluency))
}

/// A number as JavaScript writes it into JSON: `45`, not `45.0`.
fn js_number(n: f64) -> Value {
    if n.fract() == 0.0 && n.abs() < 9e15 {
        Value::from(n as i64)
    } else {
        Value::from(n)
    }
}

/// Builds the report of one ended session. The end of a session and the sweep may both come here: the second builder skips.
///
/// # Errors
/// The database's, before the report was tried: no attempt is counted then.
pub async fn build_feedback(
    ctx: &Cx,
    session_id: &str,
    now: DbTime,
) -> Result<BuildOutcome, DbError> {
    build(&ctx.db, ctx, session_id, now).await
}

/// The sweep's pass: ended sessions whose report is still pending, past the settle time, the oldest first. How many are ready now.
///
/// # Errors
/// When the list cannot be read. An error of one session never stops the others.
pub async fn build_pending_feedback(ctx: &Cx, limit: i64, now: DbTime) -> Result<u32, DbError> {
    build_pending(&ctx.db, ctx, limit, now).await
}

async fn build_pending(
    db: &Db,
    outside: &impl Outside,
    limit: i64,
    now: DbTime,
) -> Result<u32, DbError> {
    let due: Vec<String> = sqlx::query_scalar(
        r#"SELECT id FROM "ClassroomSession"
           WHERE status = 'ended' AND "feedbackStatus" = 'pending' AND "endedAt" < $1
           ORDER BY "endedAt", id LIMIT $2"#,
    )
    .bind(DbTime::from_millis(now.millis() - SETTLE_MS))
    .bind(limit)
    .fetch_all(db)
    .await?;
    let mut ready = 0;
    for id in due {
        if db.is_stopping() {
            break;
        }
        match build(db, outside, &id, now).await {
            Ok(BuildOutcome::Ready) => ready += 1,
            Ok(_) => {}
            Err(error) => {
                tracing::error!(op = "classroom.feedback.sweep", sessionId = %id, "{}", quiet(&error));
            }
        }
    }
    Ok(ready)
}

/// The write carried a learner's words: only the kind of the error is logged.
fn quiet(error: &DbError) -> String {
    quiet_error("DbError", error.sqlstate().as_deref())
}

/// In a task of its own: a visitor who leaves cannot stop it between the report and the lock.
async fn build(
    db: &Db,
    outside: &impl Outside,
    session_id: &str,
    now: DbTime,
) -> Result<BuildOutcome, DbError> {
    let (own, outside, id) = (db.clone(), outside.clone(), session_id.to_owned());
    db.run_to_end(async move {
        let key = format!("classroom-feedback:{id}");
        let token = cuid();
        if !own.kv().set_if_absent(&key, &token, Some(LOCK_TTL)).await? {
            return Ok(BuildOutcome::Skipped);
        }
        let outcome = build_locked(&own, &outside, &id, now).await;
        // Only while it still holds this builder's token, in one statement: never a successor's lock.
        let unlocked = sqlx::query("DELETE FROM public.kv_store WHERE key = $1 AND value = $2")
            .bind(&key)
            .bind(Value::from(token))
            .execute(own.one_write())
            .await;
        if let Err(error) = unlocked {
            let error = DbError::from(error);
            tracing::error!(%error, op = "classroom.feedback.unlock");
        }
        outcome
    })
    .await
}

async fn read_session(
    db: &Db,
    session_id: &str,
) -> Result<Option<(SessionRow, Vec<TurnRow>)>, DbError> {
    let session: Option<SessionRow> = sqlx::query_as(
        r#"SELECT s.status, s."feedbackStatus", s."feedbackAttempts", s."startedAt", s."endedAt", s."planId", s."planSnapshot",
                  s.mode, s."usedSeconds", s."learnerSpeechMs", s."avatarChars", e.id AS "enrollmentId", e."focusItems"
           FROM "ClassroomSession" s
           LEFT JOIN "ClassroomEnrollment" e ON e.id = s."enrollmentId"
           WHERE s.id = $1"#,
    )
    .bind(session_id)
    .fetch_optional(db)
    .await?;
    let Some(session) = session else {
        return Ok(None);
    };
    let turns = sqlx::query_as(
        r#"SELECT seq, status, "learnerText", "replyText", "supportText", "expectText", "heardAs", pron, "assessStatus", flag,
                  "aiCalls", "learnerMs"
           FROM "ClassroomTurn"
           WHERE "sessionId" = $1 AND status IN ('ok', 'processing', 'failed')
           ORDER BY seq, id"#,
    )
    .bind(session_id)
    .fetch_all(db)
    .await?;
    Ok(Some((session, turns)))
}

/// What both ways to write a report need of the session.
#[derive(Clone)]
struct Target {
    session_id: String,
    /// The seat; `None` for a teacher's test.
    seat: Option<String>,
    plan_id: Option<String>,
    started_at: DbTime,
    attempts: i32,
    safety_flag: Option<&'static str>,
    now: DbTime,
}

impl Target {
    /// The attempt is counted, and the last one is final: what fails every time must not be paid for on every sweep.
    async fn count_attempt(&self, db: &Db) -> BuildOutcome {
        let attempts = self.attempts + 1;
        let (status, outcome) = if attempts >= MAX_ATTEMPTS {
            ("failed", BuildOutcome::Failed)
        } else {
            ("pending", BuildOutcome::Pending)
        };
        let counted = sqlx::query(
            r#"UPDATE "ClassroomSession" SET "feedbackAttempts" = $2, "feedbackStatus" = $3, "updatedAt" = $4 WHERE id = $1"#,
        )
        .bind(&self.session_id)
        .bind(attempts)
        .bind(status)
        .bind(self.now)
        .execute(db.one_write())
        .await
        .and_then(one_row);
        if let Err(error) = counted {
            let error = DbError::from(error);
            tracing::error!(%error, op = "classroom.feedback.attempt");
        }
        outcome
    }

    /// The last step on every way out: a report that is ready, cannot be built or cannot be saved tells a person of the flag.
    async fn alert(&self, outside: &impl Outside) {
        if self.safety_flag.is_some() {
            outside.alert(&self.session_id).await;
        }
    }

    async fn written(
        &self,
        db: &Db,
        outside: &impl Outside,
        op: &'static str,
        written: Result<(), DbError>,
    ) -> BuildOutcome {
        let outcome = match written {
            Ok(()) => BuildOutcome::Ready,
            Err(error) => {
                tracing::error!(op, "{}", quiet(&error));
                self.count_attempt(db).await
            }
        };
        self.alert(outside).await;
        outcome
    }

    /// Everything that moves the learner on happens under the seat's plan lock, which a teacher's save and a session start take too.
    async fn lock_plans(&self, tx: &mut Tx<'_>, seat: &str) -> Result<(), DbError> {
        tx.lock(&LockKey::extended(format!("eno-classroom-plan:{seat}")))
            .await
    }

    async fn mark_ready(&self, tx: &mut Tx<'_>, cost: i64) -> Result<(), DbError> {
        sqlx::query(
            r#"UPDATE "ClassroomSession" SET "feedbackStatus" = 'ready', "costMicroUsd" = $2, "updatedAt" = $3 WHERE id = $1"#,
        )
        .bind(&self.session_id)
        .bind(cost)
        .bind(self.now)
        .execute(&mut **tx)
        .await
        .and_then(one_row)?;
        Ok(())
    }
}

/// Prisma's `update` fails when the row is gone, and with it the transaction.
fn one_row(done: sqlx::postgres::PgQueryResult) -> Result<(), sqlx::Error> {
    if done.rows_affected() == 0 {
        return Err(sqlx::Error::RowNotFound);
    }
    Ok(())
}

async fn build_locked(
    db: &Db,
    outside: &impl Outside,
    session_id: &str,
    now: DbTime,
) -> Result<BuildOutcome, DbError> {
    let Some((s, every)) = read_session(db, session_id).await? else {
        return Ok(BuildOutcome::Skipped);
    };
    if s.status != "ended" || s.feedback_status != "pending" {
        return Ok(BuildOutcome::Skipped);
    }
    // The end can come while a reply is being made: the report waits for it and for the last score.
    let on_its_way = every
        .iter()
        .any(|t| t.status == "processing" || t.assess_status == "pending");
    let settling = |ended: DbTime| now.millis() - ended.millis() < SETTLE_MS;
    if on_its_way && s.ended_at.is_some_and(settling) {
        return Ok(BuildOutcome::Waiting);
    }
    // Every turn counts for the flag, also one whose reply could not be saved.
    let harm = every.iter().any(|t| t.flag.as_deref() == Some("harm"));
    let turns: Vec<&TurnRow> = every.iter().filter(|t| t.status == "ok").collect();

    let expected: BTreeMap<i32, Option<&str>> = turns
        .iter()
        .map(|t| (t.seq, t.expect_text.as_deref()))
        .collect();
    // The reply before it asked the learner to repeat a sentence.
    let was_drill = |seq: i32| {
        let before = expected.range(..seq).next_back();
        before.is_some_and(|(_, sentence)| sentence.is_some())
    };
    // A flagged exchange stays out of the report: the family reads it. The teacher sees it, flagged, in the transcript.
    let clean: Vec<&TurnRow> = turns
        .iter()
        .copied()
        .filter(|t| t.flag.as_deref().is_none_or(str::is_empty))
        .collect();
    let mut scored = Vec::new();
    for t in &clean {
        if let Some(pron) = pron_of(&t.assess_status, t.pron.as_ref())? {
            scored.push((t.seq, pron));
        }
    }
    let practise = words_to_practise(&scored, was_drill);
    let scores = session_scores(&scored);

    let sum = |of: &dyn Fn(&TurnRow) -> i32| turns.iter().map(|t| i64::from(of(t))).sum::<i64>();
    // A scoring call that failed may still have been billed.
    let billed = |t: &TurnRow| matches!(t.assess_status.as_str(), "done" | "failed");
    let costs = CostInput {
        mode: s.mode.clone(),
        used_seconds: s.used_seconds.into(),
        assessed_ms: sum(&|t| if billed(t) { t.learner_ms } else { 0 }),
        ai_calls: sum(&|t| t.ai_calls),
        report_calls: 0,
        learner_speech_ms: s.learner_speech_ms.into(),
        avatar_chars: s.avatar_chars.into(),
    };
    let target = Target {
        session_id: session_id.to_owned(),
        seat: s.enrollment_id.clone(),
        plan_id: s.plan_id.clone(),
        started_at: s.started_at,
        attempts: s.feedback_attempts,
        safety_flag: harm.then_some("harm"),
        now,
    };
    if harm {
        tracing::warn!(
            sessionId = session_id,
            "[classroom] safety flag on a session — see /admin/classroom"
        );
    }

    let spoke = |t: &&TurnRow| t.learner_text.as_deref().is_some_and(|s| !s.is_empty());
    if !clean.iter().any(spoke) {
        let cost = estimate_cost_micro_usd(&costs);
        let own = target.clone();
        let written = db
            .transaction(move |tx| Box::pin(async move { write_empty(tx, &own, cost).await }))
            .await;
        let op = "classroom.feedback.write-empty";
        return Ok(target.written(db, outside, op, written).await);
    }

    let input = report_input(&s, &clean, &practise);
    let answer = match outside.ai() {
        Some(ai) => draft_feedback(&ai, &input).await,
        None => Err(DraftError::NotConfigured),
    };
    let (draft, calls) = match answer {
        Ok(answer) => answer,
        Err(error) => {
            // Not the error itself: it may quote the answer.
            tracing::warn!(
                attempts = target.attempts + 1,
                status = error.status(),
                "[classroom] report failed"
            );
            let outcome = target.count_attempt(db).await;
            target.alert(outside).await;
            return Ok(outcome);
        }
    };

    let cost = estimate_cost_micro_usd(&CostInput {
        report_calls: calls.into(),
        ..costs
    });
    // The talk time of what the report shows.
    let spoken_ms: i64 = clean.iter().map(|t| i64::from(t.learner_ms)).sum();
    let report = Report::new(draft, &practise, scores, spoken_ms, &input.plan_focus);
    let own = target.clone();
    let written = db
        .transaction(move |tx| Box::pin(async move { write_report(tx, &own, &report, cost).await }))
        .await;
    let op = "classroom.feedback.write";
    Ok(target.written(db, outside, op, written).await)
}

fn report_input(s: &SessionRow, clean: &[&TurnRow], practise: &[WordScore]) -> FeedbackInput {
    let snap = &s.plan_snapshot;
    let text_of = |name: &str| snap.get(name).and_then(Value::as_str);
    FeedbackInput {
        level: text_of("level").unwrap_or("B1").to_owned(),
        band: match text_of("band") {
            Some("child-young") => AgeBand::ChildYoung,
            Some("child") => AgeBand::Child,
            Some("teen") => AgeBand::Teen,
            _ => AgeBand::Adult,
        },
        plan_brief: text_of("brief").unwrap_or_default().to_owned(),
        plan_focus: parse_focus(snap.get("focus").unwrap_or(&Value::Null)),
        working_on: working_on_lines(s.focus_items.as_ref().unwrap_or(&Value::Null), 8),
        turns: clean
            .iter()
            .map(|t| Exchange {
                seq: t.seq.into(),
                learner: t.learner_text.clone(),
                // The tutor's Vietnamese help, marked, so that it is never read as English.
                avatar: match t.support_text.as_deref() {
                    None | Some("") => t.reply_text.clone(),
                    Some(help) => format!("(Vietnamese help) {help} {}", t.reply_text),
                },
            })
            .collect(),
        flagged_words: practise
            .iter()
            .map(|w| FlaggedWord {
                word: w.word.clone(),
                score: w.score,
                reliable: w.reliable,
                phonemes: w.phonemes.clone(),
            })
            .collect(),
        heard_as: clean
            .iter()
            .filter_map(|t| t.heard_as.as_array())
            .flatten()
            .take(10)
            .cloned()
            .collect(),
    }
}

async fn insert_report(
    tx: &mut Tx<'_>,
    target: &Target,
    summary: &str,
    summary_vi: &str,
    [wins, mistakes, pronunciation, vocabulary, scores]: [&Value; 5],
) -> Result<(), DbError> {
    sqlx::query(
        r#"INSERT INTO "ClassroomFeedback"
             ("sessionId", summary, "summaryVi", wins, mistakes, pronunciation, vocabulary, scores, "safetyFlag", "createdAt", "updatedAt")
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $10)
           ON CONFLICT ("sessionId") DO NOTHING"#,
    )
    .bind(&target.session_id)
    .bind(summary)
    .bind(summary_vi)
    .bind(wins)
    .bind(mistakes)
    .bind(pronunciation)
    .bind(vocabulary)
    .bind(scores)
    .bind(target.safety_flag)
    .bind(DbTime::now())
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Nothing was said: a short report without the model, and the plan given back, for the session did not practise it.
async fn write_empty(tx: &mut Tx<'_>, target: &Target, cost: i64) -> Result<(), DbError> {
    let none = json!([]);
    let scores =
        json!({ "pronunciation": null, "fluency": null, "grammarFixes": 0, "talkSeconds": 0 });
    insert_report(
        tx,
        target,
        "",
        "",
        [&none, &none, &none, &json!({}), &scores],
    )
    .await?;
    target.mark_ready(tx, cost).await?;
    let (Some(seat), Some(plan)) = (&target.seat, &target.plan_id) else {
        return Ok(());
    };
    target.lock_plans(tx, seat).await?;
    let used: Option<(String, String, DbTime)> =
        sqlx::query_as(r#"SELECT source, status, "createdAt" FROM "ClassroomPlan" WHERE id = $1"#)
            .bind(plan)
            .fetch_optional(&mut **tx)
            .await?;
    let Some((source, _, created_at)) = used.filter(|(_, status, _)| status == "used") else {
        return Ok(());
    };
    // A teacher's plan comes back unless a newer one of theirs waits or has replaced it. A draft of the model comes back only while there is
    // nothing newer, or it is stale and the next report writes a fresh one.
    let from_teacher = source == "teacher";
    let newer: bool = if from_teacher {
        sqlx::query_scalar(
            r#"SELECT EXISTS (SELECT 1 FROM "ClassroomPlan"
                 WHERE "enrollmentId" = $1 AND source = 'teacher' AND (status = 'approved' OR "createdAt" > $2))"#,
        )
        .bind(seat)
        .bind(created_at)
        .fetch_one(&mut **tx)
        .await?
    } else {
        sqlx::query_scalar(
            r#"SELECT EXISTS (SELECT 1 FROM "ClassroomPlan" WHERE "enrollmentId" = $1 AND status <> 'used')
                   OR EXISTS (SELECT 1 FROM "ClassroomSession" WHERE "enrollmentId" = $1 AND "startedAt" > $2)"#,
        )
        .bind(seat)
        .bind(target.started_at)
        .fetch_one(&mut **tx)
        .await?
    };
    if !newer {
        sqlx::query(r#"UPDATE "ClassroomPlan" SET status = $2, "updatedAt" = $3 WHERE id = $1"#)
            .bind(plan)
            .bind(if from_teacher { "approved" } else { "draft" })
            .bind(target.now)
            .execute(&mut **tx)
            .await
            .and_then(one_row)?;
    }
    Ok(())
}

/// The report as it is stored.
struct Report {
    draft: FeedbackDraft,
    wins: Value,
    mistakes: Value,
    pronunciation: Value,
    vocabulary: Value,
    scores: Value,
}

impl Report {
    fn new(
        draft: FeedbackDraft,
        practise: &[WordScore],
        (pronunciation, fluency): (Option<f64>, Option<f64>),
        spoken_ms: i64,
        plan: &PlanFocus,
    ) -> Self {
        let words: Vec<Value> = practise
            .iter()
            .map(|w| {
                let tip = draft.tips.get(&w.word);
                json!({ "word": w.word, "score": js_number(w.score), "reliable": w.reliable, "tip": tip })
            })
            .collect();
        let said: HashSet<String> = draft
            .focus_words_used
            .iter()
            .map(|word| text::to_lower_case(word))
            .collect();
        let (used, missed): (Vec<&String>, Vec<&String>) = plan
            .focus_words
            .iter()
            .partition(|word| said.contains(&text::to_lower_case(word)));
        Self {
            wins: json!(draft.wins),
            mistakes: json!(draft.mistakes),
            pronunciation: Value::from(words),
            vocabulary: json!({ "used": used, "missed": missed, "new": draft.new_words }),
            scores: json!({
                "pronunciation": pronunciation.map(js_number),
                "fluency": fluency.map(js_number),
                "grammarFixes": draft.mistakes.len(),
                "talkSeconds": js_number(number::round(spoken_ms as f64 / 1000.0)),
            }),
            draft,
        }
    }
}

async fn write_report(
    tx: &mut Tx<'_>,
    target: &Target,
    report: &Report,
    cost: i64,
) -> Result<(), DbError> {
    let draft = &report.draft;
    let parts = [
        &report.wins,
        &report.mistakes,
        &report.pronunciation,
        &report.vocabulary,
        &report.scores,
    ];
    insert_report(tx, target, &draft.summary, &draft.summary_vi, parts).await?;
    target.mark_ready(tx, cost).await?;
    // A teacher's test: a report, but no learner to adapt to.
    let Some(seat) = &target.seat else {
        return Ok(());
    };
    target.lock_plans(tx, seat).await?;
    // A late report never winds the learner back: a later session they spoke in has its report already.
    let overtaken: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM "ClassroomSession"
             WHERE "enrollmentId" = $1 AND "startedAt" > $2 AND "feedbackStatus" = 'ready' AND "turnCount" > 0)"#,
    )
    .bind(seat)
    .bind(target.started_at)
    .fetch_one(&mut **tx)
    .await?;
    if overtaken {
        return Ok(());
    }
    // Read again under the lock: two reports that merge the same old list would lose one's findings.
    let stored: Option<Value> =
        sqlx::query_scalar(r#"SELECT "focusItems" FROM "ClassroomEnrollment" WHERE id = $1"#)
            .bind(seat)
            .fetch_optional(&mut **tx)
            .await?;
    let items = merge_focus(
        parse_focus_items(&stored.unwrap_or_default()),
        &draft.focus_found,
        &draft.right_again,
        target.now,
    );
    sqlx::query(
        r#"UPDATE "ClassroomEnrollment" SET "focusItems" = $2, "updatedAt" = $3 WHERE id = $1"#,
    )
    .bind(seat)
    .bind(json!(items))
    .bind(target.now)
    .execute(&mut **tx)
    .await
    .and_then(one_row)?;
    // The teacher's plan wins. Without a brief there is no plan: the table's check would refuse it, and the whole report with it.
    let teacher_waits: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM "ClassroomPlan" WHERE "enrollmentId" = $1 AND status = 'approved')"#,
    )
    .bind(seat)
    .fetch_one(&mut **tx)
    .await?;
    let next = &draft.next_plan;
    if teacher_waits || next.brief.is_empty() {
        return Ok(());
    }
    sqlx::query(
        r#"DELETE FROM "ClassroomPlan" WHERE "enrollmentId" = $1 AND status = 'draft' AND source = 'ai'"#,
    )
    .bind(seat)
    .execute(&mut **tx)
    .await?;
    let focus = json!({
        "goals": next.focus.goals, "focusWords": next.focus.focus_words, "recycle": next.focus.recycle, "drill": next.focus.drill,
    });
    sqlx::query(
        r#"INSERT INTO "ClassroomPlan"
             (id, "enrollmentId", source, status, brief, focus, "openingLine", "fromSessionId", "createdAt", "updatedAt")
           VALUES ($1, $2, 'ai', 'draft', $3, $4, $5, $6, $7, $7)"#,
    )
    .bind(cuid())
    .bind(seat)
    .bind(&next.brief)
    .bind(focus)
    .bind(&next.opening_line)
    .bind(&target.session_id)
    .bind(DbTime::now())
    .execute(&mut **tx)
    .await?;
    Ok(())
}

#[cfg(test)]
#[path = "feedback_tests.rs"]
mod tests;
