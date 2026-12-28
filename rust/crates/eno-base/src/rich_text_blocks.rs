//! `src/lib/rich-text-blocks.ts`; unit `shared:lib#47`, note `shared-lib-47.md`.
//!
//! The structure of a description as the page renders it: a small part of markdown. The page and the screen of job texts read the same one,
//! so a text is judged as the reader sees it. The patterns of TypeScript are read by hand here, so that no text costs more than its length;
//! only Unicode's classes come from `regress`.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use js_compat::text::{is_space, nfc, to_lower_case, trim, trim_end, trim_start};
use regress::Regex;
use serde::{Deserialize, Serialize};

/// The row of the page's Details that shows the same fact.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DetailFact {
    Area,
    Bedrooms,
    Bathrooms,
    Furnishing,
    Direction,
    Floors,
    Year,
    Mileage,
    Engine,
    Transmission,
}

/// Label, value (with its `**bold**`), and the row of Details it repeats.
pub type FactRow = (String, String, Option<DetailFact>);

/// One element, in order. The texts still hold their `**bold**`; [`inline_text`] gives what the reader sees.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum RichTextGroup {
    P {
        text: String,
    },
    H {
        text: String,
    },
    Ul {
        items: Vec<String>,
    },
    Ol {
        items: Vec<String>,
    },
    /// A tick list: the seller's own mark, and the text.
    Ck {
        items: Vec<(char, String)>,
    },
    /// A table of facts.
    Dl {
        rows: Vec<FactRow>,
    },
}

struct Classes {
    letter: Regex,
    /// `\p{L}`, `\p{N}` or a closing bracket, as the whole text.
    word_end: Regex,
    label: Regex,
}

/// `None` only if one does not compile, and a test says they do.
static CLASSES: LazyLock<Option<Classes>> = LazyLock::new(|| {
    let u = |source| Regex::with_flags(source, "u").ok();
    Some(Classes {
        letter: u(r"\p{L}")?,
        word_end: u(r"^[\p{L}\p{N})]$")?,
        label: u(r"^\p{L}[\p{L}\p{M}\p{N} /&.'\-]{0,23}$")?,
    })
});

fn matches(class: impl Fn(&Classes) -> &Regex, text: &str) -> bool {
    CLASSES
        .as_ref()
        .is_some_and(|classes| class(classes).find(text).is_some())
}

/// The variation selector that makes an emoji of the character before it.
const SELECTOR: char = '\u{FE0F}';

/// `SQUARE`: sellers type these as bullets.
fn is_square(c: char) -> bool {
    matches!(
        c,
        '▪' | '▫' | '◻' | '◼' | '◽' | '◾' | '🔹' | '🔸' | '🔷' | '🔶'
    )
}

/// `LEAD`: a square, or an ornament that is dropped where it opens a line of words.
fn is_lead(c: char) -> bool {
    is_square(c)
        || matches!(
            c,
            '✨' | '💫' | '🎉' | '🎊' | '💥' | '🌸' | '🌺' | '🌼' | '🌷' | '💐'
        )
}

/// Flowers, smiles and pink hearts that are dropped after the last word of a line. ⛔ Never a red or coloured heart: "Made with ❤️".
fn is_tail(c: char) -> bool {
    matches!(
        c,
        '🌿' | '🍀'
            | '🌸'
            | '🌺'
            | '🌼'
            | '🌷'
            | '💐'
            | '✨'
            | '💫'
            | '☺'
            | '😊'
            | '😌'
            | '🥰'
            | '😍'
            | '💕'
            | '💖'
            | '💗'
            | '💓'
            | '💞'
    )
}

/// `\s*(?:MARK\uFE0F?\s*)+` at the start of `s`: what follows it, all marks and white space taken.
fn after_marks(s: &str, mark: fn(char) -> bool) -> Option<&str> {
    let mut rest = trim_start(s);
    let mut found = false;
    while let Some(next) = rest.strip_prefix(mark) {
        found = true;
        rest = trim_start(next.strip_prefix(SELECTOR).unwrap_or(next));
    }
    found.then_some(rest)
}

