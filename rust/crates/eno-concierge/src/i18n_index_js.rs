//! One JavaScript expression, or a list of them, on one text. `regress` decides every match, as V8 does, but alone it is far too slow
//! for a visitor's text of 1,000 characters, so it is asked only where a second engine without backtracking (`regex-automata`) says that
//! a match can begin. That engine runs a wider expression, made from the same source by [`superset`]: it may find a place too many, never
//! one too few.

use std::{collections::HashSet, ops::Range, sync::OnceLock};

use aho_corasick::AhoCorasick;
use regex_automata::{Anchored, Input, meta, util::syntax};
use regex_syntax::{
    ParserBuilder,
    hir::{Class, Hir, HirKind},
};
use serde::Deserialize;

/// `{source, flags}` of a JavaScript expression.
#[derive(Deserialize)]
pub(crate) struct Source {
    pub(crate) source: String,
    pub(crate) flags: String,
}

/// A text for both engines. Places are UTF-16 units, as in JavaScript.
pub(crate) struct Text {
    units: Vec<u16>,
    utf8: String,
    /// The byte of each unit and the unit of each byte; empty when the text is ASCII, where they are the same.
    byte_of: Vec<usize>,
    unit_of: Vec<usize>,
}

impl Text {
    pub(crate) fn new(s: &str) -> Self {
        let (mut byte_of, mut unit_of) = (Vec::new(), Vec::new());
        if !s.is_ascii() {
            let mut unit = 0;
            for (byte, c) in s.char_indices() {
                byte_of.extend(std::iter::repeat_n(byte, c.len_utf16()));
                unit_of.extend(std::iter::repeat_n(unit, c.len_utf8()));
                unit += c.len_utf16();
            }
            byte_of.push(s.len());
            unit_of.push(unit);
        }
        Self {
            units: s.encode_utf16().collect(),
            utf8: s.to_owned(),
            byte_of,
            unit_of,
        }
    }

    pub(crate) fn all_units(&self) -> &[u16] {
        &self.units
    }

    pub(crate) fn into_string(self) -> String {
        self.utf8
    }

    pub(crate) fn units(&self, range: Range<usize>) -> &[u16] {
        self.units.get(range).unwrap_or_default()
    }

    fn byte(&self, unit: usize) -> usize {
        self.byte_of.get(unit).copied().unwrap_or(unit)
    }

    fn unit(&self, byte: usize) -> usize {
        self.unit_of.get(byte).copied().unwrap_or(byte)
    }
}

/// JavaScript's `i` without `u` never folds a character into ASCII; `regress` folds U+017F to s, U+212A to k and
/// U+0131 to i. They are read as U+FFFD, which like them is no letter, digit or space of any expression; the places stay the same.
fn folds(c: char) -> bool {
    matches!(c, '\u{131}' | '\u{17f}' | '\u{212a}')
}

/// JavaScript's `\s`, inside a class.
const SPACE: &str = r"\t\n\x0B\x0C\r \u00A0\u1680\u2000-\u200A\u2028\u2029\u202F\u205F\u3000\uFEFF";
const ANYTHING: &str = "(?s:.)";
/// For a class with `\p{…}`: the two engines may know different versions of Unicode, and none of the properties used has the space.
const NO_SPACE: &str = "[^ ]";

/// The end of the class or group that opens at `from`.
fn end_of(source: &[char], from: usize) -> Option<usize> {
    let (mut depth, mut in_class, mut at) = (0_usize, false, from);
    loop {
        match source.get(at)? {
            '\\' => at += 1,
            '[' => in_class = true,
            ']' => in_class = false,
            '(' if !in_class => depth += 1,
            ')' if !in_class => depth -= 1,
            _ => {}
        }
        at += 1;
        if depth == 0 && !in_class {
            return Some(at);
        }
    }
}

