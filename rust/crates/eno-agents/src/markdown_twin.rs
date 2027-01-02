//! `src/lib/markdown-twin.ts`: a page's `<main>` as markdown. Only this walker writes markdown syntax; every piece of page text is
//! escaped. Positions are bytes where the TypeScript counts UTF-16 units; both are only compared with positions of the same kind.

#![warn(clippy::all, clippy::todo)]

use std::{fmt::Write as _, sync::LazyLock};

use js_compat::{
    intl::{Locale, format_number},
    text::{is_space, trim, trim_end},
    url::encode_component,
    value::to_text,
};
use regress::Regex;
use serde_json::{Map, Value};

struct Patterns {
    comments: Regex,
    drop: Regex,
    token: Regex,
    main_start: Regex,
    entity: Regex,
    class: Regex,
    aria_hidden: Regex,
    md_skip: Regex,
    role_img: Regex,
    aria_label: Regex,
    href: Regex,
    colspan: Regex,
    ordered_tail: Regex,
    web: Regex,
    ld_json: Regex,
}

/// `None` only if a pattern below does not compile, which the tests rule out.
static PATTERNS: LazyLock<Option<Patterns>> = LazyLock::new(|| {
    let re = |pattern: &str, flags: &str| Regex::with_flags(pattern, flags).ok();
    Some(Patterns {
        comments: re(r"<!--[\s\S]*?-->", "")?,
        drop: re(
            r"<(script|style|svg|noscript|template)\b[\s\S]*?<\/\1>",
            "i",
        )?,
        token: re(r"<(\/?)([a-zA-Z][a-zA-Z0-9]*)\b[^>]*>|[^<]+|<", "")?,
        main_start: re(r"<main[\s>]", "i")?,
        entity: re(r"&(#x?[0-9a-f]+|[a-z]+);", "i")?,
        class: re(r#"\bclass="([^"]*)""#, "i")?,
        aria_hidden: re(r#"\saria-hidden="true""#, "i")?,
        md_skip: re(r"\sdata-md-skip\b", "i")?,
        role_img: re(r#"\srole="img""#, "i")?,
        aria_label: re(r#"\saria-label="([^"]*)""#, "i")?,
        href: re(r#"\bhref="([^"]*)""#, "i")?,
        colspan: re(r#"\scolspan="(\d+)""#, "i")?,
        ordered_tail: re(r"(?:^|\n)\s*\d{1,9}$", "")?,
        web: re(r"^https?:\/\/", "i")?,
        ld_json: re(
            r#"<script\b[^>]*type="application\/ld\+json"[^>]*>([\s\S]*?)<\/script>"#,
            "i",
        )?,
    })
});

const SKIP: [&str; 9] = [
    "button", "form", "select", "textarea", "iframe", "video", "audio", "picture", "dialog",
];
const INLINE: [&str; 16] = [
    "span", "strong", "b", "em", "i", "small", "code", "time", "abbr", "sup", "sub", "mark", "u",
    "s", "bdi", "wbr",
];
const BLOCK_END: [&str; 12] = [
    "p",
    "div",
    "section",
    "article",
    "header",
    "ul",
    "ol",
    "blockquote",
    "dl",
    "nav",
    "aside",
    "figcaption",
];
const VOID: [&str; 11] = [
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source",
];

/// `img` is inline too, and `caption` ends a block.
fn is_inline(name: &str) -> bool {
    name == "img" || INLINE.contains(&name)
}
fn is_block_end(name: &str) -> bool {
    name == "caption" || BLOCK_END.contains(&name)
}
fn is_void(name: &str) -> bool {
    name == "track" || name == "wbr" || VOID.contains(&name)
}

/// The first group of the first match.
fn first<'a>(pattern: &Regex, text: &'a str) -> Option<&'a str> {
    pattern
        .find(text)
        .and_then(|found| found.group(1))
        .and_then(|range| text.get(range))
}

fn has(pattern: &Regex, text: &str) -> bool {
    pattern.find(text).is_some()
}

fn entity(name: &str) -> Option<&'static str> {
    Some(match name {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" | "#39" | "#x27" => "'",
        "nbsp" => " ",
        "#x2F" => "/",
        _ => return None,
    })
}

/// `decodeEntities`. A numeric one outside Unicode stays as written; a lone surrogate becomes U+FFFD, as the answer would write it.
fn decode_entities(p: &Patterns, s: &str) -> String {
    p.entity.replace_all_with(s, |found| {
        let whole = s.get(found.range()).unwrap_or_default();
        let name = found.group(1).and_then(|r| s.get(r)).unwrap_or_default();
        if let Some(text) = entity(name) {
            return text.to_owned();
        }
        let (digits, radix) = match name.strip_prefix("#x").or_else(|| name.strip_prefix("#X")) {
            Some(hex) => (hex, 16),
            None => match name.strip_prefix('#') {
                Some(decimal) => (decimal, 10),
                None => return whole.to_owned(),
            },
        };
        // `parseInt`: the digits in front.
        let digits = digits.chars().map_while(|c| c.to_digit(radix));
        let mut code: Option<u32> = None;
        for digit in digits {
            code = Some(
                code.unwrap_or(0)
                    .saturating_mul(radix)
                    .saturating_add(digit),
            );
        }
        match code {
            Some(code @ 1..=0x10_FFFF) => char::from_u32(code).unwrap_or('\u{FFFD}').to_string(),
            _ => whole.to_owned(),
        }
    })
}

/// `/\s+/g` to one `with`.
fn collapse(s: &str, with: char, space: impl Fn(char) -> bool) -> String {
    let mut out = String::with_capacity(s.len());
    let mut run = false;
    for c in s.chars() {
        if space(c) {
            if !run {
                out.push(with);
            }
            run = true;
        } else {
            out.push(c);
            run = false;
        }
    }
    out
}

/// One run of page text, as text and never as markdown, also where it opens a line.
fn literal(p: &Patterns, raw: &str) -> String {
    let text = collapse(&decode_entities(p, raw), ' ', is_space);
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(
            c,
            '\\' | '`' | '*' | '_' | '[' | ']' | '(' | ')' | '<' | '>' | '#' | '|' | '!' | '~'
        ) {
            out.push('\\');
        }
        out.push(c);
    }
    let lead = out.len() - out.trim_start_matches(is_space).len();
    let rest = out.get(lead..).unwrap_or_default();
    if rest.starts_with(['-', '+', '=']) {
        out.insert(lead, '\\');
    } else {
        let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        if digits > 0
            && rest
                .get(digits..)
                .is_some_and(|r| r.starts_with(['.', ')']))
        {
            out.insert(lead + digits, '\\');
        }
    }
    out
}

fn classes<'a>(p: &Patterns, tag: &'a str) -> impl DoubleEndedIterator<Item = &'a str> {
    first(&p.class, tag)
        .unwrap_or_default()
        .split(is_space)
        .filter(|c| !c.is_empty())
}