/// The same at the end of `s`: what stands before it.
fn before_marks(s: &str, mark: fn(char) -> bool) -> Option<&str> {
    let mut rest = trim_end(s);
    let mut found = false;
    while let Some(before) = rest
        .strip_suffix(SELECTOR)
        .unwrap_or(rest)
        .strip_suffix(mark)
    {
        found = true;
        rest = trim_end(before);
    }
    found.then_some(rest)
}

/// `s` without a `**` at its very end, and that `**`.
fn closing_bold(s: &str) -> (&str, &str) {
    s.strip_suffix("**").map_or((s, ""), |rest| (rest, "**"))
}

/// `#{1,6}\s`: what follows the hashes, from the white space on.
fn after_hashes(s: &str) -> Option<&str> {
    let rest = s.trim_start_matches('#');
    ((1..=6).contains(&(s.len() - rest.len())) && rest.starts_with(is_space)).then_some(rest)
}

/// `[*\-•]\s`: the same for a bullet.
fn after_bullet(s: &str) -> Option<&str> {
    s.strip_prefix(['*', '-', '•'])
        .filter(|rest| rest.starts_with(is_space))
}

/// `FRAMED`: a heading, a list item or a bold line. Squares around it only frame it.
fn is_framed(line: &str) -> bool {
    let s = trim_start(line);
    after_hashes(s).is_some() || after_bullet(s).is_some() || s.starts_with("**")
}

/// `replace(CLOSING, '$1')`: no squares at the end.
fn without_closing_squares(line: &str) -> String {
    let (body, bold) = closing_bold(trim_end(line));
    before_marks(body, is_square).map_or_else(|| line.to_owned(), |rest| format!("{rest}{bold}"))
}

/// Two or more groups of squares in a line are its bullets: one line for each, empty ones left out.
fn split_at_squares(line: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let (mut start, mut at) = (0, 0);
    while let Some(c) = line[at..].chars().next() {
        if let Some(rest) = after_marks(&line[at..], is_square) {
            parts.push(&line[start..at]);
            at = line.len() - rest.len();
            start = at;
        } else {
            // White space without a square behind it is passed as a whole.
            let blank = line[at..].len() - trim_start(&line[at..]).len();
            at += blank.max(c.len_utf8());
        }
    }
    if parts.len() < 2 {
        return vec![line.to_owned()];
    }
    parts.push(&line[start..]);
    let blank = |s: &str| {
        let s = trim(s);
        s.is_empty() || s == "▪"
    };
    let lines = parts.iter().enumerate().map(|(i, part)| match i {
        0 => (*part).to_owned(),
        _ => format!("▪ {part}"),
    });
    lines.filter(|line| !blank(line)).collect()
}

/// `replace(TAIL, '$1$2')`: no smiles after the last word.
fn without_tail(line: String) -> String {
    let (body, bold) = closing_bold(&line);
    let Some(rest) = before_marks(body, is_tail) else {
        return line;
    };
    let last = rest.char_indices().next_back().map_or(0, |(at, _)| at);
    if matches(|c| &c.word_end, &rest[last..]) {
        format!("{rest}{bold}")
    } else {
        line
    }
}

/// `LED`: a line of words that opens with marks. What stands before them, and the words.
fn led(line: &str) -> Option<(&str, &str)> {
    let mut rest = trim_start(line);
    if let Some(marked) = after_hashes(rest).or_else(|| after_bullet(rest)) {
        rest = trim_start(marked);
    }
    rest = rest.strip_prefix("**").unwrap_or(rest);
    let open = &line[..line.len() - rest.len()];
    let words = after_marks(rest, is_lead)?;
    // A line of marks alone has no letter, so what the pattern makes of it does not count.
    (!words.is_empty() && matches(|c| &c.letter, line)).then_some((open, words))
}

/// `replace(/[ \t]{2,}/g, ' ')`
fn one_blank(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find([' ', '\t']) {
        let (before, run) = rest.split_at(at);
        rest = run.trim_start_matches([' ', '\t']);
        out.push_str(before);
        out.push_str(match run.len() - rest.len() {
            1 => &run[..1],
            _ => " ",
        });
    }
    out.push_str(rest);
    out
}

