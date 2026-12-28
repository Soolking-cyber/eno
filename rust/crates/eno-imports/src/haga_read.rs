//! `src/lib/haga-read.ts`; unit `area:cron-haga-sync#2`, note `area-cron-haga-sync-2.md`.
//!
//! Reads hagasmartech.com for the nightly sync: its two catalogue lists and its product pages. Pure parsing plus one list walk
//! over a fetch handed in: no database, no clock, no network of its own.
//!
//! The lists are paged by ASP.NET postbacks: page 1 is a GET, every other page a POST of page 1's own `__VIEWSTATE` with the
//! page's 0-based index. A walk is complete only when it proves it ([`walk_haga_list`]); the sync writes nothing on any other.
//!
//! The patterns of the TypeScript are literals with lazy gaps, so each is read here as a search for the next literal, which
//! finds the same text in linear time: where a later literal is missing, it is missing for every later start too.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashSet;
use std::time::Duration;

use eno_base::feed_text::decode_entities;
use js_compat::number;
use js_compat::order::compare_utf16;
use js_compat::text::{is_space, to_lower_case, trim, trim_end, trim_start};
use js_compat::url::Query;

pub const HAGA_LIST_USED: &str = "/san-pham-cu/";

pub const HAGA_LIST_SERVICE: &str = "/dich-vu-sua-chua/";

/// An honest name, in the importer's style.
pub const HAGA_UA: &str = "Mozilla/5.0 (compatible; eno.vn partner sync; +https://eno.vn)";

const PAGER_TARGET: &str = "ctl00$MainContent$PQTPager1";

/// The few names HTML has that the feed table does not, seen on HAGA's pages.
const EXTRA_NAMED: [(&str, &str); 8] = [
    ("&minus;", "\u{2212}"),
    ("&Prime;", "\u{2033}"),
    ("&prime;", "\u{2032}"),
    ("&asymp;", "\u{2248}"),
    ("&plusmn;", "\u{b1}"),
    ("&le;", "\u{2264}"),
    ("&ge;", "\u{2265}"),
    ("&ne;", "\u{2260}"),
];

#[must_use]
pub fn unescape_html(s: &str) -> String {
    // No replacement holds an `&` or a `;`, so one name after the other is the same as all at once.
    let named = EXTRA_NAMED
        .iter()
        .fold(s.to_owned(), |s, (name, with)| s.replace(name, with));
    decode_entities(&named)
}

/// One product card: its page, its Vietnamese name, its price in đồng (`None` for "Liên hệ", ask), its small image.
#[derive(Clone, Debug, PartialEq)]
pub struct HagaListItem {
    pub path: String,
    pub name: String,
    pub price: Option<f64>,
    pub thumb: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HagaListPage {
    pub items: Vec<HagaListItem>,
    /// Cards on the page: more than `items` means one this parser could not read.
    pub blocks: usize,
    /// The page the pager says this is (from 1), and the last page's index (from 0); `None` when the pager is not there.
    pub current: Option<f64>,
    pub last_index: Option<f64>,
    /// The form state to post, in its order.
    pub form: Option<Vec<(String, String)>>,
}

/// `OPEN([\s\S]*?)CLOSE`, first match.
fn between<'a>(s: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let (_, rest) = s.split_once(open)?;
    Some(rest.split_once(close)?.0)
}

/// `OPEN(X+)CLOSE`, all matches: `within` is the class X, which holds neither the first character of `close` nor all of `open`.
fn runs<'a>(
    s: &'a str,
    open: &'a str,
    within: fn(char) -> bool,
    close: &'a str,
) -> impl Iterator<Item = &'a str> {
    let mut rest = s;
    std::iter::from_fn(move || {
        loop {
            rest = rest.split_once(open)?.1;
            let end = rest.find(|c| !within(c)).unwrap_or(rest.len());
            let (value, after) = rest.split_at(end);
            if let (false, Some(after)) = (value.is_empty(), after.strip_prefix(close)) {
                rest = after;
                return Some(value);
            }
        }
    })
}

