//! `src/app/api/teachers/me/import/route.ts`; unit `area:teachers#2`, note `area-teachers-2.md`.
//!
//! `POST` with a CV: the model reads it, and the answers it holds go back to the form. Neither the file nor its text is kept. ⛔ Nothing of
//! the file or of the model's answer goes into a log or an error.

#![warn(unused, clippy::all, clippy::todo)]

use std::{
    sync::{
        Arc, LazyLock,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use axum::{
    Router,
    body::Bytes,
    extract::Request,
    http::{HeaderMap, StatusCode, header},
    response::Response,
};
use eno_ai::{
    ai_retry::ai_error_status,
    claude_first::{Ai, AiEnv, AiError, ai_recipient},
    gemini::GeminiClients,
};
use eno_base::{
    consent_value::is_native_ua, edition::Edition, languages::LANGUAGE_CODES, log::log_warn,
    mcp_read_capped::header_text,
};
use eno_core::cx::{Cx, Error};
use eno_db::{Db, DbError, TxOptions, sqlx};
use eno_guard::{ApiError, BodyFault, ErrorCode, Limit, RateLimiter, code, exports, read_bytes};
use eno_session::admin::Profile;
use eno_trust::{
    ai_guard::charge_ai_teacher_reserve,
    compliance_audit::{ActorType, AuditInput, SubjectType, append_audit},
};
use js_compat::text::{is_space, utf16_len};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{
    me::{report, teacher_profile_id, visitor},
    video::{Door, Refusal, not_stored},
};
use crate::{
    import_ai::{ImportInput, count_document_tokens, document_contents, read_teacher_document},
    import_file::{ImportFile, ImportFileError, ImportPixels, read_import_file},
    import_limits::{IMPORT_MAX_BYTES, IMPORT_MAX_TEXT_CHARS},
    import_map::{IMPORT_FIELDS, TeacherImport, map_teacher_import},
    import_notice::{IMPORT_NOTICE_PARTS, TEACHER_IMPORT_NOTICE_VERSION, notice_body},
    profile::{EMPTY_TEACHER, normalize_teacher_input},
};

mod form;
use form::{Field, Form};

const HOUR: Limit = strict("teacher-import", 6, 3600);
const DAY: Limit = strict("teacher-import-day", 20, 86_400);
/// A school's network fits in it.
const IP: Limit = strict("teacher-import-ip", 100, 86_400);
/// All accounts together.
const FEATURE: Limit = strict("teacher-import-global", 400, 86_400);

const fn strict(bucket: &'static str, max: i32, window_sec: i32) -> Limit {
    Limit {
        bucket,
        max,
        window_sec,
        strict: true,
    }
}

/// Each reading holds its upload, and may have a picture drawn anew.
const MAX_IN_FLIGHT: usize = 6;
/// A CV has a few thousand.
const MAX_INPUT_TOKENS: i64 = 40_000;
/// ⛔ A larger PDF whose tokens nobody could count is not read.
const UNCOUNTED_PDF_MAX_BYTES: usize = 2 * 1024 * 1024;
/// The file and the frame of the form.
const MAX_BODY: usize = IMPORT_MAX_BYTES + 64 * 1024;
/// For the whole body.
const BODY_DEADLINE: Duration = Duration::from_secs(60);
/// Longer than any reading.
const BUSY: Duration = Duration::from_secs(240);
/// A shorter text is no CV.
const MIN_LETTERS: usize = 40;

/// The words beside the button, for the record of the consent.
static NOTICE_SHA: LazyLock<String> = LazyLock::new(|| {
    let hash = Sha256::digest(notice_body(&IMPORT_NOTICE_PARTS));
    hash.iter().take(8).map(|b| format!("{b:02x}")).collect()
});

struct Desk<P> {
    /// The photo process (package P1). ⚠️ Nothing in the workspace implements it yet, so the server hands it in.
    pixels: P,
    clients: Arc<GeminiClients>,
    in_flight: AtomicUsize,
}

/// `clients` are the process's.
pub fn routes(
    pixels: impl ImportPixels + Send + 'static,
    clients: Arc<GeminiClients>,
) -> Router<Cx> {
    let door = Door::new("/api/teachers/me/import");
    let desk = Arc::new(Desk {
        pixels,
        clients,
        in_flight: AtomicUsize::new(0),
    });
    let post = door.profile(None, move |cx, me, request| {
        import(cx, me, request, Arc::clone(&desk))
    });
    Router::new().route(door.path, exports().post(post).done())
}

/// One of the few places, until it is dropped.
struct Place<'a>(&'a AtomicUsize);

impl<'a> Place<'a> {
    fn take(count: &'a AtomicUsize) -> Option<Self> {
        let more = |n| (n < MAX_IN_FLIGHT).then_some(n + 1);
        let taken = count.try_update(Ordering::AcqRel, Ordering::Acquire, more);
        // ⛔ Not `then_some`: a place made and not given out would give one back.
        taken.is_ok().then(|| Self(count))
    }
}

impl Drop for Place<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

const fn refuse(code: ErrorCode, status: StatusCode) -> ApiError {
    ApiError::new(code, status)
}

fn capacity() -> ApiError {
    refuse(code!("import_capacity"), StatusCode::SERVICE_UNAVAILABLE)
}

/// "Try again", and nobody is to blame.
fn failed(status: StatusCode) -> ApiError {
    refuse(code!("import_failed"), status)
}

/// `randomUUID()`
fn random_id() -> Result<String, Error> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(no_random)?;
    let id = uuid::Builder::from_random_bytes(bytes).into_uuid();
    Ok(id.to_string())
}

