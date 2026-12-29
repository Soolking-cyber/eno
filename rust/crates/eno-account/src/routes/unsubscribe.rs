//! `src/app/api/unsubscribe/route.ts`; unit `area:unsubscribe#1`, note `area-unsubscribe-1.md`.
//!
//! The link in every mail that stops the mails. ⛔ The token is the only credential: who clicks is signed out, often in the mail program
//! itself, so there is no session and no limit here. `POST` acts; `GET`, which link scanners send too, only leads to the confirm page.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::{Arc, OnceLock};

use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_base::unsubscribe_token::UnsubscribeKey;
use eno_core::cx::Cx;
use eno_db::{Db, DbError, DbErrorKind, DbTime};
use eno_guard::{ApiError, BodyFault, Json, bare_500, code, exports, read_json_within};
use eno_teachers::publish::{OptIn, opt_in_writes};
use js_compat::url::{Query, encode_component};
use serde_json::{Value, json};
use url::Url;

const PATH: &str = "/api/unsubscribe";
/// The body of a mail program is 26 bytes, that of the page about 15.
const MAX_BODY: usize = 64 * 1024;
/// How often a withdrawal is tried against saves of the profile.
const ATTEMPTS: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum List {
    /// The weekly digest: whatever is no list of the others.
    Digest,
    TeacherMatches,
    /// Every mail about chats, under two names.
    Messages,
}

impl List {
    fn of(query: &Query) -> Self {
        match query.get("list") {
            Some("teacher-matches") => Self::TeacherMatches,
            Some("teacher-messages" | "messages") => Self::Messages,
            _ => Self::Digest,
        }
    }
}

pub fn routes() -> Router<Cx> {
    let key = Arc::new(OnceLock::new());
    let post = move |State(cx): State<Cx>, request: Request| {
        let key = key.get_or_init(|| UnsubscribeKey::from_env(|name| cx.config.get(name)));
        switch(cx.db, key.clone(), request)
    };
    Router::new().route(PATH, exports().get(confirm).post(post).done())
}

/// `new URL(req.url).searchParams`. [`Query::parse`] drops a question mark at the start, and the query may have one of its own.
fn query_of(request: &Request) -> Query {
    Query::parse(&format!("?{}", request.uri().query().unwrap_or_default()))
}

/// To the page that asks. The token is not looked at.
async fn confirm(State(cx): State<Cx>, request: Request) -> Response {
    let query = query_of(&request);
    let token = encode_component(query.get("token").unwrap_or_default());
    let list = match (List::of(&query), query.get("list")) {
        (List::TeacherMatches | List::Messages, Some(name)) => format!("&list={name}"),
        _ => String::new(),
    };
    let origin = cx.config.get("NEXT_PUBLIC_APP_URL");
    let origin = origin.unwrap_or("https://eno.vn");
    // Next reads the address once more, which also writes an apostrophe as `%27`.
    let to = Url::parse(&format!("{origin}/unsubscribe?token={token}{list}"));
    let Some(to) = to
        .ok()
        .and_then(|to| HeaderValue::from_str(to.as_str()).ok())
    else {
        tracing::error!("[unsubscribe] NEXT_PUBLIC_APP_URL is no address");
        return bare_500();
    };
    (StatusCode::TEMPORARY_REDIRECT, [(header::LOCATION, to)]).into_response()
}

async fn switch(db: Db, key: Option<UnsubscribeKey>, request: Request) -> Response {
    let query = query_of(&request);
    let Some(token) = query.get("token").filter(|token| !token.is_empty()) else {
        return ApiError::new(code!("missing_token"), StatusCode::BAD_REQUEST).into_response();
    };
    let opt_in = match wants_mail(request).await {
        Ok(opt_in) => opt_in,
        Err(refused) => return refused.into_response(),
    };
    let (list, token, own) = (List::of(&query), token.to_owned(), db.clone());
    // It goes on if the visitor leaves.
    let done = db.run_to_end(async move { set(&own, key.as_ref(), list, &token, opt_in).await });
    done.await.unwrap_or_else(|error: DbError| {
        tracing::error!(%error, "[unsubscribe] a switch was not saved");
        bare_500()
    })
}

/// `{"optIn":true}` only. ⛔ What is no JSON is the one click of a mail program (`List-Unsubscribe=One-Click`): it unsubscribes.
async fn wants_mail(request: Request) -> Result<bool, ApiError> {
    match read_json_within(request, MAX_BODY).await {
        Ok(body) => Ok(body.get("optIn").and_then(Value::as_bool).unwrap_or(false)),
        Err(BodyFault::Broken) => Ok(false),
        Err(fault) => Err(fault.or(code!("bad_request"))),
    }
}

fn done(opt_in: bool) -> Response {
    Json(json!({ "ok": true, "optIn": opt_in })).into_response()
}

fn invalid_token() -> Response {
    ApiError::new(code!("invalid_token"), StatusCode::NOT_FOUND).into_response()
}

