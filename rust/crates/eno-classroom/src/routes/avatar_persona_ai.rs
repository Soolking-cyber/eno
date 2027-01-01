//! `src/app/api/classroom/avatar/persona-ai/route.ts`; unit `area:classroom#1`, note `area-classroom-1.md`.
//!
//! "Write with AI": a persona and a greeting from the teacher's own profile. The answer is a draft, nothing of it is saved. ⛔ The consent
//! is on record before anything leaves for the model, as counts and never a word of the text.

#![warn(unused, clippy::all, clippy::todo)]

use std::{
    sync::{Arc, LazyLock, OnceLock},
    time::Duration,
};

use axum::{Router, http::StatusCode, response::Response};
use eno_ai::{
    claude_first::{AiEnv, GoogleGenAI},
    gemini::GeminiClients,
};
use eno_base::{errors::NoticeChanged, log::log_warn};
use eno_core::cx::{Cx, Error};
use eno_db::{Db, DbError, DbTime, sqlx};
use eno_guard::{ApiError, Limit, RateLimiter, code, exports};
use eno_session::admin::Account;
use eno_teachers::bio_context::{TeacherBioRequest, teacher_bio_request};
use eno_trust::ai_guard::charge_ai_teacher_reserve;
use serde_json::{Map, Value, json};
use tokio::{sync::Semaphore, task::spawn_blocking};
use uuid::Uuid;

use super::me::{Asked, DAY, Door, HOUR, Refusal, log_failure, no_store, strict};
use crate::{
    audit::{classroom_audit_alone, notice_sha},
    guards::{Open, require_teacher},
    http::read_capped,
    notices::{PERSONA_AI_NOTICE_VERSION, persona_ai_notice_body},
    persona::{AVATAR_NAME_MAX, PERSONA_MAX, clean_text, parse_traits},
    persona_ai::{PersonaDraft, PersonaRequest, draft_persona},
};

const MAX_BODY: usize = 8_000;
const PER_HOUR: Limit = strict("classroom-persona", 10, HOUR);
const PER_DAY: Limit = strict("classroom-persona-day", 30, DAY);
/// Of the whole classroom.
const ALL: Limit = strict("classroom-persona-global", 500, DAY);
/// Longer than any request lasts.
const BUSY: Duration = Duration::from_secs(90);

static NOTICE_SHA: LazyLock<String> = LazyLock::new(|| notice_sha(persona_ai_notice_body()));

/// Who reads a profile at one time (DECISIONS-2 28).
static READERS: Semaphore = Semaphore::const_new(2);

pub fn routes() -> Router<Cx> {
    let door = Door::new("/api/classroom/avatar/persona-ai");
    // One for the process.
    let ai = Arc::<OnceLock<GeminiClients>>::default();
    let post = door.account(None, move |asked| write(ai.clone(), asked));
    Router::new().route(door.path, exports().post(post).done())
}

fn unavailable() -> Refusal {
    let code = code!("ai_unavailable");
    ApiError::new(code, StatusCode::SERVICE_UNAVAILABLE).into()
}

/// Without a time to wait, unlike the limit of `route()`.
fn spent() -> Refusal {
    ApiError::new(code!("rate_limited"), StatusCode::TOO_MANY_REQUESTS).into()
}

/// What the teacher asked for; the facts of the profile are read later.
struct Wish {
    teacher: String,
    me: Uuid,
    body: Map<String, Value>,
}

async fn write(
    ai: Arc<OnceLock<GeminiClients>>,
    asked: Asked<Account>,
) -> Result<Response, Refusal> {
    let (cx, me) = (asked.cx, asked.me.id);
    let ai = ai.get_or_init(|| GeminiClients::new(AiEnv::new(cx.config.clone())));
    let ai = ai.get_gemini_vertex().ok_or_else(unavailable)?.clone();
    let teacher = require_teacher(&cx, me, Open::Checked).await?.id;
    let body = read_capped(asked.request, MAX_BODY).await?;
    if body.get("notice").and_then(Value::as_str) != Some(PERSONA_AI_NOTICE_VERSION) {
        let changed = NoticeChanged::new("classroom_persona");
        return Ok(no_store(StatusCode::CONFLICT, changed));
    }
    let wish = Wish { teacher, me, body };
    let db = cx.db.clone();
    // The lock is given back and a draft that was paid for ends, also when the visitor leaves.
    db.run_to_end(async move { one_at_a_time(&cx, ai, wish).await })
        .await
}

fn stopped(error: impl std::fmt::Display) -> Error {
    Error::Other(error.to_string())
}

fn random_id() -> Result<Uuid, Error> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(stopped)?;
    Ok(uuid::Builder::from_random_bytes(bytes).into_uuid())
}

/// ⛔ A second tap while the first still runs is refused before it costs anything.
async fn one_at_a_time(cx: &Cx, ai: GoogleGenAI, wish: Wish) -> Result<Response, Refusal> {
    let key = format!("classroom-persona:busy:{}", wish.me);
    let token = random_id()?.to_string();
    if !cx.db.kv().set_if_absent(&key, &token, Some(BUSY)).await? {
        return Err(spent());
    }
    let done = charge_and_ask(cx, ai, wish).await;
    if let Err(error) = give_back(&cx.db, &key, &token).await {
        log_failure("classroom.persona.unlock", error.to_string(), &[]);
    }
    done
}

