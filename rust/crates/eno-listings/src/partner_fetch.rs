//! `src/lib/partner-fetch.ts`; unit `shared:lib#37`, note `shared-lib-37.md`.
//!
//! Reads the catalogue of a partner shop: `WooCommerce`, Haravan and Sapo by their product lists, any other shop page by page through its
//! sitemap or its collections. It writes nothing. ⛔ A product that is missing may be sold or may not have been read:
//! [`StoreRead::complete`] and [`may_reconcile`] say whether a caller may take it for sold.
//!
//! The patterns are the TypeScript's own, run by `regress` off the async threads, but for two that are read by hand. What differs from it: only public https addresses are
//! asked, also after a redirect, and an answer over [`BOUNDS`] counts as one that broke off.
#![warn(unused, clippy::all, clippy::todo)]

use std::{collections::HashMap, fmt, sync::Arc, time::Duration};

use eno_base::partner_stores::{Adapter, IdFrom, StoreConfig};
use eno_core::cx::{Cx, Error};
use eno_fetch::{Bounds, Call, Failure, Fetch};
use indexmap::IndexSet;
use js_compat::{
    json::{parse, stringify},
    number::from_text,
    text::{is_space, to_lower_case, trim, utf16_len},
    value::{to_number, to_text, truthy},
};
use regress::Regex;
use serde_json::{Map, Value};
use url::Url;

use crate::secondhand_page::{
    Pattern, as_js_folds, find_from, find_i, group, ld_json_blocks, pattern, text_or_empty,
};

/// Names us, so that a shop can see who asks and refuse it.
pub const UA: &str = "Mozilla/5.0 (compatible; eno-partner-fetch/1.0; +https://eno.vn)";

/// Between two requests to the same shop.
pub const DELAY_MS: i64 = 1200;

const MAX_IMAGES: usize = 5;
/// A shop's sitemap always has a few dead pages; a shop that stops answering has more.
const MAX_READ_FAILURE_RATE: f64 = 0.02;
/// The TypeScript has the time and no size.
const BOUNDS: Bounds = Bounds::new(Duration::from_secs(45), 64 << 20);
/// Haravan and Sapo never send more, whatever is asked.
const HARAVAN_PAGE: usize = 50;

#[derive(Clone, Debug, PartialEq)]
pub struct PartnerProduct {
    pub domain: String,
    pub external_id: String,
    pub name: String,
    pub price: f64,
    pub url: String,
    /// At most five, the shop's own cover first.
    pub images: Vec<String>,
    pub desc: String,
    pub in_stock: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StoreRead {
    /// Those that can become a listing: with a name, a price and a picture.
    pub products: Vec<PartnerProduct>,
    /// Whether what is missing here is missing in the shop.
    pub complete: bool,
    /// Every product the shop shows, also those left out of `products`.
    pub seen_external_ids: IndexSet<String>,
}

/// `String.fromCodePoint` throws a `RangeError`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadCodePoint;

impl fmt::Display for BadCodePoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a numeric entity beyond the last code point")
    }
}

impl std::error::Error for BadCodePoint {}

impl From<BadCodePoint> for Error {
    fn from(error: BadCodePoint) -> Self {
        Self::Other(error.to_string())
    }
}

/// Text from HTML: tags become a space, then entities are read, then white space is folded. In UTF-16, because two numeric entities can
/// be the halves of one emoji; a lone half ends as U+FFFD.
///
/// # Errors
/// For a numeric entity beyond the last code point.
pub fn clean(html: &str) -> Result<String, BadCodePoint> {
    let text: Vec<u16> = html.encode_utf16().collect();
    let text = without_tags(&text);
    let text = with_entities(&text, |name| {
        name.strip_prefix('#').map(|digits| units(digits, 10))
    })?;
    let text = with_entities(&text, |name| {
        let digits = name.strip_prefix("#x").or_else(|| name.strip_prefix("#X"));
        digits.map(|digits| units(digits, 16))
    })?;
    let text = with_entities(&text, |name| named(name).map(|unit| Ok(Some(vec![unit]))))?;
    let mut folded: Vec<u16> = Vec::with_capacity(text.len());
    for unit in text {
        if !char::from_u32(unit.into()).is_some_and(is_space) {
            folded.push(unit);
        } else if folded.last().is_some_and(|&last| last != SPACE) {
            folded.push(SPACE);
        }
    }
    if folded.last() == Some(&SPACE) {
        folded.pop();
    }
    Ok(String::from_utf16_lossy(&folded))
}

const SPACE: u16 = b' ' as u16;