fn is_display(value: &str) -> bool {
    matches!(
        value,
        "hidden"
            | "block"
            | "flex"
            | "grid"
            | "contents"
            | "table"
            | "table-cell"
            | "table-row"
            | "inline"
            | "inline-block"
            | "inline-flex"
            | "inline-grid"
    )
}

/// What a signed-out reader on a wide screen does not see.
fn unseen(p: &Patterns, tag: &str) -> bool {
    if has(&p.aria_hidden, tag) || has(&p.md_skip, tag) {
        return true;
    }
    if classes(p, tag).any(|c| c == "no-session:hidden") {
        return true;
    }
    let shown = ["sm:", "md:", "lg:", "xl:"]
        .iter()
        .filter_map(|bp| {
            classes(p, tag)
                .rev()
                .filter_map(|c| c.strip_prefix(bp))
                .find(|value| is_display(value))
        })
        .next_back();
    shown == Some("hidden")
}

fn laid_out_as_block(p: &Patterns, tag: &str) -> bool {
    classes(p, tag).any(|c| matches!(c, "block" | "flex" | "grid"))
}

/// A link's target, only for a real address, made safe inside markdown's `(…)`.
fn safe_href(p: &Patterns, href: &str, origin: &str) -> Option<String> {
    let abs = if has(&p.web, href) {
        href.to_owned()
    } else if href.starts_with('/') && !href.starts_with("//") {
        format!("{origin}{href}")
    } else {
        return None;
    };
    let mut out = String::with_capacity(abs.len());
    for c in abs.chars() {
        if is_space(c) {
            out.push_str(&encode_component(c.encode_utf8(&mut [0; 4])));
        } else if matches!(c, '(' | ')' | '<' | '>' | '[' | ']' | '|' | '\\') {
            // Writing to a `String` cannot fail.
            let _ = write!(out, "%{:X}", u32::from(c));
        } else {
            out.push(c);
        }
    }
    Some(out)
}

