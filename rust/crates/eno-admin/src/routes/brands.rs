//! `src/app/api/admin/brands/route.ts`; unit `area:admin-brands#1`, note `area-admin-brands-1.md`.
//!
//! Admin brand curation: `GET` lists, `PATCH {id, ...}` edits one, `POST {action: "merge", sourceId, targetId}` folds one brand into
//! another. Admins by their cookies only. The body is coerced field by field as JavaScript does it: no schema.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    collections::HashSet,
    net::IpAddr,
    sync::{Arc, OnceLock},
    time::Duration,
};

use axum::{
    Router,
    extract::{Request, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_base::{brand_icons::brand_icon_path, brand_normalize::normalize_brand};
use eno_bridge::Purge;
use eno_core::{cx::Cx, supabase_server_fetch::SupabaseHttp};
use eno_db::{Db, DbError, DbTime, TxOptions, sqlx};
use eno_guard::{ApiError, ClientIp, Json, code, exports, only_get, read_json_within};
use eno_session::admin::Caller;
use js_compat::{
    text::{is_space, trim, trim_end, utf16_truncate},
    value::{to_text, truthy},
};
use serde::Serialize;
use serde_json::Value;

/// As much of a body as Next hands over (an SVG logo is sent whole): a longer one is no JSON.
pub(super) const MAX_BODY: usize = 10 * 1024 * 1024;
/// `{ timeout: 60_000 }` of the merge.
const MERGE_LIMIT: Duration = Duration::from_secs(60);
const SVG_NAMESPACE: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\"";

pub(super) type Auth = Arc<OnceLock<Result<Option<SupabaseHttp>, String>>>;

pub fn routes() -> Router<Cx> {
    let auth = Auth::default();
    let (of_get, of_patch) = (auth.clone(), auth.clone());
    let get = async move |State(cx): State<Cx>, request: Request| {
        admins_only(&cx, &of_get, request, async |_| list(&cx.db).await).await
    };
    let patch = async move |State(cx): State<Cx>, request: Request| {
        admins_only(&cx, &of_patch, request, async |request| {
            edit(&cx, request).await
        })
        .await
    };
    let post = async move |State(cx): State<Cx>, request: Request| {
        admins_only(&cx, &auth, request, async |request| {
            merge(&cx, request).await
        })
        .await
    };
    Router::new().route(
        "/api/admin/brands",
        exports().get(get).patch(patch).post(post).done(),
    )
}

/// Only the list: editing and merging stay with Next.
pub fn reads() -> Router<Cx> {
    let auth = Auth::default();
    let get = async move |State(cx): State<Cx>, request: Request| {
        admins_only(&cx, &auth, request, async |_| list(&cx.db).await).await
    };
    Router::new().route("/api/admin/brands", only_get(get))
}

/// `route({ auth: 'admin' })`: the gate comes before anything reads the body. The cookies of a renewed or ended session go on whatever
/// is answered.
pub(super) async fn admins_only(
    cx: &Cx,
    auth: &Auth,
    request: Request,
    work: impl AsyncFnOnce(Request) -> Result<Response, ApiError>,
) -> Response {
    let Ok(Some(http)) = auth.get_or_init(|| SupabaseHttp::new(&cx.config)) else {
        tracing::error!("no sign-in with these settings");
        return ApiError::internal().into_response();
    };
    let visitor = request.extensions().get::<ClientIp>();
    let visitor: Option<IpAddr> = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
    let caller = Caller::new(cx, http, request.headers(), visitor);
    let mut answer = if caller.admin().await.is_none() {
        ApiError::not_admin().into_response()
    } else {
        work(request).await.into_response()
    };
    for cookie in caller.take_set_cookies() {
        answer.headers_mut().append(header::SET_COOKIE, cookie);
    }
    answer
}

/// `await req.json()` inside its `try`: whatever cannot be read is `bad_request`.
pub(super) async fn body_of(request: Request) -> Result<Value, ApiError> {
    read_json_within(request, MAX_BODY)
        .await
        .map_err(|_| ApiError::bad_request())
}

/// A property of the body. Reading one of `null` throws in JavaScript; of any other value that is no object it is `undefined`.
pub(super) fn property<'a>(body: &'a Value, name: &str) -> Result<Option<&'a Value>, ApiError> {
    match body {
        Value::Null => Err(ApiError::internal()),
        _ => Ok(body.get(name)),
    }
}