/// `([\s\S]*?)A\s*B\s*C` for `[A, B, C]`: what stands before the first such row of tags, and what follows it.
fn before_tags<'a>(s: &'a str, first: &str, then: &[&str]) -> Option<(&'a str, &'a str)> {
    s.match_indices(first).find_map(|(at, _)| {
        let after = then.iter().try_fold(&s[at + first.len()..], |rest, tag| {
            trim_start(rest).strip_prefix(tag)
        })?;
        Some((&s[..at], after))
    })
}

/// Every tag that `length` measures becomes `with`. `length` gets the text from a `<` on; all its tags end with `>`.
fn replace_tags(s: &str, with: &str, mut length: impl FnMut(&str) -> Option<usize>) -> String {
    let (mut rest, tail) = s.split_at(s.rfind('>').map_or(0, |at| at + 1));
    let mut out = String::with_capacity(s.len());
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let step = length(rest).inspect(|_| out.push_str(with));
        if step.is_none() {
            out.push('<');
        }
        rest = &rest[step.unwrap_or(1)..];
    }
    out + rest + tail
}

fn tag_length(tag: &str) -> Option<usize> {
    tag.find('>').map(|at| at + 1)
}

/// `<[^>]+>`
fn any_tag(tag: &str) -> Option<usize> {
    tag_length(tag).filter(|length| *length > 2)
}

/// "11.700.000đ" is 11700000: the card's current price (`<span class='new'>`), or its only price; "Liên hệ" is `None`.
fn card_price(cell: &str) -> Option<f64> {
    let current = between(cell, "<span class='new'>", "</span>").unwrap_or(cell);
    let text = replace_tags(current, " ", any_tag);
    let mut prices = text.match_indices('đ').filter_map(|(at, _)| {
        dotted_before(trim_end(&text[..at])).map(|digits| number::from_text(&digits))
    });
    let price = prices.next()?;
    prices.next().is_none().then_some(price)
}

/// The digits of `[0-9]{1,3}(\.[0-9]{3})+` where it ends `s` and starts as far left as it can.
fn dotted_before(s: &str) -> Option<String> {
    // Digits and dots only: a look for the next dot must not run back through the text before them.
    let number = s
        .rsplit(|c: char| c != '.' && !c.is_ascii_digit())
        .next()
        .unwrap_or_default();
    let mut groups: Vec<&str> = Vec::new();
    for digits in number.rsplit('.') {
        if digits.is_empty() || (groups.is_empty() && digits.len() != 3) {
            break;
        }
        groups.push(&digits[digits.len().saturating_sub(3)..]);
        if digits.len() != 3 {
            break;
        }
    }
    groups.reverse();
    (groups.len() > 1).then(|| groups.concat())
}

/// `.split(blank).filter(Boolean).join(' ')`
fn squeeze(s: &str, blank: fn(char) -> bool) -> String {
    let words: Vec<&str> = s.split(blank).filter(|word| !word.is_empty()).collect();
    words.join(" ")
}

/// The next card and the text after it. One whose link does not read is passed over; one without a heading or a price runs into
/// the card after it, as in the TypeScript, and `blocks` then tells.
fn next_card(mut html: &str) -> Option<(HagaListItem, &str)> {
    loop {
        html = html.split_once("<div class=\"b03_item\">")?.1;
        let link = trim_start(html).strip_prefix("<a href='");
        let Some((path, card)) = link.and_then(|link| link.split_once('\'')) else {
            continue;
        };
        let (false, Some(card)) = (path.is_empty(), card.strip_prefix('>')) else {
            continue;
        };
        let (picture, card) = card.split_once("<h3 class=\"b03_itm_ttl\">")?;
        let (name, card) = card.split_once("</h3>")?;
        let (_, card) = card.split_once("<span class=\"price\">")?;
        let (price, after) = before_tags(card, "</span>", &["</p>"])?;
        let item = HagaListItem {
            path: path.to_owned(),
            name: squeeze(&unescape_html(name), is_space),
            price: card_price(price),
            thumb: thumb(picture),
        };
        return Some((item, after));
    }
}

