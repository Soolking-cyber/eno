//! `src/lib/classroom/join.ts`; unit `area:classroom#3`, note `area-classroom-3.md`.
//!
//! The invite as the join page shows it, and the claim of its seat: one transaction that makes or reuses the learner, records every consent
//! beside the rows it covers, binds the seat and clears its code.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use axum::http::StatusCode;
use eno_base::phone::contains_phone_number;
use eno_base::publish_guard::{PublishBlockCode, contains_contact_info};
use eno_base::site_legal::tos_version_in_force;
use eno_core::cx::{Config, Cx, Error};
use eno_db::{Db, DbError, DbTime, LockKey, Tx, cuid};
use eno_guard::{ApiError, ErrorCode, code};
use eno_session::admin::AdminEmails;
use eno_teachers::text_screen::teacher_text_refusal;
use eno_trust::first_onboarding::individual_onboarding_write;
use js_compat::text::utf16_len;
use js_compat::value::to_number;
use serde::Serialize;
use serde_json::{Map, Value, json};
use sqlx::postgres::PgQueryResult;
use uuid::Uuid;

use crate::audit::{classroom_audit, notice_sha};
use crate::config::{ClassroomConfig, ClassroomMode, mode_admits_teacher, read_classroom_config};
use crate::invite_code::{is_invite_code_shape, normalize_invite_code};
use crate::limits::{Kind, child_birth_year, needs_assent};
use crate::notices::{
    ADULT_NOTICE_VERSION, ASSENT_VERSION, GUARDIAN_NOTICE_VERSION, PRACTICE_NOTICE_VERSION,
    TEACHER_VIEW_NOTICE_VERSION, adult_notice_body, assent_body, guardian_notice_body,
    practice_notice_body, teacher_view_notice_body,
};
use crate::persona::clean_text;

const CHILDREN_MAX: i64 = 6;
const NAME_MAX: usize = 40;
const LEARNER_ID_MAX: usize = 40;

/// What a record names of each notice.
struct Shas {
    practice: String,
    teacher_view: String,
    guardian: String,
    adult: String,
    assent: String,
}

static SHAS: LazyLock<Shas> = LazyLock::new(|| Shas {
    practice: notice_sha(practice_notice_body()),
    teacher_view: notice_sha(teacher_view_notice_body()),
    guardian: notice_sha(guardian_notice_body()),
    adult: notice_sha(adult_notice_body()),
    assent: notice_sha(assent_body()),
});

/// Whose class and which seat, and nothing about a learner.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InvitePreview {
    pub seat_name: String,
    pub avatar_name: String,
    pub teacher: InviteTeacher,
    pub expires_at: DbTime,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InviteTeacher {
    pub full_name: String,
    pub photo_url: Option<String>,
}

/// For anybody who has the link. None: no such invite, or it is used, taken back or too old.
pub async fn invite_preview(
    db: &Db,
    raw: &str,
    now: DbTime,
) -> Result<Option<InvitePreview>, DbError> {
    let code = normalize_invite_code(raw);
    if !is_invite_code_shape(&code) {
        return Ok(None);
    }
    preview(db, &code, now).await
}

async fn preview(db: &Db, code: &str, now: DbTime) -> Result<Option<InvitePreview>, DbError> {
    let seat: Option<(String, String, String, Option<String>, DbTime)> = sqlx::query_as(
        r#"SELECT e."seatName", a.name, t."fullName", t."photoUrl", e."inviteExpiresAt"
             FROM "ClassroomEnrollment" e
             JOIN "ClassroomAvatar" a ON a.id = e."avatarId"
             JOIN "TeacherProfile" t ON t.id = a."teacherProfileId"
            WHERE e."inviteCode" = $1 AND e.status = 'invited' AND e."inviteExpiresAt" > $2"#,
    )
    .bind(code)
    .bind(now)
    .fetch_optional(db)
    .await?;
    Ok(seat.map(
        |(seat_name, avatar_name, full_name, photo_url, expires_at)| InvitePreview {
            seat_name,
            avatar_name,
            teacher: InviteTeacher {
                full_name,
                photo_url,
            },
            expires_at,
        },
    ))
}

/// Who the seat is for. No `Debug`: it can hold a child's name.
#[derive(Clone, PartialEq)]
pub enum JoinWho {
    /// The account holder, who said that they are 18 or older.
    SelfLearner,
    /// A new one, with the statement of the guardian.
    Child {
        display_name: String,
        birth_year: f64,
    },
    /// A learner of the account joins another class. `guardian`, `adult`: which statement came with THIS request.
    Existing {
        learner_id: String,
        guardian: bool,
        adult: bool,
    },
}

