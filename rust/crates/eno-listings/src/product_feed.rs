//! `src/lib/product-feed.ts`; unit `shared:lib#42`, note `shared-lib-42.md`.
//!
//! What the product feeds for Google and Meta have in common. The categories of Google and the words that keep a title out come from
//! `rust/contract/product-feed.json`.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashMap;
use std::sync::LazyLock;

use axum::body::Body;
use axum::http::header::{AUTHORIZATION, CACHE_CONTROL, VARY, WWW_AUTHENTICATE};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use eno_base::edition::Edition;
use eno_base::facet_tokens::facet_values;
use eno_base::home_rental_title::home_for_rent;
use eno_db::DbError;
use eno_guard::Secret;
use js_compat::base64::decode_lenient;
use js_compat::number;
use js_compat::text::{is_space, nfd, to_lower_case, trim, utf16_len};
use js_compat::url::Query;
use regress::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::Semaphore;
use url::Url;

/// `FEED_USER` and `FEED_PASSWORD`, both set. Not `Debug`: a secret.
#[derive(Clone)]
pub struct FeedCreds {
    pub user: String,
    pub password: String,
}

/// `type AttrSource`: the stored text of `Listing.attributes`.
#[derive(Clone, Copy, Debug)]
pub enum AttrSource<'a> {
    Text(&'a str),
}

/// A rent or a wage is not a price a shop can charge once.
pub const FEED_EXCLUDED_PRICE_UNITS: [&str; 4] = ["VND/hour", "VND/day", "VND/week", "VND/month"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FeedStock {
    InStock,
    OutOfStock,
}

const CATEGORIES: [&str; 12] = [
    "electronics",
    "fashion-beauty",
    "vehicles",
    "furniture-appliances",
    "baby-kids",
    "books-stationery",
    "sports",
    "hobbies-sports",
    "pets",
    "food-drink",
    "moving-sale",
    // Only in the services edition.
    "services",
];

#[must_use]
pub fn feed_categories(e: Edition) -> &'static [&'static str] {
    match e {
        Edition::Marketplace => CATEGORIES.split_last().map_or(&[], |(_, goods)| goods),
        Edition::Services => &CATEGORIES,
    }
}

#[must_use]
pub fn feed_listing_types(e: Edition) -> &'static [&'static str] {
    match e {
        Edition::Marketplace => &["sell"],
        Edition::Services => &["sell", "service"],
    }
}

#[must_use]
pub fn feed_stock(status: &str) -> FeedStock {
    if status == "active" {
        FeedStock::InStock
    } else {
        FeedStock::OutOfStock
    }
}

#[derive(Default, Deserialize)]
struct Exported {
    /// `GOOGLE_PRODUCT_CATEGORY`
    categories: HashMap<String, String>,
    /// `GPC_BY_SUBCATEGORY`: a subcategory, or `category:subcategory` for a slug two categories have.
    subcategories: HashMap<String, String>,
    /// `FEED_EXCLUDE_RULES`: a pattern on the plain title, and the reason.
    exclude: Vec<(String, String)>,
}

static EXPORTED: LazyLock<Exported> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contract/product-feed.json"))
        .inspect_err(|error| tracing::error!(%error, "product-feed.json"))
        .unwrap_or_default()
});

/// Google's number for the category.
#[must_use]
pub fn gpc_for(cat: &str, sub: Option<&str>) -> Option<&'static str> {
    let Exported {
        categories,
        subcategories,
        ..
    } = &*EXPORTED;
    let leaf = sub.filter(|sub| !sub.is_empty()).and_then(|sub| {
        let both = subcategories.get(&format!("{cat}:{sub}"));
        both.or_else(|| subcategories.get(sub))
    });
    leaf.or_else(|| categories.get(cat)).map(String::as_str)
}

/// The attributes that are a text or a number, as text.
fn attributes(raw: Option<AttrSource<'_>>) -> HashMap<String, String> {
    let Some(AttrSource::Text(raw)) = raw else {
        return HashMap::new();
    };
    let Ok(Value::Object(bag)) = js_compat::json::parse(raw) else {
        return HashMap::new();
    };
    let plain = |(key, value): (String, Value)| match value {
        Value::String(text) if !text.is_empty() => Some((key, text)),
        Value::Number(n) => Some((key, number::to_string(n.as_f64()?))),
        _ => None,
    };
    bag.into_iter().filter_map(plain).collect()
}