/// The lazy-loaded image: `data-src='…'` or `src='…'`, once the inline placeholders (`src="data:…"`) are out.
fn thumb(picture: &str) -> Option<String> {
    let mut without = String::with_capacity(picture.len());
    let mut rest = picture;
    while let Some((before, data)) = rest.split_once("src=\"data:") {
        let Some((_, after)) = data.split_once('"') else {
            break;
        };
        without.push_str(before);
        rest = after;
    }
    without.push_str(rest);
    runs(&without, "src='", |c| c != '\'', "'")
        .next()
        .map(str::to_owned)
}

fn field(html: &str, id: &str) -> Option<String> {
    between(html, &format!("id=\"{id}\" value=\""), "\"").map(unescape_html)
}

#[must_use]
pub fn parse_haga_list(html: &str) -> HagaListPage {
    let mut rest = html;
    let items = std::iter::from_fn(|| {
        let (item, after) = next_card(rest)?;
        rest = after;
        Some(item)
    })
    .collect();
    let digit = |c: char| c.is_ascii_digit();
    let pager = between(
        html,
        "<ul id=\"ctl00_MainContent_div_page\" class=\"pager\">",
        "</ul>",
    )
    .map(|pager| pager.replace("&#39;", "'"))
    .unwrap_or_default();
    let current = runs(&pager, "<strong>", digit, "</strong>")
        .next()
        .map(number::from_text)
        .filter(|page| page.is_finite() && *page >= 1.0);
    // The ›› link names the last page; on the last page itself only earlier pages are linked.
    let last_index = current.map(|page| {
        let link = format!("__doPostBack('{PAGER_TARGET}','");
        runs(&pager, &link, digit, "')")
            .map(number::from_text)
            .fold(page - 1.0, f64::max)
    });
    let form = field(html, "__VIEWSTATE").map(|state| {
        let mut form = vec![
            ("__EVENTTARGET".to_owned(), PAGER_TARGET.to_owned()),
            ("__EVENTARGUMENT".to_owned(), String::new()),
            ("__VIEWSTATE".to_owned(), state),
        ];
        for id in ["__VIEWSTATEGENERATOR", "__EVENTVALIDATION"] {
            form.extend(field(html, id).map(|value| (id.to_owned(), value)));
        }
        form
    });
    HagaListPage {
        items,
        blocks: html.matches("class=\"b03_item\"").count(),
        current,
        last_index,
        form,
    }
}

/// The POST body that asks for page `index` (from 0) from page 1's own form state.
#[must_use]
pub fn haga_page_body(form: &[(String, String)], index: u64) -> String {
    let mut query = Query::from(form.to_vec());
    query.set("__EVENTTARGET", PAGER_TARGET);
    query.set("__EVENTARGUMENT", &index.to_string());
    query.to_string()
}

#[derive(Clone, Debug)]
pub struct HagaResponse {
    pub status: u16,
    pub text: String,
    pub url: String,
}

pub trait HagaFetch: Send + Sync {
    /// `post_body`: None = GET. Err = the message JS would have had in Error.message.
    fn fetch(
        &self,
        url: &str,
        post_body: Option<String>,
    ) -> impl Future<Output = Result<HagaResponse, String>> + Send;
}

/// Complete when `why` is `None`; the pages read before a fault keep their items.
#[derive(Clone, Debug, PartialEq)]
pub struct HagaWalk {
    pub items: Vec<HagaListItem>,
    pub pages: u64,
    pub why: Option<String>,
}

/// Every page of one list, one request at a time `pace` apart. Complete only when it proves it: page 1 names the last index,
/// every page answers 200 and says it is the page asked for, every page but the last holds page 1's count, the last holds
/// 1 to that many, the last index never moves and no product appears twice.
pub async fn walk_haga_list<F: HagaFetch>(
    site: &str,
    path: &str,
    get: &F,
    pace: Duration,
) -> HagaWalk {
    let mut items = Vec::new();
    let walked = walk(&format!("{site}{path}"), get, pace, &mut items).await;
    let (pages, why) = match walked {
        Ok(pages) => (pages, None),
        Err((why, pages)) => (pages, Some(format!("{path}: {why}"))),
    };
    HagaWalk { items, pages, why }
}

