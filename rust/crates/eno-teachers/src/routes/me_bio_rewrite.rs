//! `src/app/api/teachers/me/bio-rewrite/route.ts`; unit `area:teachers#1`, note `area-teachers-1.md`.
//!
//! `POST {t, notice, lang, shown}`: "Improve with AI" under the teacher's About text. Nothing of the answers or the text is stored or
//! logged. ⛔ The consent is on record before anything leaves for the model, and a failure never hands the teacher's own text back.

#![warn(unused, clippy::all, clippy::todo)]

use std::{
    sync::{Arc, LazyLock, OnceLock},
    time::Duration,
};

use axum::{
    Router,
    extract::Request,
    http::{HeaderMap, HeaderName, StatusCode, header},
    response::Response,
};
use eno_ai::{
    ai_retry::ai_error_status,
    claude_first::{AiEnv, AiRecipient, GoogleGenAI, ai_recipient},
    gemini::GeminiClients,
};
use eno_base::{
    consent_value::is_native_ua,
    languages::LANGUAGE_CODES,
    log::{ErrorInfo, log_error, log_warn},
};
use eno_core::cx::{Cx, Error};
use eno_db::{DbError, DbTime, TxOptions, sqlx};
use eno_guard::{ApiError, ClientIp, ErrorCode, Limit, RateLimiter, code, exports};
use eno_listings::teachers_search_floor::word_count;
use eno_session::admin::Profile;
use eno_trust::{
    ai_guard::charge_ai_teacher_reserve,
    compliance_audit::{ActorType, AuditInput, SubjectType, append_audit},
};
use js_compat::{
    text::{trim, utf16_len},
    value::to_text,
};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use tokio::{runtime::Handle, sync::Semaphore, task::spawn_blocking};
use uuid::Uuid;

use super::{
    dm_quota::visitor,
    me_draft::{NoJson, json_by_hand},
    video::{Door, Refusal, not_stored},
};
use crate::{
    bio_ai::{BioFallback, BioRewrite, rewrite_teacher_bio},
    bio_context::{BIO_OWN_TEXT_MIN, TeacherBioRequest, teacher_bio_request},
    bio_notice::{TEACHER_BIO_NOTICE_VERSION, bio_notice_body},
};

const HOUR: i32 = 3600;
const DAY: i32 = 24 * HOUR;

const fn strict(bucket: &'static str, max: i32, window_sec: i32) -> Limit {
    Limit {
        bucket,
        max,
        window_sec,
        strict: true,
    }
}

const PER_HOUR: Limit = strict("teacher-bio", 10, HOUR);
const PER_DAY: Limit = strict("teacher-bio-day", 30, DAY);
/// A connection's own cap: a few throwaway accounts on one must not spend the whole day of all teachers.
const PER_IP: Limit = strict("teacher-bio-ip", 100, DAY);
const ALL: Limit = strict("teacher-bio-global", 1000, DAY);
/// Longer than any request lasts.
const BUSY: Duration = Duration::from_secs(90);

/// `NOTICE_SHA`: of the English and Vietnamese words of the notice.
static NOTICE_SHA: LazyLock<String> = LazyLock::new(|| {
    let hash = Sha256::digest(bio_notice_body());
    hash.iter().take(8).map(|b| format!("{b:02x}")).collect()
});

/// Who reads the answers of a form at one time (DECISIONS-2 28).
static READERS: Semaphore = Semaphore::const_new(2);

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/teachers/me/bio-rewrite");
    // One for the process.
    let ai = Arc::<OnceLock<GeminiClients>>::default();
    let post = door.profile(None, move |cx, me, request| {
        rewrite(cx, ai.clone(), me, request)
    });
    Router::new().route(door.path, exports().post(post).done())
}

/// What the teacher asked, read and found good.
struct Asked {
    me: Uuid,
    ip: ClientIp,
    request: TeacherBioRequest,
    lang: String,
    /// The page's own hash of the words it showed.
    shown: Option<String>,
    host: String,
    native: bool,
}