/// `parseJoin` gives one only for the versions of the notices that are in force.
#[derive(Clone, PartialEq)]
pub struct JoinBody {
    pub who: JoinWho,
    /// The child's own yes was sent.
    pub assent: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoinError {
    BadRequest,
    /// The page showed another version of a notice.
    NoticeChanged,
}

/// # Errors
/// See [`JoinError`]. Whether the child's year can be is asked by [`claim_seat`].
pub fn parse_join(raw: &Map<String, Value>) -> Result<JoinBody, JoinError> {
    let text = |name| raw.get(name).and_then(Value::as_str);
    let guardian = text("guardian") == Some(GUARDIAN_NOTICE_VERSION);
    let adult = text("adult") == Some(ADULT_NOTICE_VERSION);
    if text("practice") != Some(PRACTICE_NOTICE_VERSION)
        || text("teacherView") != Some(TEACHER_VIEW_NOTICE_VERSION)
    {
        return Err(JoinError::NoticeChanged);
    }
    let assent = raw.contains_key("assent");
    if assent && text("assent") != Some(ASSENT_VERSION) {
        return Err(JoinError::NoticeChanged);
    }
    let learner_id = text("learnerId").filter(|id| utf16_len(id) <= LEARNER_ID_MAX);
    let who = match (text("who"), learner_id) {
        (Some("self"), _) if adult => JoinWho::SelfLearner,
        (Some("child"), _) if guardian => {
            let display_name = name_of(raw.get("displayName").unwrap_or(&Value::Null));
            let birth_year = to_number(raw.get("birthYear"));
            // Postgres takes no NUL (DECISIONS-2 27).
            if display_name.is_empty()
                || display_name.contains('\0')
                || !birth_year.is_finite()
                || birth_year.fract() != 0.0
            {
                return Err(JoinError::BadRequest);
            }
            JoinWho::Child {
                display_name,
                birth_year,
            }
        }
        (Some("self" | "child"), _) => return Err(JoinError::NoticeChanged),
        (Some("existing"), Some(id)) => JoinWho::Existing {
            learner_id: id.to_owned(),
            guardian,
            adult,
        },
        _ => return Err(JoinError::BadRequest),
    };
    Ok(JoinBody { who, assent })
}

fn name_of(value: &Value) -> String {
    clean_text(value, NAME_MAX).replace('\n', " ")
}

/// The account that joins, as its row was when the request came in. No `Debug`: it names a person.
#[derive(Clone)]
pub struct JoinAccount {
    pub id: Uuid,
    /// None: the account step was never done, so the join does it.
    pub account_type: Option<String>,
    pub display_name: Option<String>,
    pub tos_version: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Claimed {
    pub seat_id: String,
    pub learner_id: String,
    /// The account step was done with it: `after_individual_onboarding` is due.
    pub onboarded: bool,
}

/// Why the transaction rolls back.
enum Stop {
    Refused(ApiError),
    Failed(DbError),
}

impl From<DbError> for Stop {
    fn from(error: DbError) -> Self {
        Self::Failed(error)
    }
}

impl From<sqlx::Error> for Stop {
    fn from(error: sqlx::Error) -> Self {
        Self::Failed(error.into())
    }
}

const fn refused(code: ErrorCode, status: StatusCode) -> Stop {
    Stop::Refused(ApiError::new(code, status))
}

const INVITE_INVALID: ApiError = ApiError::new(code!("invite_invalid"), StatusCode::NOT_FOUND);

/// Claims the seat of an invite for a learner of `account`. Two taps, or two people with one link, cannot both have it.
///
/// # Errors
/// With the code the page explains.
pub async fn claim_seat(
    cx: &Cx,
    raw: &str,
    account: &JoinAccount,
    req: JoinBody,
    now: DbTime,
) -> Result<Claimed, ApiError> {
    let code = normalize_invite_code(raw);
    if !is_invite_code_shape(&code) {
        return Err(INVITE_INVALID);
    }
    claim(cx, code, account, req, now).await
}

async fn claim(
    cx: &Cx,
    code: String,
    account: &JoinAccount,
    req: JoinBody,
    now: DbTime,
) -> Result<Claimed, ApiError> {
    // Read before the transaction, which must not wait for a second place in the pool.
    let class = read_classroom_config(&cx.db).await;
    let (settings, account) = (cx.config.clone(), account.clone());
    let claimed = cx.db.transaction(move |tx| {
        Box::pin(async move {
            let class = (&*class, &*settings);
            claim_in(tx, class, &code, &account, &req, now).await
        })
    });
    claimed.await.map_err(|stop| match stop {
        Stop::Refused(error) => error,
        Stop::Failed(error) => Error::from(error).into(),
    })
}

async fn claim_in(
    tx: &mut Tx<'_>,
    class: (&ClassroomConfig, &Config),
    code: &str,
    account: &JoinAccount,
    req: &JoinBody,
    now: DbTime,
) -> Result<Claimed, Stop> {
    // One join of an account at a time, or two invites at once would make two "me" learners. ⛔ Before the lock of the seat's row.
    let key = format!("eno-classroom-account:{}", account.id);
    tx.lock(&LockKey::extended(key)).await?;
    let seat: Option<(String, String, Option<DbTime>, String)> = sqlx::query_as(
        r#"SELECT id, status, "inviteExpiresAt", "avatarId" FROM "ClassroomEnrollment" WHERE "inviteCode" = $1 FOR UPDATE"#,
    )
    .bind(code)
    .fetch_optional(&mut **tx)
    .await?;
    // By the clock after the locks: a claim that waited must not outlive its invite.
    let clock = DbTime::now();
    let (seat, avatar) = match seat {
        Some((id, status, Some(until), avatar)) if status == "invited" && until > clock => {
            (id, avatar)
        }
        _ => return Err(Stop::Refused(INVITE_INVALID)),
    };
    let owner: Option<(String, Uuid)> = sqlx::query_as(
        r#"SELECT t.id, t."profileId" FROM "ClassroomAvatar" a JOIN "TeacherProfile" t ON t.id = a."teacherProfileId" WHERE a.id = $1"#,
    )
    .bind(avatar)
    .fetch_optional(&mut **tx)
    .await?;
    let closed = refused(code!("classroom_closed"), StatusCode::FORBIDDEN);
    let Some((teacher, teacher_account)) = owner else {
        return Err(closed);
    };
    if teacher_account == account.id {
        return Err(refused(code!("invite_own"), StatusCode::CONFLICT));
    }
    // A class that cannot run takes no family's consents.
    if !is_open(tx, class, teacher_account).await? {
        return Err(closed);
    }

    let learner = learner_for(tx, account.id, req, now).await?;
    // One seat for a learner and a teacher, whichever tutor: two would give the child two weekly counts.
    let enrolled: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM "ClassroomEnrollment" e JOIN "ClassroomAvatar" a ON a.id = e."avatarId"
             WHERE a."teacherProfileId" = $1 AND e."learnerId" = $2 AND e.status IN ('active', 'paused'))"#,
    )
    .bind(teacher)
    .bind(&learner.id)
    .fetch_one(&mut **tx)
    .await?;
    if enrolled {
        return Err(refused(code!("already_enrolled"), StatusCode::CONFLICT));
    }

