//! `src/lib/ucp/catalog.ts`; unit `shared:lib/ucp#1`, note `shared-lib_ucp-1.md`.
//!
//! eno.vn's catalog over UCP 2026-08-25: goods for sale only. Visibility and seller text are the MCP search server's,
//! reused. A partner shop's product names the shop and links its own return policy. No guessed fact.
//!
//! A caller makes one [`Catalog`] for the process (the feed it searches keeps memory) and writes an answer with
//! `js_compat::json::stringify`.

#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashMap;

use eno_base::listing_condition::condition_choice;
use eno_base::listing_where::{Column, ListingWhere, Scalar, Test};
use eno_base::log::{ErrorInfo, log_error};
use eno_base::partner_return_policies::{
    PARTNER_RETURN_POLICIES, PartnerReturnPolicy, partner_return_policy,
};
use eno_base::strip_md::strip_markdown;
use eno_base::taxonomy::TAXONOMY;
use eno_browse::listings_feed_payload::FeedPayloads;
use eno_core::cx::{Cx, Error};
use eno_core::edition_scope::{EditionScope, RequestMemo};
use eno_db::DbError;
use eno_imports::vehicle_rental_listing::redact_contact;
use eno_listings::product_feed::{AttrSource, feed_identifiers, gpc_for};
use eno_listings::semantic_rank::{Engine, VertexEngine};
use eno_oauth::protected_resource::Site;
use js_compat::text::{to_lower_case, trim};
use js_compat::value::{to_number, to_text};
use serde_json::{Map, Value, json};
use sqlx::{Postgres, QueryBuilder};

use crate::mcp_search_tools::{
    ListingDetail, ListingRow, SearchDeps, SearchError, SearchOut, Surface, get_listing_details,
    search_listings,
};
use crate::ucp_ad_item::{AdTarget, Inputs, Lang, ad_product, inputs_json, parse_ad_id, target};
use crate::ucp_agent::{CHECKOUT_VERSION, CatalogError, UCP_CHECKOUT};
use crate::ucp_vietqr_handler::vietqr_profile_handlers;

pub const UCP_VERSION: &str = "2026-08-25";
const SPEC: &str = "https://ucp.dev/2026-08-25";
pub const UCP_SEARCH: &str = "dev.ucp.shopping.catalog.search";
pub const UCP_LOOKUP: &str = "dev.ucp.shopping.catalog.lookup";

const LIMIT_DEFAULT: f64 = 10.0;
/// The MCP search's own page cap.
const LIMIT_MAX: f64 = 20.0;
const OFFSET_MAX: i64 = 200;
/// Each id is one detail read: the rate limit counts requests.
const LOOKUP_MAX: usize = 10;

#[derive(Clone, Debug)]
pub struct UcpRequestError {
    pub code: &'static str,
    pub message: String,
}

fn request(code: &'static str, message: impl Into<String>) -> UcpRequestError {
    UcpRequestError {
        code,
        message: message.into(),
    }
}

/// What the catalog reads. One for the process.
pub struct Catalog<E: Engine = VertexEngine> {
    cx: Cx,
    search: SearchDeps<E>,
    scope: EditionScope,
}

impl<E: Engine> Catalog<E> {
    #[must_use]
    pub fn new(cx: &Cx, scope: EditionScope, feeds: FeedPayloads<E>) -> Self {
        Self {
            cx: cx.clone(),
            search: SearchDeps::new(cx, scope.clone(), feeds),
            scope,
        }
    }
}

/// The business profile served at `/.well-known/ucp`.
#[must_use]
pub fn ucp_profile(site: &Site) -> Value {
    profile_with(site, vietqr_profile_handlers(site))
}