/// `<[^>]+>` becomes a space.
fn without_tags(text: &[u16]) -> Vec<u16> {
    let [open, close] = (*b"<>").map(u16::from);
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.iter().position(|&unit| unit == open) {
        let (before, tag) = rest.split_at(at);
        out.extend_from_slice(before);
        match tag.iter().position(|&unit| unit == close) {
            // `<>` is no tag.
            Some(1) => {
                out.extend_from_slice(&tag[..2]);
                rest = &tag[2..];
            }
            Some(end) => {
                out.push(SPACE);
                rest = &tag[end + 1..];
            }
            None => {
                rest = tag;
                break;
            }
        }
    }
    out.extend_from_slice(rest);
    out
}

type Units = Result<Option<Vec<u16>>, BadCodePoint>;

/// Asks `read` for each `&name;` of ASCII letters, digits and `#`; what it does not know stays.
fn with_entities(
    text: &[u16],
    read: impl Fn(&str) -> Option<Units>,
) -> Result<Vec<u16>, BadCodePoint> {
    let plain = |unit: &u16| {
        u8::try_from(*unit)
            .ok()
            .filter(|b| *b == b'#' || b.is_ascii_alphanumeric())
    };
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text;
    while let Some((&unit, after)) = rest.split_first() {
        rest = after;
        if unit == u16::from(b'&') {
            let name: String = after.iter().map_while(plain).map(char::from).collect();
            if after.get(name.len()) == Some(&u16::from(b';'))
                && let Some(units) = read(&name).transpose()?.flatten()
            {
                out.extend(units);
                rest = &after[name.len() + 1..];
                continue;
            }
        }
        out.push(unit);
    }
    Ok(out)
}

/// The UTF-16 of a numeric entity, a lone surrogate included.
fn units(digits: &str, radix: u32) -> Units {
    if digits.is_empty() || !digits.chars().all(|c| c.is_digit(radix)) {
        return Ok(None);
    }
    // Too many digits for the type are too many for a code point.
    let point = u32::from_str_radix(digits, radix).map_err(|_| BadCodePoint)?;
    if let Ok(unit) = u16::try_from(point) {
        return Ok(Some(vec![unit]));
    }
    let c = char::from_u32(point).ok_or(BadCodePoint)?;
    Ok(Some(c.encode_utf16(&mut [0; 2]).to_vec()))
}

/// The TypeScript also finds `constructor`, a name every JavaScript object has; here it is no entity (decision 27).
fn named(name: &str) -> Option<u16> {
    let c = match name.to_ascii_lowercase().as_str() {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        "hellip" => '…',
        "ndash" => '–',
        "mdash" => '—',
        _ => return None,
    };
    u16::try_from(u32::from(c)).ok()
}

/// What failed in one call of [`fetch_store`].
#[derive(Clone, Copy, Debug, Default)]
struct ReadLog {
    /// Product pages that answered, with whatever status.
    attempted: u32,
    /// Product pages without a product. One that gave no answer at all counts here and not above, as in the TypeScript.
    failed: u32,
    /// A list broke off: nobody knows what was in the rest.
    fatal: bool,
}

/// `fetchStore`: the products of a shop, at most `limit` of them, all for 0. One request at a time, [`DELAY_MS`] apart, so a large shop
/// takes an hour. It writes nothing, so it can be dropped at any time.
///
/// # Errors
/// When a product list, a sitemap or a collection gives no answer or one of another form. A product page that fails is counted.
pub async fn fetch_store(cx: &Cx, cfg: &StoreConfig, limit: usize) -> Result<StoreRead, Error> {
    let shop = Shop {
        fetch: &cx.fetch,
        cfg: Arc::new(cfg.clone()),
        limit,
        #[cfg(test)]
        recorded: None,
    };
    shop.read().await
}

/// An answer that has arrived. `body` fails by itself: a page that breaks off has still answered.
struct Answer {
    status: u16,
    ok: bool,
    total_pages: Option<String>,
    total: Option<String>,
    body: Result<String, Failure>,
}

struct Shop<'a> {
    fetch: &'a Fetch,
    cfg: Arc<StoreConfig>,
    limit: usize,
    /// Made-up answers, given without a pause.
    #[cfg(test)]
    recorded: Option<&'a tests::Pages>,
}