/// What tells one product from another.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Identifiers {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gtin: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mpn: Option<String>,
    /// ⚠️ As in TypeScript, `true` says that the product has none of them and no brand either.
    pub identifier_exists: bool,
}

#[must_use]
pub fn feed_identifiers(attrs: Option<AttrSource<'_>>, brand_slug: Option<&str>) -> Identifiers {
    let a = attributes(attrs);
    let has_brand = brand_slug.is_some_and(|brand| !brand.is_empty());
    let gtin = ["gtin", "barcode", "ean", "upc"]
        .iter()
        .find_map(|key| a.get(*key));
    let gtin = gtin.map(|gtin| gtin.replace(is_space, ""));
    let gtin = gtin.filter(|gtin| is_gtin(gtin));
    let mpn = a.get("mpn").map(|mpn| trim(mpn).to_owned());
    let mpn = mpn.filter(|mpn| has_brand && !mpn.is_empty());
    Identifiers {
        identifier_exists: gtin.is_none() && !has_brand,
        gtin,
        mpn,
    }
}

/// 8, 12, 13 or 14 digits with the right last one.
#[must_use]
pub fn is_gtin(value: &str) -> bool {
    if !matches!(value.len(), 8 | 12..=14) || !value.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let digit = |b: u8| u32::from(b - b'0');
    let mut digits = value.bytes().rev().map(digit);
    let check = digits.next();
    let weights = [3, 1].into_iter().cycle();
    let sum: u32 = digits
        .zip(weights)
        .map(|(digit, weight)| digit * weight)
        .sum();
    check == Some((10 - sum % 10) % 10)
}

#[must_use]
pub fn is_apparel(sub: Option<&str>) -> bool {
    matches!(
        sub,
        Some(
            "womens"
                | "mens"
                | "shoes"
                | "sportswear"
                | "sports-shoes"
                | "swimming"
                | "kids-clothing"
                | "kids-shoes"
                | "maternity"
        )
    )
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Apparel {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gender: Option<&'static str>,
    pub age_group: &'static str,
}

/// More than one size is no size.
#[must_use]
pub fn feed_apparel(
    sub: Option<&str>,
    attrs: Option<AttrSource<'_>>,
    facet_tokens: Option<&str>,
) -> Apparel {
    let a = attributes(attrs);
    let own = |key: &str| a.get(key).map(String::as_str);
    let mut sizes = facet_values(facet_tokens, "size");
    sizes.extend(facet_values(facet_tokens, "shoeSize"));
    let size = match sizes.as_slice() {
        [] => own("size").or_else(|| own("shoeSize")),
        [one] => Some(*one),
        _ => None,
    };
    let gender = match to_lower_case(own("gender").unwrap_or("")).as_str() {
        "men" => Some("male"),
        "women" => Some("female"),
        "unisex" => Some("unisex"),
        _ => match sub {
            Some("womens" | "maternity") => Some("female"),
            Some("mens") => Some("male"),
            _ => None,
        },
    };
    let color = own("color").map(|color| (color, to_lower_case(color)));
    let color = color.filter(|(_, lower)| lower != "other");
    Apparel {
        color: color.map(|(color, lower)| color_label(&lower).unwrap_or(color).to_owned()),
        size: size.and_then(|size| size_label(&to_lower_case(size))),
        gender,
        age_group: if sub.is_some_and(|sub| sub.starts_with("kids-")) {
            "kids"
        } else {
            "adult"
        },
    }
}

fn color_label(color: &str) -> Option<&'static str> {
    Some(match color {
        "black" => "Black",
        "white" => "White",
        "grey" => "Grey",
        "red" => "Red",
        "blue" => "Blue",
        "green" => "Green",
        "neutral" => "Beige",
        _ => return None,
    })
}

