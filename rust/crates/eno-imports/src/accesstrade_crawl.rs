//! `src/lib/accesstrade-crawl.ts`; unit `shared:lib#1`, note `shared-lib-1.md`.
//!
//! Hoàng Hà's and ShopDunk's used stock, read from the shops' own pages. It fetches and parses; it never writes. A read says when its
//! absences mean nothing (`log.fatal`, `complete`). A redirect is a failure, not a page.
//!
//! The regular expressions run on `regress`, which reads them as JavaScript does.
#![warn(unused, clippy::all, clippy::todo)]

use std::future::Future;
use std::pin::Pin;
use std::sync::LazyLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use eno_fetch::{Bounds, Call, Fetch, Redirects};
use eno_listings::partner_fetch::UA;
use eno_listings::partner_fetch::clean;
use indexmap::{IndexMap, IndexSet};
use js_compat::{number, text, value};
use regress::Regex;
use serde_json::{Map, Value};
use url::Url;

use crate::accesstrade_crawl_feed::CrawlError;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// The waits and the clock of a read: `CrawlOpts.sleep` and `Date.now()`.
pub trait Sleeper: Send + Sync {
    fn sleep(&self, ms: u64) -> BoxFuture<'_, ()>;

    /// Epoch milliseconds.
    fn now_ms(&self) -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
    }
}

/// The real waits.
#[derive(Clone, Copy, Debug, Default)]
pub struct TokioSleeper;

impl Sleeper for TokioSleeper {
    fn sleep(&self, ms: u64) -> BoxFuture<'_, ()> {
        Box::pin(tokio::time::sleep(Duration::from_millis(ms)))
    }
}

/// One answer of a shop. `body` is read for a 200 only.
#[derive(Clone, Debug)]
pub struct PageReply {
    pub status: u16,
    pub location: Option<String>,
    pub body: String,
}

/// One GET that follows no redirect: `CrawlOpts.fetchImpl`.
pub trait PageTransport: Send + Sync {
    /// The error is the text TypeScript puts in the read's reason: `name: message`.
    fn get<'a>(&'a self, url: &'a str) -> BoxFuture<'a, Result<PageReply, String>>;
}

/// TypeScript sets no size limit; `eno-fetch` needs one. The largest page seen is far below it.
const MAX_PAGE_BYTES: usize = 8 * 1024 * 1024;
const TIMEOUT: Duration = Duration::from_secs(30);

/// The shops over the internet, through the public client.
#[derive(Clone, Copy, Debug)]
pub struct FetchTransport<'f>(pub &'f Fetch);

impl PageTransport for FetchTransport<'_> {
    fn get<'a>(&'a self, url: &'a str) -> BoxFuture<'a, Result<PageReply, String>> {
        Box::pin(async move {
            let call = Call::get(url)
                .header("user-agent", UA)
                .header("accept", "text/html")
                .redirects(Redirects::HandBack);
            let failed = |e: eno_fetch::Failure| match e {
                eno_fetch::Failure::Timeout => "TimeoutError: The operation timed out.".to_owned(),
                other => format!("Error: {other}"),
            };
            let reply = self
                .0
                .send(call, Bounds::new(TIMEOUT, MAX_PAGE_BYTES))
                .await
                .map_err(failed)?;
            let status = reply.status();
            // `headers.get`: one character a byte, several values joined.
            let values: Vec<String> = reply
                .headers()
                .get_all("location")
                .iter()
                .map(|v| v.as_bytes().iter().map(|&b| char::from(b)).collect())
                .collect();
            let location = (!values.is_empty()).then(|| values.join(", "));
            let body = if status == 200 {
                reply.text().await.map_err(failed)?
            } else {
                String::new()
            };
            Ok(PageReply {
                status,
                location,
                body,
            })
        })
    }
}

#[derive(Clone, Debug)]
pub struct CrawlRow {
    pub sku: String,
    pub name: String,
    /// A whole number.
    pub price: f64,
    pub url: String,
    pub in_stock: bool,
    pub images: Vec<String>,
    pub desc: String,
}

#[derive(Clone, Debug, Default)]
pub struct CrawlLog {
    pub pages: u32,
    pub failed: u32,
    pub fatal: bool,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct CrawlRead {
    /// Seen and parsed, in stock or not.
    pub rows: IndexMap<String, CrawlRow>,
    /// Seen but not readable: never to be treated as gone.
    pub unknown: IndexSet<String>,
    pub skipped_new: usize,
    /// Ids whose title declares new goods.
    pub new_skus: IndexSet<String>,
    pub complete: bool,
    pub shelf_proven: Option<bool>,
    pub log: CrawlLog,
}

#[derive(Clone)]
pub struct CrawlOpts<'a> {
    /// Epoch milliseconds.
    pub deadline_ms: i64,
    pub with_photos: bool,
    pub held: &'a [String],
    pub transport: &'a dyn PageTransport,
    pub delay_ms: u64,
    pub sleeper: &'a dyn Sleeper,
}

pub const HH_ORIGIN: &str = "https://hoanghamobile.com";
pub const SD_ORIGIN: &str = "https://shopdunk.com";
/// Waits before the 1st and 2nd retry of a page.
pub const RETRY_BACKOFF_MS: [u64; 2] = [2_000, 6_000];
const MAX_IMAGES: usize = 5;
const MAX_FAILURE_RATE: f64 = 0.02;
const MAX_FAILURE_STREAK: u32 = 5;
const MAX_PAGES: u32 = 60;
const MAX_GONE_MODEL_SHARE: f64 = 0.1;

// ── Regular expressions ─────────────────────────────────────────────────────────────────────────────

/// Every pattern here is fixed and compiles (the tests use each); one that did not would match nothing.
struct Pattern(LazyLock<Option<Regex>>);

/// ⚠️ `regress` folds `ı`, `ſ` and the Kelvin sign to `i`, `s` and `k` under a plain `i`; JavaScript does so under `iu` only. A pattern
/// with one of these letters, or a range over them, writes both cases out in place of the flag.
macro_rules! pattern {
    ($name:ident, $source:expr, $flags:literal) => {
        static $name: Pattern = Pattern(LazyLock::new(|| Regex::with_flags($source, $flags).ok()));
    };
}

