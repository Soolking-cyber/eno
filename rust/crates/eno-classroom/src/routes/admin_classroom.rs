//! `src/app/api/admin/classroom/route.ts`; unit `area:admin-classroom#1`, note `area-admin-classroom-1.md`.
//!
//! The classroom's admin page: the switch, this month's use, and the queues (likenesses to make or delete, rooms, voices, failed
//! reports, flagged exchanges). `PUT` moves the switch and the caps, `POST {action}` acts on one item. Each of them answers the
//! whole page again.
//!
//! What differs from TypeScript: a NUL character in an id or an address is an unknown id (DECISIONS-2 27), not a database error.

#![warn(unused, clippy::all, clippy::todo)]

use std::{
    collections::HashMap,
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
    log::{ErrorInfo, log_error},
    teachers_surface::TEACHER_SURFACE_ORIGIN,
};
use eno_core::{cx::Cx, supabase_server_fetch::SupabaseHttp};
use eno_db::{Db, DbError, DbTime, TxOptions, sqlx};
use eno_guard::{ApiError, ClientIp, Json, code, exports, read_json_within};
use eno_send::{
    emails_layout::{BrandEmail, render_brand_email},
    mail::{MailMessage, send_mail},
};
use eno_session::admin::{Caller, put_set_cookies};
use eno_trust::compliance_audit::{ActorType, AuditInput, SubjectType, append_audit};
use js_compat::text::{is_space, to_lower_case, trim};
use serde_json::{Map, Value, json};

use crate::{
    backgrounds::{RoomSize, uploaded_room_url},
    budget::{BudgetUse, budget_use},
    config::{classroom_sweep_is_fresh, reset_classroom_config_cache},
    feedback::build_feedback,
    library_avatars::library_avatar_by_id,
    likeness::{mark_likeness_deleted, pending_likeness_deletions},
    own_voice::{DeletedBy, delete_own_voice, pending_voice_deletions},
    session_voice::SessionVoice,
};

const PATH: &str = "/api/admin/classroom";
/// `maxBodyBytes` of the `PUT`, and `JSON_BODY_CAP` for the `POST`.
const PUT_CAP: usize = 256 * 1024;
const POST_CAP: usize = eno_guard::JSON_BODY_CAP;
const DAY_MS: i64 = 86_400_000;

/// `lines`: the voice lines the process keeps. A voice an admin deletes leaves them too.
pub fn routes(lines: SessionVoice) -> Router<Cx> {
    let door = AdminDoor::new(PATH);
    let (of_put, of_post) = (door.clone(), door.clone());
    let get = async move |State(cx): State<Cx>, request: Request| {
        door.open(&cx, request, async |_, _| Ok(page(describe(&cx.db).await?)))
            .await
    };
    let put = async move |State(cx): State<Cx>, request: Request| {
        of_put
            .open(&cx, request, async |admin, request| {
                let body = body_of(request, PUT_CAP).await?;
                let put = Put::read(&body).ok_or(ApiError::bad_request())?;
                let owned = cx.clone();
                cx.db
                    .run_to_end(async move { change(&owned.db, &admin, put).await })
                    .await
            })
            .await
    };
    let post = async move |State(cx): State<Cx>, request: Request| {
        let lines = lines.clone();
        of_post
            .open(&cx, request, async |admin, request| {
                let body = body_of(request, POST_CAP).await?;
                let action = Action::read(&body).ok_or(ApiError::bad_request())?;
                let owned = cx.clone();
                cx.db
                    .run_to_end(async move { act(&owned, &lines, &admin, action).await })
                    .await
            })
            .await
    };
    Router::new().route(PATH, exports().get(get).put(put).post(post).done())
}

/// Why a request is not answered as asked.
#[derive(Debug)]
pub(super) enum Fail {
    Code(ApiError),
    /// Nobody expected it: it is logged, the admin reads `internal_error`.
    Fault(String),
}

impl From<ApiError> for Fail {
    fn from(error: ApiError) -> Self {
        Self::Code(error)
    }
}

impl From<DbError> for Fail {
    fn from(error: DbError) -> Self {
        Self::Fault(error.to_string())
    }
}

impl From<sqlx::Error> for Fail {
    fn from(error: sqlx::Error) -> Self {
        DbError::from(error).into()
    }
}

impl From<eno_core::cx::Error> for Fail {
    fn from(error: eno_core::cx::Error) -> Self {
        Self::Fault(error.to_string())
    }
}

/// `route({ auth: 'admin' })` for one address.
#[derive(Clone)]
pub(super) struct AdminDoor {
    path: &'static str,
    auth: Arc<OnceLock<Result<Option<SupabaseHttp>, String>>>,
}