    let consents = consents_of(&learner, &seat, account, now);
    let who = account.id.to_string();
    classroom_audit(tx, &who, "classroom.learner.consent", consents).await?;
    let saved = sqlx::query(
        r#"UPDATE "ClassroomLearner"
              SET "practiceConsentVersion" = $2, "practiceConsentAt" = $4, "teacherViewConsentVersion" = $3, "teacherViewConsentAt" = $4,
                  "withdrawnAt" = NULL, "updatedAt" = $4, "assentAt" = CASE WHEN $5 THEN $4 ELSE "assentAt" END
            WHERE id = $1"#,
    )
    .bind(&learner.id)
    .bind(PRACTICE_NOTICE_VERSION)
    .bind(TEACHER_VIEW_NOTICE_VERSION)
    .bind(now)
    .bind(learner.assented)
    .execute(&mut **tx)
    .await?;
    // Its owner may delete a learner at the same moment.
    one_row(&saved)?;
    let saved = sqlx::query(
        r#"UPDATE "ClassroomEnrollment"
              SET status = 'active', "learnerId" = $2, "claimedAt" = $3, "inviteCode" = NULL, "updatedAt" = $3
            WHERE id = $1"#,
    )
    .bind(&seat)
    .bind(&learner.id)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    one_row(&saved)?;

    let onboarded = account.account_type.is_none() && onboard(tx, account).await?;
    Ok(Claimed {
        seat_id: seat,
        learner_id: learner.id,
        onboarded,
    })
}

