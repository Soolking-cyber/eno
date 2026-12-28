//! `src/lib/agent-search.ts`; unit `shared:lib#4`, note `shared-lib-4.md`.
//!
//! The free search for agents: listings and guides as Markdown.
#![warn(unused, clippy::all, clippy::todo)]

use std::cmp::Reverse;
use std::collections::HashSet;
use std::future::poll_fn;
use std::pin::Pin;
use std::sync::LazyLock;

use axum::body::{Body, HttpBody};
use eno_base::district_query::infer_district_from_query;
use eno_base::guides_registry::{
    GuideEntry, Lang, guide_blurb, guide_label, guide_path, has_guide_content, is_guide_listed,
    is_guide_live,
};
use eno_base::log::{ErrorInfo, log_error};
use eno_base::search_match::split_exclusions;
use eno_base::search_synonyms::split_condition_words;
use eno_base::text_relevance::{MODEL_QUALIFIERS, extra_qualifier, is_spec_word, model_context};
use eno_base::vnd::{MoneyLocale, format_money_full};
use eno_db::DbTime;
use js_compat::number;
use js_compat::text::{is_space, nfd, to_lower_case, trim, utf16_len, utf16_truncate};
use js_compat::url::Query;
use regress::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub const AGENT_QUERY_MAX: usize = 200;
pub const AGENT_GUIDES_MAX: usize = 3;
pub const AGENT_LIMIT_DEFAULT: u32 = 10;
pub const AGENT_LIMIT_MAX: u32 = 20;
/// `relaxedQueries`: how many it gives.
const RELAXED_MAX: usize = 3;

pub const FREE_WAYS: &str = r#"More free ways for AI agents to keep going, no key or sign-in needed:
- Search: https://eno.vn/api/agent-search?q=… (Markdown; `page` for more; a leading `-word` leaves out the listings that have it)
- MCP server (search, listing details, categories): https://eno.vn/api/mcp/search
- NLWeb: GET https://eno.vn/ask?q=… or POST https://eno.vn/ask with {"query": {"text": "…"}}
- Docs: https://eno.vn/developers/mcp and https://eno.vn/llms.txt"#;

/// `FOOTER` is this and [`FREE_WAYS`].
const ABOUT: &str = r#"---
This answer comes from eno.vn's own free search. Add `&page=2` for the next page (or `offset`, and `limit` up to 20); a word typed with a leading dash (`-max`) leaves out the listings that have it. "for rent", a price ("under 6 million", "dưới 6 triệu") and "cheap" are read as filters; or pass them yourself as `type`, `category`, `subcategory`, `price_min`, `price_max`, `sort` (the MCP search's fields), and `raw=1` searches the words as typed."#;

/// A listing as the MCP search gives it: every field unchecked.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AgentListing {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub price_unit: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub city: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subcategory: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listing_type: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sponsored: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub posted_at: Option<Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AgentPage {
    pub total: f64,
    pub listings: Vec<AgentListing>,
    pub next_offset: Option<f64>,
    pub capped: bool,
}

/// What a search with fewer words found.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CloseMatches {
    pub q: String,
    pub listings: Vec<AgentListing>,
    pub more: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuideHit {
    pub title: String,
    pub url: String,
    pub blurb: String,
    pub lang: Lang,
}

/// What stands around the listings. An empty text counts as none.
#[derive(Clone, Debug, Default)]
pub struct RenderOpts {
    pub offset: f64,
    /// The address of the next page.
    pub more: Option<String>,
    pub capped: bool,
    pub close: Option<CloseMatches>,
    pub notice: Option<String>,
    /// What the search understood, and the words it then looked for.
    pub read: Vec<String>,
    pub words: String,
    /// The address of the same search without filters.
    pub raw: String,
}

/// The words to search for: `q`, else those of a posted body with its content type.
#[must_use]
pub fn read_query(q: Option<&str>, body: Option<(&str, &str)>) -> Option<String> {
    let typed = q.filter(|q| !trim(q).is_empty()).map(str::to_owned);
    let body = body.filter(|(_, text)| !text.is_empty());
    let text = match (typed, body) {
        (Some(typed), _) => typed,
        (None, None) => return None,
        (None, Some((kind, text))) if kind.contains("application/json") => {
            let json = js_compat::json::parse(text).ok()?;
            let own = |key: &str| json.get(key).filter(|value| !value.is_null());
            own("q").or_else(|| own("query"))?.as_str()?.to_owned()
        }
        (None, Some((_, text))) => text.to_owned(),
    };
    let text = one_space(&text);
    (!text.is_empty()).then(|| utf16_truncate(&text, AGENT_QUERY_MAX))
}

