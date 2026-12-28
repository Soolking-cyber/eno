//! `src/lib/new-apple-read.ts`; unit `shared:lib#32`, note `shared-lib-32.md`.
//!
//! Price and stock of a new Apple row from the shop's own product page. A row is sold only on evidence: the page is gone, or its own markup
//! says so. What cannot be established is [`PageRead::Unknown`], and the row stays as it is.
//!
//! `shopDunkCards` and `vndText` are called by `scripts/import-new-apple.ts` alone, which stays TypeScript.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;
use std::time::Duration;

use eno_base::feed_text::decode_entities;
use eno_fetch::{Bounds, Call, Failure, Fetch};
use eno_listings::new_apple::{NewAppleShop, new_apple_line};
use js_compat::json::{only_javascript_reads, parse};
use js_compat::text::{to_upper_case, trim, utf16_truncate};
use js_compat::url::Query;
use js_compat::{number, value};
use regress::Regex;
use serde_json::Value;
use url::Url;

#[derive(Clone, Debug, PartialEq)]
pub enum PageRead {
    In {
        price: f64,
        name: Option<String>,
        images: Vec<String>,
    },
    Out {
        name: Option<String>,
    },
    /// 404 or 410.
    Gone {
        status: u16,
    },
    Unknown {
        why: String,
    },
}

fn unknown(why: impl Into<String>) -> PageRead {
    PageRead::Unknown { why: why.into() }
}

const AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36";
/// The size is new: the TypeScript reads a page of any size. A product page has about one megabyte.
const PAGE: Bounds = Bounds::new(Duration::from_secs(15), 16 * 1024 * 1024);

struct Page {
    status: u16,
    /// Empty unless the status is a good one.
    html: String,
    final_url: String,
}

async fn fetch_product_page(fetch: &Fetch, url: &str) -> Result<Page, Failure> {
    let call = Call::get(url)
        .agent(AGENT)
        .header("accept-language", "vi-VN,vi;q=0.9");
    let reply = fetch.send(call, PAGE).await?;
    let (status, final_url) = (reply.status(), reply.url().to_owned());
    let html = if reply.ok() {
        reply.text().await?
    } else {
        String::new()
    };
    Ok(Page {
        status,
        html,
        final_url,
    })
}

fn pattern(source: &str, flags: &str) -> Option<Regex> {
    Regex::with_flags(source, flags).ok()
}

/// The first group of the first match.
fn group<'t>(regex: &LazyLock<Option<Regex>>, text: &'t str) -> Option<&'t str> {
    let found = regex.as_ref()?.find(text)?;
    text.get(found.group(1)?)
}

fn num(v: Option<&Value>) -> Option<f64> {
    match v? {
        Value::Number(n) => positive(n.as_f64()?),
        Value::String(s) => num_text(s),
        _ => None,
    }
}

fn num_text(text: &str) -> Option<f64> {
    let kept = |c: &char| c.is_ascii_digit() || *c == '.';
    positive(number::from_text(
        &text.chars().filter(kept).collect::<String>(),
    ))
}

fn positive(n: f64) -> Option<f64> {
    (n.is_finite() && n > 0.0).then(|| number::round(n))
}

/// What `/<script[^>]*type=["']?application\/ld\+json["']?[^>]*>([\s\S]*?)<\/script>/gi` finds, group 1. Not as a pattern: on a page of
/// tags that never end it looks at the rest of the page again for each of them. This passes over the page once.
fn ld_blocks(html: &str) -> Vec<&str> {
    // ASCII only, as `i` without `u` does; the places stay the same.
    let lower = html.to_ascii_lowercase();
    let find = |word: &str, from: usize| {
        let at = lower.get(from..)?.find(word)?;
        Some(from + at)
    };
    let mut blocks = Vec::new();
    let mut from = 0;
    while let Some(tag) = find("<script", from) {
        let Some(tag_end) = find(">", tag) else { break };
        // A tag that is not ours has no better start further on: every start before the same `>` sees less of it.
        from = tag_end + 1;
        if lower.get(tag..tag_end).is_some_and(is_ld_tag) {
            // Without an end for this block there is none for a later one.
            let Some(end) = find("</script>", from) else {
                break;
            };
            blocks.extend(html.get(from..end));
            from = end + "</script>".len();
        }
    }
    blocks
}

/// `/type=["']?application\/ld\+json/`
fn is_ld_tag(tag: &str) -> bool {
    tag.split("type=").skip(1).any(|value| {
        let value = value.strip_prefix(['"', '\'']).unwrap_or(value);
        value.starts_with("application/ld+json")
    })
}