fn no_random(error: getrandom::Error) -> Error {
    Error::Other(error.to_string())
}

async fn import<P: ImportPixels + Send + 'static>(
    cx: Cx,
    me: Profile,
    request: Request,
    desk: Arc<Desk<P>>,
) -> Result<Response, Refusal> {
    let ai = desk.clients.get_gemini_vertex().map(Ai::as_judge);
    let ai = ai.ok_or(refuse(
        code!("import_unavailable"),
        StatusCode::SERVICE_UNAVAILABLE,
    ))?;
    // The import fills a new profile. A published one is edited by its teacher.
    if teacher_profile_id(&cx.db, me.id).await?.is_some() {
        return Err(refuse(code!("teacher_exists"), StatusCode::CONFLICT).into());
    }
    let own = cx.clone();
    // ⛔ To its end, also when the visitor has left: the lock, the place and the second half of the record would be lost.
    cx.db
        .run_to_end(async move {
            // ⛔ One reading at a time for each account, before the body is read: a second upload is refused unread.
            let (key, token) = (format!("teacher-import:busy:{}", me.id), random_id()?);
            if !own.db.kv().set_if_absent(&key, &token, Some(BUSY)).await? {
                let code = code!("import_busy");
                return Err(refuse(code, StatusCode::TOO_MANY_REQUESTS).into());
            }
            let answer = one_at_a_time(&own, &me, request, &desk, &ai).await;
            if let Err(error) = unlock(&own.db, &key, &token).await {
                report(&error, "teachers.import.unlock");
            }
            answer
        })
        .await
}

/// ⛔ Only its own lock: a later request may hold it by now.
async fn unlock(db: &Db, key: &str, token: &str) -> Result<(), DbError> {
    if db.kv().get::<Value>(key).await? == Some(token.into()) {
        db.kv().delete(key).await?;
    }
    Ok(())
}