async fn rewrite(
    cx: Cx,
    ai: Arc<OnceLock<GeminiClients>>,
    me: Profile,
    request: Request,
) -> Result<Response, Refusal> {
    let ai = ai.get_or_init(|| GeminiClients::new(AiEnv::new(cx.config.clone())));
    let ai = ai.get_gemini_vertex().ok_or(unavailable())?.clone();
    let (ip, headers) = (visitor(&request), request.headers().clone());
    let body = json_by_hand(request).await.map_err(|why| match why {
        NoJson::TooLarge => ApiError::too_large(),
        NoJson::Broken => ApiError::bad_request(),
    })?;
    let answers = body.get("t").filter(|t| t.is_object());
    let answers = answers.ok_or(ApiError::bad_request())?;
    if body.get("notice").and_then(Value::as_str) != Some(TEACHER_BIO_NOTICE_VERSION) {
        let changed = json!({ "error": "notice_changed", "notice": "bio" });
        return Ok(not_stored(StatusCode::CONFLICT, changed));
    }
    let too_short = ApiError::new(code!("too_short"), StatusCode::BAD_REQUEST);
    let own = answers.get("bio").and_then(Value::as_str);
    let own = utf16_len(trim(own.unwrap_or_default()));
    if i64::try_from(own).is_ok_and(|own| own < BIO_OWN_TEXT_MIN) {
        return Err(too_short.into());
    }
    let request = read_answers(answers.clone()).await?;
    // An About text that was only contact details, and no answers.
    if request.facts.is_empty() && request.own_bio.is_empty() {
        return Err(too_short.into());
    }
    let lang = to_text(body.get("lang"));
    let known = LANGUAGE_CODES.contains(&lang.as_str());
    let shown = to_text(body.get("shown"));
    let hash = shown.len() == 64
        && shown
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    let asked = Asked {
        me: me.id,
        ip,
        request,
        lang: if known { lang } else { "en".to_owned() },
        shown: hash.then_some(shown),
        host: header_text(&headers, header::HOST),
        native: is_native_ua(&header_text(&headers, header::USER_AGENT)),
    };
    let own = cx.clone();
    // What was sent has its result on record, and the lock is given back, also when the visitor leaves.
    cx.db
        .run_to_end(async move { one_at_a_time(&own, ai, asked).await })
        .await
}

fn unavailable() -> ApiError {
    let code = code!("ai_unavailable");
    ApiError::new(code, StatusCode::SERVICE_UNAVAILABLE)
}

/// `headers.get(name) ?? ''`: JavaScript reads each byte as a character.
fn header_text(headers: &HeaderMap, name: HeaderName) -> String {
    let value = headers.get(name).map(|value| value.as_bytes());
    let bytes = value.unwrap_or_default().iter();
    bytes.copied().map(char::from).collect()
}

fn stopped(error: impl std::fmt::Display) -> Error {
    Error::Other(error.to_string())
}

async fn read_answers(answers: Value) -> Result<TeacherBioRequest, Error> {
    let place = READERS.acquire().await.map_err(stopped)?;
    let this_year = DbTime::now().as_utc().year();
    let read = spawn_blocking(move || {
        let _place = place;
        teacher_bio_request(&answers, this_year)
    });
    read.await.map_err(stopped)
}

fn random_id() -> Result<Uuid, Error> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(stopped)?;
    Ok(uuid::Builder::from_random_bytes(bytes).into_uuid())
}

/// ⛔ A second tap while the first still runs is refused before it costs anything. The lock is owned: a request that ran past its time never
/// gives back the lock of a later one.
async fn one_at_a_time(cx: &Cx, ai: GoogleGenAI, asked: Asked) -> Result<Response, Refusal> {
    let (key, token) = (
        format!("teacher-bio:busy:{}", asked.me),
        random_id()?.to_string(),
    );
    if !cx.db.kv().set_if_absent(&key, &token, Some(BUSY)).await? {
        return Err(spent(code!("rate_limited")));
    }
    let done = charge_and_ask(cx, ai, asked).await;
    let kv = cx.db.kv();
    let given_back = async {
        // `kv.get<string>`: a value of another kind is not ours either.
        let held: Option<Value> = kv.get(&key).await?;
        if held.as_ref().and_then(Value::as_str) == Some(token.as_str()) {
            kv.delete(&key).await?;
        }
        Ok::<_, DbError>(())
    };
    if let Err(error) = given_back.await {
        let error = ErrorInfo {
            name: None,
            message: error.to_string(),
            stack: None,
        };
        let op = ("op".to_owned(), "teachers.bio.unlock".into());
        log_error(error, Map::from_iter([op]));
    }
    done
}

fn spent(code: ErrorCode) -> Refusal {
    ApiError::new(code, StatusCode::TOO_MANY_REQUESTS).into()
}

/// ⛔ One after another: a refused attempt counts too, so an account at its end must not reach the next counter. The account's own first,
/// those of everybody last, and theirs are never called "your limit".
async fn charge(cx: &Cx, asked: &Asked) -> Result<(), Refusal> {
    let (me, ClientIp(ip)) = (asked.me.to_string(), &asked.ip);
    for limit in [&PER_HOUR, &PER_DAY] {
        if !cx.db.check(limit, &me).await.allowed {
            return Err(spent(code!("rate_limited")));
        }
    }
    let open = cx.db.check(&PER_IP, ip).await.allowed
        && cx.db.check(&ALL, "all").await.allowed
        && charge_ai_teacher_reserve(&cx.db).await;
    if open {
        Ok(())
    } else {
        Err(unavailable().into())
    }
}