/// `String(value)`. An object with a key `toString` of its own has no function there: JavaScript throws, so does an array holding one.
pub(super) fn text_of(value: &Value) -> Result<String, ApiError> {
    fn throws(value: &Value) -> bool {
        match value {
            Value::Object(object) => object.contains_key("toString"),
            Value::Array(items) => items.iter().any(throws),
            _ => false,
        }
    }
    if throws(value) {
        return Err(ApiError::internal());
    }
    Ok(to_text(Some(value)))
}

fn failed(error: impl std::fmt::Display) -> ApiError {
    tracing::error!(%error, op = "admin.brands", "a request failed");
    ApiError::internal()
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Row {
    id: String,
    slug: String,
    name: String,
    normalized: String,
    aliases: String,
    icon_slug: Option<String>,
    logo_path: Option<String>,
    listing_count: i32,
    status: String,
    curated_at: Option<DbTime>,
}

/// The fields in the order of the Prisma `select`, then `iconPath`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Brand {
    id: String,
    slug: String,
    name: String,
    normalized: String,
    aliases: String,
    icon_slug: Option<String>,
    logo_path: Option<String>,
    listing_count: i32,
    status: String,
    curated_at: Option<DbTime>,
    icon_path: Option<String>,
}

impl From<Row> for Brand {
    fn from(row: Row) -> Self {
        let icon_path = brand_icon_path(row.logo_path.as_deref(), row.icon_slug.as_deref());
        let icon_path = icon_path.map(|path| path.into_owned());
        Self {
            id: row.id,
            slug: row.slug,
            name: row.name,
            normalized: row.normalized,
            aliases: row.aliases,
            icon_slug: row.icon_slug,
            logo_path: row.logo_path,
            listing_count: row.listing_count,
            status: row.status,
            curated_at: row.curated_at,
            icon_path,
        }
    }
}

#[derive(Serialize)]
struct Brands {
    brands: Vec<Brand>,
}

#[derive(Serialize)]
struct Done {
    ok: bool,
}

/// Uncurated first, as TypeScript asks (`nulls: 'first'`).
async fn list(db: &Db) -> Result<Response, ApiError> {
    let rows: Vec<Row> = sqlx::query_as(
        r#"SELECT id, slug, name, normalized, aliases, "iconSlug", "logoPath", "listingCount", status, "curatedAt" FROM "Brand" ORDER BY "curatedAt" ASC NULLS FIRST, "listingCount" DESC, name ASC, id ASC LIMIT 1000"#,
    )
    .fetch_all(db)
    .await
    .map_err(failed)?;
    let brands = rows.into_iter().map(Brand::from).collect();
    Ok(Json(Brands { brands }).into_response())
}

/// `raw.search(/<svg[\s>]/i)`. Without the flag `u`, `i` folds no other letter onto these three.
fn svg_at(raw: &str) -> Option<usize> {
    let lower = raw.to_ascii_lowercase();
    let mut found = lower.match_indices("<svg").map(|(at, _)| at);
    found.find(|at| {
        let next = lower[at + 4..].chars().next();
        next.is_some_and(|c| c == '>' || is_space(c))
    })
}

/// `text.replace(/<name[\s\S]*?<\/name>/gi, '')`, `name` in small letters. One pass: what two cuts put together stays.
fn without_element(text: &str, name: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let (open, close) = (format!("<{name}"), format!("</{name}>"));
    let mut out = String::with_capacity(text.len());
    let mut from = 0;
    while let Some(start) = lower[from..].find(&open).map(|at| from + at) {
        let inside = start + open.len();
        // Without a closing tag after this one there is none after a later one either.
        let Some(end) = lower[inside..].find(&close) else {
            break;
        };
        out.push_str(&text[from..start]);
        from = inside + end + close.len();
    }
    out.push_str(&text[from..]);
    out
}

fn after_space(text: &str) -> &str {
    text.trim_start_matches(is_space)
}

/// `\s*=\s*` at the start of `text`: what follows.
fn after_equals(text: &str) -> Option<&str> {
    after_space(text).strip_prefix('=').map(after_space)
}

/// `"[^"]*"|'[^']*'` at the start of `text`: what follows.
fn after_quoted(text: &str) -> Option<&str> {
    let quote = text.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    text[1..].split_once(quote).map(|(_, rest)| rest)
}

/// What follows a match of `on\w+\s*=\s*("[^"]*"|'[^']*'|[^\s>]+)` at the start of `text`, the `\s` before it already taken.
fn after_handler(text: &str) -> Option<&str> {
    let name = text.get(..2).filter(|on| on.eq_ignore_ascii_case("on"))?;
    let word = &text[name.len()..];
    let rest = word.trim_start_matches(|c: char| c.is_ascii_alphanumeric() || c == '_');
    if rest.len() == word.len() {
        return None;
    }
    let value = after_equals(rest)?;
    after_quoted(value).or_else(|| {
        let bare = value.trim_start_matches(|c: char| c != '>' && !is_space(c));
        (bare.len() < value.len()).then_some(bare)
    })
}

