//! `src/lib/secondhand-page.ts`; unit `shared:lib#49`, note `shared-lib-49.md`.
//!
//! The shapes and helpers the generic reader and every shop's own rules share. Pure: no fetching, no database. The patterns are the
//! TypeScript's own, run by `regress`.

use std::borrow::Cow;
use std::sync::LazyLock;

use js_compat::number::{from_text, round};
use js_compat::text::{to_lower_case, trim};
use js_compat::value::{to_text, truthy};
use regress::{Match, Regex};
use serde_json::{Map, Value};

use crate::partner_fetch::clean;
use crate::secondhand_shop_rules::RuleError;

/// A pattern compiled at first use.
pub(crate) type Pattern = LazyLock<Result<Regex, regress::Error>>;

macro_rules! pattern {
    ($name:ident, $source:expr, $flags:literal) => {
        static $name: $crate::secondhand_page::Pattern =
            ::std::sync::LazyLock::new(|| ::regress::Regex::with_flags($source, $flags));
    };
}
pub(crate) use pattern;

pub(crate) fn compiled(p: &'static Pattern) -> Result<&'static Regex, RuleError> {
    p.as_ref()
        .map_err(|_| RuleError("a shop pattern does not compile"))
}

/// The text a JavaScript `/i` pattern without `u` may be matched against: `regress` takes the long s, the dotless i and the Kelvin sign for
/// `s`, `i` and `k`, JavaScript does not. Each is replaced by a character of the same length, so a match's ranges cut the original.
pub(crate) fn as_js_folds(s: &str) -> Cow<'_, str> {
    if s.contains(['ſ', 'ı', '\u{212a}']) {
        Cow::Owned(s.replace(['ſ', 'ı'], "¤").replace('\u{212a}', "☃"))
    } else {
        Cow::Borrowed(s)
    }
}

/// `p.exec(s)` for an `/i` pattern. The patterns are constants a test compiles, so `None` means no match.
pub(crate) fn find_i(p: &'static Pattern, s: &str) -> Option<Match> {
    p.as_ref().ok()?.find(&as_js_folds(s))
}

/// `p.exec(s)` for a pattern without `i`, or with `iu`.
pub(crate) fn find(p: &'static Pattern, s: &str) -> Option<Match> {
    p.as_ref().ok()?.find(s)
}

/// The text of a capture group.
pub(crate) fn group<'t>(m: &Match, i: usize, s: &'t str) -> Option<&'t str> {
    m.group(i).and_then(|r| s.get(r))
}

/// What a fetch of one page brought.
#[derive(Clone, Debug)]
pub struct PageRead {
    pub url: String,
    pub status: u16,
    pub final_url: String,
    pub html: String,
    pub error: Option<String>,
}

impl PageRead {
    /// `read.finalUrl || read.url`.
    pub(crate) fn landed(&self) -> &str {
        if self.final_url.is_empty() {
            &self.url
        } else {
            &self.final_url
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    Available {
        reason: String,
        price: Option<f64>,
        name: Option<String>,
        moved_to: Option<String>,
    },
    Unavailable {
        reason: String,
        name: Option<String>,
    },
    Unknown {
        reason: String,
        blocked: bool,
        /// A second URL the shop's rules can decide from.
        follow_up: Option<String>,
    },
}

pattern!(SCHEME, r"^https?:\/\/(www\.)?", "i");
pattern!(QUERY, r"[?#].*$", "");
pattern!(TRAILING_SLASHES, r"\/+$", "");

/// Host and path, without the scheme, `www.`, the query and a trailing slash.
pub fn norm_url(u: &str) -> String {
    let mut s = u;
    if let Some(m) = find_i(&SCHEME, s) {
        s = s.get(m.end()..).unwrap_or_default();
    }
    if let Some(m) = find(&QUERY, s) {
        s = s.get(..m.start()).unwrap_or_default();
    }
    if let Some(m) = find(&TRAILING_SLASHES, s) {
        s = s.get(..m.start()).unwrap_or_default();
    }
    to_lower_case(s)
}

pub fn same_page(r: &PageRead) -> bool {
    norm_url(r.landed()) == norm_url(&r.url)
}

pattern!(
    BOT_WALL,
    r"Attention Required!|Just a moment\.\.\.|cf-browser-verification|challenge-platform|cf_chl_",
    "i"
);

/// A Cloudflare or WAF interstitial: a block on the crawler, never evidence about the product.
pub fn is_bot_wall(status: u16, html: &str) -> bool {
    matches!(status, 403 | 429 | 503) && find_i(&BOT_WALL, html).is_some()
}

/// `text.indexOf(what, from)`
pub(crate) fn find_from(text: &str, from: usize, what: &str) -> Option<usize> {
    text.get(from..)?.find(what).map(|at| from + at)
}

/// What `/<script[^>]+application\/ld\+json[^>]*>([\s\S]*?)<\/script>/gi` captures; `folded` is [`as_js_folds`] of `html`. By hand, in
/// one walk.
pub(crate) fn ld_json_blocks<'t>(folded: &str, html: &'t str) -> Vec<&'t str> {
    let text = folded.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(open) = find_from(&text, from, "<script") {
        let open = open + "<script".len();
        let Some(close) = find_from(&text, open, ">") else {
            break;
        };
        // At least one character stands before the type.
        let tag = text.get(open..close).unwrap_or_default();
        let ours = tag.rfind("application/ld+json").is_some_and(|at| at > 0);
        from = close + 1;
        if ours {
            // Without an end here there is none for a later script either.
            let Some(end) = find_from(&text, from, "</script>") else {
                break;
            };
            out.extend(html.get(from..end));
            from = end + "</script>".len();
        }
    }
    out
}