impl Shop<'_> {
    async fn get(&self, url: &str) -> Result<Answer, Failure> {
        #[cfg(test)]
        if let Some(pages) = self.recorded {
            return pages.answer(url);
        }
        let call = Call::get(url)
            .agent(UA)
            .header("accept", "application/json");
        let reply = self.fetch.send(call, BOUNDS).await?;
        let header = |name| reply.header(name).map(str::to_owned);
        Ok(Answer {
            status: reply.status(),
            ok: reply.ok(),
            total_pages: header("x-wp-totalpages"),
            total: header("x-wp-total"),
            // The body of a refusal is not read.
            body: if reply.ok() {
                reply.text().await
            } else {
                Ok(String::new())
            },
        })
    }

    async fn rest(&self) {
        #[cfg(test)]
        if let Some(pages) = self.recorded {
            return pages.rest();
        }
        tokio::time::sleep(Duration::from_millis(DELAY_MS.unsigned_abs())).await;
    }

    fn is_full(&self, count: usize) -> bool {
        self.limit > 0 && count >= self.limit
    }

    async fn read(&self) -> Result<StoreRead, Error> {
        let (domain, limit) = (self.cfg.domain.as_str(), self.limit);
        let mut log = ReadLog::default();
        tracing::info!(domain, name = self.cfg.name, adapter = ?self.cfg.adapter, "partner shop: read");
        let mut rows = match self.cfg.adapter {
            Adapter::Woocommerce => self.woocommerce(&mut log).await?,
            Adapter::Haravan | Adapter::Sapo => self.haravan(&mut log).await?,
            Adapter::SitemapJsonld => {
                let urls = self.sitemaps(&mut log).await?;
                self.product_pages(&urls, &mut log).await
            }
            Adapter::CollectionCrawl => {
                let urls = self.collections(&mut log).await?;
                self.product_pages(&urls, &mut log).await
            }
        };

        let shared = drop_shared_images(&mut rows);
        if shared > 0 {
            tracing::info!(
                domain,
                shared,
                "partner shop: pictures of many products dropped"
            );
        }
        let seen_external_ids: IndexSet<String> = rows
            .iter()
            .map(|r| r.external_id.clone())
            .filter(|id| !id.is_empty())
            .collect();
        let fetched = rows.len();
        rows.retain(|r| {
            r.price.is_finite() && r.price > 0.0 && !r.images.is_empty() && !r.name.is_empty()
        });
        tracing::info!(
            domain,
            fetched,
            usable = rows.len(),
            "partner shop: products"
        );

        let ReadLog {
            attempted, failed, ..
        } = log;
        let rate = if attempted > 0 {
            f64::from(failed) / f64::from(attempted)
        } else {
            0.0
        };
        let complete = !log.fatal && rate <= MAX_READ_FAILURE_RATE && limit == 0;
        if !complete {
            let why = if log.fatal {
                "an enumeration failed"
            } else if limit > 0 {
                "a limit was set"
            } else {
                "product pages failed"
            };
            tracing::info!(
                domain,
                why,
                failed,
                attempted,
                "partner shop: INCOMPLETE read, nothing may be retired"
            );
        }
        if limit > 0 {
            rows.truncate(limit);
        }
        Ok(StoreRead {
            products: rows,
            complete,
            seen_external_ids,
        })
    }

    async fn woocommerce(&self, log: &mut ReadLog) -> Result<Vec<PartnerProduct>, Error> {
        let domain = self.cfg.domain.as_str();
        let mut out = Vec::new();
        let (mut page, mut total) = (1_u32, 1.0);
        while f64::from(page) <= total {
            let answer = self
                .get(&numbered(&self.cfg.endpoint, "{page}", page))
                .await?;
            if !answer.ok {
                tracing::error!(
                    domain,
                    page,
                    status = answer.status,
                    "partner shop: list refused"
                );
                log.fatal = true;
                break;
            }
            if page == 1 {
                let pages = answer.total_pages.as_deref().unwrap_or_default();
                let pages = if pages.is_empty() {
                    1.0
                } else {
                    from_text(pages)
                };
                total = if pages.is_finite() && pages > 0.0 {
                    pages
                } else {
                    1.0
                };
                tracing::info!(
                    domain,
                    products = answer.total,
                    pages = total,
                    "partner shop: list"
                );
            }
            let (cfg, body) = (self.cfg.clone(), answer.body?);
            let rows = aside(move || woocommerce_rows(&cfg.domain, &body)).await?;
            if rows.is_empty() {
                break;
            }
            out.extend(rows);
            if self.is_full(out.len()) {
                break;
            }
            self.rest().await;
            page += 1;
        }
        Ok(out)
    }

    async fn haravan(&self, log: &mut ReadLog) -> Result<Vec<PartnerProduct>, Error> {
        let domain = self.cfg.domain.as_str();
        let mut out = Vec::new();
        for page in 1..=200 {
            let answer = self
                .get(&numbered(&self.cfg.endpoint, "{page}", page))
                .await?;
            if !answer.ok {
                tracing::error!(
                    domain,
                    page,
                    status = answer.status,
                    "partner shop: list refused"
                );
                log.fatal = true;
                break;
            }
            let (cfg, body) = (self.cfg.clone(), answer.body?);
            let rows = aside(move || haravan_rows(&cfg.domain, &body)).await?;
            let count = rows.len();
            out.extend(rows);
            if count < HARAVAN_PAGE || self.is_full(out.len()) {
                break;
            }
            self.rest().await;
        }
        Ok(out)
    }

    fn url_match(&self) -> Result<Arc<Option<Regex>>, Error> {
        let pattern = self.cfg.url_match.as_deref().filter(|p| !p.is_empty());
        let compiled = pattern.map(Regex::new).transpose();
        compiled
            .map(Arc::new)
            .map_err(|_| other("the shop's address pattern does not compile"))
    }

    async fn sitemaps(&self, log: &mut ReadLog) -> Result<IndexSet<String>, Error> {
        let url_match = self.url_match()?;
        let mut urls = IndexSet::new();
        for sitemap in &self.cfg.sitemaps {
            let answer = self.get(sitemap).await?;
            if !answer.ok {
                tracing::error!(
                    sitemap,
                    status = answer.status,
                    "partner shop: sitemap refused"
                );
                // One sitemap can be half the shop.
                log.fatal = true;
                continue;
            }
            let (url_match, xml) = (url_match.clone(), answer.body?);
            let found = aside(move || Ok(locations(&xml, (*url_match).as_ref()))).await?;
            urls.extend(found);
            self.rest().await;
        }
        Ok(urls)
    }

    async fn collections(&self, log: &mut ReadLog) -> Result<IndexSet<String>, Error> {
        let url_match = self.url_match()?;
        let param = self.cfg.page_param.as_deref().unwrap_or("?page={n}");
        let mut urls = IndexSet::new();
        for base in &self.cfg.collections {
            // Its own progress: the first pages of a collection may repeat another one's products.
            let mut mine = IndexSet::new();
            let mut nothing_new = 0;
            for page in 1..=self.cfg.max_pages.unwrap_or(40) {
                let url = if page == 1 {
                    base.clone()
                } else {
                    base.trim_end_matches('/').to_owned() + &numbered(param, "{n}", page)
                };
                let answer = self.get(&url).await?;
                if !answer.ok {
                    // Not found is the end of a collection, but not on its first page.
                    if page == 1 || !matches!(answer.status, 404 | 410) {
                        tracing::error!(
                            url,
                            status = answer.status,
                            "partner shop: collection refused"
                        );
                        log.fatal = true;
                    }
                    break;
                }
                let (cfg, url_match, html) = (self.cfg.clone(), url_match.clone(), answer.body?);
                let found =
                    aside(move || Ok(links(&html, &cfg.domain, (*url_match).as_ref()))).await?;
                let before = mine.len();
                urls.extend(found.iter().cloned());
                mine.extend(found);
                self.rest().await;
                // Many themes repeat the last page for every page after it, so an empty page is not what ends the walk.
                if mine.len() == before {
                    nothing_new += 1;
                    if nothing_new >= 2 {
                        break;
                    }
                } else {
                    nothing_new = 0;
                }
                if self.is_full(urls.len()) {
                    break;
                }
            }
        }
        Ok(urls)
    }

    async fn product_pages(
        &self,
        urls: &IndexSet<String>,
        log: &mut ReadLog,
    ) -> Vec<PartnerProduct> {
        let domain = self.cfg.domain.as_str();
        let take = if self.limit > 0 {
            self.limit
        } else {
            urls.len()
        };
        tracing::info!(
            domain,
            matched = urls.len(),
            take,
            "partner shop: product addresses"
        );
        let mut out = Vec::new();
        let mut without = 0;
        for url in urls.iter().take(take) {
            match self.product_page(url, log).await {
                Ok(Some(product)) => out.push(product),
                // A page that answers without a product may be a wall or a new theme: not read, rather than sold.
                Ok(None) => {
                    without += 1;
                    log.failed += 1;
                }
                Err(_) => log.failed += 1,
            }
            self.rest().await;
        }
        if without > 0 {
            tracing::info!(
                domain,
                without,
                "partner shop: pages without Product JSON-LD"
            );
        }

        // Two addresses with one id would overwrite each other's listing: none of them is taken.
        let mut times: HashMap<String, usize> = HashMap::new();
        for product in &out {
            *times.entry(product.external_id.clone()).or_default() += 1;
        }
        let twice = times.values().filter(|&&n| n > 1).count();
        if twice > 0 {
            tracing::error!(
                domain,
                twice,
                "partner shop: external ids collide, their products are dropped"
            );
            log.fatal = true;
            out.retain(|p| times.get(&p.external_id) == Some(&1));
        }
        out
    }

    async fn product_page(
        &self,
        url: &str,
        log: &mut ReadLog,
    ) -> Result<Option<PartnerProduct>, Error> {
        let answer = self.get(url).await?;
        log.attempted += 1;
        if !answer.ok {
            return Err(other("the page was refused"));
        }
        let (cfg, url, html) = (self.cfg.clone(), url.to_owned(), answer.body?);
        aside(move || product_of(&cfg, &url, &html)).await
    }
}

