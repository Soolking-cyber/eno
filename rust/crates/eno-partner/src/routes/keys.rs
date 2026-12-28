//! `src/app/api/keys/route.ts`; unit `area:keys#1`, note `area-keys-1.md`.
//!
//! Dashboard › Developers: the partner API keys of a shop, for its person when signed in with a business account. The keys themselves open
//! `/api/v1`. A guest gets the 403 of everybody else who has no shop, not a 401.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    net::IpAddr,
    sync::{Arc, OnceLock},
};

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_core::{
    cx::{Cx, Error},
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::{BoxFuture, Db, DbError, DbTime, cuid, sqlx};
use eno_guard::{
    ApiError, BodyFault, ClientIp, Json, bare_500, code, error_text, exports, read_json_within,
};
use eno_oauth::{
    auth::{NewKey, new_api_key},
    oauth_grant::pending_at,
};
use eno_session::admin::{Caller, PhoneCredit, Profile, put_set_cookies};
use eno_trust::trust::record_phone_verified;
use js_compat::{
    text::{trim, utf16_truncate},
    value::{to_text, truthy},
};
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

const VALID_SCOPES: [&str; 5] = [
    "listings:read",
    "analytics:read",
    "listings:write",
    "media:write",
    "ads:write",
];
const DEFAULT_SCOPES: [&str; 2] = ["listings:read", "analytics:read"];
/// The live sign-ins of apps ("Sign in with eno") count, too: they are rows of the same table.
const MAX_KEYS_PER_SHOP: i64 = 10;
const LONGEST_NAME: usize = 60;
/// As much of a body as Next hands over.
const BODY_CAP: usize = 10 << 20;

pub(super) type Auth = Arc<OnceLock<Result<Option<SupabaseHttp>, String>>>;

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let of_post = auth.clone();
    let get = async move |State(cx): State<Cx>, request: Request| {
        let caller = caller(&cx, &auth, &request);
        let answer = list(&cx.db, caller.as_ref()).await;
        finished(caller.as_ref(), answer)
    };
    let post = async move |State(cx): State<Cx>, request: Request| {
        let caller = caller(&cx, &of_post, &request);
        let answer = mint(&cx.db, caller.as_ref(), request).await;
        finished(caller.as_ref(), answer)
    };
    Router::new().route("/api/keys", exports().get(get).post(post).done())
}

// ── Who asks, for both files ──

/// What a phone confirmed after the account was made adds to its trust.
struct Credit(Db);

impl PhoneCredit for Credit {
    fn record_phone_verified(&self, profile: Uuid) -> BoxFuture<'_, Result<(), Error>> {
        Box::pin(async move { record_phone_verified(&self.0, profile).await.map(drop) })
    }
}

/// None without a sign-in service: then nobody is signed in.
pub(super) fn caller(cx: &Cx, auth: &Auth, request: &Request) -> Option<Caller> {
    let Ok(Some(http)) = auth.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
        tracing::error!("no sign-in with these settings");
        return None;
    };
    let visitor = request.extensions().get::<ClientIp>();
    let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
    let credit = Arc::new(Credit(cx.db.clone()));
    // No sign-in record here: until sign-in moves, only Next writes it.
    Some(Caller::new(cx, http, request.headers(), visitor).with_credit(credit))
}

/// The answer with the caller's cookies. An error nobody expected is Next's empty 500: these routes do not use `route()`.
pub(super) fn finished(caller: Option<&Caller>, answer: Result<Response, Error>) -> Response {
    let mut answer = answer.unwrap_or_else(|error| {
        tracing::error!(%error, "a request about API keys failed");
        bare_500()
    });
    if let Some(caller) = caller {
        put_set_cookies(caller, answer.headers_mut());
    }
    answer
}

pub(super) async fn business(caller: Option<&Caller>) -> Result<Option<Profile>, Error> {
    let Some(caller) = caller else {
        return Ok(None);
    };
    let profile = caller.profile().await?;
    Ok(profile.filter(|profile| profile.account_type.as_deref() == Some("business")))
}

pub(super) async fn shop_of(db: &Db, owner: Uuid) -> Result<Option<String>, DbError> {
    Ok(
        sqlx::query_scalar(r#"SELECT "id" FROM "Seller" WHERE "ownerId" = $1"#)
            .bind(owner)
            .fetch_optional(db)
            .await?,
    )
}

pub(super) fn business_only() -> Response {
    ApiError::new(code!("business_only"), StatusCode::FORBIDDEN).into_response()
}

/// The person and the shop. None for a guest, for a personal account and for a business without a shop alike.
async fn caller_shop(db: &Db, caller: Option<&Caller>) -> Result<Option<(Profile, String)>, Error> {
    let Some(profile) = business(caller).await? else {
        return Ok(None);
    };
    let shop = shop_of(db, profile.id).await?;
    Ok(shop.map(|shop| (profile, shop)))
}

// ── POST ──

/// The key as its maker sees it, this once with the secret. ⛔ No `Debug`: the secret must not reach a log.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MadeKey {
    id: String,
    name: String,
    prefix: String,
    scopes: String,
    created_at: DbTime,
    secret: String,
}

#[derive(Serialize)]
struct Made {
    key: MadeKey,
}