fn size_label(size: &str) -> Option<&'static str> {
    Some(match size {
        "xs" => "XS",
        "s" => "S",
        "m" => "M",
        "l" => "L",
        "xl" => "XL",
        "xxl" => "XXL",
        "free-size" => "One size",
        "eu-35" => "35",
        "eu-36" => "36",
        "eu-37" => "37",
        "eu-38" => "38",
        "eu-39" => "39",
        "eu-40" => "40",
        "eu-41" => "41",
        "eu-42" => "42",
        "eu-43" => "43",
        "eu-44" => "44",
        _ => return None,
    })
}

struct Rule {
    pattern: Regex,
    reason: &'static str,
    /// No [`phrases`]: the pattern is tried on every title.
    always: bool,
}

/// The banned list. Trying each pattern at every letter of every title took longer than the rest of a feed, so most are tried only on a
/// title that has one of their phrases.
struct Rules {
    list: Vec<Rule>,
    /// By the first word of a phrase: the place of its rule, and the phrase.
    phrases: HashMap<&'static str, Vec<(usize, &'static str)>>,
}

/// `None` if one of them does not compile: then nothing is let into a feed. A test says they do.
static EXCLUDE: LazyLock<Option<Rules>> = LazyLock::new(|| {
    let mut rules = Rules {
        list: Vec::new(),
        phrases: HashMap::new(),
    };
    for (at, (source, reason)) in EXPORTED.exclude.iter().enumerate() {
        let known = phrases(source);
        rules.list.push(Rule {
            pattern: Regex::new(source).ok()?,
            reason,
            always: known.is_none(),
        });
        for phrase in known.into_iter().flatten() {
            let word = phrase.split(' ').next().unwrap_or(phrase);
            rules.phrases.entry(word).or_default().push((at, phrase));
        }
    }
    Some(rules).filter(|rules| !rules.list.is_empty())
});

/// The phrases of the two common kinds of pattern: `\bone\b|(?<!not )\btwo\b` and `^(?=.*\b(?:one|two)\b)` with more behind it. `None`
/// for any other, which is then tried on every title.
fn phrases(source: &'static str) -> Option<Vec<&'static str>> {
    let whole = |phrase: &'static str| {
        let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b' ';
        let phrase = Some(phrase).filter(|phrase| phrase.bytes().all(plain));
        phrase.filter(|phrase| !phrase.is_empty() && phrase.trim() == *phrase)
    };
    if let Some(rest) = source.strip_prefix(r"^(?=.*\b(?:") {
        return rest.split_once(r")\b)")?.0.split('|').map(whole).collect();
    }
    let alone = |part: &'static str| {
        // What may not stand before the phrase.
        let part = part.rsplit_once("(?<!").map_or(Some(part), |(_, rest)| {
            rest.split_once(')').map(|(_, phrase)| phrase)
        })?;
        whole(part.strip_prefix(r"\b")?.strip_suffix(r"\b")?)
    };
    source.split('|').map(alone).collect()
}

impl Rules {
    /// The places of the rules of which the title has a phrase, as whole words.
    fn possible(&self, title: &str) -> Vec<usize> {
        // `\w` of a pattern without the flag u.
        let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
        let mut found = Vec::new();
        let mut rest = title;
        for piece in title.split_inclusive(|c| !is_word(c)) {
            let word = piece.trim_end_matches(|c| !is_word(c));
            for (rule, phrase) in self.phrases.get(word).into_iter().flatten() {
                let after = rest.strip_prefix(phrase);
                if after.is_some_and(|after| !after.starts_with(is_word)) {
                    found.push(*rule);
                }
            }
            rest = rest.get(piece.len()..).unwrap_or_default();
        }
        found
    }
}

fn plain_title(title: &str) -> String {
    let title: String = nfd(title)
        .chars()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .map(|c| match c {
            'đ' | 'Đ' => 'd',
            '-' | '–' | '—' | '_' | '/' | '\\' | '|' | ',' | ';' | ':' | '(' | ')' | '[' | ']'
            | '{' | '}' => ' ',
            c => c,
        })
        // JavaScript counts an emoji as two characters, and one rule counts: "vang", at most 40 of them, "750ml".
        .flat_map(|c| {
            let units = c.len_utf16();
            let c = if units == 2 { '\u{fffd}' } else { c };
            std::iter::repeat_n(c, units)
        })
        .collect();
    let words: Vec<&str> = title
        .split(is_space)
        .filter(|word| !word.is_empty())
        .collect();
    to_lower_case(&words.join(" "))
}