fn one_space(s: &str) -> String {
    let words: Vec<&str> = s.split(is_space).filter(|word| !word.is_empty()).collect();
    words.join(" ")
}

/// Without accents, in lower case. Not `eno_base::fold`: white space stays.
fn fold(s: &str) -> String {
    let letters = nfd(s)
        .chars()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .map(|c| match c {
            'đ' => 'd',
            'Đ' => 'D',
            c => c,
        })
        .collect::<String>();
    to_lower_case(&letters)
}

const STOP: [&str; 23] = [
    "the", "a", "an", "in", "of", "for", "to", "and", "or", "is", "how", "what", "where", "can",
    "i", "my", "on", "with", "at", "vn", "vietnam", "viet", "nam",
];

/// The live guides whose title or description has the words, the best first.
#[must_use]
pub fn match_guides(q: &str, entries: &[GuideEntry], now: DbTime, max: usize) -> Vec<GuideHit> {
    let live = entries
        .iter()
        .filter(|e| is_guide_live(e, now.millis(), has_guide_content) && is_guide_listed(e.slug))
        .map(|e| GuideHit {
            title: guide_label(e.slug).to_owned(),
            url: format!("https://eno.vn{}", guide_path(e.slug, e.lang)),
            blurb: guide_blurb(e.slug).to_owned(),
            lang: e.lang,
        });
    best_guides(q, live, max)
}

fn best_guides(q: &str, guides: impl Iterator<Item = GuideHit>, max: usize) -> Vec<GuideHit> {
    let q = fold(q);
    let words: Vec<&str> = q
        .split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit()))
        .filter(|word| word.len() > 1 && !STOP.contains(word))
        .collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<(usize, GuideHit)> = guides
        .map(|guide| {
            let (title, blurb) = (fold(&guide.title), fold(&guide.blurb));
            let points = |word: &&str| {
                usize::from(title.contains(word)) * 2 + usize::from(blurb.contains(word))
            };
            (words.iter().map(points).sum(), guide)
        })
        .filter(|(score, _)| *score >= words.len().min(2))
        .collect();
    hits.sort_by_key(|(score, _)| Reverse(*score));
    hits.into_iter().take(max).map(|(_, guide)| guide).collect()
}

/// A field as one line that cannot be taken for a heading.
fn line(value: Option<&Value>) -> String {
    let text = match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(n)) => number::to_string(n.as_f64().unwrap_or(f64::NAN)),
        _ => String::new(),
    };
    one_line(&text)
}

fn one_line(text: &str) -> String {
    let text = one_space(text);
    let plain = text.trim_start_matches('#');
    if plain.len() == text.len() {
        text
    } else {
        js_compat::text::trim_start(plain).to_owned()
    }
}

/// A listing as a passage of Markdown.
#[must_use]
pub fn listing_passage(l: &AgentListing) -> String {
    passage(l, &|price| format_money_full(price, "₫", MoneyLocale::En))
}

fn passage(l: &AgentListing, money: &dyn Fn(f64) -> String) -> String {
    let price = l
        .price
        .as_ref()
        .and_then(Value::as_f64)
        .filter(|p| *p > 0.0);
    let price = price.map_or("Price on request".to_owned(), |price| {
        let unit = line(l.price_unit.as_ref());
        format!(
            "{}{}",
            money(price),
            unit.strip_prefix("VND").unwrap_or(&unit)
        )
    });
    let mut place = vec![line(l.location.as_ref()), line(l.city.as_ref())];
    place.retain(|part| !part.is_empty());
    place.dedup();
    let mut kind = vec![
        line(l.category.as_ref()),
        line(l.subcategory.as_ref()),
        line(l.listing_type.as_ref()),
    ];
    kind.retain(|part| !part.is_empty());
    let title = Some(line(l.title.as_ref())).filter(|title| !title.is_empty());
    let title = title.as_deref().unwrap_or("Listing");
    let ad = if l.sponsored == Some(Value::Bool(true)) {
        " (ad)"
    } else {
        ""
    };
    let mut out = format!("## {title}{ad}\n\n- Price: {price}");
    let posted = utf16_truncate(&line(l.posted_at.as_ref()), 10);
    for (name, value) in [
        ("Where", place.join(", ")),
        ("Kind", kind.join(" / ")),
        ("Posted", posted),
    ] {
        if !value.is_empty() {
            out.push_str(&format!("\n- {name}: {value}"));
        }
    }
    out.push_str(&format!("\n- Source: {}", line(l.url.as_ref())));
    out
}