fn is_product_type(t: &Value) -> bool {
    let text = to_text(Some(t));
    let last = text.rsplit(['/', '#']).next().unwrap_or_default();
    last == "Product" || last == "IndividualProduct"
}

fn walk(n: Value, out: &mut Vec<Map<String, Value>>) {
    match n {
        Value::Array(items) => items.into_iter().for_each(|x| walk(x, out)),
        Value::Object(o) => {
            let product = match o.get("@type") {
                Some(Value::Array(types)) => types.iter().any(is_product_type),
                Some(one) => is_product_type(one),
                None => false,
            };
            let graph = o.get("@graph").filter(|g| g.is_array()).cloned();
            if product {
                out.push(o);
            }
            if let Some(graph) = graph {
                walk(graph, out);
            }
        }
        _ => {}
    }
}

/// Every Product node in the page's JSON-LD: a bare object, an `@graph`, a top-level array.
pub fn product_nodes(html: &str) -> Vec<Map<String, Value>> {
    let mut out = Vec::new();
    for body in ld_json_blocks(&as_js_folds(html), html) {
        // A malformed block is not fatal.
        if let Ok(value) = js_compat::json::parse(trim(body)) {
            walk(value, &mut out);
        }
    }
    out
}

/// `String(v ?? '')`.
pub(crate) fn text_or_empty(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => String::new(),
        v => to_text(v),
    }
}

/// `clean(..) || undefined`.
pub(crate) fn cleaned(s: &str) -> Result<Option<String>, RuleError> {
    let text = clean(s).map_err(|_| RuleError("an entity out of range"))?;
    Ok(Some(text).filter(|s| !s.is_empty()))
}

/// The node's cleaned name. `Err` where `clean` throws: an entity out of range.
pub fn name_of(node: Option<&Map<String, Value>>) -> Result<Option<String>, RuleError> {
    node.map_or(Ok(None), |n| cleaned(&text_or_empty(n.get("name"))))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Availability {
    In,
    Out,
    Other,
    None,
}

/// What a Product node's offers say.
#[derive(Clone, Debug, PartialEq)]
pub struct OfferFacts {
    pub availability: Availability,
    pub values: Vec<String>,
    /// The lowest price among the offers not out of stock.
    pub price: Option<f64>,
    /// Set only when every such offer carries that same price: the only price a run may write.
    pub one_price: Option<f64>,
}

pattern!(OUT_OF_STOCK, r"^(OutOfStock|SoldOut|Discontinued)$", "i");
pattern!(
    IN_STOCK,
    r"^(InStock|LimitedAvailability|OnlineOnly|InStoreOnly)$",
    "i"
);
pattern!(STRUCK_PRICE, r"ListPrice|StrikethroughPrice", "i");

/// `value.key` of a JSON value: reading a key of `null` throws.
pub(crate) fn field<'a>(v: &'a Value, key: &str) -> Result<Option<&'a Value>, RuleError> {
    match v {
        Value::Null => Err(RuleError("a key read from null")),
        v => Ok(v.get(key)),
    }
}

/// `String(v ?? '').split(/[/#]/).pop()`.
pub(crate) fn tail(v: Option<&Value>) -> String {
    let text = text_or_empty(v);
    text.rsplit(['/', '#'])
        .next()
        .unwrap_or_default()
        .to_owned()
}

fn positive(v: Option<&Value>) -> Option<f64> {
    let n = vnd_amount(v);
    (n.is_finite() && n > 0.0).then_some(n)
}