/// The class between its brackets.
fn class(inner: &[char], ignore_case: bool) -> Option<String> {
    let (negated, inner) = match inner.split_first() {
        Some(('^', rest)) => (true, rest),
        _ => (false, inner),
    };
    let (mut out, mut space, mut property, mut escapes) = (String::new(), false, false, false);
    let mut chars = inner.iter();
    while let Some(&c) = chars.next() {
        match c {
            '\\' => {
                let escaped = *chars.next()?;
                escapes |= escaped.is_ascii_alphabetic();
                match escaped {
                    'd' => out.push_str("0-9"),
                    'w' => out.push_str("0-9A-Za-z_"),
                    's' => {
                        space = true;
                        out.push_str(SPACE);
                    }
                    'p' => {
                        property = true;
                        chars.by_ref().find(|c| **c == '}')?;
                    }
                    'u' => out.push_str("\\u"),
                    c if c.is_ascii_punctuation() => out.extend(['\\', c]),
                    _ => return None,
                }
            }
            '[' | '&' | '~' | '^' => out.extend(['\\', c]),
            _ => {
                space |= c == ' ';
                out.push(c);
            }
        }
    }
    Some(match (negated, property) {
        (true, _) if escapes || ignore_case || inner.is_empty() => ANYTHING.to_owned(),
        (true, _) => format!("[^{out}]"),
        (false, true) if space => ANYTHING.to_owned(),
        (false, true) => NO_SPACE.to_owned(),
        (false, false) => format!("[{out}]"),
    })
}

/// An expression for `regex-automata` that matches wherever the JavaScript one does: what stands round a match (`(?=…)`, `(?<!…)` and
/// the like) is left out, a back reference is any text. Only a `(?=…)` that ends the expression is kept, as text to be read: without it
/// `\d+(?=đ)` could begin at every digit. `None` for syntax the lists do not use.
fn superset(source: &str, flags: &str) -> Option<String> {
    let ignore_case = flags.contains('i');
    let source: Vec<char> = source.chars().collect();
    let mut out = String::new();
    let mut at = 0;
    while let Some(&c) = source.get(at) {
        let rest = source.get(at..)?;
        match c {
            '(' if rest.starts_with(&['(', '?', '=']) && end_of(&source, at)? == source.len() => {
                out.push_str("(?:");
                at += 3;
                continue;
            }
            '(' if ["(?=", "(?!", "(?<=", "(?<!"]
                .iter()
                .any(|open| open.chars().eq(rest.iter().copied().take(open.len()))) =>
            {
                at = end_of(&source, at)?;
                continue;
            }
            '[' => {
                let end = end_of(&source, at)?;
                out.push_str(&class(source.get(at + 1..end - 1)?, ignore_case)?);
                at = end;
                continue;
            }
            '.' => out.push_str(ANYTHING),
            '\\' => {
                at += 1;
                match *source.get(at)? {
                    'b' if ignore_case && flags.contains('u') => {}
                    'b' => out.push_str(r"(?-u:\b)"),
                    'd' => out.push_str("[0-9]"),
                    'w' => out.push_str("[0-9A-Za-z_]"),
                    's' => out.extend(["[", SPACE, "]"]),
                    'S' => out.push_str(ANYTHING),
                    'p' => {
                        at += source.get(at..)?.iter().position(|c| *c == '}')?;
                        out.push_str(NO_SPACE);
                    }
                    '1'..='9' => out.push_str("(?s:.)*"),
                    'u' => out.push_str("\\u"),
                    c if c.is_ascii_punctuation() => out.extend(['\\', c]),
                    _ => return None,
                }
            }
            c => out.push(c),
        }
        at += 1;
    }
    Some(out)
}

/// The most one search's table of states may take, in bytes; it grows as texts need it. ⚠️ With the usual 2 MB a large list
/// makes the engine fall back, without a word, to one a thousand times slower.
const STATES: usize = 16 << 20;

/// The searcher of one wider expression.
fn searcher(superset: &str, ignore_case: bool) -> Option<meta::Regex> {
    meta::Builder::new()
        .configure(
            meta::Config::new()
                .nfa_size_limit(None)
                .hybrid_cache_capacity(STATES),
        )
        .syntax(syntax::Config::new().case_insensitive(ignore_case))
        .build(superset)
        .inspect_err(|error| tracing::error!(%error, "a concierge expression made wider"))
        .ok()
}

/// A compiled JavaScript expression that never matches the empty text. Without the flag `u` it reads UTF-16 units, with it code points.
pub(crate) struct Js {
    re: regress::Regex,
    unicode: bool,
    ignore_case: bool,
    /// Where a match can begin; `None` for an expression that `regress` reads quickly by itself.
    superset: Option<String>,
    places: OnceLock<Option<meta::Regex>>,
}