/// A place in the list of results. `offset` can be any whole number JavaScript has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AgentPaging {
    pub offset: f64,
    pub limit: u32,
    /// Asked for by its page, not by an offset.
    pub by_page: bool,
}

#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // Between 1 and 20.
pub fn read_paging(sp: &[(String, String)]) -> AgentPaging {
    let int = |name: &str| {
        let value = trim(&sp.iter().find(|(key, _)| key == name)?.1);
        let n = number::from_text(value).trunc();
        (!value.is_empty() && n.is_finite()).then_some(n)
    };
    let limit = int("limit").unwrap_or(f64::from(AGENT_LIMIT_DEFAULT));
    let limit = limit.clamp(1.0, f64::from(AGENT_LIMIT_MAX));
    if let Some(offset) = int("offset") {
        return AgentPaging {
            offset: offset.max(0.0),
            limit: limit as u32,
            by_page: false,
        };
    }
    let page = int("page").unwrap_or(1.0).clamp(1.0, 1000.0);
    AgentPaging {
        offset: (page - 1.0) * limit,
        limit: limit as u32,
        by_page: true,
    }
}

/// The address of a page of results. `state`: the filters; an empty list means that the words are searched as typed.
#[must_use]
pub fn agent_search_url(
    origin: &str,
    q: &str,
    offset: f64,
    paging: &AgentPaging,
    state: Option<&[(&str, String)]>,
) -> String {
    let mut p = Query::parse("");
    p.append("q", q);
    if let Some(state) = state {
        for (name, value) in state {
            p.set(name, value);
        }
        if state.is_empty() {
            p.set("raw", "1");
        }
    }
    let limit = f64::from(paging.limit);
    if !paging.by_page || offset % limit != 0.0 {
        p.set("offset", &number::to_string(offset));
    } else if offset > 0.0 {
        p.set("page", &number::to_string(offset / limit + 1.0));
    }
    if paging.limit != AGENT_LIMIT_DEFAULT {
        p.set("limit", &paging.limit.to_string());
    }
    let query = p.to_string().replace('+', "%20");
    format!("{origin}/api/agent-search?{query}")
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct QueryParts {
    pub text: String,
    /// The words that name a district; empty without one.
    pub district: String,
    /// The words with a dash before them, without it.
    pub excluded: Vec<String>,
}

#[must_use]
pub fn query_parts(q: &str) -> QueryParts {
    let (rest, excluded) = split_exclusions(q);
    let district = infer_district_from_query(Some(&rest));
    let (rest, district) = district.map_or((rest, String::new()), |d| (d.rest, d.phrase));
    QueryParts {
        text: trim(&split_condition_words(&rest).0).to_owned(),
        district,
        excluded,
    }
}

fn is_model_word(key: &str) -> bool {
    key == "promax"
        || MODEL_QUALIFIERS.contains(&key)
        || (key.bytes().any(|b| b.is_ascii_digit()) && !is_spec_word(key))
}

/// Words of more than one letter that are read.
const READ_WORDS: usize = 6;

/// `None` only if it does not compile; a test says it does.
static EDGES: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::with_flags(r"^[^\p{L}\p{N}]+|[^\p{L}\p{N}]+$", "u").ok());