/// ⛔ In one statement and only while the lock holds this request's own token: one that ran past its time never takes the lock of a later one.
async fn give_back(db: &Db, key: &str, token: &str) -> Result<(), DbError> {
    let own = sqlx::query("DELETE FROM public.kv_store WHERE key = $1 AND value = $2");
    let own = own.bind(key).bind(Value::from(token));
    own.execute(db.one_write()).await?;
    Ok(())
}

/// ⛔ One after another: a refused attempt counts too, so an account at its end must not reach the counters of everybody.
async fn charge(db: &Db, me: Uuid) -> Result<(), Refusal> {
    let me = me.to_string();
    for limit in [&PER_HOUR, &PER_DAY] {
        if !db.check(limit, &me).await.allowed {
            return Err(spent());
        }
    }
    if db.check(&ALL, "all").await.allowed && charge_ai_teacher_reserve(db).await {
        Ok(())
    } else {
        Err(unavailable())
    }
}

/// The columns the bio route's reader looks at: never the name, a phone, an email, a photo, a video or the CV. ⛔ `teachAreas` is always a
/// list, which tells the reader that the row is in today's shape.
const PROFILE: &str = r#"SELECT jsonb_build_object(
      'livesIn', "livesIn", 'currentCity', "currentCity", 'currentProvince', "currentProvince",
      'currentDistrictKey', "currentDistrictKey", 'teachAreas', coalesce("teachAreas", '{}'), 'jobTypes', "jobTypes",
      'subjects', subjects, 'teachLanguages', "teachLanguages", 'ageGroups', "ageGroups",
      'experienceBand', "experienceBand", 'experience', experience,
      'degreeLevel', "degreeLevel", 'degreeMajor', "degreeMajor", 'degreeInstitution', "degreeInstitution", 'degreeYear', "degreeYear",
      'certificates', certificates, 'nationality', nationality, 'englishLevel', "englishLevel",
      'languages', languages, 'headline', headline, 'bio', bio)
    FROM "TeacherProfile" WHERE id = $1"#;

/// `Label: value`, and last the teacher's own words about themselves.
async fn facts_of(db: &Db, teacher: &str) -> Result<Vec<String>, Refusal> {
    let row: Option<Value> = sqlx::query_scalar(PROFILE)
        .bind(teacher)
        .fetch_optional(db)
        .await?;
    let row = row.unwrap_or_else(|| json!({}));
    let place = READERS.acquire().await.map_err(stopped)?;
    let this_year = DbTime::now().as_utc().year();
    let read = spawn_blocking(move || {
        let _place = place;
        teacher_bio_request(&row, this_year)
    });
    let TeacherBioRequest {
        mut facts, own_bio, ..
    } = read.await.map_err(stopped)?;
    if !own_bio.is_empty() {
        facts.push(format!("About (the teacher's own words): {own_bio}"));
    }
    Ok(facts)
}

/// Wrong types are empty or the usual, never an error.
fn request_of(body: &Map<String, Value>, facts: Vec<String>) -> PersonaRequest {
    let part = |name| body.get(name).unwrap_or(&Value::Null);
    let text = |name, most: i64| clean_text(part(name), usize::try_from(most).unwrap_or(0));
    PersonaRequest {
        avatar_name: text("name", AVATAR_NAME_MAX).replace('\n', " "),
        traits: parse_traits(part("traits")),
        facts,
        own_text: text("persona", PERSONA_MAX),
    }
}

async fn charge_and_ask(cx: &Cx, ai: GoogleGenAI, wish: Wish) -> Result<Response, Refusal> {
    charge(&cx.db, wish.me).await?;
    let facts = facts_of(&cx.db, &wish.teacher).await?;
    let request = request_of(&wish.body, facts);
    let consent = json!({
        "notice": PERSONA_AI_NOTICE_VERSION,
        "noticeSha": *NOTICE_SHA,
        "facts": request.facts.len(),
        "ownText": !request.own_text.is_empty(),
    });
    let action = "classroom.persona.consent";
    // ⛔ Without this row nothing leaves.
    let written = classroom_audit_alone(&cx.db, &wish.me.to_string(), action, consent).await;
    if let Err(error) = written {
        log_failure("classroom.persona.audit", error.to_string(), &[]);
        return Err(unavailable());
    }
    let (message, detail) = match draft_persona(&ai, &request).await {
        PersonaDraft::Ok { persona, greeting } => {
            let draft = json!({ "persona": persona, "greeting": greeting });
            return Ok(no_store(StatusCode::OK, draft));
        }
        PersonaDraft::Model { calls } => (
            "[classroom] persona draft: no answer",
            json!({ "calls": calls }),
        ),
        PersonaDraft::Rejected { reason, calls } => (
            "[classroom] persona draft refused",
            json!({ "reason": reason, "calls": calls }),
        ),
    };
    let detail = detail.as_object().cloned().unwrap_or_default();
    log_warn(message, detail);
    Err(ApiError::new(code!("ai_failed"), StatusCode::BAD_GATEWAY).into())
}