impl Js {
    pub(crate) fn new(source: &str, flags: &str) -> Option<Self> {
        let Some(superset) = superset(source, flags) else {
            tracing::error!(source, "a concierge expression with unknown syntax");
            return None;
        };
        // With an empty choice at the end, `regress` answers at the place where it is asked and does not go on to the next one.
        let mut js = Self::class(&format!("(?:{source})|"), flags)?;
        js.superset = Some(superset);
        Some(js)
    }

    /// One class of characters, once or repeated: `regress` needs one look at each character.
    pub(crate) fn class(source: &str, flags: &str) -> Option<Self> {
        let re = regress::Regex::with_flags(source, flags)
            .inspect_err(|error| tracing::error!(%error, source, "a concierge expression"))
            .ok()?;
        Some(Self {
            re,
            unicode: flags.contains('u'),
            ignore_case: flags.contains('i'),
            superset: None,
            places: OnceLock::new(),
        })
    }

    pub(crate) fn from(source: &Source) -> Option<Self> {
        Self::new(&source.source, &source.flags)
    }

    fn exact(&self, text: &Text, start: usize) -> Option<Range<usize>> {
        #[cfg(test)]
        tests::ASKED.with(|n| n.set(n.get() + 1));
        let found = if self.unicode {
            self.re.find_from_utf16(&text.units, start).next()
        } else {
            self.re.find_from_ucs2(&text.units, start).next()
        };
        found.map(|m| m.range).filter(|m| !m.is_empty())
    }

    fn places(&self, superset: &str) -> Option<&meta::Regex> {
        self.places
            .get_or_init(|| searcher(superset, self.ignore_case))
            .as_ref()
    }

    /// Whether a match begins at this byte. Only for a text without a character that [`folds`].
    fn matches_at(&self, text: &Text, at: usize) -> bool {
        let Some(places) = self.superset.as_deref().and_then(|s| self.places(s)) else {
            return false;
        };
        let here = Input::new(&text.utf8).range(at..).anchored(Anchored::Yes);
        places.is_match(here) && self.exact(text, text.unit(at)).is_some()
    }

    fn find_at(&self, text: &Text, start: usize) -> Option<Range<usize>> {
        let Some(superset) = &self.superset else {
            return self.exact(text, start);
        };
        let places = self.places(superset)?;
        let mut from = text.byte(start);
        loop {
            let at = places.find(Input::new(&text.utf8).range(from..))?.start();
            if let Some(found) = self.exact(text, text.unit(at)) {
                return Some(found);
            }
            from = at + text.utf8.get(at..)?.chars().next()?.len_utf8();
        }
    }

    /// Every match, as the flag `g` gives them.
    pub(crate) fn all(&self, text: &Text) -> Vec<Range<usize>> {
        let masked;
        let text = if self.ignore_case && !self.unicode && text.utf8.contains(folds) {
            masked = Text::new(&text.utf8.replace(folds, "\u{fffd}"));
            &masked
        } else {
            text
        };
        let mut at = 0;
        std::iter::from_fn(|| {
            let found = self.find_at(text, at)?;
            at = found.end;
            Some(found)
        })
        .collect()
    }

    /// `test`.
    pub(crate) fn test(&self, text: &Text) -> bool {
        if self.ignore_case && !self.unicode && text.utf8.contains(folds) {
            return !self.all(text).is_empty();
        }
        self.find_at(text, 0).is_some()
    }

    /// `replace` with the flag `g` and a replacement without `$`.
    pub(crate) fn replace_all(&self, text: Text, with: &str) -> Text {
        let all = self.all(&text);
        if all.is_empty() {
            return text;
        }
        let with: Vec<u16> = with.encode_utf16().collect();
        let mut out = Vec::with_capacity(text.units.len());
        let mut at = 0;
        for found in all {
            out.extend_from_slice(text.units(at..found.start));
            out.extend_from_slice(&with);
            at = found.end;
        }
        out.extend_from_slice(text.units(at..text.units.len()));
        Text::new(&String::from_utf16_lossy(&out))
    }

    pub(crate) fn replace(&self, text: &str, with: &str) -> String {
        self.replace_all(Text::new(text), with).into_string()
    }
}