struct Row {
    cells: Vec<String>,
    head: bool,
}

struct Table {
    rows: Vec<Row>,
    cell_start: Option<usize>,
    span: u32,
}

/// A valid markdown table: a header row, the separator, the body.
fn table_markdown(rows: &[Row]) -> String {
    let filled: Vec<&Row> = rows
        .iter()
        .filter(|r| r.cells.iter().any(|c| !c.is_empty()))
        .collect();
    let Some(top) = filled.first() else {
        return String::new();
    };
    let width = filled.iter().map(|r| r.cells.len()).max().unwrap_or(0);
    let line = |cells: &[String]| {
        let cells: Vec<&str> = (0..width)
            .map(|i| cells.get(i).map_or("", String::as_str))
            .collect();
        format!("| {} |", cells.join(" | "))
    };
    let head: &[String] = if top.head { &top.cells } else { &[] };
    let mut out = vec![line(head), format!("|{}", " --- |".repeat(width))];
    out.extend(
        filled
            .iter()
            .skip(usize::from(top.head))
            .map(|r| line(&r.cells)),
    );
    out.join("\n")
}

/// Text on one line, `between` what the page shows on separate lines.
fn one_line(s: &str, between: &str) -> String {
    s.split('\n')
        .map(|line| {
            let line = collapse(line, ' ', is_space);
            let line = trim(&line);
            line.strip_prefix("- ").unwrap_or(line).to_owned()
        })
        .filter(|line| !line.is_empty() && line != "-")
        .collect::<Vec<_>>()
        .join(between)
}

/// `at`, moved into the text if a rewrite has shortened it.
fn boundary(buf: &str, at: usize) -> usize {
    let mut at = at.min(buf.len());
    while !buf.is_char_boundary(at) {
        at -= 1;
    }
    at
}

fn break_line(buf: &mut String) {
    let line = trim(buf.rsplit('\n').next().unwrap_or_default());
    if !line.is_empty() && line != "-" && !line.bytes().all(|b| b == b'#') {
        buf.push('\n');
    }
}

fn ends_in_word(buf: &str) -> bool {
    buf.chars().next_back().is_some_and(|c| !is_space(c))
}

/// `buf.slice(-16)`.
fn tail(buf: &str) -> String {
    let mut units = 0;
    let mut chars = Vec::new();
    for c in buf.chars().rev() {
        if units >= 16 {
            break;
        }
        units += c.len_utf16();
        // Half of a pair is no digit and no space.
        chars.push(if units > 16 { '\u{FFFD}' } else { c });
    }
    chars.iter().rev().collect()
}

struct Token<'a> {
    text: &'a str,
    closing: bool,
    /// Lower case; `None` for a run of text.
    name: Option<String>,
}

fn tokens<'a>(p: &Patterns, html: &'a str) -> Vec<Token<'a>> {
    p.token
        .find_iter(html)
        .map(|found| Token {
            text: html.get(found.range()).unwrap_or_default(),
            closing: found.group(1).is_some_and(|r| !r.is_empty()),
            name: found
                .group(2)
                .and_then(|r| html.get(r))
                .map(str::to_ascii_lowercase),
        })
        .collect()
}

