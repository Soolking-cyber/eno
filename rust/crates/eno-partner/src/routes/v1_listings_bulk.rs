//! `src/app/api/v1/listings/bulk/route.ts`; unit `area:v1#1`, note `area-v1-1.md`.
//!
//! Up to 200 new listings in one call. A bad row fails alone, and the answer says so row by row.
#![warn(unused, clippy::all, clippy::todo)]

use axum::{
    Extension, Router,
    extract::{Request, State},
    response::Response,
};
use eno_core::cx::{Cx, Error};
use eno_guard::{ClientIp, exports};
use eno_listings::{
    bulk::{BULK_MAX_ROWS, BulkOutcome, BulkRow, BulkRowResult, BulkSeller},
    listings::CreateSeller,
};
use eno_oauth::{
    auth::resolve_api_key,
    idempotency::{Outcome, with_idempotency},
    respond::{PartnerApi, or_500},
};
use eno_trust::compliance_publish_block_response::publish_blocked_v1;
use js_compat::{text::trim, value::to_text};
use serde_json::{Map, Value, json};

use super::v1_listings::{Cores, Live, body_of, broken_body, no_shop, refused, seller, shut};

pub fn routes() -> Router<Cx> {
    group(Live)
}

pub(super) fn group(cores: impl Cores) -> Router<Cx> {
    let post = async move |cx: State<Cx>, api: PartnerApi, ip: Extension<ClientIp>, r: Request| {
        post(cx, api, ip, r, cores).await
    };
    Router::new().route("/api/v1/listings/bulk", exports().post(post).done())
}

async fn post(
    State(cx): State<Cx>,
    PartnerApi { grants, reply }: PartnerApi,
    Extension(ip): Extension<ClientIp>,
    request: Request,
    cores: impl Cores,
) -> Response {
    let headers = request.headers().clone();
    let asked = resolve_api_key(&grants, &headers, &ip, Some("listings:write"), None).await;
    let (auth, rate) = match asked {
        Ok(caller) => caller,
        Err(refusal) => return reply.refused(&refusal),
    };
    let work = import(cx, cores, auth.seller_id, request);
    let answer = with_idempotency(&grants.db, &headers, &auth.key_id, &rate, work).await;
    or_500(answer, "v1.listings.bulk")
}

async fn import(
    cx: Cx,
    cores: impl Cores,
    shop: String,
    request: Request,
) -> Result<Outcome, Error> {
    let Some(body) = body_of(request).await else {
        return Ok(broken_body());
    };
    let list = |name: &str| body.get(name).and_then(Value::as_array);
    // An empty `listings` does not make way for `rows`.
    let sent = list("listings").or_else(|| list("rows"));
    let Some(sent) = sent.filter(|sent| !sent.is_empty()) else {
        let message = "Provide a non-empty `listings` array.";
        return Ok(refused(422, "invalid_input", message));
    };
    if sent.len() > BULK_MAX_ROWS {
        let message = format!("At most {BULK_MAX_ROWS} listings per call.");
        return Ok(refused(422, "too_many_rows", &message));
    }
    let Some(seller) = seller(&cx.db, &shop).await? else {
        return Ok(no_shop());
    };
    if let Some(shut) = shut(&cx, &seller).await? {
        return Ok(shut);
    }
    let rows: Vec<BulkRow> = sent.iter().map(row).collect();
    let seller = without_phone(seller);
    let done = cores.import(&cx, &seller, &rows).await?;
    let created: Vec<String> = done.results.iter().filter_map(|r| r.id.clone()).collect();
    let answer = answer(&done)?;
    if done.blocked.is_none() && !created.is_empty() {
        cores.announce(&cx, seller.id, created);
    }
    Ok(answer)
}

pub(super) fn without_phone(seller: CreateSeller) -> BulkSeller {
    BulkSeller {
        id: seller.id,
        owner_id: seller.owner_id,
        trust_tier: seller.trust_tier,
        trust_score: seller.trust_score,
    }
}

fn answer(done: &BulkOutcome) -> Result<Outcome, Error> {
    let shown = |result: &BulkRowResult| {
        json!({
            "row": result.row,
            "id": result.id,
            "external_id": result.external_id,
            "error": result.error,
        })
    };
    let results: Vec<Value> = done.results.iter().map(shown).collect();
    let counts = json!({
        "created": done.created,
        "failed": done.failed,
        "image_budget_reached": done.image_budget_reached,
        "results": results,
    });
    // The seller's identity refused the batch before any row was touched.
    let Some(code) = done.blocked else {
        let (status, body) = (200, counts);
        return Ok(Outcome { status, body });
    };
    let mut body = serde_json::to_value(publish_blocked_v1(code))?;
    if let (Value::Object(body), Value::Object(counts)) = (&mut body, counts) {
        body.extend(counts);
    }
    Ok(Outcome { status: 403, body })
}

/// The names of the importer from those of the API, or from its own. What is `null` was not sent.
fn row(sent: &Value) -> BulkRow {
    let first = |names: &[&str]| {
        let mut values = names.iter().filter_map(|name| sent.get(name));
        values
            .find(|value| !value.is_null())
            .map(|value| to_text(Some(value)))
    };
    let images = sent.get("images").and_then(Value::as_array);
    let images: Vec<String> = images
        .into_iter()
        .flatten()
        .map(|url| trim(&to_text(Some(url))).to_owned())
        .filter(|url| !url.is_empty())
        .collect();
    let images = if images.is_empty() {
        first(&["image_urls"])
    } else {
        Some(images.join("|"))
    };
    let texts = [
        ("category_slug", first(&["categorySlug", "category_slug"])),
        ("title", first(&["title"])),
        ("description", first(&["description"])),
        ("district", first(&["district"])),
        ("condition", first(&["condition"])),
        ("image_urls", images),
        ("external_id", first(&["externalId", "external_id"])),
    ];
    let texts = texts
        .into_iter()
        .filter_map(|(name, text)| Some((name.to_owned(), Value::from(text?))));
    let mut row: Map<String, Value> = texts.collect();
    // As it was sent: the importer reads it.
    if let Some(price) = sent.get("price") {
        row.insert("price".to_owned(), price.clone());
    }
    BulkRow(row.into())
}