impl Pattern {
    fn all<'s>(&'s self, s: &'s str) -> impl Iterator<Item = regress::Match> + 's {
        self.0.iter().flat_map(move |re| re.find_iter(s))
    }

    fn first(&self, s: &str) -> Option<regress::Match> {
        self.0.as_ref()?.find(s)
    }

    fn test(&self, s: &str) -> bool {
        self.first(s).is_some()
    }

    /// `s.replace(/…/g, with)`, `with` taken literally.
    fn replace_all(&self, s: &str, with: &str) -> String {
        let mut out = String::new();
        let mut last = 0;
        for m in self.all(s) {
            out.push_str(&s[last..m.start()]);
            out.push_str(with);
            last = m.end();
        }
        out.push_str(&s[last..]);
        out
    }
}

/// A group of a match, or the empty text.
fn group<'s>(s: &'s str, m: &regress::Match, n: usize) -> &'s str {
    m.group(n).and_then(|r| s.get(r)).unwrap_or_default()
}

pattern!(
    CATEGORY_LINK,
    r#"href="(/kho-san-pham-cu/[A-Za-z0-9-]+)""#,
    ""
);
pattern!(UNIT_LINK_END, r"-p\d+$", "");
pattern!(
    MODEL_LINK,
    r#"href="(/kho-san-pham-cu/[A-Za-z0-9-]+/[A-Za-z0-9-]+)""#,
    ""
);
pattern!(UNIT_ID, r#"data-used-device-id="(\d+)""#, "");
pattern!(LISTING, r"\sdata-category-products[\s>]", "");
pattern!(
    MORE_BUTTON,
    r"<button\b[^>]*\sdata-category-more\b[^>]*>",
    ""
);
pattern!(
    NEXT_PAGE_ATTR,
    r#"\sdata-next-page\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>]+?)(?=\s|/?>))"#,
    "i"
);
pattern!(
    CLASS_ATTR,
    r#"\s[Cc][Ll][Aa][Ss][Ss]\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>]+?)(?=\s|/?>))"#,
    ""
);
pattern!(
    DEVICE_ID_ATTR,
    r#"\s[Dd][Aa][Tt][Aa]-[Uu][Ss][Ee][Dd]-[Dd][Ee][Vv][Ii][Cc][Ee]-[Ii][Dd]\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>]+?)(?=\s|/?>))"#,
    ""
);
pattern!(
    ARTICLE,
    r"(<[Aa][Rr][Tt][Ii][Cc][Ll][Ee]\b[^>]*>)([\s\S]*?)</[Aa][Rr][Tt][Ii][Cc][Ll][Ee]>",
    ""
);
pattern!(H3, r"(<h3\b[^>]*>)([\s\S]*?)</h3>", "i");
pattern!(ANCHOR, r"(<a\b[^>]*>)([\s\S]*?)</a>", "i");
pattern!(PARAGRAPH, r"(<p\b[^>]*>)([\s\S]*?)</p>", "i");
pattern!(
    SPAN,
    r"(<[Ss][Pp][Aa][Nn]\b[^>]*>)([\s\S]*?)</[Ss][Pp][Aa][Nn]>",
    ""
);
pattern!(DIGITS, r"^\d+$", "");
pattern!(PRICE_DONG, r"(\d[\d.]*)\s*(?:đ|₫)", "");
pattern!(PRICE_ANY, r"(\d[\d.]*)", "");
pattern!(
    TERM,
    r"<dt\b[^>]*>([\s\S]*?)</dt>\s*<dd\b[^>]*>([\s\S]*?)</dd>",
    ""
);
pattern!(STORE_LABEL, r"^cửa hàng", "i");
pattern!(WARRANTY_LABEL, r"^bảo hành", "i");
pattern!(
    THUMB,
    r#"<img\b[^>]*\ssrc="(https://i\.hoanghamobile\.vn/Uploads/[^"]+)""#,
    ""
);
pattern!(
    IMEI,
    r"(?:\b[Ii][Mm][Ee][Ii]\s*[:#]?\s*)?(?<!\d)\d{15}(?!\d)",
    ""
);
pattern!(LOOSE_SEPARATOR, r"\s*[-_|/]\s*(?=[-_|/]|$)", "");
pattern!(SPACES, r"\s{2,}", "");
pattern!(SIZE_SUFFIX, r";.*$", "");
pattern!(REENCODE, r"_\d+(\.[a-z0-9]+)$", "");
pattern!(
    UPLOAD,
    r#"[Hh][Tt][Tt][Pp][Ss]://[Ii]\.[Hh][Oo][Aa][Nn][Gg][Hh][Aa][Mm][Oo][Bb][Ii][Ll][Ee]\.[Vv][Nn]/[Uu][Pp][Ll][Oo][Aa][Dd][Ss]/[^\s"'<>;]+?\.(?:[Jj][Pp][Ee]?[Gg]|[Pp][Nn][Gg]|[Ww][Ee][Bb][Pp])(?![A-Za-z0-9])"#,
    ""
);
pattern!(
    WAREHOUSE_PATH,
    r"^/kho-san-pham-cu(?:/[A-Za-z0-9-]+)?/?$",
    ""
);
pattern!(
    FLIGHT,
    r"self\.__next_f\.push\((\[1,[\s\S]*?\])\)</script>",
    ""
);
pattern!(
    IPHONE_CODE,
    r"^IP\d+[A-Z]*?(64|128|256|512|[12]T)(?!\d)",
    ""
);
pattern!(CAPACITY, r"^(\d+)\s*(GB|TB)$", "i");
pattern!(
    SD_PHOTO,
    r"^https://(?:[a-z0-9-]+\.)*shopdunk(?:plus)?\.com/images/",
    ""
);
pattern!(HELD_SKU, r"^(\d+)-\d+$", "");
pattern!(
    NEW_GOODS_TITLE,
    r"nguyên\s*seal|new\s*seal|\bsealed\b|brand[\s-]*new|chưa\s*kích\s*hoạt|mới\s*100\s*%|(?:hàng|máy)\s*mới(?!\s*(?:\d|về))|fullbox\s*mới|new\s*100\s*%|\bunopened\b|^\s*new\s",
    "iu"
);

/// Whether a title declares new goods (sealed, never activated); "Mới 99%" and "Like new" are used grades.
#[must_use]
pub fn is_new_goods_title(title: &str) -> bool {
    NEW_GOODS_TITLE.test(&text::nfc(title))
}

/// Tags out, entities decoded, composed.
fn plain(html: &str) -> Result<String, CrawlError> {
    let text = clean(html).map_err(|_| CrawlError::CodePoint)?;
    Ok(text::nfc(&text))
}

fn digits(s: &str) -> f64 {
    let m = PRICE_DONG.first(s).or_else(|| PRICE_ANY.first(s));
    let n = m.map_or(f64::NAN, |m| {
        number::from_text(&group(s, &m, 1).replace('.', ""))
    });
    if n.is_finite() && n > 0.0 { n } else { 0.0 }
}

/// An attribute of one opening tag, quoted or not.
fn attr<'s>(tag: &'s str, pattern: &Pattern) -> Option<&'s str> {
    let m = pattern.first(tag)?;
    let range = m.group(1).or_else(|| m.group(2)).or_else(|| m.group(3));
    Some(range.and_then(|r| tag.get(r)).unwrap_or_default())
}

