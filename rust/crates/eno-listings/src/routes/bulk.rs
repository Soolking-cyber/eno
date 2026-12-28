//! `src/app/api/listings/bulk/route.ts`; unit `area:listings#2`, note `area-listings-2.md`.
//!
//! A business account's upload of many listings at once. This route only lets in: the rows are `bulk_import_core`'s.

#![warn(unused, clippy::all, clippy::todo)]

use std::sync::{Arc, OnceLock};

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use eno_base::edition::EditionConfig;
use eno_core::{
    catalogue_seller::DeskScope,
    cx::{Cx, Error},
    edition_scope::EditionScope,
};
use eno_db::{DbError, Window, sqlx};
use eno_guard::{ApiError, Json, code, error_text, exports, read_bytes};
use eno_session::admin::{Profile, put_set_cookies};
use eno_trust::compliance_publish_block_response::publish_blocked_json;
use eno_trust::enforcement::posting_gate;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use super::saved_listings::{Own, caller};
use crate::bulk::{
    BULK_MAX_ROWS, BulkOutcome, BulkRow, BulkRowResult, BulkSeller, bulk_import_core,
};

/// Next cuts a longer body off, and what is left of it parses as nothing.
const MOST_READ: usize = 10 * 1024 * 1024;

pub fn routes() -> Router<Cx> {
    let own = Arc::new(Own::default());
    let scope: Arc<OnceLock<EditionScope>> = Arc::default();
    let post = async move |State(cx): State<Cx>, request: Request| {
        let caller = caller(&cx, &own, &request);
        let db = cx.db.clone();
        let scope = scope.clone();
        // As in Next, a visitor who leaves stops nothing.
        let done = db.run_to_end(async move {
            let profile = match &caller {
                Some(caller) => caller.profile().await,
                None => Ok(None),
            };
            let mut response = match profile {
                Ok(Some(profile)) => import(&cx, &scope, &profile, request)
                    .await
                    .unwrap_or_else(|error| ApiError::from(error).into_response()),
                Ok(None) => ApiError::auth_required().into_response(),
                Err(error) => ApiError::from(error).into_response(),
            };
            if let Some(caller) = &caller {
                put_set_cookies(caller, response.headers_mut());
            }
            Ok::<_, DbError>(response)
        });
        done.await
            .unwrap_or_else(|error| ApiError::from(Error::from(error)).into_response())
    };
    Router::new().route("/api/listings/bulk", exports().post(post).done())
}

fn scope_of(cx: &Cx, kept: &OnceLock<EditionScope>) -> Result<EditionScope, Error> {
    if let Some(scope) = kept.get() {
        return Ok(scope.clone());
    }
    let edition = EditionConfig::from_env(|name| cx.config.get(name).map(str::to_owned))
        .map_err(Error::Other)?;
    Ok(kept
        .get_or_init(|| EditionScope::new(cx.db.clone(), &edition))
        .clone())
}

async fn import(
    cx: &Cx,
    kept: &OnceLock<EditionScope>,
    profile: &Profile,
    request: Request,
) -> Result<Response, Error> {
    let refused = |code, status: StatusCode| Ok(ApiError::new(code, status).into_response());
    if profile.account_type.as_deref() != Some("business") {
        return refused(code!("business_only"), StatusCode::FORBIDDEN);
    }
    // Strict: every row can cost money and fetch a picture from an address the caller names.
    let key = profile.id.to_string();
    let limit = cx
        .db
        .rate_limit_strict("bulk-import", &key, 10, Window::hours(1));
    if !limit.await.success {
        return refused(code!("rate_limited"), StatusCode::TOO_MANY_REQUESTS);
    }
    let seller: Option<(String, Option<Uuid>, String, i32)> = sqlx::query_as(
        r#"SELECT id, "ownerId", "trustTier", "trustScore" FROM "Seller" WHERE "ownerId" = $1"#,
    )
    .bind(profile.id)
    .fetch_optional(&cx.db)
    .await
    .map_err(DbError::from)?;
    let Some((id, owner_id, trust_tier, trust_score)) = seller else {
        return refused(code!("no_storefront"), StatusCode::FORBIDDEN);
    };
    let desks = DeskScope::new(scope_of(cx, kept)?);
    if let Some(gate) = posting_gate(&cx.db, &desks, profile.id, &id).await? {
        return Ok((StatusCode::FORBIDDEN, Json(gate)).into_response());
    }
    let invalid = || error_text(StatusCode::BAD_REQUEST, "Invalid body");
    let Ok(bytes) = read_bytes(request, MOST_READ).await else {
        return Ok(invalid());
    };
    let Ok(mut body) = js_compat::json::parse_bytes(&bytes) else {
        return Ok(invalid());
    };
    // TypeScript answers 500 to `null`: decision 27.
    if body.is_null() {
        return Ok(invalid());
    }
    let mut rows = match body.get_mut("rows").map(Value::take) {
        Some(Value::Array(rows)) => rows,
        _ => Vec::new(),
    };
    if rows.is_empty() {
        return refused(code!("no_rows"), StatusCode::BAD_REQUEST);
    }
    if rows.len() > BULK_MAX_ROWS {
        rows.clear();
        let answer = json!({ "error": "too_many_rows", "max": BULK_MAX_ROWS });
        return Ok((StatusCode::BAD_REQUEST, Json(answer)).into_response());
    }
    let seller = BulkSeller {
        id,
        owner_id,
        trust_tier,
        trust_score,
    };
    let rows: Vec<BulkRow> = rows.into_iter().map(BulkRow).collect();
    answer(bulk_import_core(cx, &seller, &rows, None).await?)
}

