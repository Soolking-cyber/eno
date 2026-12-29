//! `src/lib/nlweb.ts`; unit `area:page-ask#1`, note `area-page-ask-1.md`.
//!
//! NLWeb v0.55 over the public listing search: this file only translates the request and the rows. The route is
//! [`crate::routes::ask`]. The summary of mode `summarize` is a sentence built from the counts, never generated text.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use js_compat::number;
use js_compat::text::{to_lower_case, trim};
use serde_json::{Map, Value, json};

use crate::ucp_ad_item::Lang;

pub const NLWEB_VERSION: &str = "0.55";
/// The search tool's own bound on `q`, in UTF-16 units.
pub const QUERY_MAX: usize = 120;

/// `Failure`: the code and the sentence of a failure envelope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub code: &'static str,
    pub message: String,
}

impl Failure {
    #[must_use]
    pub fn new(code: &'static str, message: &str) -> Self {
        Self {
            code,
            message: message.to_owned(),
        }
    }
}

/// `Row`: one row of the search tool, as far as an item reads it. An empty text counts as none, as in JavaScript.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
pub struct ListingRow {
    pub title: String,
    pub price: Option<f64>,
    pub price_unit: Option<String>,
    pub listing_type: Option<String>,
    pub condition: Option<String>,
    pub location: Option<String>,
    pub district: Option<String>,
    pub city: Option<String>,
    pub category: Option<String>,
    pub image: Option<String>,
    pub posted_at: Option<String>,
    #[serde(default)]
    pub sponsored: bool,
    pub url: String,
}

#[derive(Clone, Debug)]
pub struct AskRequest {
    pub text: String,
    pub lang: Lang,
    pub streaming: bool,
    pub summarize: bool,
}

/// The first `q=<digits and dots>` among the parameters of a media range: `(?:^|;)\s*q\s*=\s*([0-9.]+)`.
fn quality(parameters: &str) -> Option<&str> {
    let found = |text: &'_ str| -> Option<(usize, usize)> {
        let value = trim_start(trim_start(text).strip_prefix('q')?);
        let value = trim_start(value.strip_prefix('=')?);
        let digits = value
            .find(|c: char| !(c.is_ascii_digit() || c == '.'))
            .unwrap_or(value.len());
        (digits > 0).then_some((text.len() - value.len(), digits))
    };
    std::iter::once(0)
        .chain(parameters.match_indices(';').map(|(i, _)| i + 1))
        .find_map(|start| {
            let text = parameters.get(start..)?;
            let (from, length) = found(text)?;
            text.get(from..from + length)
        })
}

fn trim_start(text: &str) -> &str {
    text.trim_start_matches(js_compat::text::is_space)
}

/// SSE only when asked for plainly: `prefer.streaming: true`, or an Accept whose first choice is `text/event-stream`,
/// with no JSON beside it.
#[must_use]
pub fn wants_stream(prefer: Option<&Map<String, Value>>, accept: Option<&str>) -> bool {
    if let Some(&Value::Bool(asked)) = prefer.and_then(|p| p.get("streaming")) {
        return asked;
    }
    let lowered = to_lower_case(accept.unwrap_or_default());
    let ranges: Vec<&str> = lowered
        .split(',')
        .map(trim)
        .filter(|range| !range.is_empty())
        .collect();
    let Some(parameters) = ranges
        .first()
        .and_then(|first| first.strip_prefix("text/event-stream"))
    else {
        return false;
    };
    if ranges.iter().any(|r| r.starts_with("application/json")) {
        return false;
    }
    quality(parameters).is_none_or(|q| number::from_text(q) != 0.0)
}

/// At most `max` UTF-16 units, never ending on half of a surrogate pair.
fn cut(text: &str, max: usize) -> String {
    let mut units = 0;
    text.chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= max
        })
        .collect()
}