fn other(what: &str) -> Error {
    Error::Other(what.to_owned())
}

/// Reading a page can take long: not on a thread that serves requests.
async fn aside<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, Error> + Send + 'static,
) -> Result<T, Error> {
    match tokio::task::spawn_blocking(work).await {
        Ok(done) => done,
        Err(error) => Err(Error::Other(error.to_string())),
    }
}

fn numbered(address: &str, place: &str, page: u32) -> String {
    address.replacen(place, &page.to_string(), 1)
}

/// Drops from behind the cover every picture that stands on many products, a badge or a banner; answers how many there are.
fn drop_shared_images(rows: &mut [PartnerProduct]) -> usize {
    let mut times: HashMap<String, usize> = HashMap::new();
    for url in rows.iter().flat_map(|r| r.images.iter().skip(1)) {
        *times.entry(url.clone()).or_default() += 1;
    }
    // In doubles, as JavaScript: 2 % of 350 is a little more than 7, so 8.
    let many = (rows.len() as f64 * 0.02).ceil().max(3.0);
    times.retain(|_, n| *n as f64 >= many);
    for row in rows {
        let mut at = 0;
        row.images.retain(|url| {
            at += 1;
            at == 1 || !times.contains_key(url)
        });
    }
    times.len()
}

/// `of[key]`, which throws for null; `None` is `undefined`.
fn member<'v>(of: &'v Value, key: &str) -> Result<Option<&'v Value>, Error> {
    if of.is_null() {
        return Err(other("null where the shop's list has an object"));
    }
    Ok(of.get(key))
}