/// The number of pages, or why the walk stopped and how many pages it had read.
async fn walk<F: HagaFetch>(
    url: &str,
    get: &F,
    pace: Duration,
    items: &mut Vec<HagaListItem>,
) -> Result<u64, (String, u64)> {
    let page = async |number: u64, body: Option<String>| match get.fetch(url, body).await {
        Ok(answer) if answer.status == 200 => Ok(parse_haga_list(&answer.text)),
        Ok(answer) => Err(format!("page {number} answered {}", answer.status)),
        Err(message) => Err(format!("page {number}: {message}")),
    };
    let first = page(1, None).await.map_err(|why| (why, 0))?;
    let (Some(1.0), Some(last), Some(form)) = (first.current, first.last_index, first.form) else {
        return Err(("page 1 has no pager or form".to_owned(), 1));
    };
    let size = first.items.len();
    if size == 0 || size != first.blocks {
        let why = format!("page 1 read {size} of {} products", first.blocks);
        return Err((why, 1));
    }
    items.extend(first.items);
    // An absurd last index saturates here; the walk then ends at the first page that is not there.
    let last_page = last as u64;
    for index in 1..=last_page {
        tokio::time::sleep(pace).await;
        let number = index + 1;
        let fail = |why: String| (why, index);
        let p = page(number, Some(haga_page_body(&form, index)))
            .await
            .map_err(fail)?;
        if p.current != Some(number as f64) {
            let got = p
                .current
                .map_or_else(|| "no pager".to_owned(), number::to_string);
            return Err(fail(format!("asked for page {number}, got {got}")));
        }
        if p.last_index != Some(last) {
            return Err(fail(format!(
                "the list changed size during the walk (last page {} → {})",
                number::to_string(last + 1.0),
                number::to_string(p.last_index.unwrap_or(-1.0) + 1.0)
            )));
        }
        let count = p.items.len();
        if count != p.blocks {
            let why = format!("page {number} read {count} of {} products", p.blocks);
            return Err(fail(why));
        }
        let holds = if index == last_page {
            (1..=size).contains(&count)
        } else {
            count == size
        };
        if !holds {
            let why = format!("page {number} holds {count} products (page 1: {size})");
            return Err(fail(why));
        }
        items.extend(p.items);
    }
    let pages = last_page.saturating_add(1);
    // A product on two pages means the order moved under the walk: another one may then have been on none.
    let mut seen = HashSet::new();
    match items.iter().find(|item| !seen.insert(&item.path)) {
        Some(twice) => Err((format!("{} appears twice", twice.path), pages)),
        None => Ok(pages),
    }
}

/// The closing tags that end a line.
const LINE_ENDS: [&str; 12] = [
    "</p>", "</h1>", "</h2>", "</h3>", "</h4>", "</h5>", "</h6>", "</li>", "</ul>", "</ol>",
    "</div>", "</tr>",
];