/// `{ row, id?, external_id?, error? }`
fn result_json(result: BulkRowResult) -> Value {
    let mut out = Map::new();
    out.insert("row".to_owned(), json!(result.row));
    let optional = [
        ("id", result.id),
        ("external_id", result.external_id),
        ("error", result.error),
    ];
    for (name, value) in optional {
        if let Some(value) = value {
            out.insert(name.to_owned(), Value::String(value));
        }
    }
    Value::Object(out)
}

fn answer(outcome: BulkOutcome) -> Result<Response, Error> {
    let results: Vec<Value> = outcome.results.into_iter().map(result_json).collect();
    let Some(code) = outcome.blocked else {
        let body = json!({
            "created": outcome.created,
            "failed": outcome.failed,
            "results": results,
            "imageBudgetReached": outcome.image_budget_reached,
        });
        return Ok(Json(body).into_response());
    };
    // The identity gate refused the whole batch: answered as the refusal it is, with the rows beside it.
    let mut body = serde_json::to_value(publish_blocked_json(code))?;
    if let Some(body) = body.as_object_mut() {
        body.insert("created".to_owned(), json!(0));
        body.insert("failed".to_owned(), json!(outcome.failed));
        body.insert("results".to_owned(), Value::Array(results));
    }
    Ok((StatusCode::FORBIDDEN, Json(body)).into_response())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use axum::body::to_bytes;
    use eno_base::publish_guard::IdentityBlockCode;

    use super::*;

    const CASES: &str = include_str!("../../tests/fixtures/area-listings-2-bulk.jsonl");

    fn text(row: &Value, name: &str) -> Option<String> {
        row.get(name).and_then(Value::as_str).map(str::to_owned)
    }

    fn outcome(result: &Value) -> BulkOutcome {
        let count = |name: &str| usize::try_from(result[name].as_u64().unwrap()).unwrap();
        let rows = result["results"].as_array().unwrap().iter();
        BulkOutcome {
            created: count("created"),
            failed: count("failed"),
            results: rows
                .map(|row| BulkRowResult {
                    row: usize::try_from(row["row"].as_u64().unwrap()).unwrap(),
                    id: text(row, "id"),
                    external_id: text(row, "external_id"),
                    error: text(row, "error"),
                })
                .collect(),
            image_budget_reached: result["imageBudgetReached"] == true,
            blocked: result["blocked"].as_str().map(|code| {
                use IdentityBlockCode::{Expired, Pending, SignInRequired, Suspended, Unverified};
                [Unverified, Pending, Expired, Suspended, SignInRequired]
                    .into_iter()
                    .find(|c| c.as_str() == code)
                    .unwrap()
            }),
        }
    }

    /// What the core answered, as the route sends it on.
    #[tokio::test]
    async fn the_answer_of_the_core_as_typescript() {
        let mut n = 0;
        for line in CASES.lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            if case[0] != "core" {
                continue;
            }
            let got = answer(outcome(&case[1])).unwrap();
            assert_eq!(got.status().as_u16(), case[2], "{line}");
            let body = to_bytes(got.into_body(), 1 << 20).await.unwrap();
            assert_eq!(body, case[3].as_str().unwrap(), "{line}");
            n += 1;
        }
        assert_eq!(n, 6);
    }
}