/// A text that a match begins with, and whether it is all of what was read so far, so that what comes next can be added to it.
type Beginning = (Vec<u8>, bool);

/// What the matches of an expression begin with. The empty text that is not all of it stands for anything.
fn beginnings(hir: &Hir) -> Vec<Beginning> {
    /// Texts of this many bytes are not made longer.
    const ENOUGH: usize = 8;
    /// A class of more characters than this is anything.
    const CHARACTERS: usize = 40;
    let mut found = match hir.kind() {
        HirKind::Empty | HirKind::Look(_) => vec![(Vec::new(), true)],
        HirKind::Literal(literal) => vec![(literal.0.to_vec(), true)],
        HirKind::Class(Class::Unicode(class))
            if class.iter().map(|range| range.len()).sum::<usize>() <= CHARACTERS =>
        {
            let characters = class.iter().flat_map(|range| range.start()..=range.end());
            characters
                .map(|c| (c.to_string().into_bytes(), true))
                .collect()
        }
        HirKind::Class(_) => vec![(Vec::new(), false)],
        HirKind::Capture(capture) => beginnings(&capture.sub),
        HirKind::Alternation(each) => each.iter().flat_map(beginnings).collect(),
        HirKind::Repetition(repetition) => {
            let once = repetition.max == Some(1);
            let mut found = beginnings(&repetition.sub);
            for (_, whole) in &mut found {
                *whole &= once;
            }
            if repetition.min == 0 {
                found.push((Vec::new(), true));
            }
            found
        }
        HirKind::Concat(each) => {
            let mut found = vec![(Vec::new(), true)];
            for next in each {
                if !found
                    .iter()
                    .any(|(text, whole)| *whole && text.len() < ENOUGH)
                {
                    break;
                }
                let next = beginnings(next);
                found = found
                    .into_iter()
                    .flat_map(|(text, whole)| {
                        if !whole || text.len() >= ENOUGH {
                            return vec![(text, false)];
                        }
                        let longer = next.iter();
                        longer
                            .map(|(more, whole)| ([text.as_slice(), more].concat(), *whole))
                            .collect()
                    })
                    .collect();
                shorten(&mut found);
            }
            found
        }
    };
    shorten(&mut found);
    found
}

/// Leaves out what begins with another one that may go on in any way.
fn shorten(found: &mut Vec<Beginning>) {
    // Of two equal ones, the one that is not all of it comes first.
    found.sort();
    found.dedup_by(|longer, kept| longer == kept || (!kept.1 && longer.0.starts_with(&kept.0)));
}

/// The same without the ones that others begin with; `None` when a match can begin with anything.
fn texts(mut found: Vec<Beginning>) -> Option<Vec<Vec<u8>>> {
    found.sort();
    found.dedup_by(|longer, kept| longer.0.starts_with(&kept.0));
    let texts = found
        .into_iter()
        .map(|(text, _)| (!text.is_empty()).then_some(text));
    texts.collect()
}

/// Texts of which every match holds one, wherever it stands in it.
fn holds(hir: &Hir) -> Option<Vec<Vec<u8>>> {
    if let Some(found) = texts(beginnings(hir)) {
        return Some(found);
    }
    match hir.kind() {
        HirKind::Capture(capture) => holds(&capture.sub),
        HirKind::Repetition(repetition) if repetition.min > 0 => holds(&repetition.sub),
        HirKind::Alternation(each) => {
            let each: Option<Vec<_>> = each.iter().map(holds).collect();
            Some(each?.concat())
        }
        // Of its parts the one whose texts are the longest, so that they are seldom there.
        HirKind::Concat(each) => (1..each.len())
            .filter_map(|from| texts(beginnings(&Hir::concat(each.get(from..)?.to_vec()))))
            .chain(each.iter().filter_map(holds))
            .max_by_key(|found| found.iter().map(Vec::len).min()),
        _ => None,
    }
}

/// How a text shows that an expression may match in it.
#[derive(Default)]
struct Signs {
    /// A match begins with one of these.
    begins: Vec<Vec<u8>>,
    /// A match that begins with something else holds one of these.
    holds: Vec<Vec<u8>>,
}