/// Every schema.org `Product` of the page's JSON-LD: at the top, in a list and in a `@graph`. A broken block is passed over. None when
/// JavaScript reads a block that we cannot (a number beyond a double, very deep nesting): it may hold a second product.
fn ld_products(html: &str) -> Option<Vec<Value>> {
    let mut out = Vec::new();
    for block in ld_blocks(html) {
        let data = match parse(trim(block)) {
            Ok(data) => data,
            Err(error) if only_javascript_reads(&error) => return None,
            Err(_) => continue,
        };
        let nodes = match data {
            Value::Array(nodes) => nodes,
            Value::Object(mut top) => match top.get_mut("@graph") {
                Some(Value::Array(nodes)) => std::mem::take(nodes),
                _ => vec![Value::Object(top)],
            },
            _ => continue,
        };
        out.extend(nodes.into_iter().filter(|node| match node.get("@type") {
            Some(Value::String(kind)) => kind == "Product",
            Some(Value::Array(kinds)) => kinds.iter().any(|kind| kind == "Product"),
            _ => false,
        }));
    }
    Some(out)
}

/// `/<end>$/i`
fn ends_with(text: &str, end: &str) -> bool {
    text.len()
        .checked_sub(end.len())
        .and_then(|at| text.get(at..))
        .is_some_and(|tail| tail.eq_ignore_ascii_case(end))
}

const OUT: [&str; 3] = [
    "schema.org/OutOfStock",
    "schema.org/SoldOut",
    "schema.org/Discontinued",
];
const IN: [&str; 4] = [
    "schema.org/InStock",
    "schema.org/LimitedAvailability",
    "schema.org/OnlineOnly",
    "schema.org/InStoreOnly",
];

fn ld_images(v: Option<&Value>) -> Vec<String> {
    let list = match v {
        Some(Value::Array(list)) => list.as_slice(),
        Some(one) => std::slice::from_ref(one),
        None => &[],
    };
    let address = |x: &Value| match x {
        Value::String(url) => Some(url.clone()),
        _ => x.get("url").and_then(Value::as_str).map(str::to_owned),
    };
    list.iter()
        .filter_map(address)
        .filter(|url| url.starts_with("https://"))
        .map(|url| url.strip_suffix(";p=zoom").unwrap_or(&url).to_owned())
        .collect()
}

/// CellphoneS and Hoàng Hà: the one product of the page.
fn read_ld_page(html: &str) -> PageRead {
    let Some(products) = ld_products(html) else {
        return unknown("JSON-LD beyond what is read");
    };
    let [product] = products.as_slice() else {
        return unknown(format!("{} JSON-LD products", products.len()));
    };
    let offer = match product.get("offers") {
        Some(Value::Array(offers)) => match offers.as_slice() {
            [offer] => Some(offer),
            _ => None,
        },
        offer => offer,
    };
    let Some(offer) = offer.filter(|offer| offer.is_object() || offer.is_array()) else {
        return unknown("not one offer");
    };
    // `null` counts as absent.
    let field = |name: &str| offer.get(name).filter(|v| !v.is_null());
    let text = |name: &str| field(name).map_or_else(String::new, |v| value::to_text(Some(v)));
    let name = product.get("name").and_then(Value::as_str);
    let name = name.map(|name| trim(&decode_entities(name)).to_owned());
    let availability = text("availability");
    if OUT.iter().any(|end| ends_with(&availability, end)) {
        return PageRead::Out { name };
    }
    if !IN.iter().any(|end| ends_with(&availability, end)) {
        let start = utf16_truncate(&availability, 40);
        return unknown(format!("availability \"{start}\""));
    }
    if to_upper_case(&text("priceCurrency")) != "VND" {
        return unknown("not VND");
    }
    if field("itemCondition").is_some() && !ends_with(&text("itemCondition"), "NewCondition") {
        return unknown("not NewCondition");
    }
    match num(field("price").or_else(|| field("lowPrice"))) {
        Some(price) => PageRead::In {
            price,
            name,
            images: ld_images(product.get("image")),
        },
        None => unknown("no price"),
    }
}