/// Prisma's `update`: a row that is gone is an error.
fn one_row(saved: &PgQueryResult) -> Result<(), Stop> {
    if saved.rows_affected() == 0 {
        return Err(sqlx::Error::RowNotFound.into());
    }
    Ok(())
}

/// `classroomOpenFor` on the connection of the transaction.
async fn is_open(
    tx: &mut Tx<'_>,
    (class, settings): (&ClassroomConfig, &Config),
    teacher: Uuid,
) -> Result<bool, Stop> {
    if class.mode == ClassroomMode::Off || !class.swept_ok {
        return Ok(false);
    }
    let mut staff = false;
    if class.mode != ClassroomMode::All {
        let email: Option<Option<String>> =
            sqlx::query_scalar(r#"SELECT email FROM "Profile" WHERE id = $1"#)
                .bind(teacher)
                .fetch_optional(&mut **tx)
                .await?;
        staff = AdminEmails::from_config(settings).contains(email.flatten().as_deref());
    }
    Ok(mode_admits_teacher(class, teacher, staff))
}

/// What the record says was agreed to. What does not apply is left out, never null: the row is hashed.
fn consents_of(learner: &Learner, seat: &str, account: &JoinAccount, now: DbTime) -> Value {
    let shas = &*SHAS;
    let mut detail = json!({
        "learnerId": learner.id,
        "seatId": seat,
        "kind": learner.kind,
        "practice": PRACTICE_NOTICE_VERSION,
        "practiceSha": shas.practice,
        "teacherView": TEACHER_VIEW_NOTICE_VERSION,
        "teacherViewSha": shas.teacher_view,
    });
    match learner.kind {
        Kind::Child => {
            detail["guardian"] = GUARDIAN_NOTICE_VERSION.into();
            detail["guardianSha"] = shas.guardian.as_str().into();
        }
        Kind::SelfLearner => {
            detail["adult"] = ADULT_NOTICE_VERSION.into();
            detail["adultSha"] = shas.adult.as_str().into();
        }
    }
    if learner.assented {
        detail["assent"] = ASSENT_VERSION.into();
        detail["assentSha"] = shas.assent.as_str().into();
    }
    if account.account_type.is_none() {
        // Whole milliseconds, far below 2^53.
        #[allow(clippy::cast_precision_loss)]
        let now = now.millis() as f64;
        detail["terms"] = tos_version_in_force(now).into();
    }
    detail
}

/// The account step of a new account, which saw the Terms beside "Join". Its name stays as sign-in set it: the page only asks for a
/// child's. False when somebody chose a type meanwhile.
async fn onboard(tx: &mut Tx<'_>, account: &JoinAccount) -> Result<bool, Stop> {
    let now = DbTime::now();
    let (name, version) = (
        account.display_name.as_deref(),
        account.tos_version.as_deref(),
    );
    let write = individual_onboarding_write(name, version, now);
    let (accepted, version) = write.tos.unzip();
    let saved = sqlx::query(
        r#"UPDATE "Profile" SET "accountType" = 'individual', "tosAcceptedAt" = coalesce($2, "tosAcceptedAt"),
                  "tosVersion" = coalesce($3, "tosVersion"), "updatedAt" = $4
            WHERE id = $1 AND "accountType" IS NULL"#,
    )
    .bind(account.id)
    .bind(accepted)
    .bind(version)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(saved.rows_affected() == 1)
}

struct Learner {
    id: String,
    kind: Kind,
    /// The child's yes is recorded with this join.
    assented: bool,
}

/// The learner this join is for: one of the account's, or a new one.
async fn learner_for(
    tx: &mut Tx<'_>,
    account: Uuid,
    req: &JoinBody,
    now: DbTime,
) -> Result<Learner, Stop> {
    match &req.who {
        JoinWho::Existing {
            learner_id,
            guardian,
            adult,
        } => {
            let learner = existing_learner(tx, account, learner_id).await?;
            let Some((kind, born, assented_before)) = learner else {
                return Err(refused(code!("learner_not_found"), StatusCode::NOT_FOUND));
            };
            // The statement that fits, given for this class: it is what the record names.
            let stated = match kind {
                Kind::Child => *guardian,
                Kind::SelfLearner => *adult,
            };
            if !stated {
                return Err(refused(code!("notice_changed"), StatusCode::CONFLICT));
            }
            let must = needs_assent(kind, born, now);
            if must && !assented_before && !req.assent {
                return Err(refused(code!("assent_required"), StatusCode::CONFLICT));
            }
            Ok(Learner {
                id: learner_id.clone(),
                kind,
                assented: must && req.assent,
            })
        }
        JoinWho::SelfLearner => Ok(Learner {
            id: self_learner(tx, account, now).await?,
            kind: Kind::SelfLearner,
            assented: false,
        }),
        JoinWho::Child {
            display_name,
            birth_year,
        } => {
            let Some(born) = child_birth_year(*birth_year, now) else {
                return Err(refused(
                    code!("birth_year_invalid"),
                    StatusCode::BAD_REQUEST,
                ));
            };
            if let Some(refusal) = teacher_text_refusal("fullName", Some(display_name)) {
                // The screen of a name knows these two.
                let code = match refusal {
                    PublishBlockCode::ContactInName => code!("contact_in_name"),
                    _ => code!("banned_words"),
                };
                return Err(refused(code, StatusCode::BAD_REQUEST));
            }
            let must = needs_assent(Kind::Child, Some(born), now);
            if must && !req.assent {
                return Err(refused(code!("assent_required"), StatusCode::CONFLICT));
            }
            let children: i64 = sqlx::query_scalar(
                r#"SELECT count(*) FROM "ClassroomLearner" WHERE "ownerId" = $1 AND kind = 'child'"#,
            )
            .bind(account)
            .fetch_one(&mut **tx)
            .await?;
            if children >= CHILDREN_MAX {
                return Err(refused(code!("learner_limit"), StatusCode::CONFLICT));
            }
            let id = cuid();
            sqlx::query(
                r#"INSERT INTO "ClassroomLearner" (id, "ownerId", kind, "displayName", "birthYear", "guardianAttestedAt", "createdAt", "updatedAt")
                   VALUES ($1, $2, 'child', $3, $4, $5, $6, $6)"#,
            )
            .bind(&id)
            .bind(account)
            .bind(display_name)
            .bind(born)
            .bind(now)
            .bind(DbTime::now())
            .execute(&mut **tx)
            .await?;
            Ok(Learner {
                id,
                kind: Kind::Child,
                assented: must,
            })
        }
    }
}

/// Kind, year of birth, and whether they said yes before.
async fn existing_learner(
    tx: &mut Tx<'_>,
    account: Uuid,
    id: &str,
) -> Result<Option<(Kind, Option<i32>, bool)>, DbError> {
    // Postgres takes no NUL, so no learner has such an id.
    if id.contains('\0') {
        return Ok(None);
    }
    let row: Option<(String, Option<i32>, bool)> = sqlx::query_as(
        r#"SELECT kind, "birthYear", "assentAt" IS NOT NULL FROM "ClassroomLearner" WHERE id = $1 AND "ownerId" = $2"#,
    )
    .bind(id)
    .bind(account)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(row.map(|(kind, born, assented)| (Kind::from_db(&kind), born, assented)))
}

/// "Me": the one the account has, or a new one under the name of the account.
async fn self_learner(tx: &mut Tx<'_>, account: Uuid, now: DbTime) -> Result<String, DbError> {
    let own: Option<String> = sqlx::query_scalar(
        r#"SELECT id FROM "ClassroomLearner" WHERE "ownerId" = $1 AND kind = 'self' ORDER BY id LIMIT 1"#,
    )
    .bind(account)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some(id) = own {
        return Ok(id);
    }
    let name: Option<Option<String>> =
        sqlx::query_scalar(r#"SELECT "displayName" FROM "Profile" WHERE id = $1"#)
            .bind(account)
            .fetch_optional(&mut **tx)
            .await?;
    let mut name = name_of(&name.flatten().into());
    // The teacher's list shows it: a name with a number or a handle is not copied.
    if name.is_empty() || contains_phone_number(&name) || contains_contact_info(&name) {
        "Me".clone_into(&mut name);
    }
    let id = cuid();
    sqlx::query(
        r#"INSERT INTO "ClassroomLearner" (id, "ownerId", kind, "displayName", "adultAttestedAt", "createdAt", "updatedAt")
           VALUES ($1, $2, 'self', $3, $4, $5, $5)"#,
    )
    .bind(&id)
    .bind(account)
    .bind(name)
    .bind(now)
    .bind(DbTime::now())
    .execute(&mut **tx)
    .await?;
    Ok(id)
}

#[cfg(test)]
#[path = "join_tests.rs"]
mod tests;