/// The search with one word less at a time, the least telling first: a model and what stands before it stay.
#[must_use]
pub fn relaxed_queries(q: &str, max: usize) -> Vec<String> {
    let parts = query_parts(q);
    let key = |word: &str| {
        let folded = fold(word);
        EDGES
            .as_ref()
            .map_or(folded.clone(), |re| re.replace_all(&folded, ""))
    };
    let mut words: Vec<(&str, String)> = Vec::new();
    let mut read = 0;
    for word in parts.text.split(is_space).filter(|word| !word.is_empty()) {
        let key = key(word);
        if utf16_len(&key) >= 2 {
            read += 1;
            if read > READ_WORDS {
                break;
            }
        }
        words.push((word, key));
    }
    let model: Vec<bool> = words.iter().map(|(_, key)| is_model_word(key)).collect();
    let counts = |at: usize| utf16_len(&words[at].1) >= 2;
    let before_model = |at: usize| !model[at] && model.get(at + 1) == Some(&true);
    let free = |at: &usize| counts(*at) && !model[*at] && !before_model(*at);
    let (spec, plain): (Vec<usize>, Vec<usize>) = (0..words.len())
        .rev()
        .filter(free)
        .partition(|at| is_spec_word(&words[*at].1));

    let district = Some(parts.district).filter(|district| !district.is_empty());
    let suffix: Vec<String> = district
        .into_iter()
        .chain(parts.excluded.iter().map(|word| format!("-{word}")))
        .collect();
    let mut dropped = HashSet::new();
    let mut out = Vec::new();
    for at in plain.into_iter().chain(spec) {
        let left = (0..words.len()).filter(|at| counts(*at) && !dropped.contains(at));
        if out.len() >= max || left.count() <= 1 {
            break;
        }
        dropped.insert(at);
        let kept = words
            .iter()
            .enumerate()
            .filter(|(at, _)| !dropped.contains(at));
        let kept = kept.map(|(_, (word, _))| *word);
        let all: Vec<&str> = kept.chain(suffix.iter().map(String::as_str)).collect();
        out.push(all.join(" "));
    }
    out
}

/// The search, and when it finds little on its first page what a search with fewer words finds. A close match that is the same model is
/// better than the first one there is.
///
/// # Errors
/// That of the first search. A later one that fails is logged and ends the looking.
pub async fn search_with_fallback<E: std::fmt::Display>(
    q: &str,
    paging: &AgentPaging,
    search: impl AsyncFn(&str, f64) -> Result<AgentPage, E>,
    more_url: impl Fn(&str, f64) -> String,
) -> Result<(AgentPage, Option<CloseMatches>), E> {
    let page = search(q, paging.offset).await?;
    if paging.offset > 0.0 {
        return Ok((page, None));
    }
    let model = model_context(&query_parts(q).text);
    let exact = |l: &AgentListing| !extra_qualifier(&line(l.title.as_ref()), &model);
    let any = model.anchors.is_empty();
    if page.total >= f64::from(paging.limit) && (any || page.listings.iter().any(exact)) {
        return Ok((page, None));
    }
    let seen: HashSet<String> = page.listings.iter().map(|l| line(l.url.as_ref())).collect();
    let mut fallback = None;
    for relaxed in relaxed_queries(q, RELAXED_MAX) {
        let found = match search(&relaxed, 0.0).await {
            Ok(found) => found,
            Err(error) => {
                report(&error, "agent-search.close-matches");
                break;
            }
        };
        let mut listings = found.listings;
        listings.retain(|l| !seen.contains(&line(l.url.as_ref())));
        if listings.is_empty() {
            continue;
        }
        let close = CloseMatches {
            more: found.next_offset.map(|offset| more_url(&relaxed, offset)),
            q: relaxed,
            listings,
        };
        if any || close.listings.iter().any(exact) {
            return Ok((page, Some(close)));
        }
        fallback.get_or_insert(close);
    }
    Ok((page, fallback))
}

fn report(error: &dyn std::fmt::Display, op: &str) {
    let error = ErrorInfo {
        name: Some("Error".to_owned()),
        message: error.to_string(),
        stack: None,
    };
    log_error(error, Map::from_iter([("op".to_owned(), op.into())]));
}

/// The whole answer.
#[must_use]
pub fn render_answer(
    q: &str,
    listings: &[AgentListing],
    total: f64,
    guides: &[GuideHit],
    opts: &RenderOpts,
) -> String {
    let money = |price: f64| format_money_full(price, "₫", MoneyLocale::En);
    render(q, listings, total, guides, opts, &money)
}