/// A row of the compliance log. It waits a second at most for the log's lock.
async fn audit(cx: &Cx, me: Uuid, action: &'static str, detail: Value) -> Result<(), DbError> {
    let options = TxOptions {
        wait: Duration::from_secs(1),
        ..TxOptions::default()
    };
    let write = cx.db.transaction_with(options, move |tx| {
        Box::pin(async move {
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
    });
    write.await
}

fn warn(message: &str, detail: Value) {
    let detail = match detail {
        Value::Object(detail) => detail,
        _ => Map::new(),
    };
    log_warn(message, detail);
}

async fn charge_and_ask(cx: &Cx, ai: GoogleGenAI, asked: Asked) -> Result<Response, Refusal> {
    charge(cx, &asked).await?;
    let read_id = random_id()?.to_string();
    let AiRecipient {
        recipient,
        location,
    } = ai_recipient(&AiEnv::new(cx.config.clone()));
    let lang = asked.lang.as_str();
    // Counts and flags of what is sent, never a word of it.
    let consent = json!({
        "readId": read_id,
        "notice": TEACHER_BIO_NOTICE_VERSION,
        "noticeSha": *NOTICE_SHA,
        "shownSha": asked.shown,
        "lang": lang,
        "translated": lang != "en" && lang != "vi",
        "edition": edition(cx),
        "host": asked.host,
        "native": asked.native,
        "recipient": recipient,
        "location": location,
        "facts": asked.request.facts.len(),
        "ownText": !asked.request.own_bio.is_empty(),
    });
    // ⛔ Without this row nothing leaves.
    if let Err(error) = audit(cx, asked.me, "teacher.bio.consent", consent).await {
        let name = format!("{:?}", error.kind());
        warn(
            "[teacher-bio] consent record failed",
            json!({ "name": name }),
        );
        return Err(unavailable().into());
    }
    let fallback = if lang == "vi" {
        BioFallback::Vietnamese
    } else {
        BioFallback::English
    };
    let (request, runtime) = (asked.request, Handle::current());
    // On a thread of its own: the answer is judged in there, and that may take a while.
    let written = spawn_blocking(move || {
        let now = || DbTime::now().millis();
        runtime.block_on(rewrite_teacher_bio(&ai, &request, fallback, now))
    });
    let written = written.await.map_err(stopped)?;
    let mut result = match &written {
        BioRewrite::Ok { bio, model, calls } => {
            json!({ "outcome": "ok", "model": model, "calls": calls, "words": word_count(Some(bio)) })
        }
        BioRewrite::Rejected { reason, calls } => {
            json!({ "outcome": "rejected", "reason": reason, "calls": calls })
        }
        BioRewrite::Model { calls, .. } => json!({ "outcome": "failed", "calls": calls }),
    };
    result["readId"] = read_id.into();
    // The text is sent by now: a row that fails must not cost the teacher the answer.
    if let Err(error) = audit(cx, asked.me, "teacher.bio.result", result).await {
        let name = format!("{:?}", error.kind());
        warn(
            "[teacher-bio] outcome record failed",
            json!({ "name": name }),
        );
    }
    // ⛔ The kind of a failure only: its message may quote the answer, which is the teacher's text.
    let why = match written {
        BioRewrite::Ok { bio, model, .. } => {
            let body = json!({ "bio": bio, "model": model });
            return Ok(not_stored(StatusCode::OK, body));
        }
        BioRewrite::Rejected { reason, calls } => json!({
            "failure": "rejected", "reason": reason, "calls": calls, "name": null, "status": null,
        }),
        BioRewrite::Model { calls, error } => json!({
            "failure": "model", "reason": null, "calls": calls, "name": error.name(), "status": ai_error_status(&error),
        }),
    };
    warn("[teacher-bio] no rewrite", why);
    Err(ApiError::new(code!("ai_failed"), StatusCode::BAD_GATEWAY).into())
}

/// `EDITION`: every other word is the services edition.
fn edition(cx: &Cx) -> &'static str {
    match cx.config.get("NEXT_PUBLIC_ENO_EDITION") {
        Some("marketplace") => "marketplace",
        _ => "services",
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// Printed by `oracle/db.ts` from the TypeScript.
    #[test]
    fn the_hash_of_the_notice() {
        assert_eq!(*NOTICE_SHA, "3caf56c21b121227");
    }
}