fn classes(tag: &str) -> Vec<&str> {
    attr(tag, &CLASS_ATTR)
        .unwrap_or_default()
        .split(text::is_space)
        .filter(|c| !c.is_empty())
        .collect()
}

/// Every non-nested element as (opening tag, inner).
fn elements<'s>(html: &'s str, pattern: &Pattern) -> Vec<(&'s str, &'s str)> {
    pattern
        .all(html)
        .map(|m| (group(html, &m, 1), group(html, &m, 2)))
        .collect()
}

fn unique_groups(html: &str, pattern: &Pattern) -> IndexSet<String> {
    pattern
        .all(html)
        .map(|m| group(html, &m, 1).to_owned())
        .collect()
}

// ── Fetching ────────────────────────────────────────────────────────────────────────────────────────

/// What unwinds a read.
enum Halt {
    /// The deadline passed, or the host stopped answering. Caught by the read.
    Stop(String),
    /// Anything else: the read fails.
    Throw(CrawlError),
}

impl From<CrawlError> for Halt {
    fn from(e: CrawlError) -> Self {
        Self::Throw(e)
    }
}

const DEADLINE: &str = "deadline";

enum Got<T> {
    Page(T),
    /// The one answer the caller takes as a definitive "nothing here".
    Gone,
    Failed(String),
}

/// One per read.
struct Fetcher<'a> {
    pages: u32,
    failed: u32,
    streak: u32,
    started: bool,
    o: &'a CrawlOpts<'a>,
}

impl<'a> Fetcher<'a> {
    fn new(o: &'a CrawlOpts<'a>) -> Self {
        Self {
            pages: 0,
            failed: 0,
            streak: 0,
            started: false,
            o,
        }
    }

    fn check_deadline(&self) -> Result<(), Halt> {
        if self.o.sleeper.now_ms() >= self.o.deadline_ms {
            return Err(Halt::Stop(DEADLINE.to_owned()));
        }
        Ok(())
    }

    /// A 200 that `accept` takes, after up to 2 retries. `accept` answers None for a page it does not recognise, and an error for
    /// one it threw on.
    async fn get<T: Send>(
        &mut self,
        url: &str,
        mut accept: impl FnMut(String) -> Result<Option<T>, CrawlError> + Send,
        mut gone: impl FnMut(u16, Option<&str>) -> bool + Send,
    ) -> Result<Got<T>, Halt> {
        self.pages += 1;
        let mut reason = String::new();
        for attempt in 0..=RETRY_BACKOFF_MS.len() {
            if self.started {
                self.check_deadline()?;
                let backoff = attempt
                    .checked_sub(1)
                    .and_then(|i| RETRY_BACKOFF_MS.get(i))
                    .copied()
                    .unwrap_or(0);
                self.o.sleeper.sleep(self.o.delay_ms.max(backoff)).await;
            }
            self.check_deadline()?;
            self.started = true;
            match self.o.transport.get(url).await {
                Err(e) => reason = e,
                Ok(res) if res.status != 200 => {
                    let location = res.location.as_deref();
                    reason = format!("HTTP {}", res.status);
                    if let Some(to) = location.filter(|l| !l.is_empty()) {
                        reason.push_str(" → ");
                        reason.push_str(to);
                    }
                    if gone(res.status, location) {
                        self.streak = 0;
                        return Ok(Got::Gone);
                    }
                }
                Ok(res) => match accept(res.body) {
                    Ok(Some(page)) => {
                        self.streak = 0;
                        return Ok(Got::Page(page));
                    }
                    Ok(None) => "HTTP 200 but not the page expected".clone_into(&mut reason),
                    Err(e) => reason = format!("RangeError: {e}"),
                },
            }
        }
        self.failed += 1;
        self.streak += 1;
        if self.streak >= MAX_FAILURE_STREAK {
            return Err(Halt::Stop(format!(
                "{} pages in a row failed, last {url}: {reason}",
                self.streak
            )));
        }
        Ok(Got::Failed(reason))
    }
}

/// Pages 1, 2, … until a page adds no key this walk has not seen. None when the walk ended cleanly, else why it did not. A pager that
/// offered a page which then adds nothing is a broken read.
async fn walk(
    f: &mut Fetcher<'_>,
    path: &str,
    keys_of: fn(&str) -> IndexSet<String>,
    mut on_page: impl FnMut(&str) -> Result<(), CrawlError> + Send,
    mut gone: impl FnMut(u16, Option<&str>) -> bool + Send,
) -> Result<Option<String>, Halt> {
    let mut seen = IndexSet::new();
    let mut offered: Option<f64> = None;
    for n in 1..=MAX_PAGES {
        let url = hh_url(path, n);
        let listing = |h: String| Ok(is_hoang_ha_listing(&h).then_some(h));
        let html = match f.get(&url, listing, &mut gone).await? {
            Got::Page(html) => html,
            Got::Gone => String::new(),
            Got::Failed(reason) => return Ok(Some(format!("{path} page {n}: {reason}"))),
        };
        let keys = keys_of(&html);
        if keys.iter().all(|k| seen.contains(k)) {
            let promised = offered == Some(f64::from(n));
            return Ok(promised.then(|| {
                format!(
                    "{path}: page {} offered page {n}, which added nothing",
                    n - 1
                )
            }));
        }
        seen.extend(keys);
        on_page(&html)?;
        offered = hoang_ha_next_page(&html);
    }
    Ok(Some(format!(
        "{path}: still finding new entries at page {MAX_PAGES}"
    )))
}