/// `text.replace(/\son\w+\s*=\s*("[^"]*"|'[^']*'|[^\s>]+)/gi, '')`
fn without_handlers(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let (mut kept, mut skip_to) = (0, 0);
    for (at, c) in text.char_indices() {
        if at < skip_to || !is_space(c) {
            continue;
        }
        if let Some(rest) = after_handler(&text[at + c.len_utf8()..]) {
            out.push_str(&text[kept..at]);
            kept = text.len() - rest.len();
            skip_to = kept;
        }
    }
    out.push_str(&text[kept..]);
    out
}

/// `text.replace(/javascript:/gi, '')`
fn without_javascript(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut from = 0;
    for (at, found) in lower.match_indices("javascript:") {
        out.push_str(&text[from..at]);
        from = at + found.len();
    }
    out.push_str(&text[from..]);
    out
}

/// `tag.replace(/\s+xmlns\s*=\s*("[^"]*"|'[^']*')/i, '')`: the first one only.
fn without_xmlns(tag: &str) -> String {
    let lower = tag.to_ascii_lowercase();
    for (at, name) in lower.match_indices("xmlns") {
        let before = tag[..at].trim_end_matches(is_space);
        if before.len() == at {
            continue;
        }
        if let Some(rest) = after_equals(&tag[at + name.len()..]).and_then(after_quoted) {
            return format!("{before}{rest}");
        }
    }
    tag.to_owned()
}

/// Whether `text` starts with `<svg\b`, in any case.
fn opens_svg(text: &str) -> bool {
    text.get(..4)
        .is_some_and(|open| open.eq_ignore_ascii_case("<svg"))
        && !text[4..].starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
}

/// `.replace(/<svg\b[^>]*>/i, tag => …)`: the first tag loses its namespace and gets the right one.
fn with_namespace(text: &str) -> String {
    let mut starts = text.match_indices('<').map(|(at, _)| at);
    let Some(start) = starts.find(|at| opens_svg(&text[*at..])) else {
        return text.to_owned();
    };
    let Some(length) = text[start..].find('>') else {
        return text.to_owned();
    };
    let end = start + length + 1;
    let mut tag = without_xmlns(&text[start..end]);
    // Text stuck to the removed attribute leaves no `\b` behind `<svg`, and then nothing is put in.
    if opens_svg(&tag) {
        tag.replace_range(..4, SVG_NAMESPACE);
    }
    format!("{}{tag}{}", &text[..start], &text[end..])
}

/// The cleaning of `logoPath`, step for step; `raw` is the trimmed text. None: stored as NULL.
fn clean_logo(raw: &str) -> Option<String> {
    // A leading XML prolog or comment goes, so "<?xml …?><svg>" files are seen.
    let raw = match svg_at(raw) {
        Some(at) => &raw[at..],
        None => raw,
    };
    let clean = if raw.starts_with("<svg") {
        let text = without_element(raw, "script");
        let text = without_element(&text, "foreignobject");
        let text = without_javascript(&without_handlers(&text));
        let stripped = utf16_truncate(&with_namespace(&text), 20_000);
        let lower = stripped.to_ascii_lowercase();
        // `/^<svg[\s\S]*<\/svg>\s*$/i`
        if lower.starts_with("<svg") && trim_end(&lower).ends_with("</svg>") {
            stripped
        } else {
            String::new()
        }
    } else {
        // Bare path data: only its characters.
        let path = raw.chars();
        let path = path.filter(|&c| c.is_ascii_alphanumeric() || ".,-".contains(c) || is_space(c));
        // All of them are one UTF-16 unit.
        path.take(20_000).collect()
    };
    Some(clean).filter(|clean| !clean.is_empty())
}

/// What a `PATCH` writes beside `curatedAt`. The outer None: the column is left alone.
#[derive(Debug, Default, PartialEq)]
struct Change {
    name: Option<String>,
    icon_slug: Option<Option<String>>,
    logo_path: Option<Option<String>>,
    status: Option<String>,
    aliases: Option<String>,
}