/// `a ?? b ?? …`
fn first_set<'v>(values: &[Option<&'v Value>]) -> Option<&'v Value> {
    values.iter().copied().flatten().find(|v| !v.is_null())
}

/// `(v ?? [])`, of which `map` is asked.
fn list_or_empty(v: Option<&Value>) -> Result<&[Value], Error> {
    match first_set(&[v]) {
        None => Ok(&[]),
        Some(Value::Array(items)) => Ok(items),
        Some(_) => Err(other("no list where the shop's list has one")),
    }
}

/// The addresses among `src`, five at most.
fn pictures<'v>(src: impl Iterator<Item = Option<&'v Value>>) -> Result<Vec<String>, Error> {
    let mut kept = Vec::new();
    for src in src {
        match src {
            Some(Value::String(url)) if url.starts_with("http") => kept.push(url.clone()),
            Some(Value::String(_)) => {}
            src if truthy(src) => return Err(other("a picture's address is no text")),
            _ => {}
        }
    }
    kept.truncate(MAX_IMAGES);
    Ok(kept)
}

/// A page of the `WooCommerce` Store API; empty is the end.
fn woocommerce_rows(domain: &str, body: &str) -> Result<Vec<PartnerProduct>, Error> {
    let Value::Array(rows) = parse(body)? else {
        return Ok(Vec::new());
    };
    let row = |r: &Value| -> Result<PartnerProduct, Error> {
        let prices = first_set(&[member(r, "prices")?]);
        let price = |key: &str| first_set(&[prices.and_then(|p| p.get(key))]);
        let minor = price("currency_minor_unit").map_or(0.0, |v| to_number(Some(v)));
        let raw = to_number(price("price"));
        let images = list_or_empty(r.get("images"))?;
        Ok(PartnerProduct {
            domain: domain.to_owned(),
            external_id: text_or_empty(r.get("id")),
            name: clean(&text_or_empty(r.get("name")))?,
            // In the smallest unit of the currency; the row says how many decimals that is.
            price: if raw.is_finite() {
                raw / 10_f64.powf(if minor.is_finite() { minor } else { 0.0 })
            } else {
                f64::NAN
            },
            url: text_or_empty(r.get("permalink")),
            images: pictures(images.iter().map(|image| image.get("src")))?,
            desc: clean(&text_or_empty(first_set(&[
                r.get("short_description"),
                r.get("description"),
            ])))?,
            in_stock: r.get("is_in_stock") != Some(&Value::Bool(false)),
        })
    };
    rows.iter().map(row).collect()
}