/// Keeps the first reason.
fn fatal(log: &mut CrawlLog, reason: String) {
    log.fatal = true;
    log.reason.get_or_insert(reason);
}

// ── Hoàng Hà ────────────────────────────────────────────────────────────────────────────────────────

/// Index → the one-segment category links; a unit link is one segment too and is not a category.
fn parse_hoang_ha_category_links(html: &str) -> Vec<String> {
    unique_groups(html, &CATEGORY_LINK)
        .into_iter()
        .filter(|h| !UNIT_LINK_END.test(h))
        .collect()
}

fn parse_hoang_ha_model_links(html: &str) -> IndexSet<String> {
    unique_groups(html, &MODEL_LINK)
}

fn parse_hoang_ha_unit_ids(html: &str) -> IndexSet<String> {
    unique_groups(html, &UNIT_ID)
}

fn is_hoang_ha_listing(html: &str) -> bool {
    LISTING.test(html)
}

/// The page the "Xem thêm" button loads next.
fn hoang_ha_next_page(html: &str) -> Option<f64> {
    let m = MORE_BUTTON.first(html)?;
    let tag = html.get(m.range())?;
    let n = attr(tag, &NEXT_PAGE_ATTR).map_or(0.0, number::from_text);
    (n.is_finite() && n.fract() == 0.0 && n > 1.0).then_some(n)
}

/// A model page that redirects to the warehouse or a category is a model with no units left.
fn is_hoang_ha_model_gone(status: u16, location: Option<&str>) -> bool {
    let Some(location) = location.filter(|l| !l.is_empty()) else {
        return false;
    };
    if ![301, 302, 303, 307, 308].contains(&status) {
        return false;
    }
    let Ok(base) = Url::parse(HH_ORIGIN) else {
        return false;
    };
    let Ok(to) = base.join(location) else {
        return false;
    };
    to.origin() == base.origin() && WAREHOUSE_PATH.test(to.path())
}

struct HoangHaUnit {
    sku: String,
    name: String,
    price: f64,
    url: String,
    badges: Vec<String>,
    spec: String,
    warranty: String,
    store: String,
    thumb: Option<String>,
}

fn hh_bare(u: &str) -> String {
    match SIZE_SUFFIX.first(u) {
        Some(m) => format!("{}{}", &u[..m.start()], &u[m.end()..]),
        None => u.to_owned(),
    }
}

/// No device identifier is published: unit titles carry the 15-digit IMEI.
fn strip_imei(s: &str) -> String {
    let s = IMEI.replace_all(s, " ");
    let s = LOOSE_SEPARATOR.replace_all(&s, " ");
    text::trim(&SPACES.replace_all(&s, " ")).to_owned()
}

/// Model page → its unit cards as (id, unit). The unit is None for a card that would not parse.
fn parse_hoang_ha_units(html: &str) -> Result<Vec<(String, Option<HoangHaUnit>)>, CrawlError> {
    let mut out = Vec::new();
    for (tag, inner) in elements(html, &ARTICLE) {
        let Some(sku) = attr(tag, &DEVICE_ID_ATTR).filter(|s| DIGITS.test(s)) else {
            continue;
        };
        let link = Regex::new(&format!(
            r#"href="(/kho-san-pham-cu/[A-Za-z0-9-]+-p{sku})""#
        ))
        .ok();
        let href = link
            .and_then(|re| re.find(inner))
            .map(|m| group(inner, &m, 1));
        let name = match elements(inner, &H3).first() {
            Some(&(_, h3)) => {
                let a = elements(h3, &ANCHOR).first().map_or(h3, |&(_, a)| a);
                strip_imei(&plain(a)?)
            }
            None => strip_imei(""),
        };
        let paragraphs = elements(inner, &PARAGRAPH);
        let main = paragraphs.iter().find(|(t, _)| {
            let c = classes(t);
            c.contains(&"text-danger-900")
                && c.contains(&"font-bold")
                && !c.contains(&"line-through")
        });
        let price = match main {
            Some(&(_, p)) => digits(&plain(p)?),
            None => 0.0,
        };
        let mut badges = Vec::new();
        for (t, i) in elements(inner, &SPAN) {
            let c = classes(t);
            if c.contains(&"rounded") && c.contains(&"text-[11px]") && c.contains(&"font-semibold")
            {
                let badge = plain(i)?;
                if !badge.is_empty() {
                    badges.push(badge);
                }
            }
        }
        let spec_paragraph = paragraphs.iter().find(|(t, _)| {
            let c = classes(t);
            c.contains(&"line-clamp-1") && c.contains(&"text-[11px]")
        });
        let mut warranty = String::new();
        let mut store = String::new();
        for m in TERM.all(inner) {
            let label = plain(group(inner, &m, 1))?;
            let value = plain(group(inner, &m, 2))?;
            if STORE_LABEL.test(&label) {
                store = value;
            } else if WARRANTY_LABEL.test(&label) {
                warranty = value;
            }
        }
        let thumb = THUMB.first(inner).map(|m| group(inner, &m, 1));
        let unit = match href {
            Some(href) if !name.is_empty() && price > 0.0 => Some(HoangHaUnit {
                sku: sku.to_owned(),
                name,
                price,
                url: format!("{HH_ORIGIN}{href}"),
                badges,
                spec: match spec_paragraph {
                    Some(&(_, p)) => strip_imei(&plain(p)?),
                    None => String::new(),
                },
                warranty,
                store,
                thumb: thumb.map(hh_bare),
            }),
            _ => None,
        };
        out.push((sku.to_owned(), unit));
    }
    Ok(out)
}