fn profile_with(site: &Site, payment_handlers: Value) -> Value {
    let endpoint = format!("{}/api/ucp", site.issuer);
    let service = |transport: &str, schema: &str, endpoint: String| {
        json!({
            "version": UCP_VERSION,
            "spec": format!("{SPEC}/specification/overview"),
            "transport": transport,
            "schema": format!("{SPEC}/services/shopping/{schema}"),
            "endpoint": endpoint,
        })
    };
    let capability = |version: &str, spec: &str, schema: &str| {
        json!([{
            "version": version,
            "spec": format!("{SPEC}/specification/shopping/{spec}"),
            "schema": format!("{SPEC}/schemas/shopping/{schema}.json"),
        }])
    };
    let mut capabilities = Map::new();
    capabilities.insert(
        UCP_SEARCH.to_owned(),
        capability(UCP_VERSION, "catalog/search", "catalog_search"),
    );
    capabilities.insert(
        UCP_LOOKUP.to_owned(),
        capability(UCP_VERSION, "catalog/lookup", "catalog_lookup"),
    );
    // eno.vn's own ads only: paid on eno.vn by VietQR, the handler below.
    capabilities.insert(
        UCP_CHECKOUT.to_owned(),
        capability(CHECKOUT_VERSION, "checkout", "checkout"),
    );
    json!({
        "ucp": {
            "version": UCP_VERSION,
            "services": {
                "dev.ucp.shopping": [
                    service("rest", "rest.openapi.json", endpoint.clone()),
                    service("mcp", "mcp.openrpc.json", format!("{endpoint}/mcp")),
                ],
            },
            "capabilities": capabilities,
            "payment_handlers": payment_handlers,
        }
    })
}

/// The `ucp` member of a catalog answer: version, status, the capability used.
fn meta(capability: &str, status: &str) -> Value {
    let mut used = Map::new();
    used.insert(capability.to_owned(), json!([{ "version": UCP_VERSION }]));
    json!({ "version": UCP_VERSION, "status": status, "capabilities": used })
}

/// A UCP error body.
#[must_use]
pub fn ucp_error(capability: &str, code: &str, content: &str) -> Value {
    json!({
        "ucp": meta(capability, "error"),
        "messages": [{ "type": "error", "code": code, "content": content, "severity": "unrecoverable" }],
    })
}

/// A whole number without `.0`.
fn number(n: f64) -> Value {
    if n.fract() == 0.0 && n.abs() < 9_007_199_254_740_992.0 {
        // Within 2^53, so the cast is exact.
        Value::from(n as i64)
    } else {
        Value::from(n)
    }
}

/// `Number.isInteger(v)`: a number, not a text that reads as one.
fn integer(v: Option<&Value>) -> Option<f64> {
    v.and_then(Value::as_f64)
        .filter(|n| n.is_finite() && n.fract() == 0.0)
}

/// The request's `context.language`: Vietnamese when it starts with "vi", else English.
fn lang_of(body: &Value) -> Lang {
    let language = body
        .get("context")
        .and_then(|c| c.get("language"))
        .and_then(Value::as_str);
    match language {
        Some(l) if to_lower_case(l).starts_with("vi") => Lang::Vi,
        _ => Lang::En,
    }
}

/// A category filter value to one of the marketplace's category slugs (by slug or name, any case).
fn category_slug(value: &str) -> Option<&'static str> {
    let v = to_lower_case(trim(value));
    TAXONOMY
        .iter()
        .find(|c| {
            c.slug != "teachers"
                && (c.slug == v || to_lower_case(&c.name) == v || to_lower_case(&c.name_vi) == v)
        })
        .map(|c| c.slug.as_str())
}

/// The marketplace path in the request's language: "Electronics > Phones", or the category alone.
fn category_path(slug: &str, sub: Option<&str>, lang: Lang) -> String {
    let Some(c) = TAXONOMY.iter().find(|c| c.slug == slug) else {
        return slug.to_owned();
    };
    let pick = |name: &str, name_vi: &str| match lang {
        Lang::Vi => name_vi.to_owned(),
        Lang::En => name.to_owned(),
    };
    let s = sub
        .filter(|sub| !sub.is_empty())
        .and_then(|sub| c.subcategories.iter().find(|x| x.slug == sub));
    match s {
        Some(s) => format!(
            "{} > {}",
            pick(&c.name, &c.name_vi),
            pick(&s.name, &s.name_vi)
        ),
        None => pick(&c.name, &c.name_vi),
    }
}