/// The request body as what to search, or the NLWeb failure that says why not.
///
/// # Errors
/// `INVALID_QUERY`, `UNSUPPORTED_FORMAT` or `UNSUPPORTED_MODE`.
pub fn parse_ask(
    body: &Value,
    accept: Option<&str>,
    accept_language: Option<&str>,
) -> Result<AskRequest, Failure> {
    let prefer = body.get("prefer").and_then(Value::as_object);
    let field = |name: &str| prefer.and_then(|p| p.get(name));
    let text = body
        .get("query")
        .and_then(|q| q.get("text"))
        .and_then(Value::as_str)
        .map_or("", trim);
    if text.is_empty() {
        return Err(Failure::new(
            "INVALID_QUERY",
            "query.text is required: what to look for, in English or Vietnamese.",
        ));
    }
    if field("response_format").is_some_and(|f| f.as_str() != Some("conversational_search")) {
        return Err(Failure::new(
            "UNSUPPORTED_FORMAT",
            "This agent answers in the conversational_search format only.",
        ));
    }
    let modes: Vec<&str> = match field("mode").and_then(Value::as_str) {
        Some(mode) => mode
            .split(',')
            .map(trim)
            .filter(|m| !m.is_empty())
            .collect(),
        None => vec!["list"],
    };
    if modes.iter().any(|m| !matches!(*m, "list" | "summarize")) {
        return Err(Failure::new(
            "UNSUPPORTED_MODE",
            "Supported modes: list, summarize.",
        ));
    }
    // The spec's own field first, then the HTTP header.
    let wanted = field("accept-language")
        .and_then(Value::as_str)
        .unwrap_or_else(|| accept_language.unwrap_or_default());
    let lang = if to_lower_case(trim(wanted)).starts_with("vi") {
        Lang::Vi
    } else {
        Lang::En
    };
    Ok(AskRequest {
        text: cut(text, QUERY_MAX),
        lang,
        streaming: wants_stream(prefer, accept),
        summarize: modes.contains(&"summarize"),
    })
}

/// A text that is there and not empty.
fn filled(value: Option<&String>) -> Option<&str> {
    value.map(String::as_str).filter(|v| !v.is_empty())
}

/// schema.org's `OfferItemCondition`; anything else is left out.
fn item_condition(condition: &str) -> Option<&'static str> {
    match to_lower_case(condition).as_str() {
        "new" => Some("https://schema.org/NewCondition"),
        "used" | "like_new" => Some("https://schema.org/UsedCondition"),
        "refurbished" => Some("https://schema.org/RefurbishedCondition"),
        _ => None,
    }
}

/// The period of a price unit (`VND/month`) as a salary's `unitText`: `/\/(hour|day|week|month|year)\b/i`.
fn period(unit: &str) -> Option<&'static str> {
    unit.match_indices('/').find_map(|(at, _)| {
        let rest = unit.get(at + 1..)?;
        ["HOUR", "DAY", "WEEK", "MONTH", "YEAR"]
            .into_iter()
            .find(|word| {
                let Some(head) = rest.get(..word.len()) else {
                    return false;
                };
                let next = rest.as_bytes().get(word.len());
                head.eq_ignore_ascii_case(word)
                    && !next.is_some_and(|&b| b.is_ascii_alphanumeric() || b == b'_')
            })
    })
}

fn put(into: &mut Map<String, Value>, key: &str, value: impl Into<Value>) {
    into.insert(key.to_owned(), value.into());
}

/// One search row as a schema.org item: a `Demand` for a wanted ad, a `JobPosting` for a job, otherwise a `Product` with
/// its `Offer` (price in VND).
#[must_use]
pub fn to_item(r: &ListingRow) -> Value {
    let parts: Vec<&str> = [filled(r.district.as_ref()), filled(r.city.as_ref())]
        .into_iter()
        .flatten()
        .collect();
    let joined = parts.join(", ");
    let place = if joined.is_empty() {
        filled(r.location.as_ref())
    } else {
        Some(joined.as_str())
    };
    let kind = r.listing_type.as_deref();
    let mut item = Map::new();
    put(
        &mut item,
        "@type",
        match kind {
            Some("wanted") => "Demand",
            Some("job") => "JobPosting",
            _ => "Product",
        },
    );
    if kind == Some("job") {
        put(&mut item, "title", r.title.as_str());
    }
    put(&mut item, "name", r.title.as_str());
    put(&mut item, "url", r.url.as_str());
    if let Some(image) = filled(r.image.as_ref()) {
        put(&mut item, "image", image);
    }
    if let Some(posted) = filled(r.posted_at.as_ref()) {
        put(&mut item, "datePosted", posted);
    }
    if r.sponsored {
        put(&mut item, "sponsored", true);
    }
    put(&mut item, "grounding", json!({ "source": r.url }));

    let address = |place: &str| json!({ "@type": "Place", "address": place });
    if kind == Some("job") {
        if let Some(place) = place {
            put(&mut item, "jobLocation", address(place));
        }
        if let Some(price) = r.price {
            let mut value = Map::new();
            put(&mut value, "@type", "QuantitativeValue");
            put(&mut value, "value", price);
            if let Some(unit) = r.price_unit.as_deref().and_then(period) {
                put(&mut value, "unitText", unit);
            }
            let salary = json!({ "@type": "MonetaryAmount", "currency": "VND", "value": value });
            put(&mut item, "baseSalary", salary);
        }
        return Value::Object(item);
    }
    if let Some(category) = filled(r.category.as_ref()) {
        put(&mut item, "category", category);
    }
    if kind == Some("wanted") {
        if let Some(price) = r.price {
            let spec =
                json!({ "@type": "PriceSpecification", "price": price, "priceCurrency": "VND" });
            put(&mut item, "priceSpecification", spec);
        }
        if let Some(place) = place {
            put(&mut item, "availableAtOrFrom", address(place));
        }
        return Value::Object(item);
    }
    if let Some(condition) = filled(r.condition.as_ref()).and_then(item_condition) {
        put(&mut item, "itemCondition", condition);
    }
    if let Some(price) = r.price {
        let mut offer = Map::new();
        put(&mut offer, "@type", "Offer");
        put(&mut offer, "price", number::to_string(price));
        put(&mut offer, "priceCurrency", "VND");
        put(&mut offer, "url", r.url.as_str());
        if let Some(unit) = filled(r.price_unit.as_ref()).filter(|&u| u != "VND") {
            let spec = json!({
                "@type": "UnitPriceSpecification",
                "price": price,
                "priceCurrency": "VND",
                "unitText": unit,
            });
            put(&mut offer, "priceSpecification", spec);
        }
        if kind == Some("rent") {
            let lease = "http://purl.org/goodrelations/v1#LeaseOut";
            put(&mut offer, "businessFunction", lease);
        }
        if let Some(place) = place {
            put(&mut offer, "availableAtOrFrom", address(place));
        }
        put(&mut item, "offers", offer);
    }
    Value::Object(item)
}