/// A seller's decoration, read as structure. ⛔ A short list, never every emoji: "❌ Pets" says the opposite without its mark.
fn plain_marks(text: &str) -> Vec<String> {
    let lines = text.split('\n');
    if !text.contains(|c| is_lead(c) || is_tail(c)) {
        return lines.map(str::to_owned).collect();
    }
    let lines: Vec<String> = lines
        .flat_map(|line| {
            if is_framed(line) {
                vec![without_closing_squares(line)]
            } else {
                split_at_squares(line)
            }
        })
        .map(without_tail)
        .collect();
    let led: Vec<_> = lines.iter().map(|line| led(line)).collect();
    let has_mark = |i: Option<usize>| i.and_then(|i| led.get(i)).is_some_and(Option::is_some);
    lines
        .iter()
        .enumerate()
        .map(|(i, line)| {
            let Some((open, words)) = led[i] else {
                return line.clone();
            };
            // Such lines one after another are a list: without their marks they would run together.
            let list = matches!(trim(open), "" | "**")
                && (has_mark(i.checked_sub(1))
                    || has_mark(Some(i + 1))
                    || trim_start(line).starts_with(is_square));
            let line = one_blank(&format!("{open}{words}"));
            format!("{}{}", if list { "- " } else { "" }, trim_end(&line))
        })
        .collect()
}

/// `/^[-–—_=~*•·.…\s]{3,}$/u`: a drawn rule.
fn is_rule(line: &str) -> bool {
    let drawn = |c| {
        matches!(
            c,
            '-' | '–' | '—' | '_' | '=' | '~' | '*' | '•' | '·' | '.' | '…'
        ) || is_space(c)
    };
    line.chars().all(drawn) && line.chars().nth(2).is_some()
}

/// `\s+(.+)` after a marker, or `\s*(.+)`: the text up to the next character a `.` does not match. `None` when nothing is left.
fn item(rest: &str) -> Option<&str> {
    let text = trim_start(rest)
        .split(['\r', '\u{2028}', '\u{2029}'])
        .next();
    text.filter(|text| !text.is_empty())
}

/// `^([✓✔✅☑])\uFE0F?\s*(.+)`
fn tick(line: &str) -> Option<(char, &str)> {
    let mark = line.chars().next()?;
    let rest = line.strip_prefix(['✓', '✔', '✅', '☑'])?;
    let text = rest.strip_prefix(SELECTOR).unwrap_or(rest);
    // "☑️" alone: the selector is then the text.
    Some((mark, item(text).or_else(|| item(rest))?))
}

/// `^\d{1,3}[.)]\s+(.+)`
fn numbered(line: &str) -> Option<&str> {
    let rest = line.trim_start_matches(|c: char| c.is_ascii_digit());
    if !(1..=3).contains(&(line.len() - rest.len())) {
        return None;
    }
    let rest = rest.strip_prefix(['.', ')'])?;
    item(rest.strip_prefix(is_space)?)
}

/// `KV` without `SENTENCE_END`: a short label and a value of at most 80 characters that does not end like a sentence.
fn fact(line: &str) -> Option<(&str, &str)> {
    let (label, rest) = line.split_once(':')?;
    let value = trim_start(rest.strip_prefix(is_space)?);
    let fits = !value.is_empty()
        && value.chars().nth(80).is_none()
        && !value.contains(['\r', '\u{2028}', '\u{2029}']);
    let sentence = value
        .trim_end_matches(['"', '\'', '”', '’', ')'])
        .ends_with(['.', '!', '?', '…']);
    (fits && !sentence && matches(|c| &c.label, label)).then_some((label, value))
}