/// Block HTML as lines: headings as "# …", list items as "- …".
#[must_use]
pub fn haga_text_of(fragment: &str) -> String {
    let mut pairs = vec![("<script", "</script>"), ("<style", "</style>")];
    let mut f = replace_tags(fragment, "", |tag| {
        let at = pairs.iter().position(|(open, _)| tag.starts_with(open))?;
        let (open, close) = pairs[at];
        let inside = open.len() + tag_length(&tag[open.len()..])?;
        let end = tag[inside..].find(close);
        if end.is_none() {
            // None further on either: the next one need not look.
            pairs.remove(at);
        }
        Some(inside + end? + close.len())
    });
    f = replace_tags(&f, "\n", |tag| {
        let rest = trim_start(tag.strip_prefix("<br")?);
        let rest = rest.strip_prefix('/').unwrap_or(rest).strip_prefix('>')?;
        Some(tag.len() - rest.len())
    });
    f = replace_tags(&f, "\n# ", |tag| {
        tag.strip_prefix("<h")?
            .starts_with(|c| matches!(c, '1'..='6'))
            .then(|| tag_length(tag))?
    });
    f = replace_tags(&f, "\n- ", |tag| {
        tag.starts_with("<li").then(|| tag_length(tag))?
    });
    f = replace_tags(&f, "\n", |tag| {
        let end = LINE_ENDS.iter().find(|end| tag.starts_with(**end))?;
        Some(end.len())
    });
    f = replace_tags(&f, "\n", |tag| {
        tag.starts_with("<hr").then(|| tag_length(tag))?
    });
    f = replace_tags(&f, "", any_tag);
    f = unescape_html(&f).replace('\u{a0}', " ");
    let mut lines: Vec<String> = Vec::new();
    for raw in f.split('\n') {
        let squeezed = squeeze(raw, |c| matches!(c, ' ' | '\t'));
        let line = trim(&squeezed);
        if matches!(line, "" | "-" | "#") {
            continue;
        }
        let item = line
            .strip_prefix("# ")
            .filter(|item| item.starts_with("- "));
        lines.push(item.unwrap_or(line).to_owned());
    }
    lines.join("\n")
}

/// What a product page says it is, by HAGA's own first breadcrumb.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HagaPageKind {
    Used,
    Service,
    Discontinued,
    Other,
}

impl HagaPageKind {
    /// The TypeScript's own word, which the sync's answers print ("filed as used").
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Used => "used",
            Self::Service => "service",
            Self::Discontinued => "discontinued",
            Self::Other => "other",
        }
    }

    fn of(first_crumb: &str) -> Self {
        let head = to_lower_case(first_crumb);
        match head.as_str() {
            _ if head.contains("ngừng kinh doanh") || head.contains("discontinued") => {
                Self::Discontinued
            }
            "sản phẩm cũ" | "pre-owned products" => Self::Used,
            "dịch vụ sửa chữa" | "repair service" => Self::Service,
            _ => Self::Other,
        }
    }
}