async fn one_at_a_time<P: ImportPixels>(
    cx: &Cx,
    me: &Profile,
    request: Request,
    desk: &Desk<P>,
    ai: &Ai,
) -> Result<Response, Refusal> {
    let _place = Place::take(&desk.in_flight).ok_or(capacity())?;
    let (account, ip) = (me.id.to_string(), visitor(&request));
    let busy = StatusCode::TOO_MANY_REQUESTS;
    // ⛔ One after the other, the account's own first: a refused try counts too, and must not reach the next.
    for (limit, who, refusal) in [
        (&HOUR, &*account, refuse(code!("import_rate_hour"), busy)),
        (&DAY, &*account, refuse(code!("import_rate_day"), busy)),
        // Never "your limit": a school's network can reach it first.
        (&IP, &*ip.0, capacity()),
    ] {
        if !cx.db.check(limit, who).await.allowed {
            return Err(refusal.into());
        }
    }
    let headers = request.headers().clone();
    let body = body_in_time(request).await?;
    let kind = headers.get(header::CONTENT_TYPE);
    let kind = kind.map_or(&b""[..], |kind| kind.as_bytes());
    let form = Form::read(kind, &body).ok_or(ApiError::bad_request())?;
    if form.text("notice") != Some(TEACHER_IMPORT_NOTICE_VERSION) {
        let body = json!({ "error": "notice_changed", "notice": "import" });
        return Ok(not_stored(StatusCode::CONFLICT, body));
    }
    let input = input_of(&form, &desk.pixels).await?;
    // Once the file is known to be one: bad files cannot use up everybody's day.
    let open = cx.db.check(&FEATURE, "all").await.allowed;
    if !open || !charge_ai_teacher_reserve(&cx.db).await {
        return Err(capacity().into());
    }
    let page = Page::of(&form, &headers);
    drop((form, body));
    read_and_record(cx, me.id, input, &page, ai).await
}

/// ⛔ The time is for the whole body: one that trickles in must not hold the lock and a place.
async fn body_in_time(request: Request) -> Result<Bytes, Refusal> {
    let body = tokio::time::timeout(BODY_DEADLINE, read_bytes(request, MAX_BODY)).await;
    match body.map_err(|_| failed(StatusCode::REQUEST_TIMEOUT))? {
        Ok(body) => Ok(body),
        Err(BodyFault::TooLarge) => Err(too_big().into()),
        Err(_) => Err(Error::Other("the body was cut off".to_owned()).into()),
    }
}

fn too_big() -> ApiError {
    refuse(code!("import_size"), StatusCode::PAYLOAD_TOO_LARGE)
}

/// The document of the form, as the model may read it.
async fn input_of(form: &Form, pixels: &impl ImportPixels) -> Result<ImportInput, ApiError> {
    let too_long = || refuse(code!("import_too_long"), StatusCode::PAYLOAD_TOO_LARGE);
    let no_cv = || refuse(code!("import_type"), StatusCode::UNSUPPORTED_MEDIA_TYPE);
    if let Some(Field::File(file)) = form.get("file") {
        if file.len() > IMPORT_MAX_BYTES {
            return Err(too_big());
        }
        return match read_import_file(file.clone(), pixels).await {
            Ok(ImportFile::Pdf(file)) => Ok(ImportInput::Pdf(file)),
            Ok(ImportFile::Image(file)) => Ok(ImportInput::Image(file)),
            Err(ImportFileError::Locked) => Err(refuse(
                code!("import_locked"),
                StatusCode::UNPROCESSABLE_ENTITY,
            )),
            Err(ImportFileError::TooLong) => Err(too_long()),
            Err(ImportFileError::Type | ImportFileError::Empty) => Err(no_cv()),
            Err(ImportFileError::Unavailable) => Err(refuse(
                code!("import_capacity"),
                StatusCode::SERVICE_UNAVAILABLE,
            )),
        };
    }
    let text = form.text("text").ok_or(ApiError::bad_request())?;
    // Measured as the browser counted it: a form makes two characters of every line's end on its way.
    let text = text.replace("\r\n", "\n");
    if utf16_len(&text) > IMPORT_MAX_TEXT_CHARS {
        return Err(too_long());
    }
    let letters = text.chars().filter(|c| !is_space(*c)).map(char::len_utf16);
    if letters.sum::<usize>() < MIN_LETTERS {
        return Err(no_cv());
    }
    Ok(ImportInput::Text(text))
}