static SD_PRICE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    pattern(
        r#"<meta\s+itemprop=["']?price["']?\s+content=["']?([\d.,]+)"#,
        "i",
    )
});
static SD_NAME: LazyLock<Option<Regex>> =
    LazyLock::new(|| pattern(r#"<span class=["']?main-name["']?>([^<]+)</span>"#, "i"));
static SD_IMAGE: LazyLock<Option<Regex>> = LazyLock::new(|| {
    pattern(
        r#"<meta\s+property=["']?og:image["']?\s+content=["']?(https://[^"' >]+)"#,
        "i",
    )
});
static SD_SLOT: LazyLock<Option<Regex>> = LazyLock::new(|| {
    pattern(
        r#"<div class=["']?first-add-to-cart["']?>\s*<div class=["']?add-to-cart["']?>\s*(<button[^>]*>[^<]*</button>)"#,
        "i",
    )
});

/// The price without its last `,<digits>`, then without a last `.00`.
fn without_fraction(price: &str) -> &str {
    let whole = match price.rsplit_once(',') {
        Some((whole, end)) if !end.is_empty() && end.bytes().all(|b| b.is_ascii_digit()) => whole,
        _ => price,
    };
    whole.strip_suffix(".00").unwrap_or(whole)
}

/// `/id=["']?add-to-cart-button-<id>["'\s>]/`
fn has_cart_button(html: &str, product_id: &str) -> bool {
    let name = format!("add-to-cart-button-{product_id}");
    html.match_indices(&name).any(|(at, _)| {
        let (before, after) = (&html[..at], &html[at + name.len()..]);
        let ends = |c: char| matches!(c, '"' | '\'' | '>') || js_compat::text::is_space(c);
        let before = before.strip_suffix(['"', '\'']).unwrap_or(before);
        before.ends_with("id=") && after.starts_with(ends)
    })
}

/// ShopDunk: the price of the markup, and the product's own button. Its markup calls every product in stock, so that is not read: sold out
/// is the place of the button when it holds "Đăng ký nhận tin" (tell me) instead.
fn read_shopdunk_page(html: &str, product_id: &str) -> PageRead {
    let digits = product_id.bytes().all(|b| b.is_ascii_digit());
    if !digits || !(1..=9).contains(&product_id.len()) {
        return unknown("bad product id");
    }
    let name = decode_entities(group(&SD_NAME, html).unwrap_or_default());
    let name = Some(trim(&name).to_owned()).filter(|name| !name.is_empty());
    if !has_cart_button(html, product_id) {
        let slot = group(&SD_SLOT, html).unwrap_or_default();
        // The shop's own spelling.
        return if slot.contains("subcribe-button") && slot.contains("Đăng ký nhận tin") {
            PageRead::Out { name }
        } else {
            unknown("no add-to-cart button")
        };
    }
    let price = group(&SD_PRICE, html).and_then(|price| num_text(without_fraction(price)));
    let Some(price) = price else {
        return unknown("no price");
    };
    let image = group(&SD_IMAGE, html).map(str::to_owned);
    PageRead::In {
        price,
        name,
        images: image.into_iter().collect(),
    }
}

/// `line` names the model of a product's title. A page that names another one says nothing about this row: shops give an address to the
/// next model.
fn read_page(
    campaign: &str,
    html: &str,
    product_id: &str,
    model: &str,
    line: impl Fn(&str) -> Option<&'static str>,
) -> PageRead {
    let read = if campaign == "shopdunk_web" {
        read_shopdunk_page(html, product_id)
    } else {
        read_ld_page(html)
    };
    let (PageRead::In { name, .. } | PageRead::Out { name }) = &read else {
        return read;
    };
    match name.as_deref().filter(|name| !name.is_empty()) {
        None if matches!(read, PageRead::In { .. }) => unknown("no product name"),
        None => read,
        Some(name) if line(name) == Some(model) => read,
        Some(name) => unknown(format!("page names \"{}\"", utf16_truncate(name, 60))),
    }
}

fn line_of(name: &str) -> Option<&'static str> {
    new_apple_line(Some(name), None).map(|line| line.model)
}

fn is_of(url: &Url, shop: &NewAppleShop) -> bool {
    let host = url.host_str().unwrap_or_default();
    host.strip_prefix("www.").unwrap_or(host) == shop.host
}

fn page_of_shop(shop: &NewAppleShop, url: &str) -> Option<Url> {
    let url = Url::parse(url).ok()?;
    (url.scheme() == "https" && is_of(&url, shop)).then_some(url)
}

/// One product page, read and judged.
pub async fn read_product(
    fetch: &Fetch,
    shop: &NewAppleShop,
    url: &str,
    product_id: &str,
    model: &str,
) -> PageRead {
    let Some(url) = page_of_shop(shop, url) else {
        return unknown("url not on the shop");
    };
    let page = match fetch_product_page(fetch, url.as_str()).await {
        Ok(page) => page,
        Err(error) => return unknown(error.to_string()),
    };
    let (shop, product_id, model) = (shop.clone(), product_id.to_owned(), model.to_owned());
    // Patterns over a whole page: not on a thread that answers visitors.
    let work = move || judge(&shop, &url, &page, &product_id, &model, line_of);
    tokio::task::spawn_blocking(work)
        .await
        .unwrap_or_else(|_| unknown("the page reader broke down"))
}

fn judge(
    shop: &NewAppleShop,
    asked: &Url,
    page: &Page,
    product_id: &str,
    model: &str,
    line: impl Fn(&str) -> Option<&'static str>,
) -> PageRead {
    match page.status {
        404 | 410 => {
            return PageRead::Gone {
                status: page.status,
            };
        }
        200 => {}
        status => return unknown(format!("HTTP {status}")),
    }
    let same = |url: Url| is_of(&url, shop) && url.path() == asked.path();
    if !Url::parse(&page.final_url).is_ok_and(same) {
        let start = utf16_truncate(&page.final_url, 80);
        return unknown(format!("redirected to {start}"));
    }
    read_page(shop.campaign, &page.html, product_id, model, line)
}

/// The shop's page inside a tracking link: `…/deep_link/<publisher>/<campaign>?url=<page>`.
#[must_use]
pub fn page_url_of_tracking_link(link: Option<&str>) -> Option<String> {
    let link = Url::parse(link?).ok()?;
    if link.host_str() != Some("go.isclix.com") {
        return None;
    }
    let query = Query::parse(link.query()?);
    let page = query.get("url")?;
    page.starts_with("https://").then(|| page.to_owned())
}

#[cfg(test)]
#[path = "new_apple_read_tests.rs"]
pub(crate) mod tests;