/// One product page in one language. A page read by [`parse_haga_page`] always has a title.
#[derive(Clone, Debug, PartialEq)]
pub struct HagaPage {
    pub title: Option<String>,
    pub sku: Option<String>,
    pub price: Option<f64>,
    pub stock: Option<f64>,
    pub intro: Option<String>,
    pub image: Option<String>,
    pub gallery: Vec<String>,
    pub crumbs: Vec<String>,
    pub description: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HagaPageRead {
    pub page: HagaPage,
    pub kind: HagaPageKind,
    pub en_url: Option<String>,
}

fn clean(s: &str) -> String {
    trim(&unescape_html(s)).to_owned()
}

/// The digits of a text as one number; `None` when it has none.
fn digits(s: &str) -> Option<f64> {
    let digits: String = s.chars().filter(char::is_ascii_digit).collect();
    (!digits.is_empty()).then(|| number::from_text(&digits))
}

const ZOOM: &str = "data-zoom-image=\"";

fn not_quote(c: char) -> bool {
    c != '"'
}

/// `id="ctl00_MainContent_imgBig"[^>]*data-zoom-image="([^"]+)"`: of two such attributes in the tag the last one counts.
fn main_image(mut html: &str) -> Option<&str> {
    loop {
        html = html.split_once("id=\"ctl00_MainContent_imgBig\"")?.1;
        let (tag, after) = html.split_at(html.find('>').unwrap_or(html.len()));
        let value = tag.rmatch_indices(ZOOM).find_map(|(at, _)| {
            let (value, _) = html[at + ZOOM.len()..].split_once('"')?;
            (!value.is_empty()).then_some(value)
        });
        if value.is_some() {
            return value;
        }
        html = after;
    }
}

/// `<li><a href='[^']+'>([^<]+)</a></li>`, all of them.
fn crumbs(mut list: &str) -> Vec<String> {
    let mut crumbs = Vec::new();
    while let Some((_, link)) = list.split_once("<li><a href='") {
        list = link;
        let Some((href, after)) = link.split_once('\'') else {
            break;
        };
        let text = after.strip_prefix('>').unwrap_or_default();
        let (text, end) = text.split_at(text.find('<').unwrap_or(text.len()));
        if let (false, false, Some(after)) = (
            href.is_empty(),
            text.is_empty(),
            end.strip_prefix("</a></li>"),
        ) {
            crumbs.push(clean(text));
            list = after;
        }
    }
    crumbs
}

/// The block that stands right before the tabs.
fn description(html: &str) -> Option<&str> {
    let open = "<div class=\"xvnet-content";
    let body = html.match_indices(open).find_map(|(at, _)| {
        let (_, after) = html[at + open.len()..].split_once('"')?;
        after.strip_prefix('>')
    })?;
    let then = ["</div>", "<div class=\" pro-tab-main"];
    before_tags(body, "</div>", &then).map(|(body, _)| body)
}

/// One product page (either language), or `None` when the page is not a product page at all.
#[must_use]
pub fn parse_haga_page(html: &str) -> Option<HagaPageRead> {
    let one = |open: &str, close: &str| between(html, open, close).map(clean);
    let title = one("id=\"ctl00_MainContent_lblTitle\">", "</span>").filter(|t| !t.is_empty())?;
    // The intro is unescaped and trimmed before `haga_text_of`, and an empty one is no intro.
    let intro = one("<div class=\"pro-txt\">", "</div>").filter(|intro| !intro.is_empty());
    let crumbs = crumbs(between(html, "<ul class=\"topic-path\">", "</ul>").unwrap_or_default());
    let mut gallery: Vec<String> = runs(html, ZOOM, not_quote, "\"")
        .map(str::to_owned)
        .collect();
    gallery.sort_by(|a, b| compare_utf16(a, b));
    gallery.dedup();
    let price = one("id=\"ctl00_MainContent_hdn_price\" value=\"", "\"");
    let stock = one("id=\"ctl00_MainContent_Lbl_StockQty\">", "</span>");
    let english = "<link rel=\"alternate\" hreflang=\"en\" href=\"";
    Some(HagaPageRead {
        kind: HagaPageKind::of(crumbs.first().map_or("", String::as_str)),
        en_url: runs(html, english, not_quote, "\"")
            .next()
            .map(str::to_owned),
        page: HagaPage {
            title: Some(title),
            sku: one("id=\"ctl00_MainContent_Lbl_Model\">", "</span>"),
            price: price.as_deref().and_then(digits),
            stock: stock.as_deref().and_then(digits),
            intro: intro.as_deref().map(haga_text_of),
            image: main_image(html).map(clean),
            gallery,
            crumbs,
            description: description(html).map(haga_text_of),
        },
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use std::sync::Mutex;
    use std::time::Instant;

    use serde_json::{Value, json};

    use super::*;

    const CASES: &str = include_str!("../tests/fixtures/haga_read/cases.jsonl");
    const WALKS: &str = include_str!("../tests/fixtures/haga_read/walks.jsonl");

    /// `JSON.stringify` of a number that may be `Infinity`.
    fn num(n: Option<f64>) -> Value {
        match n {
            Some(n) if n.is_finite() && n.fract() == 0.0 && n < 9e15 => json!(n as u64),
            Some(n) => json!(n),
            None => Value::Null,
        }
    }

    fn items(items: &[HagaListItem]) -> Value {
        let item = |i: &HagaListItem| json!({"path": i.path, "name": i.name, "price": num(i.price), "thumb": i.thumb});
        items.iter().map(item).collect()
    }

    fn list(html: &str) -> Value {
        let p = parse_haga_list(html);
        json!({"items": items(&p.items), "blocks": p.blocks, "current": num(p.current), "lastIndex": num(p.last_index), "form": p.form})
    }

    fn page(html: &str) -> Value {
        let Some(HagaPageRead {
            page: p,
            kind,
            en_url,
        }) = parse_haga_page(html)
        else {
            return Value::Null;
        };
        json!({
            "title": p.title, "sku": p.sku, "price": num(p.price), "stock": num(p.stock), "intro": p.intro, "image": p.image,
            "gallery": p.gallery, "crumbs": p.crumbs, "description": p.description, "kind": kind.as_str(), "enUrl": en_url,
        })
    }

    fn answer(case: &Value) -> Value {
        let text = case["in"].as_str().unwrap();
        match case["f"].as_str().unwrap() {
            "decode" => json!(decode_entities(text)),
            "unescape" => json!(unescape_html(text)),
            "text" => json!(haga_text_of(text)),
            "list" => list(text),
            "page" => page(text),
            "body" => {
                let form: Vec<(String, String)> = serde_json::from_str(text).unwrap();
                json!(haga_page_body(&form, case["index"].as_u64().unwrap()))
            }
            f => panic!("{f}"),
        }
    }

    fn equal(cases: &str) -> usize {
        let mut count = 0;
        for line in cases.lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            assert_eq!(answer(&case), case["out"], "{line}");
            count += 1;
        }
        count
    }

    #[test]
    fn reads_as_the_typescript() {
        assert!(equal(CASES) > 100);
    }

    /// The whole recording: `HAGA_FULL=<cases.jsonl> cargo test -- --ignored`.
    #[test]
    #[ignore = "needs the full recording"]
    fn reads_as_the_typescript_in_full() {
        let path = std::env::var("HAGA_FULL").unwrap();
        println!("{} cases", equal(&std::fs::read_to_string(path).unwrap()));
    }

    #[test]
    fn reads_saved_pages_as_the_typescript() {
        let pages = [
            (
                include_str!("../tests/fixtures/haga_read/list-used-p1.html"),
                include_str!("../tests/fixtures/haga_read/list-used-p1.json"),
            ),
            (
                include_str!("../tests/fixtures/haga_read/list-used-p12.html"),
                include_str!("../tests/fixtures/haga_read/list-used-p12.json"),
            ),
            (
                include_str!("../tests/fixtures/haga_read/page-discontinued-vi.html"),
                include_str!("../tests/fixtures/haga_read/page-discontinued-vi.json"),
            ),
            (
                include_str!("../tests/fixtures/haga_read/page-service-en.html"),
                include_str!("../tests/fixtures/haga_read/page-service-en.json"),
            ),
            (
                include_str!("../tests/fixtures/haga_read/page-service-vi.html"),
                include_str!("../tests/fixtures/haga_read/page-service-vi.json"),
            ),
            (
                include_str!("../tests/fixtures/haga_read/page-used-en-2026-11-25.html"),
                include_str!("../tests/fixtures/haga_read/page-used-en-2026-11-25.json"),
            ),
            (
                include_str!("../tests/fixtures/haga_read/page-used-en.html"),
                include_str!("../tests/fixtures/haga_read/page-used-en.json"),
            ),
            (
                include_str!("../tests/fixtures/haga_read/page-used-vi-2026-11-25.html"),
                include_str!("../tests/fixtures/haga_read/page-used-vi-2026-11-25.json"),
            ),
            (
                include_str!("../tests/fixtures/haga_read/page-used-vi.html"),
                include_str!("../tests/fixtures/haga_read/page-used-vi.json"),
            ),
        ];
        for (html, expected) in pages {
            let expected: Value = serde_json::from_str(expected).unwrap();
            assert_eq!(json!({"list": list(html), "page": page(html)}), expected);
        }
    }

    /// Answers from a script and writes down what was asked.
    struct Site<'a> {
        answers: &'a [Value],
        asked: Mutex<Vec<Value>>,
    }

    impl HagaFetch for Site<'_> {
        async fn fetch(
            &self,
            url: &str,
            post_body: Option<String>,
        ) -> Result<HagaResponse, String> {
            let mut asked = self.asked.lock().unwrap();
            let answer = &self.answers[asked.len()];
            asked.push(json!([url, post_body]));
            match answer["throws"].as_str() {
                Some(message) => Err(message.to_owned()),
                None => Ok(HagaResponse {
                    status: u16::try_from(answer["status"].as_u64().unwrap()).unwrap(),
                    text: answer["text"].as_str().unwrap().to_owned(),
                    url: url.to_owned(),
                }),
            }
        }
    }