impl AdminDoor {
    pub(super) fn new(path: &'static str) -> Self {
        Self {
            path,
            auth: Arc::default(),
        }
    }

    /// The gate comes before anything reads the body. The cookies of a renewed or ended session go on whatever is answered.
    pub(super) async fn open(
        &self,
        cx: &Cx,
        request: Request,
        work: impl AsyncFnOnce(String, Request) -> Result<Response, Fail>,
    ) -> Response {
        let method = request.method().clone();
        let http = self.auth.get_or_init(|| SupabaseHttp::new(&cx.config));
        // `createSupabaseServer()` throws.
        let Ok(Some(http)) = http else {
            let message = "no sign-in with these settings".to_owned();
            return self.unhandled(method.as_str(), message).into_response();
        };
        let visitor = request.extensions().get::<ClientIp>();
        let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
        let caller = Caller::new(cx, http, request.headers(), visitor);
        let done = match caller.admin().await {
            Some(admin) => work(admin, request).await,
            None => Err(ApiError::not_admin().into()),
        };
        let mut answer = done.unwrap_or_else(|fail| match fail {
            Fail::Code(error) => error.into_response(),
            Fail::Fault(message) => self.unhandled(method.as_str(), message).into_response(),
        });
        put_set_cookies(&caller, answer.headers_mut());
        answer
    }

    fn unhandled(&self, method: &str, message: String) -> ApiError {
        let error = ErrorInfo {
            name: None,
            message,
            stack: None,
        };
        let context = [
            ("op", "route.unhandled"),
            ("path", self.path),
            ("method", method),
        ];
        let context = context.map(|(name, value)| (name.to_owned(), Value::from(value)));
        log_error(error, Map::from_iter(context));
        ApiError::internal()
    }
}

/// `readJsonCapped`: too much is 413, anything that is no JSON is `bad_request`.
async fn body_of(request: Request, most: usize) -> Result<Value, ApiError> {
    read_json_within(request, most)
        .await
        .map_err(|fault| fault.or(code!("bad_request")))
}

fn page(body: Value) -> Response {
    (StatusCode::OK, Json(body)).into_response()
}

// ── the schemas ─────────────────────────────────────────────────────────────────────────────────────────────────────

/// An object with no key but `keys` (`z.strictObject`).
fn strict<'a>(body: &'a Value, keys: &[&str]) -> Option<&'a Map<String, Value>> {
    let object = body.as_object()?;
    object
        .keys()
        .all(|key| keys.contains(&key.as_str()))
        .then_some(object)
}

/// An optional field: absent is `Some(None)`; a value `read` refuses (a `null` too) is `None`.
fn optional<T>(
    object: &Map<String, Value>,
    key: &str,
    read: impl FnOnce(&Value) -> Option<T>,
) -> Option<Option<T>> {
    match object.get(key) {
        None => Some(None),
        Some(value) => read(value).map(Some),
    }
}

/// How long zod 4.6 holds a string to be: in code points, not in the UTF-16 units of `.length`.
fn length(text: &str) -> usize {
    text.chars().count()
}

/// A string of `least` to `most` code points.
fn text(object: &Map<String, Value>, key: &str, least: usize, most: usize) -> Option<String> {
    let text = object.get(key)?.as_str()?;
    (least..=most)
        .contains(&length(text))
        .then(|| text.to_owned())
}

/// `z.string().trim().min(4).max(120)`
fn spatius_id(object: &Map<String, Value>) -> Option<String> {
    let id = trim(object.get("spatiusAvatarId")?.as_str()?);
    (4..=120).contains(&length(id)).then(|| id.to_owned())
}

/// `z.number().int().min(0).max(most)`: `5.0` is 5.
fn whole(value: &Value, most: i32) -> Option<i32> {
    let number = value.as_f64()?;
    let fits = number.fract() == 0.0 && number >= 0.0 && number <= f64::from(most);
    // Checked above: a whole number within an i32.
    fits.then_some(number as i32)
}

/// `[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}`, without regard to case where `any_case`.
fn is_uuid(text: &str, any_case: bool) -> bool {
    text.len() == 36
        && text.bytes().enumerate().all(|(at, byte)| match at {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => {
                byte.is_ascii_digit()
                    || (b'a'..=b'f').contains(&byte)
                    || (any_case && (b'A'..=b'F').contains(&byte))
            }
        })
}

/// `^[^\s@]+@[^\s@]+\.[^\s@]+$` with JavaScript's `\s`.
fn is_address(text: &str) -> bool {
    let Some((name, domain)) = text.split_once('@') else {
        return false;
    };
    let plain = |part: &str| !part.chars().any(|c| c == '@' || is_space(c));
    let dotted = domain
        .char_indices()
        .any(|(at, c)| c == '.' && at > 0 && at + 1 < domain.len());
    !name.is_empty() && plain(name) && plain(domain) && dotted
}