/// `FACT_LABELS`: the labels the importers write, in both languages. `Some(None)`: Details has no such row.
fn fact_label(label: &str) -> Option<Option<DetailFact>> {
    use DetailFact as F;
    Some(match to_lower_case(&nfc(label)).as_str() {
        "area" | "diện tích" => Some(F::Area),
        "bedrooms" | "phòng ngủ" => Some(F::Bedrooms),
        "bathrooms" | "phòng vệ sinh" | "phòng tắm" | "số toilet" => Some(F::Bathrooms),
        "furnishing" | "nội thất" => Some(F::Furnishing),
        "direction" | "facing" | "hướng" | "hướng nhà" => Some(F::Direction),
        "floors" | "số tầng" => Some(F::Floors),
        "engine" | "dung tích" | "phân khối" => Some(F::Engine),
        "year" | "đời xe" => Some(F::Year),
        "mileage" | "số km đã đi" => Some(F::Mileage),
        "transmission" | "hộp số" => Some(F::Transmission),
        "type" | "building" | "project" | "street" | "ward" | "former ward" | "district"
        | "city" | "location" | "address" | "rent" | "price" | "deposit" | "delivery"
        | "listing code" | "loại hình" | "loại" | "loại xe" | "dự án" | "đường" | "phường/xã"
        | "phường cũ" | "quận/huyện" | "tỉnh/thành" | "khu vực" | "địa chỉ" | "giá thuê"
        | "mã tin" => None,
        _ => return None,
    })
}

/// Which kind of line is being collected.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Open {
    Nothing,
    Para,
    Ul,
    Ol,
    Ck,
    /// Also while a paragraph waits: facts that make no table join it.
    Facts,
}

#[derive(Default)]
struct Groups<'a> {
    out: Vec<RichTextGroup>,
    para: Vec<String>,
    ul: Vec<String>,
    ol: Vec<String>,
    ck: Vec<(char, String)>,
    facts: Vec<(&'a str, &'a str)>,
}

impl<'a> Groups<'a> {
    fn flush_para(&mut self) {
        if !self.para.is_empty() {
            let text = std::mem::take(&mut self.para).join(" ");
            self.out.push(RichTextGroup::P { text });
        }
    }

    /// Two facts with labels of the importers, or three of any kind, are a table. Fewer go back to the paragraph as the lines they were.
    fn flush_facts(&mut self) {
        let facts = std::mem::take(&mut self.facts);
        let known = || facts.iter().all(|(label, _)| fact_label(label).is_some());
        if facts.len() >= 3 || (facts.len() == 2 && known()) {
            self.flush_para();
            let row = |(label, value): (&str, &str)| {
                let fact = fact_label(label).flatten();
                (label.to_owned(), value.to_owned(), fact)
            };
            let rows = facts.into_iter().map(row).collect();
            self.out.push(RichTextGroup::Dl { rows });
        } else {
            let lines = facts
                .iter()
                .map(|(label, value)| format!("{label}: {value}"));
            self.para.extend(lines);
        }
    }

    /// Ends everything but `next`. Facts end first, so that lines they give back keep their place in the text.
    fn turn_to(&mut self, next: Open) {
        if next == Open::Facts {
            // The paragraph before them stays open.
        } else {
            self.flush_facts();
            if next != Open::Para {
                self.flush_para();
            }
        }
        if next != Open::Ul && !self.ul.is_empty() {
            let items = std::mem::take(&mut self.ul);
            self.out.push(RichTextGroup::Ul { items });
        }
        if next != Open::Ol && !self.ol.is_empty() {
            let items = std::mem::take(&mut self.ol);
            self.out.push(RichTextGroup::Ol { items });
        }
        if next != Open::Ck && !self.ck.is_empty() {
            let items = std::mem::take(&mut self.ck);
            self.out.push(RichTextGroup::Ck { items });
        }
    }

    fn line(&mut self, line: &'a str) {
        if line.is_empty() || is_rule(line) {
            self.turn_to(Open::Nothing);
        } else if let Some(text) = after_hashes(line).and_then(item) {
            self.turn_to(Open::Nothing);
            let text = text.to_owned();
            self.out.push(RichTextGroup::H { text });
        } else if let Some((mark, text)) = tick(line) {
            self.turn_to(Open::Ck);
            self.ck.push((mark, text.to_owned()));
        } else if let Some(text) = after_bullet(line).and_then(item) {
            self.turn_to(Open::Ul);
            self.ul.push(text.to_owned());
        } else if let Some(text) = numbered(line) {
            self.turn_to(Open::Ol);
            self.ol.push(text.to_owned());
        } else if let Some(fact) = fact(line) {
            self.turn_to(Open::Facts);
            self.facts.push(fact);
        } else {
            self.turn_to(Open::Para);
            self.para.push(line.to_owned());
        }
    }
}