async fn mint(db: &Db, caller: Option<&Caller>, request: Request) -> Result<Response, Error> {
    let Some((profile, shop)) = caller_shop(db, caller).await? else {
        return Ok(business_only());
    };
    // The rule of `Grants::eligible_shop`, for "Sign in with eno"; the rest of it was just asked.
    if matches!(&*profile.enforcement_state, "held" | "suspended") {
        return Ok(error_text(StatusCode::FORBIDDEN, "restricted"));
    }
    let body = match read_json_within(request, BODY_CAP).await {
        Ok(body) => body,
        // On purpose: a call without a body, or with a broken one, makes a key with the defaults.
        Err(BodyFault::Broken) => json!({}),
        // ⛔ Never here: what was sent may have asked for other scopes.
        Err(_) => return Ok(ApiError::bad_request().into_response()),
    };
    let Some(Wanted { name, scopes }) = wanted(&body) else {
        return Ok(ApiError::bad_request().into_response());
    };
    if scopes.is_empty() {
        let refusal = ApiError::new(code!("invalid_scopes"), StatusCode::BAD_REQUEST);
        return Ok(refusal.into_response());
    }
    let live: i64 = sqlx::query_scalar(
        r#"SELECT count(*) FROM "ApiKey" WHERE "sellerId" = $1 AND "revokedAt" IS NULL"#,
    )
    .bind(&shop)
    .fetch_one(db)
    .await
    .map_err(DbError::from)?;
    if live >= MAX_KEYS_PER_SHOP {
        let refusal = json!({ "error": "too_many_keys", "max": MAX_KEYS_PER_SHOP });
        return Ok((StatusCode::BAD_REQUEST, Json(refusal)).into_response());
    }
    // Postgres holds no NUL.
    if name.contains('\0') {
        return Ok(ApiError::bad_request().into_response());
    }
    let new = new_api_key().map_err(|error| Error::Other(error.to_string()))?;
    // It goes on if the visitor leaves.
    let own = db.clone();
    let made =
        db.run_to_end(async move { insert(&own, profile.id, &shop, &name, &scopes, new).await });
    let made = Made { key: made.await? };
    Ok((StatusCode::CREATED, Json(made)).into_response())
}

async fn insert(
    db: &Db,
    profile: Uuid,
    shop: &str,
    name: &str,
    scopes: &str,
    new: NewKey,
) -> Result<MadeKey, DbError> {
    let (id, name, prefix, scopes, created_at) = sqlx::query_as(
        r#"INSERT INTO "ApiKey" ("id", "sellerId", "profileId", "name", "prefix", "hashedKey", "scopes", "createdAt")
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING "id", "name", "prefix", "scopes", "createdAt""#,
    )
    .bind(cuid())
    .bind(shop)
    .bind(profile)
    .bind(name)
    .bind(&new.prefix)
    .bind(&new.hashed_key)
    .bind(scopes)
    .bind(DbTime::now())
    .fetch_one(db.one_write())
    .await?;
    Ok(MadeKey {
        id,
        name,
        prefix,
        scopes,
        created_at,
        secret: new.secret,
    })
}

#[derive(Debug, PartialEq, Eq)]
struct Wanted {
    /// Empty when none was given: the page then shows a word of its own, translated.
    name: String,
    /// Joined by a space; empty when no valid one is left. As sent: in that order, and a doubled one twice.
    scopes: String,
}

/// None where TypeScript throws: for `null`, and for an object that JavaScript cannot make a text of.
fn wanted(body: &Value) -> Option<Wanted> {
    if body.is_null() {
        return None;
    }
    let name = body.get("name").filter(|name| truthy(Some(name)));
    let name = name.map_or(Some(String::new()), text)?;
    let scopes: Vec<String> = match body.get("scopes") {
        Some(Value::Array(scopes)) => scopes.iter().map(text).collect::<Option<_>>()?,
        _ => DEFAULT_SCOPES.map(str::to_owned).into(),
    };
    let valid = scopes.iter().map(String::as_str);
    let valid: Vec<&str> = valid.filter(|scope| VALID_SCOPES.contains(scope)).collect();
    Some(Wanted {
        name: utf16_truncate(trim(&name), LONGEST_NAME),
        scopes: valid.join(" "),
    })
}

/// `String(value)`. An object with a `toString` of its own has none that can be called, and JavaScript throws.
fn text(value: &Value) -> Option<String> {
    fn throws(value: &Value) -> bool {
        match value {
            Value::Array(items) => items.iter().any(throws),
            Value::Object(fields) => fields.contains_key("toString"),
            _ => false,
        }
    }
    (!throws(value)).then(|| to_text(Some(value)))
}

// ── GET ──

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
struct KeyRow {
    id: String,
    name: String,
    prefix: String,
    scopes: String,
    last_used_at: Option<DbTime>,
    revoked_at: Option<DbTime>,
    created_at: DbTime,
}

#[derive(Serialize)]
struct Keys {
    keys: Vec<KeyRow>,
}

async fn list(db: &Db, caller: Option<&Caller>) -> Result<Response, Error> {
    let Some((_, shop)) = caller_shop(db, caller).await? else {
        let refusal = json!({ "error": "business_only", "keys": [] });
        return Ok((StatusCode::FORBIDDEN, Json(refusal)).into_response());
    };
    // A sign-in that still waits for its code is no key yet. ⛔ `IS NULL` is needed: `<>` alone would hide every live key.
    let keys = sqlx::query_as(
        r#"SELECT "id", "name", "prefix", "scopes", "lastUsedAt", "revokedAt", "createdAt" FROM "ApiKey"
        WHERE "sellerId" = $1 AND ("revokedAt" IS NULL OR "revokedAt" <> $2)
        ORDER BY "createdAt" DESC, "id" DESC"#,
    )
    .bind(shop)
    .bind(pending_at())
    .fetch_all(db)
    .await
    .map_err(DbError::from)?;
    Ok(Json(Keys { keys }).into_response())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "keys_tests.rs"]
mod tests;