fn change_of(body: &Value) -> Result<Change, ApiError> {
    let mut change = Change::default();
    if let Some(name) = body.get("name") {
        let name = utf16_truncate(trim(&text_of(name)?), 60);
        change.name = Some(name).filter(|name| !name.is_empty());
    }
    if let Some(slug) = body.get("iconSlug") {
        change.icon_slug = Some(if truthy(Some(slug)) {
            Some(utf16_truncate(trim(&text_of(slug)?), 80))
        } else {
            None
        });
    }
    if let Some(logo) = body.get("logoPath") {
        let raw = if truthy(Some(logo)) {
            text_of(logo)?
        } else {
            String::new()
        };
        change.logo_path = Some(clean_logo(trim(&raw)));
    }
    let status = body.get("status").and_then(Value::as_str);
    change.status = status
        .filter(|status| matches!(*status, "active" | "hidden"))
        .map(str::to_owned);
    if let Some(Value::Array(aliases)) = body.get("aliases") {
        let mut kept: Vec<String> = Vec::new();
        let mut seen = HashSet::new();
        for alias in aliases {
            let alias = normalize_brand(&text_of(alias)?);
            if !alias.is_empty() && seen.insert(alias.clone()) {
                kept.push(alias);
            }
        }
        change.aliases = Some(js_compat::json::stringify(&kept).map_err(failed)?);
    }
    Ok(change)
}

/// A row that is not there is an error, as Prisma's P2025 is.
async fn write_change(db: &Db, id: &str, change: Change) -> Result<(), ApiError> {
    let written = sqlx::query(
        r#"UPDATE "Brand" SET "curatedAt" = $2, name = COALESCE($3, name), "iconSlug" = CASE WHEN $4 THEN $5 ELSE "iconSlug" END, "logoPath" = CASE WHEN $6 THEN $7 ELSE "logoPath" END, status = COALESCE($8, status), aliases = COALESCE($9, aliases) WHERE id = $1"#,
    )
    .bind(id)
    .bind(DbTime::now())
    .bind(change.name)
    .bind(change.icon_slug.is_some())
    .bind(change.icon_slug.flatten())
    .bind(change.logo_path.is_some())
    .bind(change.logo_path.flatten())
    .bind(change.status)
    .bind(change.aliases)
    .execute(db.one_write())
    .await
    .map_err(failed)?;
    if written.rows_affected() == 0 {
        return Err(failed("no brand with that id"));
    }
    Ok(())
}

/// The write and the refresh of `/brands`, to their end even if the visitor leaves.
async fn then_refresh(
    cx: &Cx,
    write: impl Future<Output = Result<(), ApiError>> + Send + 'static,
) -> Result<Response, ApiError> {
    let (db, bridge) = (cx.db.clone(), cx.bridge.clone());
    let work = async move {
        if let Err(refusal) = write.await {
            return Ok::<_, DbError>(Err(refusal));
        }
        let mut pages = Purge::default();
        pages.path("/brands");
        bridge.refresh(&db, pages).await;
        Ok(Ok(()))
    };
    cx.db.run_to_end(work).await.map_err(failed)??;
    Ok(Json(Done { ok: true }).into_response())
}

async fn edit(cx: &Cx, request: Request) -> Result<Response, ApiError> {
    let body = body_of(request).await?;
    let id = property(&body, "id")?;
    if !truthy(id) {
        return Err(ApiError::new(code!("missing_id"), StatusCode::BAD_REQUEST));
    }
    let change = change_of(&body)?;
    // Prisma refuses an id that is no text.
    let Some(id) = id.and_then(Value::as_str).map(str::to_owned) else {
        return Err(failed("the id is no text"));
    };
    let db = cx.db.clone();
    then_refresh(cx, async move { write_change(&db, &id, change).await }).await
}

/// `[...JSON.parse(text)]` with the `try` around the parse alone: text that is no JSON gives nothing, a value that cannot be spread throws.
fn spread(text: &str) -> Result<Vec<Value>, ApiError> {
    match js_compat::json::parse(text) {
        Ok(Value::Array(items)) => Ok(items),
        Ok(Value::String(text)) => Ok(text.chars().map(|c| c.to_string().into()).collect()),
        Ok(_) => Err(failed("stored aliases cannot be spread")),
        // JavaScript would read these: dropping the names would be worse than refusing.
        Err(error) if js_compat::json::only_javascript_reads(&error) => Err(failed(error)),
        Err(_) => Ok(Vec::new()),
    }
}

/// `JSON.stringify(Array.from(new Set([...t, ...s, source.normalized].filter(Boolean))))`
fn merged_aliases(target: &str, source: &str, normalized: &str) -> Result<String, ApiError> {
    let mut all = spread(target)?;
    all.extend(spread(source)?);
    all.push(normalized.into());
    let mut seen = HashSet::new();
    all.retain(|alias| {
        truthy(Some(alias))
            && match alias {
                // A Set compares these by identity: two equal ones both stay.
                Value::Array(_) | Value::Object(_) => true,
                Value::Number(n) => seen.insert((1, n.as_f64().unwrap_or_default().to_string())),
                Value::String(text) => seen.insert((2, text.clone())),
                Value::Bool(_) | Value::Null => seen.insert((0, String::new())),
            }
    });
    js_compat::json::stringify(&all).map_err(failed)
}