/// The tag that closes the element opened at `i`, counted by depth; the end when it is never closed.
fn close_of(tokens: &[Token<'_>], i: usize) -> usize {
    let Some(open) = tokens.get(i) else {
        return tokens.len();
    };
    let name = open.name.as_deref().unwrap_or_default();
    if is_void(name) || open.text.ends_with("/>") {
        return i;
    }
    let mut depth = 1_usize;
    for (j, token) in tokens.iter().enumerate().skip(i + 1) {
        if token.name.as_deref() != Some(name) || token.text.ends_with("/>") {
            continue;
        }
        if token.closing {
            depth -= 1;
        } else {
            depth += 1;
        }
        if depth == 0 {
            return j;
        }
    }
    tokens.len()
}

/// Does the text after tag `i` belong to the word before it?
fn continues(p: &Patterns, tokens: &[Token<'_>], i: usize) -> bool {
    tokens
        .iter()
        .skip(i + 1)
        .find(|t| t.name.is_none())
        .is_some_and(|t| {
            decode_entities(p, t.text)
                .starts_with([',', '.', ';', ':', '!', '?', ')', ']', '%', '…', '”', '’'])
        })
}

fn html_to_markdown(p: &Patterns, main_html: &str, origin: &str) -> String {
    let html = p.comments.replace_all(main_html, "");
    let html = p.drop.replace_all(&html, " ");
    let tokens = tokens(p, &html);
    let mut buf = String::new();
    let mut links: Vec<(Option<String>, usize)> = Vec::new();
    let mut tables: Vec<Table> = Vec::new();
    let mut blocks: Vec<bool> = Vec::new();
    let mut heading: Option<usize> = None;
    let mut in_value: Option<usize> = None;
    let mut after_close = false;
    let mut i = 0;
    while i < tokens.len() {
        let at = i;
        i += 1;
        let Some(token) = tokens.get(at) else { break };
        let tok = token.text;
        let Some(name) = token.name.as_deref() else {
            let text = literal(p, tok);
            // `<b>1</b>. x` is two runs that together would open a numbered list.
            let opens_list = text
                .strip_prefix(['.', ')'])
                .is_some_and(|rest| rest.chars().next().is_none_or(is_space))
                && has(&p.ordered_tail, &tail(&buf));
            if opens_list {
                buf.push('\\');
            }
            buf.push_str(&text);
            after_close = false;
            continue;
        };
        let closing = token.closing;
        // A picture made of elements says what it is in its label.
        let label = (!closing && is_inline(name) && has(&p.role_img, tok))
            .then(|| first(&p.aria_label, tok))
            .flatten()
            .filter(|label| !label.is_empty());
        if let Some(label) = label
            && !unseen(p, tok)
        {
            i = close_of(&tokens, at) + 1;
            if ends_in_word(&buf) {
                buf.push(' ');
            }
            buf.push_str(&literal(p, label));
            after_close = true;
            continue;
        }
        let bare_figure = || {
            let end = close_of(&tokens, at).min(tokens.len());
            !tokens
                .get(at..end)
                .unwrap_or_default()
                .iter()
                .any(|t| t.name.as_deref() == Some("table"))
        };
        if !closing
            && (SKIP.contains(&name) || unseen(p, tok) || (name == "figure" && bare_figure()))
        {
            i = close_of(&tokens, at) + 1;
            buf.push(' ');
            continue;
        }
        match name {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                if closing {
                    // A heading is one line, however many the page lays it out on.
                    if let Some(start) = heading.take() {
                        let start = boundary(&buf, start);
                        let line = one_line(&buf.split_off(start), " ");
                        buf.push_str(&line);
                    }
                    buf.push_str("\n\n");
                } else {
                    let level = name.as_bytes().get(1).map_or(1, |b| usize::from(b - b'0'));
                    buf.push_str("\n\n");
                    buf.push_str(&"#".repeat(level));
                    buf.push(' ');
                    heading = Some(buf.len());
                }
            }
            "li" => buf.push_str(if closing { "\n" } else { "\n- " }),
            "br" => buf.push('\n'),
            "table" => {
                if !closing {
                    break_line(&mut buf);
                    tables.push(Table {
                        rows: Vec::new(),
                        cell_start: None,
                        span: 1,
                    });
                } else if let Some(table) = tables.pop() {
                    buf.push_str("\n\n");
                    buf.push_str(&table_markdown(&table.rows));
                    buf.push_str("\n\n");
                }
            }
            "tr" => {
                if !closing && let Some(table) = tables.last_mut() {
                    table.rows.push(Row {
                        cells: Vec::new(),
                        head: true,
                    });
                }
            }
            "td" | "th" => match tables.last_mut() {
                Some(table) if !table.rows.is_empty() => {
                    if !closing {
                        table.cell_start = Some(buf.len());
                        // `Math.min(20, Number(…))`: more digits than fit are more than 20.
                        table.span = first(&p.colspan, tok)
                            .map_or(1, |n| n.parse::<u32>().unwrap_or(20).min(20));
                    } else if let Some(start) = table.cell_start.take() {
                        let start = boundary(&buf, start);
                        let cell = one_line(&buf.split_off(start), " · ");
                        let span = table.span;
                        if let Some(row) = table.rows.last_mut() {
                            row.cells.push(cell);
                            for _ in 1..span {
                                row.cells.push(String::new());
                            }
                            if name == "td" {
                                row.head = false;
                            }
                        }
                    }
                }
                _ => buf.push(' '),
            },
            "a" => {
                if !closing {
                    // Two links side by side are separate words on the page.
                    if after_close && ends_in_word(&buf) && !continues(p, &tokens, at) {
                        buf.push(' ');
                    }
                    let href = first(&p.href, tok)
                        .filter(|h| !h.is_empty())
                        .map(|h| decode_entities(p, h));
                    links.push((href, buf.len()));
                } else if let Some((href, start)) = links.pop() {
                    let start = boundary(&buf, start);
                    let text = one_line(&buf.split_off(start), " · ");
                    let url = href.and_then(|href| safe_href(p, &href, origin));
                    match url {
                        Some(url) if !text.is_empty() => {
                            let _ = write!(buf, "[{text}]({url})");
                        }
                        _ => buf.push_str(&text),
                    }
                }
            }
            "dt" => {
                if closing {
                    buf.truncate(trim_end(&buf).len());
                    buf.push_str(": ");
                } else {
                    break_line(&mut buf);
                    buf.push_str("- ");
                }
                in_value = None;
            }
            "dd" => {
                if closing {
                    if let Some(start) = in_value.take() {
                        let start = boundary(&buf, start);
                        let value = one_line(&buf.split_off(start), " · ");
                        buf.push_str(&value);
                    }
                    buf.push('\n');
                } else {
                    in_value = Some(buf.len());
                }
            }
            name if is_block_end(name) => {
                if closing {
                    buf.push_str("\n\n");
                } else {
                    break_line(&mut buf);
                }
            }
            name if is_inline(name) => {
                if is_void(name) {
                    continue;
                }
                if !closing {
                    let block = laid_out_as_block(p, tok);
                    blocks.push(block);
                    if block {
                        break_line(&mut buf);
                    } else if after_close && ends_in_word(&buf) && !continues(p, &tokens, at) {
                        buf.push(' ');
                    }
                } else if blocks.pop() == Some(true) {
                    break_line(&mut buf);
                }
            }
            _ => buf.push(' '),
        }
        after_close = closing && (name == "a" || is_inline(name));
    }
    let mut out: Vec<String> = Vec::new();
    for raw in buf.split('\n') {
        let line = collapse(raw, ' ', |c| c == ' ' || c == '\t');
        let line = trim(&line);
        let line = line.strip_suffix(" ·").unwrap_or(line);
        if line.is_empty() || line == "-" || line == "|" {
            if out.last().is_some_and(|l| !l.is_empty()) {
                out.push(String::new());
            }
            continue;
        }
        // Consecutive list items stay one list.
        if line.starts_with("- ")
            && out.len() >= 2
            && out.last().is_some_and(String::is_empty)
            && out.get(out.len() - 2).is_some_and(|l| l.starts_with("- "))
        {
            out.pop();
        }
        out.push(line.to_owned());
    }
    let joined = out.join("\n");
    let mut text = String::with_capacity(joined.len());
    let mut breaks = 0;
    for c in joined.chars() {
        breaks = if c == '\n' { breaks + 1 } else { 0 };
        if breaks <= 2 {
            text.push(c);
        }
    }
    trim(&text).to_owned()
}

fn per_unit(code: &str) -> Option<&'static str> {
    Some(match code {
        "MON" => "month",
        "WEE" => "week",
        "DAY" => "day",
        "HUR" => "hour",
        "KGM" => "kg",
        _ => return None,
    })
}