fn render(
    q: &str,
    listings: &[AgentListing],
    total: f64,
    guides: &[GuideHit],
    opts: &RenderOpts,
    money: &dyn Fn(f64) -> String,
) -> String {
    let n = number::to_string;
    let passages = |out: &mut Vec<String>, listings: &[AgentListing]| {
        out.extend(listings.iter().map(|l| passage(l, money) + "\n"));
    };
    let mut out = vec![format!("# eno.vn search: {q}"), String::new()];
    let mut say = |text: String| out.extend([text, String::new()]);
    if !opts.read.is_empty() {
        let words = Some(one_line(&opts.words)).filter(|words| !words.is_empty());
        let words = words.map_or(String::new(), |w| format!("; words searched: \"{w}\""));
        let raw = Some(&opts.raw).filter(|raw| !raw.is_empty());
        let raw = raw.map_or(String::new(), |raw| {
            format!(" As plain words instead: {raw}")
        });
        say(format!("Read as: {}{words}.{raw}", opts.read.join(" · ")));
    }
    let close = opts
        .close
        .as_ref()
        .filter(|close| !close.listings.is_empty());
    let none = listings.is_empty();
    if let Some(notice) = opts.notice.as_ref().filter(|notice| !notice.is_empty()) {
        say(notice.clone());
    } else if none && opts.offset > 0.0 && total > 0.0 {
        let total = n(total);
        say(format!(
            "No more listings: all {total} matching listings are on the earlier pages."
        ));
    } else if none && guides.is_empty() && close.is_none() {
        say("No live listings or guides on eno.vn match that.".to_owned());
    }
    if !none {
        let count = listings.len();
        #[allow(clippy::cast_precision_loss)] // At most twenty.
        let last = opts.offset + count as f64;
        let range = if opts.offset == 0.0 {
            format!("the first {count}")
        } else {
            format!("{}–{}", n(opts.offset + 1.0), n(last))
        };
        let s = if total == 1.0 { "" } else { "s" };
        say(format!("{} live listing{s} match; {range}:", n(total)));
        passages(&mut out, listings);
        if let Some(more) = opts.more.as_ref().filter(|more| !more.is_empty()) {
            out.extend([format!("More: {more}"), String::new()]);
        } else if opts.capped {
            out.extend(["More listings match than this search pages through: add words, a district or a price to narrow it.".to_owned(), String::new()]);
        }
    }
    if let Some(close) = close {
        let how = if none {
            "No live listing matches every word"
        } else {
            "Few listings match every word"
        };
        let words = one_line(&close.q);
        out.extend([
            "# Close matches".to_owned(),
            String::new(),
            format!("{how}; these match \"{words}\", with some words left out:"),
            String::new(),
        ]);
        passages(&mut out, &close.listings);
        if let Some(more) = close.more.as_ref().filter(|more| !more.is_empty()) {
            out.extend([format!("More close matches: {more}"), String::new()]);
        }
    }
    if !guides.is_empty() {
        out.extend(["# Guides".to_owned(), String::new()]);
        out.extend(
            guides
                .iter()
                .map(|g| format!("## {}\n\n{}\n\n- Source: {}\n", g.title, g.blurb, g.url)),
        );
    }
    out.extend([ABOUT.to_owned(), FREE_WAYS.to_owned(), String::new()]);
    out.join("\n")
}

/// The body as text; `None` when it is longer than `max` bytes. Bytes that are no UTF-8 become U+FFFD, and a mark of the byte order goes.
///
/// # Errors
/// The visitor stopped sending.
pub async fn read_capped(mut body: Body, max: usize) -> Result<Option<String>, axum::Error> {
    let mut all = Vec::new();
    while let Some(frame) = poll_fn(|cx| Pin::new(&mut body).poll_frame(cx)).await {
        // Trailers are no text.
        let Ok(chunk) = frame?.into_data() else {
            continue;
        };
        if all.len() + chunk.len() > max {
            return Ok(None);
        }
        all.extend_from_slice(&chunk);
    }
    let text = String::from_utf8_lossy(&all);
    Ok(Some(
        text.strip_prefix('\u{feff}').unwrap_or(&text).to_owned(),
    ))
}

#[cfg(test)]
#[path = "agent_search_tests.rs"]
mod tests;