/// The text as the elements the page renders, in order.
#[must_use]
pub fn rich_text_groups(text: &str) -> Vec<RichTextGroup> {
    let lines = plain_marks(&text.replace("\r\n", "\n").replace('\r', "\n"));
    let mut groups = Groups::default();
    for line in &lines {
        groups.line(trim(line));
    }
    groups.turn_to(Open::Nothing);
    groups.out
}

/// `**bold**` without its asterisks: `replace(/\*\*(.+?)\*\*/g, '$1')`.
#[must_use]
pub fn inline_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("**") {
        let bold = &rest[at + 2..];
        // One character at least: of "***" the third belongs to the text.
        let first = bold.chars().next().map_or(0, char::len_utf8);
        let end = bold[first..].find("**").map(|end| first + end);
        let end = end.filter(|&end| !bold[..end].contains(['\n', '\r', '\u{2028}', '\u{2029}']));
        if let Some(end) = end {
            out.push_str(&rest[..at]);
            out.push_str(&bold[..end]);
            rest = &bold[end + 2..];
        } else {
            out.push_str(&rest[..=at]);
            rest = &rest[at + 1..];
        }
    }
    out.push_str(rest);
    out
}

/// The text of each rendered block as the reader sees it: a paragraph, a heading, a list item, a row of a table as "label: value". The mark
/// of a tick item is left out.
#[must_use]
pub fn rich_text_blocks(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for group in rich_text_groups(text) {
        match group {
            RichTextGroup::P { text } | RichTextGroup::H { text } => out.push(inline_text(&text)),
            RichTextGroup::Ul { items } | RichTextGroup::Ol { items } => {
                out.extend(items.iter().map(|item| inline_text(item)));
            }
            RichTextGroup::Ck { items } => {
                out.extend(items.iter().map(|(_, item)| inline_text(item)));
            }
            RichTextGroup::Dl { rows } => {
                let row = |(label, value, _): &FactRow| format!("{label}: {}", inline_text(value));
                out.extend(rows.iter().map(row));
            }
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// Text, groups, blocks, and the text as one line of bold.
    type Case = (String, Vec<RichTextGroup>, Vec<String>, String);

    fn check(lines: &str) -> usize {
        for line in lines.lines() {
            let (text, groups, blocks, inline): Case = serde_json::from_str(line).unwrap();
            assert_eq!(rich_text_groups(&text), groups, "{text:?}");
            assert_eq!(rich_text_blocks(&text), blocks, "{text:?}");
            assert_eq!(inline_text(&text), inline, "{text:?}");
        }
        lines.lines().count()
    }

    #[test]
    fn as_typescript() {
        assert!(CLASSES.is_some());
        let shapes = include_str!("../tests/fixtures/shared-lib-47-rich.jsonl");
        let marks = include_str!("../tests/fixtures/shared-lib-47-rich-marks.jsonl");
        assert!(check(shapes) > 200 && check(marks) > 200);
    }

    /// `RICH_FULL=<file>`: the whole recording, unpacked from `oracle/full/rich.jsonl.gz`.
    #[test]
    #[ignore = "needs the full recording"]
    fn the_full_recording() {
        let path = std::env::var("RICH_FULL").unwrap();
        assert!(check(&std::fs::read_to_string(path).unwrap()) > 10_000);
    }

    /// Eight times the text may take about eight times as long; a square would take 64 times. Measured as a ratio, so a slow or
    /// busy machine does not fail it, and up to five times, as one pause can spoil a measurement.
    #[test]
    fn hostile_text_costs_its_length() {
        let cost = |text: &str| {
            let start = Instant::now();
            assert!(rich_text_blocks(text).len() <= text.len());
            start.elapsed()
        };
        for piece in [
            " ",
            "* ",
            "**",
            "▪",
            "▪ ",
            "a ✨",
            "✨ ",
            "**a",
            "☺\u{FE0F}",
            "a:",
            "\n▪ a",
        ] {
            for start in ["✨", ""] {
                let end = if start.is_empty() { "" } else { "x▪" };
                let text = |times| format!("{start}{}{end}", piece.repeat(times));
                let (short, long) = (text(10_000), text(80_000));
                let fair = (0..5).any(|_| cost(&long) < cost(&short) * 30);
                assert!(fair, "{start}{piece:?}");
            }
        }
    }
}