/// `Err` where the TypeScript throws: a `null` in an offer's own `offers` or in `priceSpecification`.
pub fn offer_facts(node: &Map<String, Value>) -> Result<OfferFacts, RuleError> {
    let offers: Vec<&Value> = match node.get("offers") {
        Some(Value::Array(items)) => items.iter().collect(),
        Some(one) if truthy(Some(one)) => vec![one],
        _ => Vec::new(),
    };
    let mut flat: Vec<&Value> = Vec::new();
    for o in offers.into_iter().filter(|o| o.is_object() || o.is_array()) {
        match o.get("offers") {
            Some(Value::Array(items)) => flat.extend(items),
            Some(inner @ Value::Object(_)) => flat.push(inner),
            _ => flat.push(o),
        }
    }
    let mut tails = Vec::with_capacity(flat.len());
    for o in &flat {
        tails.push(tail(field(o, "availability")?));
    }
    let values: Vec<String> = tails.iter().filter(|v| !v.is_empty()).cloned().collect();
    let is_out = |v: &str| find_i(&OUT_OF_STOCK, v).is_some();
    let availability = if values.is_empty() {
        Availability::None
    } else if values.iter().any(|v| find_i(&IN_STOCK, v).is_some()) {
        Availability::In
    } else if values.iter().all(|v| is_out(v)) {
        Availability::Out
    } else {
        Availability::Other
    };
    let mut prices = Vec::new();
    for (o, state) in flat.iter().zip(&tails) {
        if flat.len() > 1 && is_out(state) {
            continue;
        }
        if let Some(direct) = positive(o.get("price")).or_else(|| positive(o.get("lowPrice"))) {
            prices.push(direct);
            continue;
        }
        let specs: Vec<&Value> = match o.get("priceSpecification") {
            Some(Value::Array(items)) => items.iter().collect(),
            Some(one) if truthy(Some(one)) => vec![one],
            _ => Vec::new(),
        };
        for s in specs {
            let kind = text_or_empty(field(s, "priceType")?);
            if find_i(&STRUCK_PRICE, &kind).is_some() {
                continue;
            }
            if let Some(n) = positive(s.get("price")) {
                prices.push(n);
                break;
            }
        }
    }
    let price = prices.iter().copied().reduce(f64::min).map(round);
    let mut distinct: Vec<f64> = prices.into_iter().map(round).collect();
    distinct.sort_by(f64::total_cmp);
    distinct.dedup();
    let one_price = match distinct.as_slice() {
        [only] => Some(*only),
        _ => None,
    };
    Ok(OfferFacts {
        availability,
        values,
        price,
        one_price,
    })
}

pattern!(GROUPED, r"^\d{1,3}([.,])\d{3}(?:\1\d{3})*$", "");
pattern!(DECIMAL, r"^\d+(?:\.\d+)?$", "");

/// A VND amount as a shop writes it, and NaN for anything else. NaN is not zero.
pub fn vnd_amount(v: Option<&Value>) -> f64 {
    let mut s = text_or_empty(v);
    s.retain(|c| c.is_ascii_digit() || c == '.' || c == ',');
    if find(&GROUPED, &s).is_some() {
        return from_text(&s.replace(['.', ','], ""));
    }
    if find(&DECIMAL, &s).is_some() {
        from_text(&s)
    } else {
        f64::NAN
    }
}

/// `vndAmount` of a string that may be `undefined`.
pub(crate) fn vnd_text(s: Option<String>) -> f64 {
    vnd_amount(s.map(Value::String).as_ref())
}

/// A page read's error when the address (or a redirect) left the partner shops' hosts.
pub const OFF_SITE: &str = "off-site address";

pattern!(INPUT_VALUE, r#"\bvalue\s*=\s*(?:"([^"]*)"|'([^']*)')"#, "i");

/// The value of the hidden input with this id. `id` goes into the pattern as it is: pass a constant.
pub fn input_value(html: &str, id: &str) -> Option<String> {
    let re = Regex::with_flags(
        &format!(r#"<input\b[^>]*\bid\s*=\s*["']{id}["'][^>]*>"#),
        "i",
    )
    .ok()?;
    let tag = html.get(re.find(&as_js_folds(html))?.range())?;
    let v = find_i(&INPUT_VALUE, tag)?;
    group(&v, 1, tag)
        .or_else(|| group(&v, 2, tag))
        .map(|s| trim(s).to_owned())
}

pattern!(APOSTROPHE, r"&#0?39;", "g");

pub fn decode_entities(s: &str) -> String {
    let quoted = s.replace("&quot;", "\"");
    let apostrophes = match APOSTROPHE.as_ref() {
        Ok(re) => re.replace_all(&quoted, "'"),
        Err(_) => quoted,
    };
    apostrophes
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

pub fn available(
    reason: &str,
    price: Option<f64>,
    name: Option<&str>,
    moved_to: Option<&str>,
) -> Verdict {
    Verdict::Available {
        reason: reason.to_owned(),
        price,
        name: name.map(str::to_owned),
        moved_to: moved_to.map(str::to_owned),
    }
}

pub fn unavailable(reason: &str, name: Option<&str>) -> Verdict {
    Verdict::Unavailable {
        reason: reason.to_owned(),
        name: name.map(str::to_owned),
    }
}

pub fn unknown(reason: &str) -> Verdict {
    Verdict::Unknown {
        reason: reason.to_owned(),
        blocked: false,
        follow_up: None,
    }
}