/// How many row loops run at once: the feeds are few, and each may take seconds.
static ROW_LOOPS: Semaphore = Semaphore::const_new(2);

/// Runs the loop over a feed's rows on a thread that answers no visitor (decision 28). The place is held until the loop ends, also when the
/// caller has left.
///
/// # Errors
/// When the loop panicked.
pub async fn row_loop<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, DbError> {
    let crashed = || DbError::from(sqlx::Error::WorkerCrashed);
    let place = ROW_LOOPS.acquire().await.map_err(|_| crashed())?;
    let work = move || {
        let _place = place;
        work()
    };
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| crashed())
}

/// Why a title may not be in a feed: a kind of goods that Google or Meta refuses.
///
/// ⛔ Over many rows call it inside [`row_loop`]: a title runs through every pattern, which took 0.65 to 0.85 ms in a debug build and 0.03 ms
/// in TypeScript.
#[must_use]
pub fn feed_excluded(title: &str) -> Option<&'static str> {
    let Some(rules) = &*EXCLUDE else {
        return Some("unchecked");
    };
    let title = plain_title(title);
    let possible = rules.possible(&title);
    let mut rules = rules.list.iter().enumerate();
    let rule = rules.find(|(at, rule)| {
        (rule.always || possible.contains(at)) && rule.pattern.find(&title).is_some()
    });
    rule.map(|(_, rule)| rule.reason)
}

/// The same for all titles of a listing. A home for rent among the goods stays out too. ⛔ As [`feed_excluded`]: inside [`row_loop`].
#[must_use]
pub fn goods_feed_excluded(titles: &[Option<&str>]) -> Option<&'static str> {
    if home_for_rent(titles).is_some() {
        return Some("home_for_rent");
    }
    let mut titles = titles.iter().flatten().filter(|title| !title.is_empty());
    titles.find_map(|title| feed_excluded(title))
}

/// All pictures are from a service for sample pictures.
#[must_use]
pub fn is_mock_images(images: &[String]) -> bool {
    let is_mock = |image: &String| {
        let url = Url::parse(image).ok();
        let host = url.as_ref().and_then(Url::host_str).unwrap_or("");
        ["picsum.photos", "loremflickr.com", "placehold"]
            .iter()
            .any(|mock| host.contains(mock))
    };
    !images.is_empty() && images.iter().all(is_mock)
}

/// The answer to somebody who may not read a feed. Without a login set, everybody may.
#[must_use]
pub fn feed_auth_error(
    uri: &Uri,
    headers: &HeaderMap,
    creds: Option<&FeedCreds>,
) -> Option<Response> {
    let creds = creds.filter(|c| !c.user.is_empty() && !c.password.is_empty())?;
    let query = Query::parse(uri.query().unwrap_or(""));
    let same = |ours: &str, given: &[u8]| Secret::new(ours).is_some_and(|ours| ours.is(given));
    if query
        .get("key")
        .is_some_and(|key| same(&creds.password, key.as_bytes()))
    {
        return None;
    }
    if let Some(given) = basic(headers) {
        let given = String::from_utf8_lossy(&given);
        let expected = format!("{}:{}", creds.user, creds.password);
        if same(&expected, given.as_bytes()) {
            return None;
        }
        // Node compares only texts of one size: with letters beyond ASCII these two have one length and two sizes, and it throws.
        if utf16_len(&given) == utf16_len(&expected) && given.len() != expected.len() {
            return Some(StatusCode::INTERNAL_SERVER_ERROR.into_response());
        }
    }
    let headers = [
        (
            WWW_AUTHENTICATE,
            r#"Basic realm="eno-feeds", charset="UTF-8""#,
        ),
        (CACHE_CONTROL, "no-store"),
        // No Content-Type: Bun gives none to a text answer that names none.
        (VARY, "Authorization"),
    ];
    Some(
        (
            StatusCode::UNAUTHORIZED,
            headers,
            Body::from("Unauthorized"),
        )
            .into_response(),
    )
}