/// `None` when some match has no sign.
fn signs(hir: &Hir) -> Option<Signs> {
    let each: Vec<Signs> = if let Some(begins) = texts(beginnings(hir)) {
        let holds = Vec::new();
        return Some(Signs { begins, holds });
    } else {
        match hir.kind() {
            HirKind::Capture(capture) => return signs(&capture.sub),
            HirKind::Alternation(each) => each.iter().map(signs).collect::<Option<_>>()?,
            HirKind::Concat(each) => {
                let (first, rest) = each.split_first()?;
                let mut first = first;
                while let HirKind::Capture(capture) = first.kind() {
                    first = &capture.sub;
                }
                let HirKind::Alternation(choices) = first.kind() else {
                    let (begins, holds) = (Vec::new(), holds(hir)?);
                    return Some(Signs { begins, holds });
                };
                // (a|b)c is ac|bc.
                let whole = |choice: &Hir| {
                    signs(&Hir::concat([std::slice::from_ref(choice), rest].concat()))
                };
                choices.iter().map(whole).collect::<Option<_>>()?
            }
            _ => {
                let (begins, holds) = (Vec::new(), holds(hir)?);
                return Some(Signs { begins, holds });
            }
        }
    };
    let mut all = Signs::default();
    for signs in each {
        all.begins.extend(signs.begins);
        all.holds.extend(signs.holds);
    }
    Some(all)
}

fn signs_of(superset: &str, ignore_case: bool) -> Option<Signs> {
    let mut parser = ParserBuilder::new().case_insensitive(ignore_case).build();
    let mut signs = signs(&parser.parse(superset).ok()?)?;
    for found in [&mut signs.begins, &mut signs.holds] {
        found.sort();
        found.dedup_by(|longer, kept| longer.starts_with(kept));
    }
    Some(signs)
}

/// Several expressions. One pass over the text finds the signs that one of them can match, and only that one is then asked, most often at
/// that one place. ⚠️ One search for all of them is no way: on 1,000 characters of ordinary speech it has thousands of states to build
/// and takes up to half a second.
pub(crate) struct List {
    each: Vec<Js>,
    signs: AhoCorasick,
    /// Whose sign each one is, as a place in `each`, and whether a match begins with it.
    owners: Vec<(usize, bool)>,
}

impl List {
    /// `None` when an expression gives no sign: a list with such a one would be slow.
    pub(crate) fn new(each: Vec<Js>) -> Option<Self> {
        let (mut texts, mut owners) = (Vec::new(), Vec::new());
        for (owner, js) in each.iter().enumerate() {
            let superset = js.superset.as_deref()?;
            let Some(signs) = signs_of(superset, js.ignore_case) else {
                tracing::error!(
                    superset,
                    "a concierge expression that can begin with anything"
                );
                return None;
            };
            for (found, begins) in [(signs.begins, true), (signs.holds, false)] {
                owners.extend(std::iter::repeat_n((owner, begins), found.len()));
                texts.extend(found);
            }
        }
        let signs = AhoCorasick::new(&texts)
            .inspect_err(|error| tracing::error!(%error, "the signs of a list"))
            .ok()?;
        Some(Self {
            each,
            signs,
            owners,
        })
    }

    pub(crate) fn from(sources: &[Source]) -> Option<Self> {
        Self::new(sources.iter().map(Js::from).collect::<Option<_>>()?)
    }

    /// Whether one of them matches.
    pub(crate) fn test(&self, text: &Text) -> bool {
        if text.utf8.contains(folds) {
            return self.each.iter().any(|js| js.test(text));
        }
        let mut asked = HashSet::new();
        self.signs.find_overlapping_iter(&text.utf8).any(|found| {
            let Some(&(owner, begins)) = self.owners.get(found.pattern().as_usize()) else {
                return false;
            };
            let Some(js) = self.each.get(owner) else {
                return false;
            };
            if begins {
                js.matches_at(text, found.start())
            } else {
                asked.insert(owner) && js.test(text)
            }
        })
    }

    /// `replace` with each in turn.
    pub(crate) fn replace_all(&self, text: Text, with: &str) -> Text {
        if !self.signs.is_match(&text.utf8) {
            return text;
        }
        let each = self.each.iter();
        each.fold(text, |text, js| js.replace_all(text, with))
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.each.len()
    }
}

#[cfg(test)]
#[path = "i18n_index_js_tests.rs"]
pub(crate) mod tests;