/// A page of `products.json`. Sapo names several fields otherwise than Haravan; both are read.
fn haravan_rows(domain: &str, body: &str) -> Result<Vec<PartnerProduct>, Error> {
    let body = parse(body)?;
    let Some(Value::Array(rows)) = member(&body, "products")? else {
        return Ok(Vec::new());
    };
    let row = |r: &Value| -> Result<PartnerProduct, Error> {
        let variants = list_or_empty(member(r, "variants")?)?;
        let images = list_or_empty(r.get("images"))?;
        let mut cheapest: Option<f64> = None;
        let mut available = r.get("available") == Some(&Value::Bool(true));
        for variant in variants {
            let price = to_number(member(variant, "price")?);
            if price.is_finite() && price > 0.0 {
                cheapest = Some(cheapest.map_or(price, |least| least.min(price)));
            }
            available |= variant.get("available") != Some(&Value::Bool(false));
        }
        let own = to_number(r.get("price"));
        let url = r.get("url").and_then(Value::as_str);
        Ok(PartnerProduct {
            domain: domain.to_owned(),
            external_id: text_or_empty(r.get("id")),
            name: clean(&text_or_empty(first_set(&[r.get("title"), r.get("name")])))?,
            // 0 is a product whose price must be asked.
            price: cheapest.unwrap_or(if own.is_finite() { own } else { 0.0 }),
            url: match url {
                Some(url) if url.starts_with("http") => url.to_owned(),
                _ => {
                    let slug = text_or_empty(first_set(&[r.get("handle"), r.get("alias")]));
                    format!("https://{domain}/products/{slug}")
                }
            },
            images: pictures(images.iter().map(|image| {
                if image.is_string() {
                    Some(image)
                } else {
                    image.get("src")
                }
            }))?,
            desc: clean(&text_or_empty(first_set(&[
                r.get("body_html"),
                r.get("content"),
                r.get("summary"),
            ])))?,
            in_stock: available,
        })
    };
    rows.iter().map(row).collect()
}