fn kind_of(name: &str) -> Option<&'static str> {
    Some(match name {
        "RealEstateListing" => "For rent",
        "Product" => "For sale",
        "Service" => "Service",
        "JobPosting" => "Job",
        _ => return None,
    })
}

static EMPTY: LazyLock<Map<String, Value>> = LazyLock::new(Map::new);

fn obj(v: Option<&Value>) -> &Map<String, Value> {
    v.and_then(Value::as_object).unwrap_or(&EMPTY)
}

fn num(v: Option<&Value>) -> String {
    v.and_then(Value::as_f64)
        .filter(|n| n.is_finite())
        .map_or_else(String::new, |n| format_number(n, Locale::En, 0, 3))
}

fn word(p: &Patterns, v: Option<&Value>) -> String {
    v.and_then(Value::as_str)
        .map_or_else(String::new, |s| trim(&literal(p, s)).to_owned())
}

fn starts_with_day(s: &str) -> Option<&str> {
    let day = s.get(..10)?;
    day.bytes()
        .enumerate()
        .all(|(i, b)| match i {
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        })
        .then_some(day)
}

/// A listing's key facts from the page's own JSON-LD, only the node that names this page.
fn listing_facts(p: &Patterns, html: &str, page_url: &str) -> Vec<String> {
    let id = page_url.rsplit('/').next().unwrap_or_default();
    for found in p.ld_json.find_iter(html) {
        let body = found.group(1).and_then(|r| html.get(r)).unwrap_or_default();
        let Ok(parsed) = js_compat::json::parse(body) else {
            continue;
        };
        let node = obj(Some(&parsed));
        // `[node['@type']].flat()`.
        let types: Vec<Option<&Value>> = match node.get("@type") {
            Some(Value::Array(items)) => items.iter().map(Some).collect(),
            other => vec![other],
        };
        let kind = types.first().and_then(|t| kind_of(&to_text(*t)));
        let offer = obj(node.get("offers"));
        let is = |v: Option<&Value>, want: &str| v.and_then(Value::as_str) == Some(want);
        let names_this = is(node.get("url"), page_url)
            || is(offer.get("url"), page_url)
            || is(node.get("sku"), id);
        let Some(kind) = kind.filter(|_| names_this) else {
            continue;
        };
        let home = if types.len() > 1 {
            node
        } else {
            obj(node.get("mainEntity"))
        };
        let at = obj(home.get("address"));
        let spec = obj(offer.get("priceSpecification"));
        let mut amount = num(spec.get("price"));
        if amount.is_empty() {
            amount = num(offer.get("price"));
        }
        let from = num(offer.get("lowPrice"));
        let code = to_text(offer.get("priceCurrency"));
        let currency = if code.len() == 3 && code.bytes().all(|b| b.is_ascii_uppercase()) {
            format!(" {code}")
        } else {
            String::new()
        };
        let unit = per_unit(&to_text(obj(spec.get("referenceQuantity")).get("unitCode")));
        // "For sale" only beside a price that is not for a time.
        let what = if kind == "For sale"
            && (amount.is_empty() || amount == "0" || unit.is_some_and(|u| u != "kg"))
        {
            ""
        } else {
            kind
        };
        let price = if amount == "0" {
            "free".to_owned()
        } else if !amount.is_empty() {
            let per = unit.map_or_else(String::new, |u| format!(" per {u}"));
            format!("{amount}{currency}{per}")
        } else if !from.is_empty() {
            format!("from {from}{currency}")
        } else {
            String::new()
        };
        let mut beds = num(home.get("numberOfBedrooms"));
        if beds.is_empty() {
            let min = num(obj(home.get("numberOfBedrooms")).get("minValue"));
            if !min.is_empty() {
                beds = format!("{min} or more");
            }
        }
        let mut detail = word(p, node.get("serviceType"));
        if detail.is_empty() && kind == "For sale" {
            detail = word(p, node.get("category"));
        }
        if detail.is_empty() {
            let class = to_text(home.get("@type"));
            let mut chars = class.chars();
            if chars.next().is_some_and(|c| c.is_ascii_uppercase())
                && class.len() > 1
                && chars.all(|c| c.is_ascii_lowercase())
            {
                detail = class.to_ascii_lowercase();
            }
        }
        let available = match to_text(offer.get("availability")).as_str() {
            "https://schema.org/InStock" => "yes",
            "https://schema.org/SoldOut" => "no, sold",
            _ => "",
        };
        let condition = to_text(offer.get("itemCondition"))
            .strip_prefix("https://schema.org/")
            .and_then(|c| c.strip_suffix("Condition"))
            .filter(|c| matches!(*c, "New" | "Used" | "Refurbished"))
            .map_or_else(String::new, str::to_ascii_lowercase);
        let area = num(obj(home.get("floorSize")).get("value"));
        let posted = to_text(node.get("datePosted"));
        let join = |parts: [String; 2]| {
            parts
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(", ")
        };
        let facts: [(&str, String); 9] = [
            (
                "Price",
                if !price.is_empty() && spec.contains_key("price") && unit.is_none() {
                    String::new()
                } else {
                    price
                },
            ),
            ("Kind", join([what.to_owned(), detail])),
            ("Available", available.to_owned()),
            ("Condition", condition),
            (
                "Floor area",
                if area.is_empty() {
                    area
                } else {
                    format!("{area} m²")
                },
            ),
            ("Bedrooms", beds),
            ("Bathrooms", num(home.get("numberOfBathroomsTotal"))),
            (
                "Place",
                join([
                    word(p, at.get("addressLocality")),
                    word(p, at.get("addressRegion")),
                ]),
            ),
            (
                "Posted",
                starts_with_day(&posted).unwrap_or_default().to_owned(),
            ),
        ];
        return facts
            .iter()
            .filter(|(_, v)| !v.is_empty())
            .map(|(k, v)| format!("- {k}: {v}"))
            .collect();
    }
    Vec::new()
}