#[derive(Debug)]
struct MergeFault(ApiError);

impl From<DbError> for MergeFault {
    fn from(error: DbError) -> Self {
        Self(failed(error))
    }
}

impl From<sqlx::Error> for MergeFault {
    fn from(error: sqlx::Error) -> Self {
        Self(failed(error))
    }
}

/// One transaction, both brands locked first in id order.
async fn merge_brands(db: &Db, source_id: String, target_id: String) -> Result<(), ApiError> {
    db.transaction_with(TxOptions::limit(MERGE_LIMIT), move |tx| {
        Box::pin(async move {
            sqlx::query(r#"SELECT id FROM "Brand" WHERE id IN ($1, $2) ORDER BY id FOR UPDATE"#)
                .bind(&source_id)
                .bind(&target_id)
                .fetch_all(&mut **tx)
                .await?;
            let source: Option<(String, String, String)> =
                sqlx::query_as(r#"SELECT slug, normalized, aliases FROM "Brand" WHERE id = $1"#)
                    .bind(&source_id)
                    .fetch_optional(&mut **tx)
                    .await?;
            let target: Option<(String, String)> =
                sqlx::query_as(r#"SELECT slug, aliases FROM "Brand" WHERE id = $1"#)
                    .bind(&target_id)
                    .fetch_optional(&mut **tx)
                    .await?;
            let (Some((from, normalized, source)), Some((into, target))) = (source, target) else {
                let gone = ApiError::new(code!("not_found"), StatusCode::NOT_FOUND);
                return Err(MergeFault(gone));
            };
            let aliases = merged_aliases(&target, &source, &normalized).map_err(MergeFault)?;
            sqlx::query(r#"UPDATE "Listing" SET "brandSlug" = $1, "updatedAt" = $2 WHERE "brandSlug" = $3"#)
                .bind(&into)
                .bind(DbTime::now())
                .bind(&from)
                .execute(&mut **tx)
                .await?;
            let (live,): (i64,) = sqlx::query_as(
                r#"SELECT count(*) FROM "Listing" WHERE "brandSlug" = $1 AND verified = true AND status = 'active'"#,
            )
            .bind(&into)
            .fetch_one(&mut **tx)
            .await?;
            sqlx::query(r#"UPDATE "Brand" SET aliases = $2, "listingCount" = $3, "curatedAt" = $4 WHERE id = $1"#)
                .bind(&target_id)
                .bind(aliases)
                .bind(i32::try_from(live).unwrap_or(i32::MAX))
                .bind(DbTime::now())
                .execute(&mut **tx)
                .await?;
            sqlx::query(r#"DELETE FROM "Brand" WHERE id = $1"#)
                .bind(&source_id)
                .execute(&mut **tx)
                .await?;
            Ok(())
        })
    })
    .await
    .map_err(|MergeFault(refusal)| refusal)
}

/// The two ids of `{action: 'merge', sourceId, targetId}`.
fn merge_ids(body: &Value) -> Result<(String, String), ApiError> {
    let action = property(body, "action")?.and_then(Value::as_str);
    let (source, target) = (body.get("sourceId"), body.get("targetId"));
    // `===`: two equal objects or arrays are still two.
    let same = match (source, target) {
        (Some(Value::String(a)), Some(Value::String(b))) => a == b,
        (Some(Value::Number(a)), Some(Value::Number(b))) => a.as_f64() == b.as_f64(),
        (Some(Value::Bool(a)), Some(Value::Bool(b))) => a == b,
        _ => false,
    };
    if action != Some("merge") || !truthy(source) || !truthy(target) || same {
        return Err(ApiError::bad_request());
    }
    match (source, target) {
        (Some(Value::String(source)), Some(Value::String(target))) => {
            Ok((source.clone(), target.clone()))
        }
        _ => Err(failed("an id is no text")),
    }
}

async fn merge(cx: &Cx, request: Request) -> Result<Response, ApiError> {
    let body = body_of(request).await?;
    let (source, target) = merge_ids(&body)?;
    let db = cx.db.clone();
    then_refresh(cx, async move { merge_brands(&db, source, target).await }).await
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
#[path = "brands_tests.rs"]
mod tests;