/// Vietnamese, one fact a line.
fn hoang_ha_desc(u: &HoangHaUnit) -> String {
    let store = if u.store.is_empty() {
        String::new()
    } else {
        format!("Cửa hàng: {}", u.store)
    };
    [
        u.badges.join(" · "),
        u.spec.clone(),
        u.warranty.clone(),
        store,
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join("\n")
}

fn hoang_ha_row(u: HoangHaUnit) -> CrawlRow {
    CrawlRow {
        desc: hoang_ha_desc(&u),
        images: u.thumb.into_iter().collect(),
        sku: u.sku,
        name: u.name,
        price: u.price,
        url: u.url,
        in_stock: true,
    }
}

/// The first of each picture: size variants and `<name>_<digits>.<ext>` re-encodes are one.
fn hh_images(segment: &str) -> Vec<&str> {
    let mut out: IndexMap<String, &str> = IndexMap::new();
    for m in UPLOAD.all(segment) {
        let found = segment.get(m.range()).unwrap_or_default();
        let lower = text::to_lower_case(&hh_bare(found));
        let key = match REENCODE.first(&lower) {
            Some(r) => format!("{}{}", &lower[..r.start()], group(&lower, &r, 1)),
            None => lower,
        };
        out.entry(key).or_insert(found);
    }
    out.into_values().collect()
}

/// Unit page → at most 5 photos of its gallery: those of this unit, and only without any the maker's.
fn parse_hoang_ha_gallery(html: &str) -> Vec<String> {
    let panel = |name: &str| -> String {
        let Some(a) = html.find(&format!("data-used-device-gallery-panel=\"{name}\"")) else {
            return String::new();
        };
        // The byte after `a` is a letter of the mark.
        let rest = &html[a..];
        let end = [
            "data-used-device-gallery-panel=",
            "<article",
            "data-used-device-id=",
        ]
        .iter()
        .filter_map(|mark| rest.get(1..)?.find(mark).map(|i| i + 1))
        .min();
        match end {
            Some(end) => rest[..end].to_owned(),
            None => text::utf16_truncate(rest, 20_000),
        }
    };
    let real = panel("real");
    let source;
    let mut pictures = hh_images(&real);
    if pictures.is_empty() {
        source = panel("source");
        pictures = hh_images(&source);
    }
    pictures.into_iter().map(hh_bare).take(MAX_IMAGES).collect()
}

fn hh_url(path: &str, n: u32) -> String {
    if n > 1 {
        format!("{HH_ORIGIN}{path}?p={n}")
    } else {
        format!("{HH_ORIGIN}{path}")
    }
}

fn add_units(
    rows: &mut IndexMap<String, CrawlRow>,
    unknown: &mut IndexSet<String>,
    skipped: &mut IndexSet<String>,
    html: &str,
) -> Result<(), CrawlError> {
    for (sku, unit) in parse_hoang_ha_units(html)? {
        // A unit listed on several models: the first wins.
        if rows.contains_key(&sku) || skipped.contains(&sku) {
            continue;
        }
        let Some(unit) = unit else {
            unknown.insert(sku);
            continue;
        };
        unknown.shift_remove(&sku);
        if is_new_goods_title(&unit.name) {
            skipped.insert(sku);
            continue;
        }
        rows.insert(sku, hoang_ha_row(unit));
    }
    Ok(())
}

async fn hoang_ha_pages(
    f: &mut Fetcher<'_>,
    read: &mut CrawlRead,
    skipped: &mut IndexSet<String>,
    enumerated: &mut bool,
) -> Result<(), Halt> {
    let categories =
        |h: String| Ok(Some(parse_hoang_ha_category_links(&h)).filter(|c| !c.is_empty()));
    let index = f
        .get(
            &format!("{HH_ORIGIN}/kho-san-pham-cu"),
            categories,
            |_, _| false,
        )
        .await?;
    let categories = match index {
        Got::Page(categories) => categories,
        Got::Gone => Vec::new(),
        Got::Failed(reason) => {
            fatal(&mut read.log, format!("index: {reason}"));
            return Ok(());
        }
    };
    let mut models = IndexSet::new();
    for category in &categories {
        let add = |h: &str| {
            models.extend(parse_hoang_ha_model_links(h));
            Ok(())
        };
        if let Some(why) = walk(f, category, parse_hoang_ha_model_links, add, |_, _| false).await? {
            fatal(&mut read.log, why);
        }
    }
    if models.is_empty() {
        fatal(
            &mut read.log,
            "no model links on any category page".to_owned(),
        );
    }
    let mut gone_models = 0_u32;
    for model in &models {
        let (rows, unknown) = (&mut read.rows, &mut read.unknown);
        let add = |h: &str| add_units(rows, unknown, skipped, h);
        let gone = |status, location: Option<&str>| {
            let gone = is_hoang_ha_model_gone(status, location);
            gone_models += u32::from(gone);
            gone
        };
        if let Some(why) = walk(f, model, parse_hoang_ha_unit_ids, add, gone).await? {
            fatal(&mut read.log, why);
        }
    }
    #[allow(clippy::cast_precision_loss)]
    if f64::from(gone_models) > MAX_GONE_MODEL_SHARE * models.len() as f64 {
        fatal(
            &mut read.log,
            format!(
                "{gone_models}/{} model pages redirect to a category",
                models.len()
            ),
        );
    }
    if !models.is_empty() && read.rows.is_empty() && read.unknown.is_empty() && skipped.is_empty() {
        fatal(&mut read.log, "no units on any model page".to_owned());
    }
    *enumerated = true;

    if f.o.with_photos {
        // Photos are no completeness signal: a unit page that fails keeps the card thumbnail.
        for row in read.rows.values_mut() {
            match f.get(&row.url, |h| Ok(Some(h)), |_, _| false).await {
                Ok(Got::Page(html)) => {
                    let pictures = parse_hoang_ha_gallery(&html);
                    if !pictures.is_empty() {
                        row.images = pictures;
                    }
                }
                Ok(_) => {}
                // The host stopped answering unit pages: the rest keep their thumbnails.
                Err(Halt::Stop(why)) if why != DEADLINE => break,
                Err(halt) => return Err(halt),
            }
        }
    }
    Ok(())
}

/// Hoàng Hà's used warehouse, one row a unit: index → categories → model pages → unit cards.
///
/// # Errors
/// Only for what throws in TypeScript outside a request: an entity beyond Unicode in a unit card.
pub async fn read_hoang_ha_used(o: &CrawlOpts<'_>) -> Result<CrawlRead, CrawlError> {
    let mut f = Fetcher::new(o);
    let mut read = CrawlRead::default();
    let mut skipped = IndexSet::new();
    let mut enumerated = false;
    let mut stopped = false;
    match hoang_ha_pages(&mut f, &mut read, &mut skipped, &mut enumerated).await {
        Ok(()) => {}
        Err(Halt::Throw(e)) => return Err(e),
        Err(Halt::Stop(why)) => {
            stopped = true;
            read.log.fatal |= !enumerated;
            read.log.reason = Some(why);
        }
    }
    read.skipped_new = skipped.len();
    read.new_skus = skipped;
    let seen = read.rows.len() + read.unknown.len();
    #[allow(clippy::cast_precision_loss)]
    let unreadable = if seen == 0 {
        0.0
    } else {
        read.unknown.len() as f64 / seen as f64
    };
    if unreadable > MAX_FAILURE_RATE {
        let why = format!("{}/{seen} unit cards would not parse", read.unknown.len());
        read.log.reason.get_or_insert(why);
    }
    read.complete = !read.log.fatal && !stopped && unreadable <= MAX_FAILURE_RATE;
    read.log.pages = f.pages;
    read.log.failed = f.failed;
    Ok(read)
}

// ── ShopDunk ────────────────────────────────────────────────────────────────────────────────────────
// `/may-cu[?trang=N]` carries the shelf as data with the shop's own totals; `/may-cu/<model id>` the model, its four grades and every
// unit. One row a model and grade, id `<model id>-<grade id>`.

/// The page's data: every string Next.js streams into it, joined. A chunk that is not JSON is left out.
fn flight_text(html: &str) -> String {
    let mut out = String::new();
    for m in FLIGHT.all(html) {
        if let Ok(Value::Array(part)) = js_compat::json::parse(group(html, &m, 1))
            && let Some(Value::String(s)) = part.get(1)
        {
            out.push_str(s);
        }
    }
    out
}

/// The JSON object opening at byte `from`, or None when it is cut off or is not JSON.
fn object_at(s: &str, from: usize) -> Option<Value> {
    let mut depth = 0_i64;
    let mut in_string = false;
    let mut bytes = s.bytes().enumerate().skip(from);
    while let Some((i, c)) = bytes.next() {
        if in_string {
            if c == b'\\' {
                bytes.next();
            } else if c == b'"' {
                in_string = false;
            }
        } else if c == b'"' {
            in_string = true;
        } else if c == b'{' {
            depth += 1;
        } else if c == b'}' {
            depth -= 1;
            if depth == 0 {
                return js_compat::json::parse(s.get(from..=i)?).ok();
            }
        }
    }
    None
}

fn count(x: Option<&Value>) -> Option<f64> {
    x?.as_f64()
        .filter(|n| n.is_finite() && n.fract() == 0.0 && *n >= 0.0)
}

fn id_of(x: Option<&Value>) -> Option<f64> {
    count(x).filter(|n| *n > 0.0)
}

fn str_of(x: Option<&Value>) -> Result<String, CrawlError> {
    match x {
        Some(Value::String(s)) => plain(s),
        _ => Ok(String::new()),
    }
}

/// The first object named `key` in the page's data that `read` accepts.
fn page_data<T>(
    html: &str,
    key: &str,
    mut read: impl FnMut(&Map<String, Value>) -> Result<Option<T>, CrawlError>,
) -> Result<Option<T>, CrawlError> {
    let data = flight_text(html);
    let mark = format!("\"{key}\":{{");
    let mut from = 0;
    while let Some(found) = data.get(from..).and_then(|rest| rest.find(&mark)) {
        let at = from + found;
        if let Some(Value::Object(o)) = object_at(&data, at + mark.len() - 1)
            && let Some(got) = read(&o)?
        {
            return Ok(Some(got));
        }
        from = at + mark.len();
    }
    Ok(None)
}

fn shop_dunk_shelf_url(page: u32) -> String {
    if page > 1 {
        format!("{SD_ORIGIN}/may-cu?trang={page}")
    } else {
        format!("{SD_ORIGIN}/may-cu")
    }
}

/// A model's page, opened on one unit.
fn shop_dunk_model_url(id: &str, unit: Option<f64>) -> String {
    match unit {
        Some(unit) => format!("{SD_ORIGIN}/may-cu/{id}?may={}", number::to_string(unit)),
        None => format!("{SD_ORIGIN}/may-cu/{id}"),
    }
}

struct ShopDunkShelf {
    total_models: f64,
    total_units: f64,
    total_pages: f64,
    /// (id, units)
    models: Vec<(String, f64)>,
}

/// Page `page` of the used shelf, or None when it is not that page or one of its models is not understood.
fn parse_shop_dunk_shelf(html: &str, page: u32) -> Result<Option<ShopDunkShelf>, CrawlError> {
    page_data(html, "list", |o| {
        let index = o.get("PageIndex").and_then(Value::as_f64);
        let (Some(total_models), Some(total_units), Some(total_pages), Some(Value::Array(items))) = (
            count(o.get("TotalModels")),
            count(o.get("TotalUnits")),
            count(o.get("TotalPages")),
            o.get("Items"),
        ) else {
            return Ok(None);
        };
        if index != Some(f64::from(page) - 1.0) {
            return Ok(None);
        }
        let models = items
            .iter()
            .map(|item| {
                let item = item.as_object()?;
                let id = id_of(item.get("ProductId"))?;
                Some((number::to_string(id), count(item.get("UnitCount"))?))
            })
            .collect::<Option<Vec<_>>>();
        Ok(models.map(|models| ShopDunkShelf {
            total_models,
            total_units,
            total_pages,
            models,
        }))
    })
}

/// A unit filed under the wrong storage is not this model's. Only iPhone codes name the storage this way.
fn wrong_storage(code: &str, capacity: &str) -> bool {
    let code = text::to_upper_case(code);
    let (Some(unit), Some(model)) = (IPHONE_CODE.first(&code), CAPACITY.first(capacity)) else {
        return false;
    };
    let size = group(capacity, &model, 1);
    let want = if group(capacity, &model, 2).starts_with(['t', 'T']) {
        format!("{size}T")
    } else {
        size.to_owned()
    };
    group(&code, &unit, 1) != want
}

fn photo(x: Option<&Value>) -> Option<String> {
    x.and_then(Value::as_str)
        .filter(|s| SD_PHOTO.test(s))
        .map(str::to_owned)
}

struct ShopDunkGrade {
    id: String,
    name: String,
    /// None when the page contradicts itself: unknown, never sold out.
    units: Option<usize>,
    price: f64,
    /// The cheapest unit nobody has on hold.
    unit: Option<f64>,
    images: Vec<String>,
    desc: String,
}

struct ShopDunkModel {
    name: String,
    /// Every unit on the page, whatever its grade or storage.
    listed: usize,
    grades: Vec<ShopDunkGrade>,
}

struct Priced {
    price: f64,
    unit: Option<f64>,
    held: bool,
}

/// Model page → its grades, or None when it is not model `id`'s page. The grade's flag and the unit list must agree.
fn parse_shop_dunk_model(html: &str, id: &str) -> Result<Option<ShopDunkModel>, CrawlError> {
    page_data(html, "model", |o| {
        let name = str_of(o.get("Name"))?;
        if value::to_text(o.get("ProductId")) != id || name.is_empty() {
            return Ok(None);
        }
        let (Some(Value::Array(all_grades)), Some(Value::Array(all_units))) =
            (o.get("Grades"), o.get("Units"))
        else {
            return Ok(None);
        };
        if all_grades.is_empty() {
            return Ok(None);
        }
        let Some(units) = all_units
            .iter()
            .map(|u| u.as_object().filter(|u| id_of(u.get("GradeId")).is_some()))
            .collect::<Option<Vec<_>>>()
        else {
            return Ok(None);
        };
        let grade_of = |u: &Map<String, Value>| id_of(u.get("GradeId"));
        let mut grades = Vec::new();
        let mut grade_ids = Vec::new();
        for g in all_grades {
            let Some(g) = g.as_object() else {
                return Ok(None);
            };
            let Some(grade_id) = id_of(g.get("Id")) else {
                return Ok(None);
            };
            let grade_name = str_of(g.get("Name"))?;
            let Some(&Value::Bool(sold_out)) = g.get("SoldOut") else {
                return Ok(None);
            };
            if grade_name.is_empty() {
                return Ok(None);
            }
            let listed: Vec<_> = units
                .iter()
                .filter(|u| grade_of(u) == Some(grade_id))
                .collect();
            let mut own = Vec::new();
            for &&u in &listed {
                if !wrong_storage(&str_of(u.get("Sku"))?, &str_of(o.get("Capacity"))?) {
                    own.push(u);
                }
            }
            let mut priced: Vec<Priced> = own
                .iter()
                .map(|u| Priced {
                    price: value::to_number(u.get("Price")),
                    unit: id_of(u.get("Id")),
                    held: u
                        .get("Hold")
                        .and_then(Value::as_object)
                        .is_some_and(|h| h.get("IsHeld") == Some(&Value::Bool(true))),
                })
                .filter(|u| u.price.is_finite() && u.price.fract() == 0.0 && u.price > 0.0)
                .collect();
            // Stable, as `sort` is.
            priced.sort_by(|a, b| {
                a.held
                    .cmp(&b.held)
                    .then(a.price.total_cmp(&b.price))
                    .then(a.unit.unwrap_or(0.0).total_cmp(&b.unit.unwrap_or(0.0)))
            });
            let agrees = sold_out == listed.is_empty() && priced.len() == own.len();
            // The row outlives any one unit: the model's own picture first.
            let images = match photo(o.get("PictureUrl")) {
                Some(picture) => vec![picture],
                None => own
                    .iter()
                    .filter_map(|u| photo(u.get("ThumbnailUrl")))
                    .collect::<IndexSet<_>>()
                    .into_iter()
                    .take(MAX_IMAGES)
                    .collect(),
            };
            let state = [str_of(g.get("Condition"))?, str_of(g.get("Description"))?]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(". ");
            let desc = [
                ("Tình trạng", state),
                ("Phụ kiện", str_of(g.get("Accessories"))?),
                ("Bảo hành", str_of(g.get("Warranty"))?),
            ]
            .into_iter()
            .filter(|(_, v)| !v.is_empty())
            .map(|(k, v)| format!("{k}: {v}"))
            .collect::<Vec<_>>()
            .join("\n");
            grade_ids.push(grade_id);
            grades.push(ShopDunkGrade {
                id: number::to_string(grade_id),
                name: grade_name,
                units: agrees.then_some(own.len()),
                price: priced.first().map_or(0.0, |p| p.price),
                unit: priced.first().and_then(|p| p.unit),
                images,
                desc,
            });
        }
        // A unit of a grade the page does not describe: the page is not understood.
        if !units
            .iter()
            .all(|u| grade_of(u).is_some_and(|g| grade_ids.contains(&g)))
        {
            return Ok(None);
        }
        Ok(Some(ShopDunkModel {
            name,
            listed: units.len(),
            grades,
        }))
    })
}

/// What a ShopDunk read knows of the shelf and of what we hold.
#[derive(Default)]
struct Shelf {
    /// Model id → units.
    models: IndexMap<String, f64>,
    /// Model id → the rows we hold of it.
    held: IndexMap<String, Vec<String>>,
    done: IndexSet<String>,
    model_failures: usize,
}

impl Shelf {
    /// Every model on the shelf, then every one we hold that left it.
    fn ids(&self) -> IndexSet<String> {
        self.models
            .keys()
            .chain(self.held.keys())
            .cloned()
            .collect()
    }

    fn unknown(&self, read: &mut CrawlRead, id: &str) {
        let placeholder = [format!("{id}-?")];
        let skus = self.held.get(id).map_or(&placeholder[..], Vec::as_slice);
        for sku in skus {
            if !read.rows.contains_key(sku) && !read.new_skus.contains(sku) {
                read.unknown.insert(sku.clone());
            }
        }
    }
}

async fn shop_dunk_pages(
    f: &mut Fetcher<'_>,
    read: &mut CrawlRead,
    shelf: &mut Shelf,
) -> Result<(), Halt> {
    let mut totals: Option<ShopDunkShelf> = None;
    let mut n = 1;
    while f64::from(n)
        <= totals
            .as_ref()
            .map_or(1.0, |t| t.total_pages)
            .min(f64::from(MAX_PAGES))
        && !read.log.fatal
    {
        let got = f
            .get(
                &shop_dunk_shelf_url(n),
                |h| parse_shop_dunk_shelf(&h, n),
                |_, _| false,
            )
            .await?;
        match got {
            Got::Page(page) => {
                for (id, units) in &page.models {
                    shelf.models.insert(id.clone(), *units);
                }
                totals = Some(page);
            }
            Got::Gone => break,
            Got::Failed(reason) => {
                fatal(&mut read.log, format!("shelf page {n}: {reason}"));
                break;
            }
        }
        n += 1;
    }
    let units = shelf.models.values().fold(0.0, |a, b| a + b);
    if let Some(totals) = &totals
        && !read.log.fatal
    {
        #[allow(clippy::cast_precision_loss)]
        let models = shelf.models.len() as f64;
        if totals.total_models == 0.0 || totals.total_units == 0.0 {
            fatal(&mut read.log, "the shelf is empty".to_owned());
        } else if models != totals.total_models || units != totals.total_units {
            let why = format!(
                "the shelf says {} models and {} units, {} and {} were read",
                number::to_string(totals.total_models),
                number::to_string(totals.total_units),
                shelf.models.len(),
                number::to_string(units),
            );
            fatal(&mut read.log, why);
        }
    }
    if read.log.fatal {
        return Ok(());
    }
    read.shelf_proven = Some(true);
    for id in shelf.ids() {
        // A model the shelf has just shown must list a unit; only one off the shelf may answer 404.
        let on_shelf = shelf.models.get(&id).copied();
        let accept = |h: String| {
            let model = parse_shop_dunk_model(&h, &id)?;
            Ok(model.filter(|m| on_shelf.is_none() || m.listed > 0))
        };
        let gone = |status, _: Option<&str>| on_shelf.is_none() && status == 404;
        let got = f.get(&shop_dunk_model_url(&id, None), accept, gone).await?;
        shelf.done.insert(id.clone());
        let page = match got {
            Got::Page(page) => Some(page),
            Got::Gone => None,
            Got::Failed(_) => {
                shelf.model_failures += 1;
                shelf.unknown(read, &id);
                continue;
            }
        };
        if let Some(model) = &page {
            // Fewer units than the shelf has just counted: no grade is called sold out on it.
            #[allow(clippy::cast_precision_loss)]
            let short = on_shelf.is_some_and(|units| (model.listed as f64) < units);
            for g in &model.grades {
                let sku = format!("{id}-{}", g.id);
                let name = format!("{} | {}", model.name, g.name);
                if is_new_goods_title(&name) {
                    read.new_skus.insert(sku);
                    continue;
                }
                match g.units {
                    Some(units) if !(short && units == 0) => {
                        let row = CrawlRow {
                            sku: sku.clone(),
                            name,
                            price: g.price,
                            url: shop_dunk_model_url(&id, g.unit),
                            in_stock: units > 0,
                            images: g.images.clone(),
                            desc: g.desc.clone(),
                        };
                        read.rows.insert(sku, row);
                    }
                    _ => {
                        read.unknown.insert(sku);
                    }
                }
            }
        }
        let left: Vec<&String> = shelf
            .held
            .get(&id)
            .into_iter()
            .flatten()
            .filter(|sku| {
                !read.rows.contains_key(*sku)
                    && !read.unknown.contains(*sku)
                    && !read.new_skus.contains(*sku)
            })
            .collect();
        if page.is_some() && !left.is_empty() {
            shelf.model_failures += 1;
        }
        for sku in left {
            if page.is_some() {
                read.unknown.insert(sku.clone());
            } else {
                let row = CrawlRow {
                    sku: sku.clone(),
                    name: String::new(),
                    price: 0.0,
                    url: shop_dunk_model_url(&id, None),
                    in_stock: false,
                    images: Vec::new(),
                    desc: String::new(),
                };
                read.rows.insert(sku.clone(), row);
            }
        }
    }
    Ok(())
}

/// ShopDunk's used catalogue: the shelf pages, checked against the shop's totals, then every model's own page. A model we hold that
/// left the shelf is asked for itself.
///
/// # Errors
/// None today: what TypeScript throws here is thrown inside a request, where it counts as a failed page.
pub async fn read_shop_dunk_used(o: &CrawlOpts<'_>) -> Result<CrawlRead, CrawlError> {
    let mut f = Fetcher::new(o);
    let mut read = CrawlRead::default();
    let mut shelf = Shelf::default();
    for sku in o.held {
        // Ids of any other shape are the old site's: not asked for.
        if let Some(m) = HELD_SKU.first(sku) {
            let id = group(sku, &m, 1).to_owned();
            shelf.held.entry(id).or_default().push(sku.clone());
        }
    }
    let mut stopped = false;
    match shop_dunk_pages(&mut f, &mut read, &mut shelf).await {
        Ok(()) => {}
        Err(Halt::Throw(e)) => return Err(e),
        Err(Halt::Stop(why)) => {
            stopped = true;
            read.log.fatal |= read.shelf_proven != Some(true);
            read.log.reason = Some(why);
            // Not reached is unknown, never gone.
            for id in shelf.ids() {
                if !shelf.done.contains(&id) {
                    shelf.unknown(&mut read, &id);
                }
            }
        }
    }
    read.skipped_new = read.new_skus.len();
    #[allow(clippy::cast_precision_loss)]
    let rate = if shelf.done.is_empty() {
        0.0
    } else {
        shelf.model_failures as f64 / shelf.done.len() as f64
    };
    if rate > MAX_FAILURE_RATE {
        let why = format!(
            "{}/{} model pages failed or lack a grade we hold",
            shelf.model_failures,
            shelf.done.len()
        );
        read.log.reason.get_or_insert(why);
    }
    read.complete = !read.log.fatal && !stopped && rate <= MAX_FAILURE_RATE;
    read.log.pages = f.pages;
    read.log.failed = f.failed;
    Ok(read)
}

#[cfg(test)]
#[path = "accesstrade_crawl_tests.rs"]
pub(crate) mod tests;