/// `^Basic\s+([A-Za-z0-9+/=]+)$`, decoded.
fn basic(headers: &HeaderMap) -> Option<Vec<u8>> {
    // Two headers are joined with a comma, which no login has.
    let mut all = headers.get_all(AUTHORIZATION).iter();
    let header = all.next().filter(|_| all.next().is_none())?;
    // Each byte is a character: `\s` also takes 0xA0.
    let header: String = header.as_bytes().iter().copied().map(char::from).collect();
    let header = header.trim_matches([' ', '\t']);
    let (scheme, login) = header.split_at_checked(5)?;
    let login = login
        .strip_prefix(is_space)
        .map(js_compat::text::trim_start)?;
    let is_base64 = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=');
    (scheme.eq_ignore_ascii_case("basic") && !login.is_empty() && login.bytes().all(is_base64))
        .then(|| decode_lenient(login))
}

#[must_use]
pub fn feed_cache_headers() -> [(HeaderName, HeaderValue); 2] {
    [
        (CACHE_CONTROL, HeaderValue::from_static("private, no-store")),
        (VARY, HeaderValue::from_static("Authorization")),
    ]
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use serde_json::json;

    /// `SHARED_LIB_42_FULL`: the folder of the whole recording, unpacked.
    #[test]
    fn as_typescript() {
        let full = std::env::var("SHARED_LIB_42_FULL")
            .ok()
            .map(|dir| std::fs::read_to_string(format!("{dir}/product-feed.jsonl")).unwrap());
        let kept = include_str!("../tests/fixtures/shared-lib-42-product-feed.jsonl");
        let mut n = 0;
        for line in full.as_deref().unwrap_or(kept).lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let text = |key: &str| case[key].as_str();
            let attrs = text("attrs").map(AttrSource::Text);
            let got = match text("f").unwrap() {
                "gpc" => json!(gpc_for(text("cat").unwrap(), text("sub"))),
                "ids" => json!(feed_identifiers(attrs, text("brand"))),
                "gtin" => json!(is_gtin(text("g").unwrap())),
                "apparel" => json!([
                    feed_apparel(text("sub"), attrs, text("tokens")),
                    is_apparel(text("sub"))
                ]),
                "title" => {
                    let titles: Vec<_> = case["t"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(Value::as_str)
                        .collect();
                    json!([
                        titles[0].and_then(feed_excluded),
                        goods_feed_excluded(&titles)
                    ])
                }
                "mock" => {
                    let images: Vec<String> =
                        serde_json::from_value(case["images"].clone()).unwrap();
                    json!(is_mock_images(&images))
                }
                "auth" => json!(ask(&case).map(|r| r.status().as_u16())),
                "refusal" => {
                    // Everything but the body, which the next test reads.
                    let case = json!({ "user": "a", "pass": "b", "path": "/", "login": null });
                    let refusal = ask(&case).unwrap();
                    let mut got: serde_json::Map<String, Value> = refusal
                        .headers()
                        .iter()
                        .map(|(k, v)| (k.to_string(), json!(v.to_str().unwrap())))
                        .collect();
                    // With one the server would also name Accept-Encoding in Vary.
                    assert!(!got.contains_key("content-type"));
                    got.insert("body".to_owned(), json!("Unauthorized"));
                    Value::Object(got)
                }
                "lists" => {
                    let headers = feed_cache_headers().map(|(_, v)| v.to_str().unwrap().to_owned());
                    let stock = ["active", "sold", "", "Active"].map(feed_stock);
                    json!([
                        feed_categories(Edition::Marketplace),
                        feed_listing_types(Edition::Marketplace),
                        FEED_EXCLUDED_PRICE_UNITS,
                        { "Cache-Control": headers[0], "Vary": headers[1] },
                        stock
                    ])
                }
                other => panic!("{other}"),
            };
            assert_eq!(got, case["out"], "{line}");
            n += 1;
        }
        assert!(n > 500, "{n}");
        assert!(
            EXCLUDE
                .as_ref()
                .is_some_and(|rules| rules.list.len() == EXPORTED.exclude.len())
        );
    }

    fn ask(case: &Value) -> Option<Response> {
        let text = |key: &str| case[key].as_str();
        let creds = FeedCreds {
            user: text("user").unwrap().to_owned(),
            password: text("pass").unwrap().to_owned(),
        };
        let mut headers = HeaderMap::new();
        if let Some(login) = text("login") {
            // A header is Latin-1.
            let bytes: Vec<u8> = login
                .chars()
                .map(|c| u8::try_from(u32::from(c)).unwrap())
                .collect();
            headers.insert(AUTHORIZATION, HeaderValue::from_bytes(&bytes).unwrap());
        }
        feed_auth_error(
            &text("path").unwrap().parse().unwrap(),
            &headers,
            Some(&creds),
        )
    }

    /// A title that holds a phrase of the list is judged as if every pattern had been tried.
    #[test]
    fn the_phrases_leave_no_title_out() {
        let rules = EXCLUDE.as_ref().unwrap();
        let always = rules.list.iter().filter(|rule| rule.always).count();
        // `^(?=.*\bthermometer\b)…` and `^vang\b…`.
        assert_eq!(always, 2, "patterns that are tried on every title");
        let ends = ["", " ", "x", "x ", "é", "é ", "0 ", "10 ml ", " 750ml", "."];
        for phrase in rules.phrases.values().flatten().map(|(_, phrase)| phrase) {
            for before in ends {
                for after in ends {
                    let title = format!("{before}{phrase}{after} {phrase}{before}");
                    let plain = plain_title(&title);
                    let mut all = rules.list.iter();
                    let all = all.find(|rule| rule.pattern.find(&plain).is_some());
                    assert_eq!(
                        feed_excluded(&title),
                        all.map(|rule| rule.reason),
                        "{title}"
                    );
                }
            }
        }
    }

    /// Among the goods a home for rent has a reason of its own; the title alone has none.
    #[test]
    fn a_home_for_rent_is_no_goods() {
        let title = "FOR RENT: MINI VILLA HOUSE IN DISTRICT 2";
        assert_eq!(feed_excluded(title), None);
        assert_eq!(
            goods_feed_excluded(&[Some(title), None]),
            Some("home_for_rent")
        );
        assert_eq!(
            goods_feed_excluded(&[Some("Honda Vision 2022"), None]),
            None
        );
    }

    #[test]
    fn open_without_a_whole_login() {
        let ask = |creds: Option<&FeedCreds>| {
            feed_auth_error(&Uri::from_static("/x"), &HeaderMap::new(), creds)
        };
        assert!(ask(None).is_none());
        for (user, password) in [("", "b"), ("a", "")] {
            let creds = FeedCreds {
                user: user.to_owned(),
                password: password.to_owned(),
            };
            assert!(ask(Some(&creds)).is_none());
        }
    }

    /// The loop is off the threads of the runtime, a third waits for a place, and a place outlives a caller who leaves.
    #[tokio::test]
    async fn row_loops_leave_the_runtime_free() {
        use std::sync::mpsc::channel;
        let here = std::thread::current().id();
        let there = row_loop(|| std::thread::current().id()).await.unwrap();
        assert_ne!(here, there);

        let (started, starts) = channel();
        let mut ends = Vec::new();
        for _ in 0..2 {
            let (end, ended) = channel::<()>();
            ends.push(end);
            let started = started.clone();
            let caller = tokio::spawn(row_loop(move || {
                started.send(()).unwrap();
                ended.recv().ok();
            }));
            while starts.try_recv().is_err() {
                tokio::task::yield_now().await;
            }
            caller.abort();
        }
        assert_eq!(ROW_LOOPS.available_permits(), 0);
        let third = tokio::spawn(row_loop(|| 3));
        tokio::task::yield_now().await;
        assert!(!third.is_finished());
        ends.clear();
        assert_eq!(third.await.unwrap().unwrap(), 3);
    }

    #[tokio::test]
    async fn the_body_of_a_refusal() {
        let case = json!({ "user": "a", "pass": "b", "path": "/", "login": null });
        let body = ask(&case).unwrap().into_body();
        assert_eq!(
            axum::body::to_bytes(body, 100).await.unwrap(),
            "Unauthorized"
        );
    }
}