/// One entry of `cohortEmails`: an address or an account id, trimmed and in small letters.
fn cohort_entry(value: &Value) -> Option<String> {
    let entry = to_lower_case(trim(value.as_str()?));
    let good = length(&entry) <= 254 && (is_address(&entry) || is_uuid(&entry, false));
    good.then_some(entry)
}

#[derive(Debug, PartialEq, Eq)]
struct Put {
    mode: Option<String>,
    cohort: Option<Vec<String>>,
    day: Option<i32>,
    month: Option<i32>,
    teacher_month: Option<i32>,
    children: Option<bool>,
}

impl Put {
    fn read(body: &Value) -> Option<Self> {
        let body = strict(
            body,
            &[
                "mode",
                "cohortEmails",
                "dayMinutes",
                "monthMinutes",
                "teacherMonthMinutes",
                "spatiusChildrenOk",
            ],
        )?;
        let mode = |value: &Value| {
            let mode = value.as_str()?;
            ["off", "staff", "allowlist", "all"]
                .contains(&mode)
                .then(|| mode.to_owned())
        };
        let cohort = |value: &Value| {
            let entries = value.as_array().filter(|entries| entries.len() <= 200)?;
            entries.iter().map(cohort_entry).collect::<Option<Vec<_>>>()
        };
        Some(Self {
            mode: optional(body, "mode", mode)?,
            cohort: optional(body, "cohortEmails", cohort)?,
            day: optional(body, "dayMinutes", |v| whole(v, 100_000))?,
            month: optional(body, "monthMinutes", |v| whole(v, 1_000_000))?,
            teacher_month: optional(body, "teacherMonthMinutes", |v| whole(v, 100_000))?,
            children: optional(body, "spatiusChildrenOk", Value::as_bool)?,
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Action {
    LikenessReady { avatar: String, spatius: String },
    LikenessDeleted { spatius: String },
    RetryReport { session: String },
    BackgroundRemove { background: String },
    VoiceRemove { teacher: String },
}

impl Action {
    fn read(body: &Value) -> Option<Self> {
        match body.get("action")?.as_str()? {
            "likeness-ready" => {
                let body = strict(body, &["action", "avatarId", "spatiusAvatarId"])?;
                let spatius = spatius_id(body)?;
                let plain = spatius
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
                Some(Self::LikenessReady {
                    avatar: text(body, "avatarId", 0, 40)?,
                    spatius: plain.then_some(spatius)?,
                })
            }
            "likeness-deleted" => {
                let body = strict(body, &["action", "spatiusAvatarId"])?;
                Some(Self::LikenessDeleted {
                    spatius: spatius_id(body)?,
                })
            }
            "retry-report" => {
                let body = strict(body, &["action", "sessionId"])?;
                Some(Self::RetryReport {
                    session: text(body, "sessionId", 0, 40)?,
                })
            }
            "background-remove" => {
                let body = strict(body, &["action", "backgroundId"])?;
                Some(Self::BackgroundRemove {
                    background: text(body, "backgroundId", 1, 64)?,
                })
            }
            "voice-remove" => {
                let body = strict(body, &["action", "teacherProfileId"])?;
                Some(Self::VoiceRemove {
                    teacher: text(body, "teacherProfileId", 1, 64)?,
                })
            }
            _ => None,
        }
    }
}

// ── the page ────────────────────────────────────────────────────────────────────────────────────────────────────────

#[derive(sqlx::FromRow)]
struct ConfigRow {
    mode: String,
    cohort: Vec<String>,
    day_minutes: i32,
    month_minutes: i32,
    teacher_month_minutes: i32,
    spatius_children_ok: bool,
    updated_at: Option<time::OffsetDateTime>,
    updated_by: Option<String>,
    swept_at: Option<time::OffsetDateTime>,
}

#[derive(sqlx::FromRow)]
struct LikenessRow {
    id: String,
    name: String,
    status: String,
    spatius: Option<String>,
    consent_at: Option<DbTime>,
    teacher: String,
    photo: Option<String>,
    email: Option<String>,
}

#[derive(sqlx::FromRow)]
struct FlagRow {
    session: String,
    at: DbTime,
    said: Option<String>,
    reply: Option<String>,
    support: Option<String>,
    kind: Option<String>,
    birth_year: Option<i32>,
    avatar: String,
    teacher: String,
    email: Option<String>,
}

#[derive(sqlx::FromRow)]
struct RoomRow {
    id: String,
    status: String,
    at: DbTime,
    removed_by: Option<String>,
    teacher: String,
    email: Option<String>,
}

#[derive(sqlx::FromRow)]
struct VoiceRow {
    teacher_id: String,
    status: String,
    at: DbTime,
    teacher: String,
    email: Option<String>,
}

fn at(time: Option<time::OffsetDateTime>) -> Option<DbTime> {
    time.map(DbTime::from)
}

/// `budgetUse(tx, '')` in a transaction of its own. No lock is taken.
async fn used(db: &Db) -> Result<BudgetUse, DbError> {
    db.transaction(|tx| Box::pin(budget_use(tx, ""))).await
}

/// Sessions of the last 31 days: how many, what they cost in millionths of a dollar, how many seconds.
async fn last_sessions(db: &Db, now: DbTime) -> Result<(i64, i64, i64), DbError> {
    let from = DbTime::from_millis(now.millis() - 31 * DAY_MS).unwrap_or(now);
    let sums = sqlx::query_as(
        r#"SELECT count(*), coalesce(sum("costMicroUsd"), 0)::bigint, coalesce(sum("usedSeconds"), 0)::bigint FROM "ClassroomSession" WHERE "startedAt" >= $1"#,
    )
    .bind(from)
    .fetch_one(db)
    .await?;
    Ok(sums)
}

async fn requested(db: &Db) -> Result<Vec<LikenessRow>, DbError> {
    let rows = sqlx::query_as(
        r#"SELECT a.id, a.name, a."customStatus" AS status, a."spatiusAvatarId" AS spatius, a."photoConsentAt" AS consent_at,
                  t."fullName" AS teacher, t."photoUrl" AS photo, p.email
             FROM "ClassroomAvatar" a JOIN "TeacherProfile" t ON t.id = a."teacherProfileId" JOIN "Profile" p ON p.id = t."profileId"
            WHERE a."customStatus" = 'requested' ORDER BY a."updatedAt" ASC, a.id LIMIT 50"#,
    )
    .fetch_all(db)
    .await?;
    Ok(rows)
}

async fn failed_reports(db: &Db) -> Result<Vec<(String, DbTime, String)>, DbError> {
    let rows = sqlx::query_as(
        r#"SELECT s.id, s."startedAt", a.name FROM "ClassroomSession" s JOIN "ClassroomAvatar" a ON a.id = s."avatarId"
            WHERE s."feedbackStatus" = 'failed' ORDER BY s."startedAt" DESC, s.id LIMIT 30"#,
    )
    .fetch_all(db)
    .await?;
    Ok(rows)
}

async fn flagged(db: &Db) -> Result<Vec<FlagRow>, DbError> {
    let rows = sqlx::query_as(
        r#"SELECT u."sessionId" AS session, u."createdAt" AS at, u."learnerText" AS said, u."replyText" AS reply,
                  u."supportText" AS support, l.kind, l."birthYear" AS birth_year, a.name AS avatar, t."fullName" AS teacher, p.email
             FROM "ClassroomTurn" u
             JOIN "ClassroomSession" s ON s.id = u."sessionId"
             LEFT JOIN "ClassroomLearner" l ON l.id = s."learnerId"
             JOIN "ClassroomAvatar" a ON a.id = s."avatarId"
             JOIN "TeacherProfile" t ON t.id = a."teacherProfileId"
             JOIN "Profile" p ON p.id = t."profileId"
            WHERE u.flag = 'harm' ORDER BY u."createdAt" DESC, u.id LIMIT 30"#,
    )
    .fetch_all(db)
    .await?;
    Ok(rows)
}

/// The photo each avatar's teacher consented to, as the newest consent of it says.
async fn consented(db: &Db) -> Result<HashMap<String, String>, DbError> {
    let rows: Vec<(Option<String>, Option<String>)> = sqlx::query_as(
        r#"SELECT DISTINCT ON (detail->>'avatarId') detail->>'avatarId', detail->>'photoUrl'
             FROM compliance_audit WHERE action = 'classroom.photo.consent'
            ORDER BY detail->>'avatarId', "occurredAt" DESC, id DESC"#,
    )
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|(avatar, photo)| Some((avatar?, photo.filter(|photo| !photo.is_empty())?)))
        .collect())
}

/// Every live picture, newest first, then the last twenty removed.
async fn rooms(db: &Db) -> Result<Vec<RoomRow>, DbError> {
    let mut rows: Vec<RoomRow> = sqlx::query_as(
        r#"SELECT b.id, b.status, b."createdAt" AS at, b."removedBy" AS removed_by, t."fullName" AS teacher, p.email
             FROM "ClassroomBackground" b JOIN "TeacherProfile" t ON t.id = b."teacherProfileId" JOIN "Profile" p ON p.id = t."profileId"
            WHERE b.status = 'ok' ORDER BY b."createdAt" DESC, b.id"#,
    )
    .fetch_all(db)
    .await?;
    let removed: Vec<RoomRow> = sqlx::query_as(
        r#"SELECT b.id, b.status, b."createdAt" AS at, b."removedBy" AS removed_by, t."fullName" AS teacher, p.email
             FROM "ClassroomBackground" b JOIN "TeacherProfile" t ON t.id = b."teacherProfileId" JOIN "Profile" p ON p.id = t."profileId"
            WHERE b.status = 'removed' ORDER BY b."removedAt" DESC, b.id LIMIT 20"#,
    )
    .fetch_all(db)
    .await?;
    rows.extend(removed);
    Ok(rows)
}

async fn voices(db: &Db) -> Result<Vec<VoiceRow>, DbError> {
    let rows = sqlx::query_as(
        r#"SELECT v."teacherProfileId" AS teacher_id, v.status, v."createdAt" AS at, t."fullName" AS teacher, p.email
             FROM "ClassroomVoice" v JOIN "TeacherProfile" t ON t.id = v."teacherProfileId" JOIN "Profile" p ON p.id = t."profileId"
            WHERE v.status IN ('checking', 'making', 'ready') ORDER BY v."createdAt" DESC, v.id"#,
    )
    .fetch_all(db)
    .await?;
    Ok(rows)
}

/// The switch's row. `Ok(Err(()))`: the database has no classroom tables.
async fn switch(db: &Db) -> Result<Result<Option<ConfigRow>, ()>, DbError> {
    let row: Result<Option<ConfigRow>, sqlx::Error> = sqlx::query_as(
        "SELECT mode, cohort::text[] AS cohort, day_minutes, month_minutes, teacher_month_minutes, spatius_children_ok,
                updated_at, updated_by, swept_at FROM public.classroom_config WHERE id = 1",
    )
    .fetch_optional(db)
    .await;
    match row.map_err(DbError::from) {
        Ok(row) => Ok(Ok(row)),
        Err(error) if error.sqlstate().as_deref() == Some("42P01") => Ok(Err(())),
        Err(error) => Err(error),
    }
}

/// `describe()`: the whole admin page.
async fn describe(db: &Db) -> Result<Value, DbError> {
    let Ok(row) = switch(db).await? else {
        return Ok(json!({ "tables": false }));
    };
    let ids = row
        .as_ref()
        .map(|row| row.cohort.as_slice())
        .unwrap_or_default();
    let people: Vec<(String, Option<String>)> = if ids.is_empty() {
        Vec::new()
    } else {
        sqlx::query_as(r#"SELECT id::text, email FROM "Profile" WHERE id = ANY($1::uuid[])"#)
            .bind(ids)
            .fetch_all(db)
            .await?
    };
    // Four at a time: the pool has eight places.
    let (use_now, sessions, likeness, failed) = tokio::try_join!(
        used(db),
        last_sessions(db, DbTime::now()),
        requested(db),
        failed_reports(db),
    )?;
    let (flags, consents, pictures, voices) =
        tokio::try_join!(flagged(db), consented(db), rooms(db), voices(db))?;
    // Any error here is `null` on the page.
    let orphans = pending_voice_deletions(db).await.ok();
    let deletions = pending_likeness_deletions(db).await?;

    let cohort: Vec<Value> = ids
        .iter()
        .map(|id| {
            let person = people.iter().find(|person| &person.0 == id);
            json!({ "id": id, "email": person.and_then(|person| person.1.as_deref()) })
        })
        .collect();
    let row = row.as_ref();
    let (count, micro, seconds) = sessions;
    let cost = js_compat::number::round(micro as f64 / 10_000.0) / 100.0;
    let minutes = js_compat::number::round(seconds as f64 / 60.0);
    let likeness: Vec<Value> = likeness
        .iter()
        .map(|a| {
            json!({
                "avatarId": a.id, "avatarName": a.name, "teacher": a.teacher, "email": a.email,
                "photoUrl": consents.get(&a.id).or(a.photo.as_ref()),
                "status": a.status, "spatiusAvatarId": a.spatius, "consentAt": a.consent_at,
            })
        })
        .collect();
    let deletions: Vec<Value> = deletions
        .iter()
        .map(|d| {
            json!({ "spatiusAvatarId": d.spatius_avatar_id, "reason": d.reason, "queuedAt": DbTime::from(d.queued_at) })
        })
        .collect();
    let voices: Vec<Value> = voices
        .iter()
        .map(|v| {
            json!({ "teacherProfileId": v.teacher_id, "status": v.status, "at": v.at, "teacher": v.teacher, "email": v.email })
        })
        .collect();
    let pictures: Vec<Value> = pictures
        .iter()
        .map(|b| {
            json!({
                "id": b.id, "status": b.status, "removedBy": b.removed_by, "at": b.at, "teacher": b.teacher, "email": b.email,
                "thumbUrl": uploaded_room_url(&b.id, RoomSize::Thumb),
            })
        })
        .collect();
    let failed: Vec<Value> = failed
        .iter()
        .map(|(id, started, avatar)| json!({ "sessionId": id, "startedAt": started, "avatar": avatar }))
        .collect();
    let flags: Vec<Value> = flags.iter().map(flag).collect();

    Ok(json!({
        "tables": true,
        "mode": row.map_or("off", |r| r.mode.as_str()),
        "cohort": cohort,
        "dayMinutes": row.map_or(300, |r| r.day_minutes),
        "monthMinutes": row.map_or(3000, |r| r.month_minutes),
        "teacherMonthMinutes": row.map_or(600, |r| r.teacher_month_minutes),
        "spatiusChildrenOk": row.is_some_and(|r| r.spatius_children_ok),
        "updatedAt": row.and_then(|r| at(r.updated_at)),
        "updatedBy": row.and_then(|r| r.updated_by.as_deref()),
        "sweptAt": row.and_then(|r| at(r.swept_at)),
        "use": { "todayMinutes": use_now.day_minutes, "monthMinutes": use_now.month_minutes },
        "last31Days": { "sessions": count, "costUsd": cost, "minutes": minutes },
        "likeness": likeness,
        "deletions": deletions,
        "voices": voices,
        "voicesAwaitingDeletion": orphans,
        "rooms": pictures,
        "failedReports": failed,
        "flagged": flags,
    }))
}

fn flag(f: &FlagRow) -> Value {
    let learner = match f.kind.as_deref() {
        None => "teacher test".to_owned(),
        Some("child") => {
            let year = f
                .birth_year
                .map_or("null".to_owned(), |year| year.to_string());
            format!("child, born {year}")
        }
        Some(_) => "adult".to_owned(),
    };
    let reply: Vec<&str> = [&f.support, &f.reply]
        .into_iter()
        .filter_map(|text| text.as_deref())
        .filter(|text| !text.is_empty())
        .collect();
    json!({
        "sessionId": f.session, "at": f.at, "avatar": f.avatar, "teacher": f.teacher, "teacherEmail": f.email,
        "learner": learner, "said": f.said.as_deref().unwrap_or_default(), "reply": reply.join(" "),
    })
}

// ── PUT ─────────────────────────────────────────────────────────────────────────────────────────────────────────────

const SET_MODE: &str = "INSERT INTO public.classroom_config (id, mode, updated_at, updated_by) VALUES (1, $1, now(), $2)
    ON CONFLICT (id) DO UPDATE SET mode = EXCLUDED.mode, updated_at = now(), updated_by = EXCLUDED.updated_by";

/// The `PUT` after its body is read. Missing classroom tables are 503 `not_configured`.
async fn change(db: &Db, admin: &str, put: Put) -> Result<Response, Fail> {
    if let Err(error) = write(db, admin, put).await {
        return Err(match error {
            Write::Stale => not_configured(),
            Write::Db(error) if error.sqlstate().as_deref() == Some("42P01") => not_configured(),
            Write::Db(error) => error.into(),
        });
    }
    reset_classroom_config_cache();
    Ok(page(describe(db).await?))
}

fn not_configured() -> Fail {
    Fail::Code(ApiError::new(
        code!("not_configured"),
        StatusCode::SERVICE_UNAVAILABLE,
    ))
}

enum Write {
    /// A change to an open mode while the sweep does not run.
    Stale,
    Db(DbError),
}

impl From<DbError> for Write {
    fn from(error: DbError) -> Self {
        Self::Db(error)
    }
}

impl From<sqlx::Error> for Write {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(error.into())
    }
}

async fn write(db: &Db, admin: &str, put: Put) -> Result<(), Write> {
    let off = put.mode.as_deref() == Some("off");
    // The kill switch needs no read: one statement, first, whatever follows or fails.
    if off {
        sqlx::query(SET_MODE)
            .bind("off")
            .bind(admin)
            .execute(db.one_write())
            .await?;
        reset_classroom_config_cache();
    }
    let current: Option<String> =
        sqlx::query_scalar("SELECT mode FROM public.classroom_config WHERE id = 1")
            .fetch_optional(db)
            .await?;
    let open = put.mode.filter(|_| !off);
    if open.is_some() && open != current && !classroom_sweep_is_fresh(db).await {
        return Err(Write::Stale);
    }
    let ids = match put.cohort {
        None => None,
        Some(entries) => Some(found(db, &entries).await?),
    };
    let admin = admin.to_owned();
    let (day, month, teacher_month, children) =
        (put.day, put.month, put.teacher_month, put.children);
    db.transaction_with(TxOptions::default(), move |tx| {
        Box::pin(async move {
            if let Some(ids) = ids {
                sqlx::query("UPDATE public.classroom_config SET cohort = $1::uuid[] WHERE id = 1")
                    .bind(ids)
                    .execute(&mut **tx)
                    .await?;
            }
            for (sql, value) in [
                (
                    "UPDATE public.classroom_config SET day_minutes = $1 WHERE id = 1",
                    day,
                ),
                (
                    "UPDATE public.classroom_config SET month_minutes = $1 WHERE id = 1",
                    month,
                ),
                (
                    "UPDATE public.classroom_config SET teacher_month_minutes = $1 WHERE id = 1",
                    teacher_month,
                ),
            ] {
                if let Some(value) = value {
                    sqlx::query(sql).bind(value).execute(&mut **tx).await?;
                }
            }
            if let Some(children) = children {
                sqlx::query(
                    "UPDATE public.classroom_config SET spatius_children_ok = $1 WHERE id = 1",
                )
                .bind(children)
                .execute(&mut **tx)
                .await?;
            }
            if let Some(mode) = open {
                sqlx::query(SET_MODE)
                    .bind(mode)
                    .bind(admin)
                    .execute(&mut **tx)
                    .await?;
            }
            Ok::<_, DbError>(())
        })
    })
    .await?;
    Ok(())
}

/// The accounts the entries name. An address matches as it is stored; what names nobody is left out.
async fn found(db: &Db, entries: &[String]) -> Result<Vec<String>, DbError> {
    if entries.is_empty() {
        return Ok(Vec::new());
    }
    let (ids, emails): (Vec<&str>, Vec<&str>) = entries
        .iter()
        .map(String::as_str)
        // No row holds a NUL.
        .filter(|entry| !entry.contains('\0'))
        .partition(|entry| is_uuid(entry, true));
    let found = sqlx::query_scalar(
        r#"SELECT id::text FROM "Profile" WHERE email = ANY($1) OR id = ANY($2::uuid[])"#,
    )
    .bind(emails)
    .bind(ids)
    .fetch_all(db)
    .await?;
    Ok(found)
}

// ── POST ────────────────────────────────────────────────────────────────────────────────────────────────────────────

fn refused() -> Fail {
    Fail::Code(ApiError::new(code!("invalid_input"), StatusCode::CONFLICT))
}

fn unknown() -> Fail {
    Fail::Code(ApiError::new(code!("not_found"), StatusCode::NOT_FOUND))
}

/// One action of the page, then the page. No row holds a NUL, so an id with one names nothing.
async fn act(cx: &Cx, lines: &SessionVoice, admin: &str, action: Action) -> Result<Response, Fail> {
    let db = &cx.db;
    match action {
        Action::LikenessDeleted { spatius } => {
            if !spatius.contains('\0') {
                mark_likeness_deleted(db, &spatius, admin).await?;
            }
        }
        Action::BackgroundRemove { background } => {
            if !background.contains('\0') {
                take_down(db, admin, background).await?;
            }
        }
        Action::VoiceRemove { teacher } => {
            let account: Option<String> = if teacher.contains('\0') {
                None
            } else {
                sqlx::query_scalar(
                    r#"SELECT "profileId"::text FROM "TeacherProfile" WHERE id = $1"#,
                )
                .bind(&teacher)
                .fetch_optional(db)
                .await?
            };
            let account = account.ok_or_else(unknown)?;
            let by = DeletedBy::Admin {
                actor: admin.to_owned(),
            };
            delete_own_voice(cx, lines, &teacher, &account, by).await?;
        }
        Action::RetryReport { session } => {
            if !session.contains('\0') {
                let reset = sqlx::query(
                    r#"UPDATE "ClassroomSession" SET "feedbackStatus" = 'pending', "feedbackAttempts" = 0, "updatedAt" = $2
                        WHERE id = $1 AND "feedbackStatus" = 'failed'"#,
                )
                .bind(&session)
                .bind(DbTime::now())
                .execute(db.one_write())
                .await?;
                // Only a report this reset.
                if reset.rows_affected() > 0 {
                    build_feedback(cx, &session, DbTime::now()).await?;
                }
            }
        }
        Action::LikenessReady { avatar, spatius } => {
            if let Some(message) = ready(db, &avatar, &spatius).await? {
                // A mail that does not leave changes nothing in the answer.
                send_mail(cx, &message).await;
            }
        }
    }
    Ok(page(describe(db).await?))
}

/// A takedown: the picture stops being served at once. Who took it down is on the audit chain, the teacher its subject.
async fn take_down(db: &Db, admin: &str, background: String) -> Result<(), DbError> {
    let admin = admin.to_owned();
    db.transaction(move |tx| {
        Box::pin(async move {
            let owner: Option<String> = sqlx::query_scalar(
                r#"SELECT t."profileId"::text FROM "ClassroomBackground" b JOIN "TeacherProfile" t ON t.id = b."teacherProfileId" WHERE b.id = $1"#,
            )
            .bind(&background)
            .fetch_optional(&mut **tx)
            .await?;
            let done = sqlx::query(
                r#"UPDATE "ClassroomBackground" SET status = 'removed', "removedBy" = 'admin', "removedAt" = $2 WHERE id = $1 AND status = 'ok'"#,
            )
            .bind(&background)
            .bind(DbTime::now())
            .execute(&mut **tx)
            .await?;
            if let Some(owner) = owner.filter(|_| done.rows_affected() > 0) {
                let detail = json!({ "backgroundId": background });
                let row = AuditInput {
                    actor_type: ActorType::Admin,
                    actor_id: Some(&admin),
                    actor_ip: None,
                    action: "classroom.background.removed",
                    subject_type: SubjectType::Profile,
                    subject_id: &owner,
                    detail: &detail,
                    legal_basis: None,
                };
                append_audit(tx, row).await?;
            }
            Ok(())
        })
    })
    .await
}

/// `likeness-ready`: the checks, the mark, and the mail to send when the teacher has an address.
async fn ready(db: &Db, avatar: &str, spatius: &str) -> Result<Option<MailMessage>, Fail> {
    if avatar.contains('\0') {
        return Err(unknown());
    }
    let row: Option<(String, String, Option<String>)> = sqlx::query_as(
        r#"SELECT a."customStatus", t."fullName", p.email
             FROM "ClassroomAvatar" a JOIN "TeacherProfile" t ON t.id = a."teacherProfileId" JOIN "Profile" p ON p.id = t."profileId"
            WHERE a.id = $1"#,
    )
    .bind(avatar)
    .fetch_optional(db)
    .await?;
    let (status, name, email) = row.ok_or_else(unknown)?;
    // A teacher's own likeness only: a library avatar's id is shared by every class that picked it.
    if status != "requested" || library_avatar_by_id(spatius).is_some() {
        return Err(refused());
    }
    // An id let go before, deleted or not, is never given out again.
    let gone: i32 = sqlx::query_scalar(
        "SELECT count(*)::int FROM public.classroom_likeness_deletion WHERE spatius_avatar_id = $1",
    )
    .bind(spatius)
    .fetch_one(db)
    .await?;
    if gone > 0 {
        return Err(refused());
    }
    // Only while it is still requested: a teacher who withdrew a moment ago is never marked ready.
    let marked = sqlx::query(
        r#"UPDATE "ClassroomAvatar" SET "customStatus" = 'ready', "spatiusAvatarId" = $2, "updatedAt" = $3
            WHERE id = $1 AND "customStatus" = 'requested'"#,
    )
    .bind(avatar)
    .bind(spatius)
    .bind(DbTime::now())
    .execute(db.one_write())
    .await;
    let marked = match marked.map_err(DbError::from) {
        Ok(done) => done.rows_affected(),
        // Another avatar holds the id.
        Err(error) if error.sqlstate().as_deref() == Some("23505") => return Err(refused()),
        Err(error) => return Err(error.into()),
    };
    if marked == 0 {
        return Err(refused());
    }
    Ok(email
        .filter(|email| !email.is_empty())
        .map(|email| ready_mail(email, &name)))
}

/// This escapes `'` too, unlike the layout's own.
fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

/// The classroom is eno.vn's, and a teacher-facing mail speaks both languages.
fn ready_mail(to: String, name: &str) -> MailMessage {
    let name = escape_html(name);
    let body_html = format!(
        "<p>Hi {name},</p><p>Your 3D avatar is ready. Open eno Classroom to switch your class to it.</p>\
         <p>Chào {name},</p><p>Avatar 3D của bạn đã sẵn sàng. Mở eno Classroom để chuyển lớp của bạn sang avatar này.</p>"
    );
    let url = format!("{TEACHER_SURFACE_ORIGIN}/classroom");
    let html = render_brand_email(&BrandEmail {
        preheader: "Your own face is ready in eno Classroom · Khuôn mặt của bạn đã sẵn sàng trong eno Classroom",
        body_html: &body_html,
        origin: TEACHER_SURFACE_ORIGIN,
        cta: Some(("Open eno Classroom · Mở eno Classroom", &url)),
        ..BrandEmail::default()
    });
    MailMessage {
        to,
        subject: "Your 3D avatar is ready · Avatar 3D của bạn đã sẵn sàng".to_owned(),
        html,
        ..MailMessage::default()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
#[path = "admin_classroom_tests.rs"]
mod tests;