/// `markdownTwin`: the page's markdown from its top heading, and a closing line naming the page. `None` without `<main>` or H1.
#[must_use]
pub fn markdown_twin(html: &str, page_url: &str, origin: &str) -> Option<String> {
    let p = PATTERNS.as_ref()?;
    let start = p.main_start.find(html)?.start();
    let end = html.rfind("</main>")?;
    if end <= start {
        return None;
    }
    let main = html.get(start..end + "</main>".len())?;
    let md = html_to_markdown(p, main, origin);
    let from = if md.starts_with("# ") {
        0
    } else {
        md.find("\n# ")? + 1
    };
    let text = md.get(from..)?;
    let facts = if page_url.starts_with(&format!("{origin}/listings/")) {
        listing_facts(p, html, page_url)
    } else {
        Vec::new()
    };
    let title = text.split('\n').next().unwrap_or_default();
    let body = if facts.is_empty() {
        text.to_owned()
    } else {
        let rest = text.get(title.len()..).unwrap_or_default();
        format!("{title}\n\n{}{rest}", facts.join("\n"))
    };
    Some(format!(
        "{body}\n\n---\n\nThis is the markdown copy of {page_url}.\n"
    ))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// `[html, pageUrl, answer]` a line, recorded from the TypeScript by `w/md-pages/oracle/twin.ts`.
    const CASES: [&str; 2] = [
        include_str!("../tests/fixtures/md-pages-twin.jsonl"),
        include_str!("../tests/fixtures/md-pages-twin-2.jsonl"),
    ];

    #[test]
    fn as_typescript() {
        let mut checked = 0;
        for line in CASES.iter().flat_map(|cases| cases.lines()) {
            let (html, url, want): (String, String, Option<String>) =
                serde_json::from_str(line).unwrap();
            assert_eq!(markdown_twin(&html, &url, "https://eno.vn"), want, "{html}");
            checked += 1;
        }
        assert!(checked > 100, "{checked}");
    }
}