/// Cursor = the next offset, base64url JSON.
fn encode_cursor(offset: i64) -> String {
    js_compat::base64::encode_url(format!(r#"{{"o":{offset}}}"#).as_bytes())
}

fn decode_cursor(cursor: Option<&Value>) -> Result<i64, UcpRequestError> {
    match cursor {
        None | Some(Value::Null) => return Ok(0),
        Some(Value::String(s)) if s.is_empty() => return Ok(0),
        _ => {}
    }
    let bytes = js_compat::base64::decode_lenient(&to_text(cursor));
    let parsed = js_compat::json::parse(&String::from_utf8_lossy(&bytes)).ok();
    let offset = integer(parsed.as_ref().and_then(|v| v.get("o")));
    match offset {
        // Within 0..=200, so the cast is exact.
        Some(o) if o >= 0.0 && o <= OFFSET_MAX as f64 => Ok(o as i64),
        _ => Err(request(
            "invalid_cursor",
            "The pagination cursor is not one this catalog issued.",
        )),
    }
}

/// What `search_listings` is asked and what the answer adds.
struct SearchRequest {
    args: Map<String, Value>,
    messages: Vec<Value>,
    lang: Lang,
}

fn read_search(body: &Value) -> Result<SearchRequest, UcpRequestError> {
    // `get` of anything but an object finds nothing, which is TypeScript's `{}`.
    let filters = body.get("filters");
    let pagination = body.get("pagination");
    let limit = match pagination.and_then(|p| p.get("limit")) {
        None | Some(Value::Null) => LIMIT_DEFAULT,
        value => to_number(value),
    };
    if !limit.is_finite() || limit.fract() != 0.0 || limit < 1.0 {
        return Err(request(
            "invalid_request",
            "`pagination.limit` must be a whole number of at least 1.",
        ));
    }
    let offset = decode_cursor(pagination.and_then(|p| p.get("cursor")))?;
    // The feed takes one category, so the first one this catalog knows is used.
    let cats: Vec<&str> = filters
        .and_then(|f| f.get("categories"))
        .and_then(Value::as_array)
        .map(|c| c.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let slugs: Vec<&str> = cats.iter().filter_map(|c| category_slug(c)).collect();
    let mut messages = Vec::new();
    if !cats.is_empty() && slugs.is_empty() {
        let named = cats[..cats.len().min(3)].join(", ");
        messages.push(json!({
            "type": "info",
            "code": "not_found",
            "content": format!("No category here matches {named}; searched every category."),
        }));
    } else if slugs.len() > 1 {
        messages.push(json!({
            "type": "info",
            "content": format!("Searched the first matching category ({}) only.", slugs[0]),
        }));
    }
    let price = filters.and_then(|f| f.get("price"));
    let lang = lang_of(body);

    let mut args = Map::new();
    let mut set = |name: &str, value: Value| {
        args.insert(name.to_owned(), value);
    };
    if let Some(q) = body.get("query").and_then(Value::as_str) {
        set("q", q.into());
    }
    if let Some(category) = slugs.first() {
        set("category", (*category).into());
    }
    set("type", "sell".into());
    // At least 1 đồng: "contact for price" rows never reach a catalog that must state one.
    let min = integer(price.and_then(|p| p.get("min"))).unwrap_or(1.0);
    set("price_min", number(min.max(1.0)));
    if let Some(max) = integer(price.and_then(|p| p.get("max"))) {
        set("price_max", number(max));
    }
    set("limit", number(limit.min(LIMIT_MAX)));
    set("offset", offset.into());
    set(
        "lang",
        match lang {
            Lang::Vi => "vi".into(),
            Lang::En => "en".into(),
        },
    );
    Ok(SearchRequest {
        args,
        messages,
        lang,
    })
}

/// A listing as either read gives it.
struct Row {
    id: String,
    title: String,
    price: f64,
    condition: Option<String>,
    location: Option<String>,
    district: Option<String>,
    city: Option<String>,
    category: String,
    subcategory: Option<String>,
    negotiable: bool,
    posted_at: String,
    images: Vec<String>,
    sponsored: bool,
    url: String,
    /// The detail read only.
    description: Option<String>,
}

impl Row {
    fn card(r: &ListingRow) -> Self {
        Self {
            id: r.id.clone(),
            title: r.title.clone(),
            price: r.price,
            condition: r.condition.clone(),
            location: r.location.clone(),
            district: r.district.clone(),
            city: r.city.clone(),
            category: r.category.clone(),
            subcategory: r.subcategory.clone(),
            negotiable: r.negotiable,
            posted_at: r.posted_at.clone(),
            images: r.image.iter().filter(|i| !i.is_empty()).cloned().collect(),
            sponsored: r.sponsored == Some(true),
            url: r.url.clone(),
            description: None,
        }
    }

    fn detail(r: ListingDetail) -> Self {
        Self {
            id: r.id,
            title: r.title,
            price: r.price,
            condition: r.condition,
            location: r.location,
            district: r.district,
            city: r.city,
            category: r.category,
            subcategory: r.subcategory,
            negotiable: r.negotiable,
            posted_at: r.posted_at,
            images: r.images,
            sponsored: r.sponsored == Some(true),
            url: r.url,
            description: Some(r.description),
        }
    }
}

/// Only a positive price is published.
fn priced(price: f64) -> bool {
    price.is_finite() && price > 0.0
}

/// Seller text as it may leave the site: no markdown, no contact details.
fn off_site_or_null(value: Option<&str>) -> Option<String> {
    let clean = redact_contact(&strip_markdown(value?));
    let mut out = String::with_capacity(clean.len());
    // `/[ \t]+/g` to one space.
    let mut run = false;
    for c in clean.chars() {
        let gap = c == ' ' || c == '\t';
        if !gap {
            out.push(c);
        } else if !run {
            out.push(' ');
        }
        run = gap;
    }
    let out = trim(&out);
    (!out.is_empty()).then(|| out.to_owned())
}

#[derive(Debug, Default)]
struct Facts {
    brand: Option<String>,
    model: Option<String>,
    mpn: Option<String>,
    gtin: Option<String>,
}

/// id, `brandSlug`, model, attributes.
type FactRow = (String, Option<String>, Option<String>, Option<String>);

fn facts_of(rows: Vec<FactRow>, brands: &HashMap<String, String>) -> HashMap<String, Facts> {
    rows.into_iter()
        .map(|(id, brand_slug, model, attributes)| {
            let model = off_site_or_null(model.as_deref());
            let slug = brand_slug.as_deref();
            let ident = feed_identifiers(attributes.as_deref().map(AttrSource::Text), slug);
            // An MPN that only repeats the model says nothing new.
            let mpn = ident
                .mpn
                .filter(|mpn| !mpn.is_empty() && Some(mpn) != model.as_ref());
            let brand = slug
                .filter(|slug| !slug.is_empty())
                .and_then(|slug| brands.get(slug))
                .filter(|name| !name.is_empty())
                .cloned();
            let facts = Facts {
                brand,
                mpn: off_site_or_null(mpn.as_deref()),
                gtin: ident.gtin.filter(|g| !g.is_empty()),
                model,
            };
            (id, facts)
        })
        .collect()
}

fn texts(values: &[&str]) -> Vec<Scalar> {
    values
        .iter()
        .map(|v| Scalar::Text((*v).to_owned()))
        .collect()
}

fn failed(error: sqlx::Error) -> Error {
    DbError::from(error).into()
}

fn log_degraded(place: &str, error: impl std::fmt::Display) {
    let info = ErrorInfo {
        name: Some("Error".to_owned()),
        message: error.to_string(),
        stack: None,
    };
    log_error(info, Map::from_iter([("where".to_owned(), place.into())]));
}

/// `SELECT {columns} FROM "Listing"` under the edition's scope (teachers out), over `filter`.
async fn scoped_select(
    scope: &EditionScope,
    columns: &str,
    filter: ListingWhere,
) -> Result<QueryBuilder<Postgres>, Error> {
    let scope = scope
        .scoped_listing(Some(&RequestMemo::new()), false)
        .await
        .map_err(|e| Error::Other(e.to_string()))?;
    let mut sql: QueryBuilder<Postgres> =
        QueryBuilder::new(format!(r#"SELECT {columns} FROM "Listing" l WHERE "#));
    scope.and_onto(filter).push_sql(&mut sql, "l");
    Ok(sql)
}

async fn read_facts<E: Engine>(
    c: &Catalog<E>,
    ids: &[&str],
) -> Result<HashMap<String, Facts>, Error> {
    let filter = ListingWhere::Is(Column::Id, Test::In(texts(ids)));
    let columns = r#"l.id, l."brandSlug", l.model, l.attributes"#;
    let mut sql = scoped_select(&c.scope, columns, filter).await?;
    let rows: Vec<FactRow> = sql
        .build_query_as()
        .fetch_all(&c.cx.db)
        .await
        .map_err(failed)?;
    let slugs: Vec<&str> = rows
        .iter()
        .filter_map(|r| r.1.as_deref())
        .filter(|s| !s.is_empty())
        .collect();
    let brands: Vec<(String, String)> = if slugs.is_empty() {
        Vec::new()
    } else {
        sqlx::query_as(r#"SELECT slug, name FROM "Brand" WHERE slug = ANY($1)"#)
            .bind(&slugs)
            .fetch_all(&c.cx.db)
            .await
            .map_err(failed)?
    };
    Ok(facts_of(rows, &brands.into_iter().collect()))
}

/// Brand (display name), model and identifiers. Degrades to nothing on a failure.
async fn listing_facts<E: Engine>(c: &Catalog<E>, ids: &[&str]) -> HashMap<String, Facts> {
    if ids.is_empty() {
        return HashMap::new();
    }
    read_facts(c, ids).await.unwrap_or_else(|error| {
        log_degraded("ucp.listing-facts", error);
        HashMap::new()
    })
}

type Policies = HashMap<String, &'static PartnerReturnPolicy>;

async fn read_policies<E: Engine>(c: &Catalog<E>, ids: &[&str]) -> Result<Policies, Error> {
    let shops: Vec<&str> = PARTNER_RETURN_POLICIES
        .iter()
        .map(|p| p.seller_id.as_str())
        .collect();
    let filter = ListingWhere::And(vec![
        ListingWhere::Is(Column::Id, Test::In(texts(ids))),
        ListingWhere::Is(Column::SellerId, Test::In(texts(&shops))),
    ]);
    let mut sql = scoped_select(&c.scope, r#"l.id, l."sellerId""#, filter).await?;
    let rows: Vec<(String, String)> = sql
        .build_query_as()
        .fetch_all(&c.cx.db)
        .await
        .map_err(failed)?;
    Ok(rows
        .into_iter()
        .filter_map(|(id, seller)| Some((id, partner_return_policy(Some(&seller))?)))
        .collect())
}

/// Which of these listings a partner shop sells. Only partner rows come back. Degrades to nothing on a failure.
async fn partner_policies<E: Engine>(c: &Catalog<E>, ids: &[&str]) -> Policies {
    if ids.is_empty() {
        return HashMap::new();
    }
    read_policies(c, ids).await.unwrap_or_else(|error| {
        log_degraded("ucp.partner-policies", error);
        HashMap::new()
    })
}

/// What the two extra reads say of the rows.
#[derive(Default)]
struct Extra {
    partners: Policies,
    facts: HashMap<String, Facts>,
}

async fn extra<E: Engine>(c: &Catalog<E>, ids: &[&str]) -> Extra {
    let (partners, facts) = tokio::join!(partner_policies(c, ids), listing_facts(c, ids));
    Extra { partners, facts }
}

/// The response's `policies`: one return policy per partner, over the products it sells.
fn return_policies(targets: &[(String, Option<&PartnerReturnPolicy>)], lang: Lang) -> Vec<Value> {
    let mut groups: Vec<(&PartnerReturnPolicy, Vec<&str>)> = Vec::new();
    for (path, policy) in targets {
        let Some(policy) = *policy else { continue };
        match groups.iter_mut().find(|(p, _)| p.url == policy.url) {
            Some((_, paths)) => paths.push(path),
            None => groups.push((policy, vec![path])),
        }
    }
    groups
        .into_iter()
        .map(|(policy, paths)| {
            let name = &policy.name;
            let plain = match lang {
                Lang::Vi => format!(
                    "Bán bởi {name}: đổi trả và hoàn tiền theo chính sách riêng của {name} trên website của họ."
                ),
                Lang::En => format!(
                    "Sold by {name}: returns, exchanges and refunds follow {name}'s own policy on its website."
                ),
            };
            json!({
                "type": "dev.ucp.shopping.policy.return",
                "description": { "plain": plain },
                "url": policy.url,
                "applies_to": paths,
            })
        })
        .collect()
}

fn filled(value: Option<&str>) -> Option<&str> {
    value.filter(|v| !v.is_empty())
}

/// One listing to a UCP product with its single variant (a listing is one item; its id is both).
fn to_product(r: &Row, inputs: Option<Value>, lang: Lang, extra: &Extra) -> Value {
    let policy = extra.partners.get(&r.id);
    let facts = extra.facts.get(&r.id);
    let place = [&r.location, &r.district, &r.city]
        .into_iter()
        .filter_map(|p| filled(p.as_deref()))
        .collect::<Vec<_>>()
        .join(", ");
    let raw_condition = filled(r.condition.as_deref());
    let plain = match r.description.as_deref().map(trim) {
        Some(d) if !d.is_empty() => d.to_owned(),
        _ => {
            let said = raw_condition.map(|c| format!("Condition: {c}"));
            [
                Some(r.title.as_str()),
                said.as_deref(),
                Some(place.as_str()),
            ]
            .into_iter()
            .filter_map(filled)
            .collect::<Vec<_>>()
            .join(". ")
        }
    };
    let price = json!({ "amount": number(js_compat::number::round(r.price)), "currency": "VND" });
    // The form's three words when the seller picked one; otherwise the seller's own words.
    let condition = raw_condition.map(|raw| condition_choice(Some(raw)).map_or(raw, |c| c.value));

    let mut variant = Map::new();
    variant.insert("id".into(), r.id.as_str().into());
    variant.insert("title".into(), r.title.as_str().into());
    variant.insert("description".into(), json!({ "plain": plain }));
    variant.insert("url".into(), r.url.as_str().into());
    variant.insert("price".into(), price.clone());
    variant.insert(
        "availability".into(),
        json!({ "available": true, "status": "in_stock" }),
    );
    if let Some(gtin) = facts.and_then(|f| f.gtin.as_deref()) {
        variant.insert(
            "barcodes".into(),
            json!([{ "type": "GTIN", "value": gtin }]),
        );
    }
    if let Some(p) = policy {
        let title = match lang {
            Lang::Vi => format!("Chính sách đổi trả của {}", p.name),
            Lang::En => format!("{} return policy", p.name),
        };
        variant.insert(
            "seller".into(),
            json!({ "name": p.name, "links": [{ "type": "refund_policy", "url": p.url, "title": title }] }),
        );
    }
    if let Some(inputs) = inputs {
        variant.insert("inputs".into(), inputs);
    }

    let mut categories = vec![json!({
        "value": category_path(&r.category, r.subcategory.as_deref(), lang),
        "taxonomy": "merchant",
    })];
    if let Some(gpc) = filled(gpc_for(&r.category, r.subcategory.as_deref())) {
        categories.push(json!({ "value": gpc, "taxonomy": "google_product_category" }));
    }
    let media: Vec<Value> = r
        .images
        .iter()
        .enumerate()
        .map(|(i, url)| {
            let alt = if i == 0 {
                r.title.clone()
            } else {
                format!("{} ({})", r.title, i + 1)
            };
            json!({ "type": "image", "url": url, "alt_text": alt })
        })
        .collect();
    let mut tags: Vec<&str> = Vec::new();
    if let Some(c) = condition.filter(|c| condition_choice(Some(c)).is_some()) {
        tags.push(c);
    }
    if r.negotiable {
        tags.push("negotiable");
    }
    if r.sponsored {
        tags.push("sponsored");
    }
    let mut metadata = Map::new();
    let mut set = |name: &str, value: Option<&str>| {
        if let Some(value) = filled(value) {
            metadata.insert(name.to_owned(), value.into());
        }
    };
    set("condition", condition);
    set("brand", facts.and_then(|f| f.brand.as_deref()));
    set("model", facts.and_then(|f| f.model.as_deref()));
    set("mpn", facts.and_then(|f| f.mpn.as_deref()));
    let mut location = Map::new();
    for (name, value) in [
        ("area", &r.location),
        ("district", &r.district),
        ("city", &r.city),
    ] {
        if let Some(value) = filled(value.as_deref()) {
            location.insert(name.to_owned(), value.into());
        }
    }
    location.insert("country".to_owned(), "VN".into());
    metadata.insert("location".to_owned(), location.into());
    metadata.insert("negotiable".to_owned(), r.negotiable.into());
    if !r.posted_at.is_empty() {
        metadata.insert("posted_at".to_owned(), r.posted_at.as_str().into());
    }

    json!({
        "id": r.id,
        "title": r.title,
        "description": { "plain": plain },
        "url": r.url,
        "categories": categories,
        "price_range": { "min": price, "max": price },
        "media": media,
        "tags": tags,
        "metadata": metadata,
        "variants": [variant],
    })
}

fn priced_rows(out: &SearchOut) -> Vec<Row> {
    out.listings
        .iter()
        .filter(|l| priced(l.price))
        .map(Row::card)
        .collect()
}

fn search_body(
    asked: SearchRequest,
    total: i64,
    next_offset: Option<i64>,
    rows: &[Row],
    extra: &Extra,
) -> Value {
    let SearchRequest { messages, lang, .. } = asked;
    let products: Vec<Value> = rows
        .iter()
        .map(|r| to_product(r, None, lang, extra))
        .collect();
    let targets: Vec<_> = rows
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let policy = extra.partners.get(&r.id).copied();
            (format!("$.products[{i}]"), policy)
        })
        .collect();
    let policies = return_policies(&targets, lang);
    // Held here too, so a cursor this catalog issues always decodes.
    let next = next_offset.filter(|n| *n <= OFFSET_MAX);
    let mut pagination = Map::new();
    pagination.insert("has_next_page".into(), next.is_some().into());
    if let Some(next) = next {
        pagination.insert("cursor".into(), encode_cursor(next).into());
    }
    pagination.insert("total_count".into(), total.into());
    let mut body = json!({
        "ucp": meta(UCP_SEARCH, "success"),
        "products": products,
        "pagination": pagination,
    });
    if !policies.is_empty() {
        body["policies"] = policies.into();
    }
    if !messages.is_empty() {
        body["messages"] = messages.into();
    }
    body
}

/// The search tool names what is wrong with the request (a negative price): the caller's error, not ours.
fn search_failure(error: SearchError) -> CatalogError {
    match error {
        SearchError::Tool(e) => CatalogError::Request(request("invalid_request", e.message)),
        SearchError::Internal(e) => CatalogError::Internal(e),
    }
}

/// `POST /catalog/search`.
pub async fn ucp_search<E: Engine>(c: &Catalog<E>, body: &Value) -> Result<Value, CatalogError> {
    let asked = read_search(body).map_err(CatalogError::Request)?;
    let out = search_listings(&c.search, &asked.args, Surface::Site)
        .await
        .map_err(search_failure)?;
    let rows = priced_rows(&out);
    let ids: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
    let extra = extra(c, &ids).await;
    Ok(search_body(
        asked,
        out.total,
        out.next_offset,
        &rows,
        &extra,
    ))
}

/// One listing in full (the MCP detail read), or `None` when no live listing for sale has that id.
async fn read_one<E: Engine>(c: &Catalog<E>, id: &str) -> Result<Option<Row>, Error> {
    let args = Map::from_iter([("id".to_owned(), id.into())]);
    let listing = match get_listing_details(&c.search, &args, Surface::Site).await {
        Ok(out) => out.listing,
        Err(SearchError::Tool(_)) => return Ok(None),
        Err(SearchError::Internal(error)) => return Err(error),
    };
    Ok(sold_row(listing))
}

/// Only a live listing for sale with a price is a product.
fn sold_row(listing: ListingDetail) -> Option<Row> {
    let sold_here = listing.listing_type == "sell" && listing.status == "active";
    (sold_here && priced(listing.price)).then(|| Row::detail(listing))
}

/// The ids of a lookup: ads grouped by listing, the others as goods.
struct LookupPlan {
    ads: Vec<(String, Inputs)>,
    goods: Vec<String>,
}

fn read_ids(body: &Value) -> Result<LookupPlan, UcpRequestError> {
    let ids: Vec<&str> = body
        .get("ids")
        .and_then(Value::as_array)
        .map(|ids| {
            ids.iter()
                .filter_map(Value::as_str)
                .map(trim)
                .filter(|id| !id.is_empty())
                .collect()
        })
        .unwrap_or_default();
    if ids.is_empty() {
        return Err(request(
            "invalid_request",
            "`ids` must list at least one product or variant id.",
        ));
    }
    if ids.len() > LOOKUP_MAX {
        return Err(request(
            "invalid_request",
            format!("At most {LOOKUP_MAX} ids per lookup."),
        ));
    }
    let mut plan = LookupPlan {
        ads: Vec::new(),
        goods: Vec::new(),
    };
    for (at, id) in ids.iter().enumerate() {
        if ids[..at].contains(id) {
            continue;
        }
        let Some((listing, period)) = parse_ad_id(id) else {
            plan.goods.push((*id).to_owned());
            continue;
        };
        let how = if period.is_some() {
            "exact"
        } else {
            "featured"
        };
        let period = period.unwrap_or(eno_ads::bank_periods::BankPeriod::Week);
        let input = ((*id).to_owned(), how);
        let Some((_, group)) = plan.ads.iter_mut().find(|(l, _)| *l == listing) else {
            plan.ads.push((listing, vec![(period, vec![input])]));
            continue;
        };
        match group.iter_mut().find(|(p, _)| *p == period) {
            Some((_, named)) => named.push(input),
            None => group.push((period, vec![input])),
        }
    }
    Ok(plan)
}

fn lookup_body(
    lang: Lang,
    found: &[(String, Option<Row>)],
    ads: &[(Inputs, Option<AdTarget>)],
    extra: &Extra,
) -> Value {
    let hits: Vec<(&str, &Row)> = found
        .iter()
        .filter_map(|(id, row)| Some((id.as_str(), row.as_ref()?)))
        .collect();
    let mut products: Vec<Value> = hits
        .iter()
        .map(|(id, r)| {
            let inputs = inputs_json(&[((*id).to_owned(), "exact")]);
            to_product(r, Some(inputs), lang, extra)
        })
        .collect();
    let targets: Vec<_> = hits
        .iter()
        .enumerate()
        .map(|(i, (_, r))| {
            let policy = extra.partners.get(&r.id).copied();
            (format!("$.products[{i}]"), policy)
        })
        .collect();
    let policies = return_policies(&targets, lang);
    let mut missing: Vec<&str> = found
        .iter()
        .filter(|(_, row)| row.is_none())
        .map(|(id, _)| id.as_str())
        .collect();
    for (inputs, target) in ads {
        match target {
            Some(t) => products.push(ad_product(t, lang, Some(inputs))),
            None => missing.extend(
                inputs
                    .iter()
                    .flat_map(|(_, named)| named.iter().map(|(id, _)| id.as_str())),
            ),
        }
    }
    let mut body = json!({ "ucp": meta(UCP_LOOKUP, "success"), "products": products });
    if !policies.is_empty() {
        body["policies"] = policies.into();
    }
    if !missing.is_empty() {
        body["messages"] = missing
            .iter()
            .map(|id| json!({ "type": "info", "code": "not_found", "content": id }))
            .collect();
    }
    body
}

/// `POST /catalog/lookup`: product and variant ids are one id here.
pub async fn ucp_lookup<E: Engine>(c: &Catalog<E>, body: &Value) -> Result<Value, CatalogError> {
    let plan = read_ids(body).map_err(CatalogError::Request)?;
    let mut ads = Vec::with_capacity(plan.ads.len());
    for (listing, inputs) in plan.ads {
        let t = target(&c.cx, &c.search, &listing)
            .await
            .map_err(CatalogError::Internal)?;
        ads.push((inputs, t));
    }
    let mut found = Vec::with_capacity(plan.goods.len());
    for id in plan.goods {
        let row = read_one(c, &id).await.map_err(CatalogError::Internal)?;
        found.push((id, row));
    }
    let ids: Vec<&str> = found
        .iter()
        .filter_map(|(_, r)| Some(r.as_ref()?.id.as_str()))
        .collect();
    let extra = extra(c, &ids).await;
    Ok(lookup_body(lang_of(body), &found, &ads, &extra))
}

/// The id a product request names.
fn product_id(body: &Value) -> Result<&str, UcpRequestError> {
    let id = body.get("id").and_then(Value::as_str).map_or("", trim);
    if id.is_empty() {
        return Err(request("invalid_request", "`id` is required."));
    }
    Ok(id)
}

fn ad_answer(id: &str, lang: Lang, found: Option<&AdTarget>) -> Value {
    match found {
        Some(t) => {
            json!({ "ucp": meta(UCP_LOOKUP, "success"), "product": ad_product(t, lang, None) })
        }
        None => ucp_error(
            UCP_LOOKUP,
            "not_found",
            &format!("No live listing on eno.vn can carry the ad {id}."),
        ),
    }
}

fn product_body(id: &str, lang: Lang, row: Option<&Row>, extra: &Extra) -> Value {
    // A business outcome, not a transport failure: 200 with `ucp.status` "error".
    let Some(r) = row else {
        return ucp_error(
            UCP_LOOKUP,
            "not_found",
            &format!("No live listing for sale has the id {id}."),
        );
    };
    let policy = extra.partners.get(&r.id).copied();
    let policies = return_policies(&[("$.product".to_owned(), policy)], lang);
    let mut body = json!({
        "ucp": meta(UCP_LOOKUP, "success"),
        "product": to_product(r, None, lang, extra),
    });
    if !policies.is_empty() {
        body["policies"] = policies.into();
    }
    body
}

/// `POST /catalog/product`. An answer is always HTTP 200.
pub async fn ucp_product<E: Engine>(c: &Catalog<E>, body: &Value) -> Result<Value, CatalogError> {
    let id = product_id(body).map_err(CatalogError::Request)?;
    let lang = lang_of(body);
    if let Some((listing, _)) = parse_ad_id(id) {
        let t = target(&c.cx, &c.search, &listing)
            .await
            .map_err(CatalogError::Internal)?;
        return Ok(ad_answer(id, lang, t.as_ref()));
    }
    let row = read_one(c, id).await.map_err(CatalogError::Internal)?;
    let ids: Vec<&str> = row.iter().map(|r| r.id.as_str()).collect();
    let extra = extra(c, &ids).await;
    Ok(product_body(id, lang, row.as_ref(), &extra))
}

#[cfg(test)]
#[path = "ucp_catalog_tests.rs"]
mod tests;
