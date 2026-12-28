//! `src/app/api/admin/teachers/photo-override/route.ts`; unit `area:admin-teachers#1`, note `area-admin-teachers-1.md`.
//!
//! "This photo is fine": an admin overturns an automated refusal of a teacher's profile photo, for that account only, by adding a row to
//! the audit chain. Only for a key this account was refused or asked about. Admins by their cookies only.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    net::IpAddr,
    sync::{Arc, OnceLock},
};

use axum::{
    Router,
    extract::{Request, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_core::{cx::Cx, supabase_server_fetch::SupabaseHttp};
use eno_db::{Db, DbError, sqlx};
use eno_guard::{ApiError, ClientIp, Json, code, exports, read_bytes};
use eno_session::admin::Caller;
use eno_trust::compliance_audit::{ActorType, AuditInput, SubjectType, append_audit};
use serde::Serialize;
use serde_json::{Value, json};

const PATH: &str = "/api/admin/teachers/photo-override";

/// TypeScript has no limit of its own here; Next cuts a longer body off, which then is no JSON.
const MAX_BODY: usize = 10 * 1024 * 1024;

type Auth = Arc<OnceLock<Result<Option<SupabaseHttp>, String>>>;

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let post = async move |State(cx): State<Cx>, request: Request| post(&cx, &auth, request).await;
    Router::new().route(PATH, exports().post(post).done())
}

/// `route({ auth: 'admin' })`: the gate comes before anything reads the body. The cookies of a renewed or ended session go on whatever
/// is answered.
async fn post(cx: &Cx, auth: &Auth, request: Request) -> Response {
    let Ok(Some(http)) = auth.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
        tracing::error!(
            op = "route.unhandled",
            path = PATH,
            "no sign-in with these settings"
        );
        return ApiError::internal().into_response();
    };
    let visitor = request.extensions().get::<ClientIp>();
    let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
    let caller = Caller::new(cx, http, request.headers(), visitor);
    let mut answer = match caller.admin().await {
        Some(admin) => override_photo(&cx.db, admin, request).await.into_response(),
        None => ApiError::not_admin().into_response(),
    };
    for cookie in caller.take_set_cookies() {
        answer.headers_mut().append(header::SET_COOKIE, cookie);
    }
    answer
}

#[derive(Debug, Serialize)]
struct Done {
    ok: bool,
}

async fn override_photo(db: &Db, admin: String, request: Request) -> Result<Json<Done>, ApiError> {
    // A body that cannot be read is `null` to TypeScript.
    let body = read_bytes(request, MAX_BODY).await.unwrap_or_default();
    let Some((profile_id, key)) = parse_input(&body) else {
        return Err(ApiError::bad_request());
    };
    let own = db.clone();
    let found = db
        .run_to_end(async move { write_override(&own, &admin, profile_id, key).await })
        .await
        .map_err(failed)?;
    if !found {
        return Err(ApiError::new(code!("not_found"), StatusCode::NOT_FOUND));
    }
    Ok(Json(Done { ok: true }))
}

/// What `route()` does with an error nobody caught.
fn failed(error: DbError) -> ApiError {
    tracing::error!(%error, op = "route.unhandled", path = PATH, method = "POST");
    ApiError::internal()
}

/// `{profileId, key}`, if both have their shape. Whatever is no text counts as an empty one. A body only JavaScript reads (a number beyond a
/// double, more than 128 levels) is refused like a broken one, also where TypeScript would write the override: decision 21.
fn parse_input(bytes: &[u8]) -> Option<(String, String)> {
    let body = js_compat::json::parse_bytes(bytes).unwrap_or(Value::Null);
    let text = |name: &str| body.get(name).and_then(Value::as_str).unwrap_or_default();
    let (profile_id, key) = (text("profileId"), text("key"));
    (is_profile_id(profile_id) && is_key(key)).then(|| (profile_id.to_owned(), key.to_owned()))
}

/// `/^[0-9a-f-]{36}$/`: not a check for a real UUID.
fn is_profile_id(text: &str) -> bool {
    text.len() == 36
        && text
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f' | b'-'))
}

/// `/^[A-Za-z0-9][A-Za-z0-9._-]{0,200}$/`
fn is_key(text: &str) -> bool {
    text.len() <= 201
        && text.starts_with(|c: char| c.is_ascii_alphanumeric())
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// Whether this account was refused or asked about this photo; if so, the override is written. The two are not one transaction, and a
/// second call writes a second row: as in TypeScript.
async fn write_override(
    db: &Db,
    admin: &str,
    profile_id: String,
    key: String,
) -> Result<bool, DbError> {
    let seen: Option<i64> = sqlx::query_scalar(
        r#"SELECT id FROM compliance_audit
           WHERE action IN ('teacher.photo.refused', 'teacher.photo.ask') AND "subjectType" = 'profile' AND "subjectId" = $1
             AND detail #> '{key}' = to_jsonb($2::text)
           LIMIT 1"#,
    )
    .bind(&profile_id)
    .bind(&key)
    .fetch_optional(db)
    .await?;
    if seen.is_none() {
        return Ok(false);
    }
    let admin = admin.to_owned();
    db.transaction(move |tx| {
        Box::pin(async move {
            let detail = json!({ "key": key });
            let row = AuditInput {
                actor_type: ActorType::Admin,
                actor_id: Some(&admin),
                actor_ip: None,
                action: "teacher.photo.override",
                subject_type: SubjectType::Profile,
                subject_id: &profile_id,
                detail: &detail,
                legal_basis: None,
            };
            append_audit(tx, row).await?;
            Ok::<_, DbError>(())
        })
    })
    .await?;
    Ok(true)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
#[path = "admin_teachers_photo_override_tests.rs"]
mod tests;