pattern!(LOC, r"<loc>\s*([^<\s]+)\s*<\/loc>", "");
pattern!(HREF, r##"href=(?:"([^"#?]+)"|'([^'#?]+)')"##, "");
pattern!(
    IMAGE_ATTRIBUTE,
    r#"(?:\bsrc|\bdata-src|\bdata-lazy|\bdata-original)=["']([^"']+)["']"#,
    "i"
);
pattern!(PHOTO_FILE, r"\.(jpe?g|png|webp)(\?|$)", "i");
pattern!(
    NOT_A_PHOTO,
    r"logo|banner|icon|avatar|placeholder|no-?img|sprite|slide|thumb_|payment|qr-",
    "i"
);

/// The first group that matched, for every match in `text`. `folded` is `text` or, for a pattern with `i`, [`as_js_folds`] of it.
fn all<'t>(p: &'static Pattern, folded: &str, text: &'t str) -> Vec<&'t str> {
    // The patterns are constants a test compiles.
    let Ok(p) = p.as_ref() else {
        return Vec::new();
    };
    p.find_iter(folded)
        .filter_map(|m| group(&m, 1, text).or_else(|| group(&m, 2, text)))
        .collect()
}

fn locations(xml: &str, url_match: Option<&Regex>) -> Vec<String> {
    let fits = |url: &&str| url_match.is_none_or(|p| p.find(url).is_some());
    let found = all(&LOC, xml, xml).into_iter().filter(fits);
    found.map(str::to_owned).collect()
}

/// The links of a collection page that stay on the shop's own site.
fn links(html: &str, domain: &str, url_match: Option<&Regex>) -> Vec<String> {
    let host = domain.strip_prefix("www.").unwrap_or(domain);
    let link = |href: &str| {
        let href = if href.starts_with("//") {
            format!("https:{href}")
        } else if href.starts_with('/') {
            format!("https://{domain}{href}")
        } else {
            href.to_owned()
        };
        let url = Url::parse(&href).ok()?;
        let at = url.host_str().unwrap_or_default();
        let ours = at.strip_prefix("www.").unwrap_or(at) == host;
        (ours && url_match.is_none_or(|p| p.find(&href).is_some())).then_some(href)
    };
    all(&HREF, html, html)
        .into_iter()
        .filter_map(link)
        .collect()
}

/// The last part of the path, whatever follows it included.
fn last_part(url: &str) -> &str {
    url.trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default()
}

/// The product a page describes; `None` without a Product in its JSON-LD.
fn product_of(cfg: &StoreConfig, url: &str, html: &str) -> Result<Option<PartnerProduct>, Error> {
    let folded = as_js_folds(html);
    let mut blocks = ld_json_blocks(&folded, html)
        .into_iter()
        .filter_map(|block| parse(trim(block)).ok());
    let Some(json) = blocks.find(|json| product_node(json).is_some()) else {
        return Ok(None);
    };
    let Some(node) = product_node(&json) else {
        return Ok(None);
    };
    // Never the shop's own article number: some shops print the same one on every page.
    let id = if cfg.id_from == Some(IdFrom::Path) {
        let parsed = Url::parse(url).map_err(|_| other("the page has no address"))?;
        parsed.path().trim_matches('/').to_owned()
    } else {
        last_part(url).to_owned()
    };
    let listed = images_of(node);
    let seed = listed.first().cloned().unwrap_or_default();
    // Each picture once: a shop may name one twice in its own list.
    let images: IndexSet<String> = listed
        .into_iter()
        .chain(gallery(&folded, html, &seed, url))
        .collect();
    let offers = first_set(&[node.get("offers")]);
    let said = offers.map(stringify).transpose()?.unwrap_or_default();
    let said = said.to_ascii_lowercase();
    Ok(Some(PartnerProduct {
        domain: cfg.domain.clone(),
        external_id: if id.is_empty() { url.to_owned() } else { id },
        name: clean(&text_or_empty(node.get("name")))?,
        price: match price_of(offers) {
            Some(price) => price,
            None => html_price(html, &folded, cfg)?,
        },
        url: url.to_owned(),
        images: images.into_iter().take(MAX_IMAGES).collect(),
        desc: clean(&text_or_empty(node.get("description")))?,
        in_stock: !said.contains("outofstock") && !said.contains("soldout"),
    }))
}

/// `findProductNode`: the value itself, or the first Product in a list or in `@graph`.
fn product_node(json: &Value) -> Option<&Map<String, Value>> {
    // A type may be written as an address: "http://schema.org/Product".
    let names_product = |t: Option<&Value>| {
        let name = to_text(t);
        let last = name.rsplit(['/', '#']).next();
        matches!(last, Some("Product" | "IndividualProduct"))
    };
    match json {
        Value::Array(items) => items.iter().find_map(product_node),
        Value::Object(node) => {
            let is_product = match node.get("@type") {
                Some(Value::Array(types)) => types.iter().any(|t| names_product(Some(t))),
                t => names_product(t),
            };
            if is_product {
                return Some(node);
            }
            let graph = node.get("@graph").and_then(Value::as_array)?;
            graph.iter().find_map(product_node)
        }
        _ => None,
    }
}

/// The first price above 0 in the offers: one, or a list.
fn price_of(offers: Option<&Value>) -> Option<f64> {
    let pick = |offer: &Value| {
        ["price", "lowPrice", "highPrice"].iter().find_map(|key| {
            let text = text_or_empty(offer.get(key));
            let digits = text.replace(|c: char| !c.is_ascii_digit() && c != '.', "");
            Some(from_text(&digits)).filter(|price| price.is_finite() && *price > 0.0)
        })
    };
    match offers? {
        Value::Array(offers) => offers.iter().find_map(pick),
        offer => pick(offer),
    }
}

/// The price printed on the page, by the shop's own pattern; 0 for none.
fn html_price(html: &str, folded: &str, cfg: &StoreConfig) -> Result<f64, Error> {
    let Some(p) = cfg.html_price.as_deref().filter(|p| !p.is_empty()) else {
        return Ok(0.0);
    };
    let p = Regex::with_flags(p, "i")
        .map_err(|_| other("the shop's price pattern does not compile"))?;
    let Some(text) = p.find(folded).and_then(|m| group(&m, 1, html)) else {
        return Ok(0.0);
    };
    // "14.750.000 đ"
    let price = from_text(&text.replace(|c: char| !c.is_ascii_digit(), ""));
    Ok(if price.is_finite() { price } else { 0.0 })
}

/// The pictures of the JSON-LD: an address, an object with `url`, or a list of these.
fn images_of(node: &Map<String, Value>) -> Vec<String> {
    let one = |v: &Value| match v {
        Value::String(url) => url.clone(),
        v => text_or_empty(v.get("url")),
    };
    let mut images = match node.get("image") {
        Some(Value::Array(images)) => images.iter().map(one).collect(),
        Some(image) => vec![one(image)],
        None => Vec::new(),
    };
    images.retain(|url| url.starts_with("http"));
    images.truncate(MAX_IMAGES);
    images
}

/// More pictures of this product from the page: `og:image`, then those on the site of `seed` that are named after the product. Most
/// pictures of a product page show other products.
fn gallery(folded: &str, html: &str, seed: &str, product_url: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |url: &str| {
        if out.len() < MAX_IMAGES && url.starts_with("http") && !out.iter().any(|had| had == url) {
            out.push(url.to_owned());
        }
    };
    og_images(folded, html).into_iter().for_each(&mut push);

    // The last two labels, because the gallery often stands on a subdomain.
    let host = Url::parse(seed).ok();
    let host = host.as_ref().and_then(Url::host_str).unwrap_or_default();
    let from = host.rmatch_indices('.').nth(1).map_or(0, |(at, _)| at + 1);
    let root = host.get(from..).unwrap_or_default();
    if !root.is_empty() {
        let words = last_part(product_url).split('-');
        let words: Vec<&str> = words.filter(|word| utf16_len(word) >= 3).collect();
        let is_ours = |url: &str| {
            let file = to_lower_case(url.rsplit('/').next().unwrap_or_default());
            (words.is_empty() || words.iter().filter(|word| file.contains(**word)).count() >= 2)
                && (url.starts_with("http://") || url.starts_with("https://"))
                && find_i(&PHOTO_FILE, url).is_some()
                && find_i(&NOT_A_PHOTO, url).is_none()
                && Url::parse(url)
                    .is_ok_and(|url| url.host_str().unwrap_or_default().ends_with(root))
        };
        let found = all(&IMAGE_ATTRIBUTE, folded, html).into_iter();
        found.filter(|url| is_ours(url)).for_each(&mut push);
    }
    out
}

/// What `/<meta[^>]+property=["']og:image["'][^>]+content=["']([^"']+)["']/gi` captures. By hand, because the time of the pattern grows
/// with the cube of a text that opens `<meta` again and again and closes none.
fn og_images<'t>(folded: &str, html: &'t str) -> Vec<&'t str> {
    let text = folded.to_ascii_lowercase();
    let quote_at = |at: usize| matches!(text.as_bytes().get(at), Some(b'"' | b'\''));
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(open) = find_from(&text, from, "<meta") {
        let open = open + "<meta".len();
        let close = find_from(&text, open, ">").unwrap_or(text.len());
        let tag = text.get(open..close).unwrap_or_default();
        // The pattern is greedy: the last `content` with a value counts. The value may run on behind the `>`.
        let value = tag.rmatch_indices("content=").find_map(|(at, name)| {
            let quote = open + at + name.len();
            let value = html.get(quote + 1..).filter(|_| quote_at(quote))?;
            let value = value.get(..value.find(['"', '\''])?)?;
            (!value.is_empty()).then_some((at, quote + 1, value))
        });
        // At least one character stands before it, and one between the two.
        let property = tag.match_indices("property=").find_map(|(at, name)| {
            let quote = at + name.len();
            let end = quote + "\"og:image".len();
            let ours = at > 0
                && quote_at(open + quote)
                && tag.get(quote + 1..end) == Some("og:image")
                && quote_at(open + end);
            ours.then_some(end + 1)
        });
        from = match (property, value) {
            (Some(end), Some((at, start, value))) if end < at => {
                out.push(value);
                start + value.len() + 1
            }
            // A later `<meta` before the same `>` has less behind it, so it fails as well.
            _ => close + 1,
        };
    }
    out
}

/// What a read accounted for, against the live listings held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reconcile {
    /// Live listings the shop still shows.
    pub matched: usize,
    pub active_held: usize,
    pub complete: bool,
}

/// How much of the live listings a read must account for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Floors {
    /// Only for a shop with at least this many.
    pub min_rows: usize,
    pub min_fraction: f64,
}

impl Default for Floors {
    fn default() -> Self {
        Self {
            min_rows: 20,
            min_fraction: 0.5,
        }
    }
}

/// Whether the live listings a read did not see may be marked sold. ⛔ A wrong yes empties a partner's whole shop, so in doubt it is no.
#[must_use]
pub fn may_reconcile(read: Reconcile, floors: Floors) -> bool {
    let Reconcile {
        matched,
        active_held,
        complete,
    } = read;
    complete
        && active_held > 0
        && (active_held < floors.min_rows || matched >= floors.min_rows)
        && matched as f64 >= active_held as f64 * floors.min_fraction
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "partner_fetch_tests.rs"]
mod tests;