/// What the page says of itself, for the record of the consent.
struct Page {
    lang: &'static str,
    /// The page's own hash of the words it showed.
    shown: Option<String>,
    host: String,
    native: bool,
}

impl Page {
    fn of(form: &Form, headers: &HeaderMap) -> Self {
        let lang = form.text("lang");
        let known = LANGUAGE_CODES.iter().find(|known| lang == Some(**known));
        let is_hash = |text: &&str| {
            text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        };
        let agent = header_text(headers, "user-agent").unwrap_or_default();
        Self {
            lang: known.copied().unwrap_or("en"),
            shown: form.text("shown").filter(is_hash).map(str::to_owned),
            host: header_text(headers, "host").unwrap_or_default(),
            native: is_native_ua(&agent),
        }
    }
}

async fn read_and_record(
    cx: &Cx,
    me: Uuid,
    input: ImportInput,
    page: &Page,
    ai: &Ai,
) -> Result<Response, Refusal> {
    let read_id = random_id()?;
    let (kind, size) = match &input {
        ImportInput::Pdf(file) => ("pdf", file.len()),
        ImportInput::Image(file) => ("image", file.len()),
        ImportInput::Text(text) => ("text", text.len()),
    };
    let recipient = ai_recipient(&AiEnv::new(Arc::clone(&cx.config)));
    let consent = json!({
        "readId": read_id,
        "notice": TEACHER_IMPORT_NOTICE_VERSION,
        "noticeSha": *NOTICE_SHA,
        "shownSha": page.shown,
        "kind": kind,
        "lang": page.lang,
        "translated": !matches!(page.lang, "en" | "vi"),
        "edition": Edition::Marketplace.as_str(),
        "host": page.host,
        "native": page.native,
        "recipient": recipient.recipient,
        "location": recipient.location,
    });
    // ⛔ The record before the transfer, and before the count, which carries the file too: without the record nothing leaves.
    if let Err(error) = audit(&cx.db, me, "teacher.import.consent", consent).await {
        lost("[teacher-import] consent record failed", &error);
        return Err(failed(StatusCode::SERVICE_UNAVAILABLE).into());
    }
    let contents = document_contents(&input).map_err(no_random)?;
    drop(input);
    let result = |outcome: &str| json!({ "readId": read_id, "outcome": outcome });
    let stopped = async |outcome: &str| {
        let kept = audit(&cx.db, me, "teacher.import.result", result(outcome)).await;
        if let Err(error) = kept {
            report(&error, "teachers.import.result");
        }
    };
    match count_document_tokens(ai, &contents).await {
        // ⛔ A file nobody could count is not one without a limit.
        None if kind == "pdf" && size > UNCOUNTED_PDF_MAX_BYTES => {
            stopped("uncounted").await;
            return Err(failed(StatusCode::SERVICE_UNAVAILABLE).into());
        }
        Some(tokens) if tokens > MAX_INPUT_TOKENS => {
            stopped("too_long").await;
            let code = code!("import_too_long");
            return Err(refuse(code, StatusCode::PAYLOAD_TOO_LARGE).into());
        }
        _ => {}
    }
    let answer = match read_teacher_document(ai, &contents).await {
        Ok(answer) => answer,
        Err(error) => {
            stopped("failed").await;
            return Err(model_failure(&error).into());
        }
    };
    let raw = answer.raw;
    // The screens of its texts take a while. Never more at once than there are places.
    let mapped = tokio::task::spawn_blocking(move || answers(&raw, OffsetDateTime::now_utc()));
    let mapped = mapped
        .await
        .map_err(|_| Error::Other("the answer could not be mapped".to_owned()))?;
    let filled: Vec<&str> = match &mapped {
        Some((_, fields)) => fields.keys().map(String::as_str).collect(),
        None => Vec::new(),
    };
    let outcome = match &mapped {
        None => "not_cv",
        Some(_) if filled.is_empty() => "empty",
        Some(_) => "filled",
    };
    let mut result = result(outcome);
    result["model"] = answer.model.into();
    result["filled"] = json!(filled);
    // It has been read by now: a record that fails does not cost the teacher the answers.
    if let Err(error) = audit(&cx.db, me, "teacher.import.result", result).await {
        lost("[teacher-import] outcome record failed", &error);
    }
    let body = match mapped {
        Some((import, fields)) if !fields.is_empty() => json!({ "import": {
            "source": import.source,
            "fields": fields,
            "phone": import.phone,
            "skippedJobs": import.skipped_jobs,
        } }),
        _ => json!({ "import": null, "reason": outcome }),
    };
    Ok(not_stored(StatusCode::OK, body))
}