async fn set(
    db: &Db,
    key: Option<&UnsubscribeKey>,
    list: List,
    token: &str,
    opt_in: bool,
) -> Result<Response, DbError> {
    let signed = key.and_then(|key| key.verify(token));
    match (list, signed) {
        (List::Digest, Some(profile)) => {
            let by_id = r#"UPDATE "Profile" SET "weeklyDigestOptIn" = $2, "updatedAt" = $3 WHERE id = $1::text::uuid"#;
            digest(db, by_id, profile, opt_in).await
        }
        // ⚠️ Links in old mails carry the stored token and must keep working. It goes when `Profile.unsubscribeToken` goes.
        (List::Digest, None) => {
            let by_token = r#"UPDATE "Profile" SET "weeklyDigestOptIn" = $2, "updatedAt" = $3 WHERE "unsubscribeToken" = $1"#;
            digest(db, by_token, token, opt_in).await
        }
        (_, None) => Ok(invalid_token()),
        // ⛔ Match mails are a consent to AI matching, which is given only where its notice is shown: in the teacher's profile.
        (List::TeacherMatches, Some(_)) if opt_in => {
            let refused = code!("resubscribe_in_profile");
            Ok(ApiError::new(refused, StatusCode::BAD_REQUEST).into_response())
        }
        (List::TeacherMatches, Some(profile)) => teacher_matches_off(db, profile).await,
        (List::Messages, Some(profile)) => {
            messages(db, profile, opt_in).await?;
            Ok(done(opt_in))
        }
    }
}

async fn digest(
    db: &Db,
    update: &'static str,
    who: &str,
    opt_in: bool,
) -> Result<Response, DbError> {
    let updated = sqlx::query(update)
        .bind(who)
        .bind(opt_in)
        .bind(DbTime::now())
        .execute(db.one_write())
        .await?;
    Ok(if updated.rows_affected() == 0 {
        invalid_token()
    } else {
        done(opt_in)
    })
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct MatchEmails {
    id: String,
    match_email_opt_in: bool,
    match_email_opt_in_at: Option<DbTime>,
    match_email_notice_version: Option<String>,
    match_email_withdrawn_at: Option<DbTime>,
}

/// ⛔ A withdrawal is recorded, not just applied: its time is stamped and the last grant stays. The write holds only while the record is
/// what was read, so a save of the profile in between never gets old evidence written over it. Already off, or no such teacher: done.
async fn teacher_matches_off(db: &Db, profile: &str) -> Result<Response, DbError> {
    for _ in 0..ATTEMPTS {
        let row: Option<MatchEmails> = sqlx::query_as(
            r#"SELECT id, "matchEmailOptIn", "matchEmailOptInAt", "matchEmailNoticeVersion", "matchEmailWithdrawnAt"
               FROM "TeacherProfile" WHERE "profileId" = $1::text::uuid"#,
        )
        .bind(profile)
        .fetch_optional(db)
        .await?;
        let Some(row) = row.filter(|row| row.match_email_opt_in) else {
            return Ok(done(false));
        };
        let stored = OptIn {
            on: true,
            at: row.match_email_opt_in_at,
            version: row.match_email_notice_version,
            withdrawn_at: row.match_email_withdrawn_at,
        };
        let now = DbTime::now();
        let new = opt_in_writes(false, Some(&stored), now);
        let updated = sqlx::query(
            r#"UPDATE "TeacherProfile" SET "matchEmailOptIn" = $5, "matchEmailOptInAt" = $6, "matchEmailNoticeVersion" = $7,
                 "matchEmailWithdrawnAt" = $8, "updatedAt" = $9
               WHERE id = $1 AND "matchEmailOptIn" AND "matchEmailOptInAt" IS NOT DISTINCT FROM $2
                 AND "matchEmailNoticeVersion" IS NOT DISTINCT FROM $3 AND "matchEmailWithdrawnAt" IS NOT DISTINCT FROM $4"#,
        )
        .bind(row.id)
        .bind(stored.at)
        .bind(stored.version)
        .bind(stored.withdrawn_at)
        .bind(new.on)
        .bind(new.at)
        .bind(new.version)
        .bind(new.withdrawn_at)
        .bind(now)
        .execute(db.one_write())
        .await?;
        if updated.rows_affected() == 1 {
            return Ok(done(false));
        }
    }
    // Rather than claim a withdrawal that is not saved.
    Ok(ApiError::new(code!("retry"), StatusCode::CONFLICT).into_response())
}

/// A teacher who never got a mail has no row yet. For an account that is gone there is nothing left to mail.
async fn messages(db: &Db, profile: &str, opt_in: bool) -> Result<(), DbError> {
    let now = DbTime::now();
    let saved = sqlx::query(
        r#"INSERT INTO "TeacherMessageEmailState" ("profileId", "optedOutAt", "updatedAt") VALUES ($1::text::uuid, $2, $3)
           ON CONFLICT ("profileId") DO UPDATE SET "optedOutAt" = excluded."optedOutAt", "updatedAt" = excluded."updatedAt""#,
    )
    .bind(profile)
    .bind((!opt_in).then_some(now))
    .bind(now)
    .execute(db.one_write())
    .await
    .map_err(DbError::from);
    match saved {
        Err(error) if error.kind() != DbErrorKind::ForeignKeyViolation => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
#[path = "unsubscribe_tests.rs"]
mod tests;