/// The results array: the items, led by a counted summary when `summarize` was asked for.
#[must_use]
pub fn to_results(total: f64, rows: &[ListingRow], req: &AskRequest, site: &str) -> Vec<Value> {
    let items = rows.iter().map(to_item);
    if !req.summarize {
        return items.collect();
    }
    let shown = rows.len();
    // Never "3 of about 0".
    let total = number::to_string(total.max(shown as f64));
    // ⛔ The caller's own words are never quoted back under the site's name.
    let text = match req.lang {
        Lang::Vi => format!(
            "{shown} trong khoảng {total} tin đang đăng trên {site} khớp với câu hỏi; mỗi tin dẫn tới trang của nó, nơi có ảnh và liên hệ người bán."
        ),
        Lang::En => format!(
            "{shown} of about {total} live listings on {site} match the question; each links to its page, where the photos are and the seller is contacted."
        ),
    };
    std::iter::once(json!({ "@type": "SearchSummary", "text": text }))
        .chain(items)
        .collect()
}

/// `meta('answer' | 'failure', { streaming })`.
#[must_use]
pub fn meta(answer: bool, streaming: bool) -> Value {
    let mut out = Map::new();
    put(
        &mut out,
        "response_type",
        if answer { "answer" } else { "failure" },
    );
    if answer {
        put(&mut out, "response_format", "conversational_search");
    }
    put(&mut out, "version", NLWEB_VERSION);
    if streaming {
        put(&mut out, "streaming", true);
    }
    Value::Object(out)
}

#[must_use]
pub fn failure_body(f: &Failure) -> Value {
    json!({ "_meta": meta(false, false), "error": { "code": f.code, "message": f.message } })
}

/// `JSON.stringify`. A [`Value`] always serialises.
#[must_use]
pub fn written(value: &Value) -> String {
    js_compat::json::stringify(value).unwrap_or_default()
}

fn event(name: &str, data: &Value) -> String {
    format!("event: {name}\ndata: {}\n\n", written(data))
}

/// A failure as an SSE stream, for a caller that asked to stream. It opens as a failure, so that a client that branches
/// on the first `_meta` never reads it as an answer.
#[must_use]
pub fn sse_failure(f: &Failure) -> String {
    [
        event("start", &json!({ "_meta": meta(false, true) })),
        event("error", &failure_body(f)),
        event("complete", &json!({ "_meta": meta(false, false) })),
    ]
    .concat()
}

/// The SSE stream: start, one result for each item with its index, complete.
#[must_use]
pub fn sse_body(results: &[Value]) -> String {
    let mut out = event("start", &json!({ "_meta": meta(true, true) }));
    for (index, item) in results.iter().enumerate() {
        out.push_str(&event("result", &json!({ "index": index, "item": item })));
    }
    out.push_str(&event("complete", &json!({ "_meta": meta(true, false) })));
    out
}