/// What the model read as the form's own answers, in the order of [`IMPORT_FIELDS`]. `None`: it is no CV.
fn answers(raw: &Value, now: OffsetDateTime) -> Option<(TeacherImport, Map<String, Value>)> {
    let import = map_teacher_import(raw, now)?;
    let object = |value| match value {
        Ok(Value::Object(map)) => map,
        _ => Map::new(),
    };
    let read = object(serde_json::to_value(&import.fields));
    // ⛔ As a whole body: one without its teach areas would be taken for the shape of before the redesign.
    let mut whole = object(serde_json::to_value(EMPTY_TEACHER));
    whole.extend(read.clone());
    let normal = normalize_teacher_input(&Value::Object(whole));
    let mut normal = object(serde_json::to_value(normal));
    let found = IMPORT_FIELDS
        .iter()
        .filter(|name| read.contains_key(**name));
    let fields = found
        .map(|name| {
            let value = normal.get_mut(*name).map(Value::take);
            ((*name).to_owned(), value.unwrap_or_default())
        })
        .collect();
    Some((import, fields))
}

/// ⛔ Its name and status only: the message can quote the answer, and the answer is the CV.
fn model_failure(error: &AiError) -> ApiError {
    let status = ai_error_status(error);
    let said = [("name", error.name().into()), ("status", status.into())];
    let said = said.map(|(name, value): (&str, Value)| (name.to_owned(), value));
    log_warn("[teacher-import] model failed", Map::from_iter(said));
    match status {
        Some(413) => refuse(code!("import_too_long"), StatusCode::PAYLOAD_TOO_LARGE),
        Some(400 | 422) => refuse(code!("import_unreadable"), StatusCode::UNPROCESSABLE_ENTITY),
        _ => failed(StatusCode::BAD_GATEWAY),
    }
}

/// `logWarn(message, { name })`
fn lost(message: &str, error: &DbError) {
    let name = Value::from(format!("{:?}", error.kind()));
    log_warn(message, Map::from_iter([("name".to_owned(), name)]));
}

async fn audit(db: &Db, me: Uuid, action: &'static str, detail: Value) -> Result<(), DbError> {
    let options = TxOptions {
        wait: Duration::from_secs(1),
        ..TxOptions::default()
    };
    db.transaction_with(options, move |tx| {
        Box::pin(async move {
            // The whole audit log has one lock: a reading waits for it a second, no longer.
            sqlx::query("SELECT set_config('lock_timeout', '1000ms', true)")
                .execute(&mut **tx)
                .await?;
            let me = me.to_string();
            let row = AuditInput {
                actor_type: ActorType::User,
                actor_id: Some(&me),
                actor_ip: None,
                action,
                subject_type: SubjectType::Profile,
                subject_id: &me,
                detail: &detail,
                legal_basis: None,
            };
            append_audit(tx, row).await
        })
    })
    .await
}

#[cfg(test)]
#[path = "me_import_tests.rs"]
mod tests;