    fn sendable<T: Send>(future: T) -> T {
        future
    }

    #[tokio::test]
    async fn walks_as_the_typescript() {
        let mut count = 0;
        for line in WALKS.lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let site = Site {
                answers: case["answers"].as_array().unwrap(),
                asked: Mutex::default(),
            };
            let w = sendable(walk_haga_list(
                "https://example.com",
                "/x/",
                &site,
                Duration::ZERO,
            ))
            .await;
            let got = json!({
                "complete": w.why.is_none(), "why": w.why, "pages": w.pages, "items": items(&w.items),
                "asked": *site.asked.lock().unwrap(),
            });
            assert_eq!(got, case["out"], "{}", case["name"]);
            count += 1;
        }
        assert!(count > 20);
    }

    #[tokio::test]
    async fn waits_before_every_page_but_the_first() {
        for line in WALKS.lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            if case["name"] != "complete" {
                continue;
            }
            let site = Site {
                answers: case["answers"].as_array().unwrap(),
                asked: Mutex::default(),
            };
            let from = Instant::now();
            let w = walk_haga_list(
                "https://example.com",
                "/x/",
                &site,
                Duration::from_millis(40),
            )
            .await;
            assert_eq!((w.why, w.pages), (None, 4));
            assert!(from.elapsed() >= Duration::from_millis(120));
            return;
        }
        panic!("no complete walk recorded");
    }

    /// Reads the text as a list, inside every cell of a card, and inside a product page. Each unit has
    /// to be read within `limit`.
    fn reads_hostile_text(size: usize, limit: Duration) {
        for unit in [
            "<",
            "<>",
            "<li",
            "</",
            "<script>",
            "<br ",
            "&",
            "&amp;",
            "&lt;",
            "1.234",
            "234.",
            "1.234đ",
            "đ",
            " đ",
            "0đ",
            ".",
            " ",
            "'",
            "</span>",
            "src='",
            "src=\"data:",
            "data-zoom-image=\"",
            "<div class=\"b03_item\">",
            "<div class=\"b03_item\"><a href='x'>",
            "<li><a href='x'>",
            "id=\"ctl00_MainContent_imgBig\"",
            "<div class=\"xvnet-content\">",
            "</div> ",
            "<strong>1",
        ] {
            let text = unit.repeat(size / unit.len());
            let card = |picture: &str, name: &str, price: &str| {
                format!(
                    "<div class=\"b03_item\"><a href='/a.html'>{picture}<h3 class=\"b03_itm_ttl\">{name}</h3></a><span class=\"price\">{price}đ</span></p>"
                )
            };
            let page = format!(
                "id=\"ctl00_MainContent_lblTitle\">t</span><div class=\"pro-txt\">{text}</div>"
            );
            let lists = [
                ("list", text.clone()),
                ("picture", card(&text, "", "")),
                ("name", card("", &text, "")),
                ("price", card("", "", &text)),
            ];
            for (place, html) in lists {
                let from = Instant::now();
                let read = parse_haga_list(&html);
                let took = from.elapsed();
                assert!(place == "list" || read.items.len() == 1, "{unit:?} {place}");
                assert!(took < limit, "{unit:?} {place}: {took:?}");
            }
            let from = Instant::now();
            assert!(parse_haga_page(&page).is_some());
            let took = from.elapsed();
            assert!(took < limit, "{unit:?} page: {took:?}");
        }
    }

    #[test]
    fn hostile_text_takes_linear_time() {
        reads_hostile_text(512 * 1024, Duration::from_secs(3));
    }

    /// The size cap of the route is 4 MB.
    #[test]
    #[ignore = "slow in a debug build"]
    fn hostile_text_at_the_cap() {
        reads_hostile_text(4 * 1024 * 1024, Duration::from_secs(24));
    }
}
