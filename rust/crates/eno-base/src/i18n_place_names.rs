//! `src/lib/i18n/place-names.ts`; unit `shared:lib/i18n#1`, note `shared-lib_i18n-1.md`.
//!
//! A Vietnamese place name is never machine-translated: it is spelled, with its marks for a Vietnamese reader and without
//! them for an English one. The TypeScript says why each rule is here. The terms and word sets are exported into
//! `rust/contract/i18n.json`; the patterns are the TypeScript ones, run by `regress`.

#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::LazyLock;

use indexmap::{IndexMap, IndexSet};
use js_compat::text;
use regress::{Match, Regex};
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
struct Term {
    vi: String,
    en: String,
}

#[derive(Debug, Deserialize)]
struct Data {
    terms: Vec<Term>,
    #[serde(rename = "toneSwaps")]
    tone_swaps: Vec<(String, String)>,
    #[serde(rename = "samePlace")]
    same_place: HashMap<String, String>,
    #[serde(rename = "SAFE_SINGLE_EN")]
    safe_single_en: HashSet<String>,
    #[serde(rename = "ANY_CASE")]
    any_case: HashSet<String>,
    #[serde(rename = "FOLD_SAFE")]
    fold_safe: HashSet<String>,
    #[serde(rename = "RUN_TOGETHER_EN")]
    run_together_en: HashSet<String>,
    #[serde(rename = "NO_EN_TO_VI")]
    no_en_to_vi: HashSet<String>,
    #[serde(rename = "AMBIGUOUS")]
    ambiguous: HashSet<String>,
    #[serde(rename = "AMBIGUOUS_UNMARKED")]
    ambiguous_unmarked: HashSet<String>,
    #[serde(rename = "LOCATIVES")]
    locatives: HashSet<String>,
    #[serde(rename = "HONORIFICS")]
    honorifics: HashSet<String>,
    #[serde(rename = "EN_PLACE_WORDS")]
    en_place_words: HashSet<String>,
    #[serde(rename = "ONE_READING_VI")]
    one_reading_vi: HashSet<String>,
}

#[derive(Debug, Deserialize)]
struct File {
    places: Data,
}

struct Canon {
    vi: String,
    en: String,
    id: String,
}

struct Patterns {
    not_places: Regex,
    braces: Regex,
    text_has_marks: Regex,
    marks: Regex,
    letter: Regex,
    letter_or_number: Regex,
    upper_first: Regex,
    numbered: Regex,
    admin_before: Regex,
    admin_after: Regex,
    word_before_dot: Regex,
    word_before: Regex,
    word_before_far: Regex,
    word_after: Regex,
}

struct Places {
    data: Data,
    by_spelling: IndexMap<String, Canon>,
    /// Folded spellings of the any-case names.
    by_folded: IndexMap<String, Canon>,
    /// Lower-cased marked spelling to its key in `by_spelling`.
    by_marked_lower: HashMap<String, String>,
    names: Regex,
    any: Regex,
    folded: Regex,
    p: Patterns,
}

/// `None` only if the file does not read or a pattern does not compile, which a test rules out.
static PLACES: LazyLock<Option<Places>> = LazyLock::new(|| {
    let built = build();
    if built.is_none() {
        tracing::error!("place names: the tables did not load");
    }
    built
});

fn patterns() -> Option<Patterns> {
    let re = |p: &str, flags: &str| Regex::with_flags(p, flags).ok();
    Some(Patterns {
        not_places: re(
            r"(?<![\p{L}\p{M}\p{N}])(?:Thái Bình Dương|Đại Tây Dương|Ấn Độ Dương)(?![\p{L}\p{M}\p{N}])",
            "iu",
        )?,
        braces: re(r"[{｛][^{}｛｝]*[}｝]", "u")?,
        text_has_marks: re(
            r"[ăâđêôơưạảấầẩẫậắằẳẵặẹẻẽếềểễệỉịọỏốồổỗộớờởỡợụủứừửữựỳỵỷỹ]",
            "iu",
        )?,
        marks: re(r"\p{M}", "u")?,
        letter: re(r"\p{L}", "u")?,
        letter_or_number: re(r"[\p{L}\p{N}]", "u")?,
        upper_first: re(r"^\p{Lu}", "u")?,
        numbered: re(
            r"(?<![\p{L}\p{M}\p{N}])(Quận|District|Phường|Q\.)\s*([0-9]{1,2})(?![\p{L}\p{M}\p{N}])",
            "iu",
        )?,
        admin_before: re(
            r"(?:^|[^\p{L}\p{M}\p{N}])(TP\.\s?|TP\s|Thành phố\s|Tỉnh\s|Quận\s|Huyện\s)$",
            "u",
        )?,
        admin_after: re(r"^\s(City|District|Province)(?![\p{L}\p{M}\p{N}])", "u")?,
        word_before_dot: re(r"([\p{L}\p{M}]+)\.?\s+$", "u")?,
        word_before: re(r"([\p{L}\p{M}]+)\s+$", "u")?,
        word_before_far: re(r"([\p{L}\p{M}]+)[^\p{L}\p{M}.!?…\n]*$", "u")?,
        word_after: re(r"^\s+([\p{L}\p{M}]+)", "u")?,
    })
}

fn fold(marks: &Regex, s: &str) -> String {
    let decomposed = text::nfd(s);
    let mut out = String::with_capacity(decomposed.len());
    let mut last = 0;
    for m in marks.find_iter(&decomposed) {
        out.push_str(&decomposed[last..m.start()]);
        last = m.end();
    }
    out.push_str(&decomposed[last..]);
    text::to_lower_case(&out.replace('đ', "d").replace('Đ', "D"))
}

/// Old and new tone-mark placement both occur.
fn tone_variants(swaps: &[(String, String)], s: &str) -> IndexSet<String> {
    let mut out = IndexSet::from([s.to_owned()]);
    for (a, b) in swaps {
        if s.contains(a.as_str()) {
            out.insert(s.replace(a.as_str(), b));
        }
        if s.contains(b.as_str()) {
            out.insert(s.replace(b.as_str(), a));
        }
    }
    out
}

/// The keys as one pattern between word boundaries, the longest (in UTF-16) first.
fn alternation<'a>(keys: impl Iterator<Item = &'a String>, flags: &str) -> Option<Regex> {
    let mut keys: Vec<&String> = keys.collect();
    keys.sort_by_key(|k| std::cmp::Reverse(text::utf16_len(k)));
    let escaped: Vec<String> = keys
        .iter()
        .map(|k| {
            let mut out = String::new();
            for c in k.chars() {
                if ".*+?^${}()|[]\\".contains(c) {
                    out.push('\\');
                }
                out.push(c);
            }
            out
        })
        .collect();
    let pattern = format!(
        r"(?<![\p{{L}}\p{{M}}\p{{N}}])(?:{})(?![\p{{L}}\p{{M}}\p{{N}}])",
        escaped.join("|")
    );
    Regex::with_flags(&pattern, flags).ok()
}

fn build() -> Option<Places> {
    let data = serde_json::from_str::<File>(include_str!("../../../contract/i18n.json"))
        .ok()?
        .places;
    let p = patterns()?;
    let mut by_spelling: IndexMap<String, Canon> = IndexMap::new();
    let mut by_folded: IndexMap<String, Canon> = IndexMap::new();
    for t in &data.terms {
        let id = data.same_place.get(&t.vi).unwrap_or(&t.vi);
        // The first English spelling registered for a Vietnamese name is its English form.
        let first_en = &data.terms.iter().find(|x| x.vi == t.vi)?.en;
        let canon = |en: &str| Canon {
            vi: t.vi.clone(),
            en: en.to_owned(),
            id: id.clone(),
        };
        for v in tone_variants(&data.tone_swaps, &t.vi) {
            by_spelling.entry(v).or_insert_with(|| canon(first_en));
        }
        let en_is_safe = (t.en.contains(' ') || data.safe_single_en.contains(&t.en))
            && !data.no_en_to_vi.contains(&t.en);
        if en_is_safe {
            by_spelling
                .entry(t.en.clone())
                .or_insert_with(|| canon(&t.en));
        }
        let joined: String = t.en.chars().filter(|c| !text::is_space(*c)).collect();
        let mut chars = joined.chars();
        let run_together: String = chars
            .next()
            .into_iter()
            .chain(text::to_lower_case(chars.as_str()).chars())
            .collect();
        if data.run_together_en.contains(&run_together) {
            by_spelling
                .entry(run_together.clone())
                .or_insert_with(|| canon(&run_together));
        }
        if data.fold_safe.contains(&t.vi) {
            by_folded
                .entry(fold(&p.marks, &t.en))
                .or_insert_with(|| canon(&t.en));
        }
    }
    // Only spellings that carry a mark are matched in any case.
    let mut any_keys: IndexSet<String> = IndexSet::new();
    for t in data.terms.iter().filter(|t| data.any_case.contains(&t.vi)) {
        for v in tone_variants(&data.tone_swaps, &t.vi) {
            if fold(&p.marks, &v) != text::to_lower_case(&v) {
                any_keys.insert(v);
            }
        }
    }
    let by_marked_lower = any_keys
        .iter()
        .filter(|k| by_spelling.contains_key(*k))
        .map(|k| (text::to_lower_case(k), k.clone()))
        .collect();
    Some(Places {
        names: alternation(by_spelling.keys(), "u")?,
        any: alternation(any_keys.iter(), "iu")?,
        folded: alternation(by_folded.keys(), "iu")?,
        data,
        by_spelling,
        by_folded,
        by_marked_lower,
        p,
    })
}

struct Found {
    start: usize,
    end: usize,
    vi: String,
    en: String,
    id: String,
}

/// `text.slice(start - 64, start)`, in UTF-16 units. A pair cut in half is left out: no pattern takes a lone half for a letter.
fn window_before(text: &str, end: usize) -> &str {
    let mut units = 0;
    let mut start = end;
    for (i, c) in text[..end].char_indices().rev() {
        units += c.len_utf16();
        if units > 64 {
            break;
        }
        start = i;
    }
    &text[start..end]
}

/// `text.slice(end, end + 64)`.
fn window_after(text: &str, start: usize) -> &str {
    let rest = &text[start..];
    let mut units = 0;
    for (i, c) in rest.char_indices() {
        units += c.len_utf16();
        if units > 64 {
            return &rest[..i];
        }
    }
    rest
}

fn group<'a>(re: &Regex, text: &'a str) -> Option<&'a str> {
    re.find(text).and_then(|m| m.group(1)).map(|r| &text[r])
}

/// `/^District\s/i`.
fn starts_district(s: &str) -> bool {
    s.get(..8)
        .is_some_and(|head| head.eq_ignore_ascii_case("district"))
        && s[8..].chars().next().is_some_and(text::is_space)
}

/// The administrative word beside a name travels with it.
fn with_admin(canon: &Canon, before: Option<&str>, after: Option<&str>) -> (String, String) {
    let b = before.map(|b| {
        b.split(text::is_space)
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    });
    let b = b.as_deref();
    let (vi, en) = (&canon.vi, &canon.en);
    if matches!(b, Some("TP." | "TP" | "Thành phố")) || after == Some("City") {
        (format!("TP. {vi}"), format!("{en} City"))
    } else if b == Some("Tỉnh") || after == Some("Province") {
        (format!("Tỉnh {vi}"), format!("{en} Province"))
    } else if b == Some("Quận") {
        (format!("Quận {vi}"), format!("{en} District"))
    } else if b == Some("Huyện") {
        (format!("Huyện {vi}"), format!("{en} District"))
    } else if after == Some("District") {
        (vi.clone(), format!("{en} District"))
    } else {
        (vi.clone(), en.clone())
    }
}

impl Places {
    fn fold(&self, s: &str) -> String {
        fold(&self.p.marks, s)
    }

    fn unmarked(&self, s: &str) -> bool {
        self.fold(s) == text::to_lower_case(s)
    }

    fn capitalised(&self, w: Option<&str>) -> bool {
        w.is_some_and(|w| self.p.upper_first.find(w).is_some())
    }

    fn title_run(&self, w: Option<&str>) -> bool {
        self.capitalised(w) && !w.is_some_and(|w| self.data.en_place_words.contains(w))
    }

    /// The place a matched name stands for here, or `None` where the words around it say it is not one.
    fn weigh(
        &self,
        text: &str,
        span: Range<usize>,
        canon: &Canon,
        has_marks: bool,
    ) -> Option<Found> {
        let Range { mut start, mut end } = span;
        let before = window_before(text, start);
        let after = window_after(text, end);
        let pre = self.p.admin_before.find(before).and_then(|m| m.group(1));
        let post: Option<Match> = self.p.admin_after.find(after);
        let span = &text[start..end];
        let unmarked = self.unmarked(span);
        let admin = pre.is_some() || post.is_some();
        let previous = group(&self.p.word_before_dot, before).map(text::to_lower_case);
        if !admin
            && previous
                .as_ref()
                .is_some_and(|w| self.data.honorifics.contains(w))
        {
            return None;
        }
        let after_locative = previous
            .as_ref()
            .is_some_and(|w| self.data.locatives.contains(w));
        if !admin
            && !after_locative
            && unmarked
            && has_marks
            && self.p.letter.find(span).is_some()
            && !self.unmarked(&canon.vi)
            && !self.data.fold_safe.contains(&canon.vi)
        {
            return None;
        }
        // A name that is an everyday phrase however written.
        if !admin && self.data.ambiguous.contains(&canon.vi) {
            let previous = group(&self.p.word_before_far, before);
            let next = group(&self.p.word_after, after);
            if previous.is_none() && next.is_some() && !self.capitalised(next) {
                return None;
            }
            let adjacent = group(&self.p.word_before, before);
            if !self
                .data
                .locatives
                .contains(&text::to_lower_case(adjacent.unwrap_or_default()))
                && (self.title_run(adjacent) || self.title_run(next))
            {
                return None;
            }
        }
        if !admin
            && unmarked
            && self.data.ambiguous_unmarked.contains(&canon.vi)
            && (self.title_run(group(&self.p.word_before, before))
                || self.title_run(group(&self.p.word_after, after)))
        {
            return None;
        }
        let pre = pre.map(|r| &before[r]);
        let post_word = post.as_ref().and_then(|m| m.group(1)).map(|r| &after[r]);
        let (vi, en) = with_admin(canon, pre, post_word);
        start -= pre.map_or(0, str::len);
        end += post.as_ref().map_or(0, |m| m.end() - m.start());
        Some(Found {
            start,
            end,
            vi,
            en,
            id: canon.id.clone(),
        })
    }

    /// `findPlaces(text, true)`; `text` is NFC.
    fn find(&self, text: &str) -> Vec<Found> {
        // Not a place: an ocean, and anything inside braces.
        let mut excluded: Vec<(usize, usize)> = self
            .p
            .not_places
            .find_iter(text)
            .chain(self.p.braces.find_iter(text))
            .map(|m| (m.start(), m.end()))
            .collect();
        excluded.sort_by_key(|span| span.0);
        // The TypeScript's own search, not `binary_search_by`: an ocean's name inside braces overlaps the span of the braces,
        // and then the order of the probes decides the answer. `hi` is one past its `hi`.
        let is_excluded = |a: usize, b: usize| {
            let (mut lo, mut hi) = (0, excluded.len());
            while lo < hi {
                let mid = (lo + hi - 1) / 2;
                let (x, y) = excluded[mid];
                if y <= a {
                    lo = mid + 1;
                } else if x >= b {
                    hi = mid;
                } else {
                    return true;
                }
            }
            false
        };
        let has_marks = self.p.text_has_marks.find(text).is_some();
        let mut found: Vec<Found> = Vec::new();
        let mut add = |m: &Match, canon: Option<&Canon>| {
            if let Some(canon) = canon.filter(|_| !is_excluded(m.start(), m.end())) {
                found.extend(self.weigh(text, m.range(), canon, has_marks));
            }
        };
        for m in self.names.find_iter(text) {
            add(&m, self.by_spelling.get(&text[m.range()]));
        }
        for m in self.any.find_iter(text) {
            let key = self
                .by_marked_lower
                .get(&text::to_lower_case(&text[m.range()]));
            add(&m, key.and_then(|k| self.by_spelling.get(k)));
        }
        for m in self.folded.find_iter(text) {
            // Only a span with no mark at all: "hai phòng" is two rooms, never a city.
            let span = &text[m.range()];
            if self.unmarked(span) {
                add(&m, self.by_folded.get(&text::to_lower_case(span)));
            }
        }
        for m in self.p.numbered.find_iter(text) {
            let (Some(word), Some(number)) = (m.group(1), m.group(2)) else {
                continue;
            };
            let word = &text[word];
            // "Quận" and "District" need a space before the number; "Q." may be tight.
            let spaced = text[m.start() + word.len()..m.end()].contains(text::is_space);
            if !word.eq_ignore_ascii_case("q.") && !spaced {
                continue;
            }
            let n = &text[number];
            let (vi, en) = if text::to_lower_case(word) == "phường" {
                (format!("Phường {n}"), format!("Ward {n}"))
            } else {
                (format!("Quận {n}"), format!("District {n}"))
            };
            if !is_excluded(m.start(), m.end()) {
                found.push(Found {
                    start: m.start(),
                    end: m.end(),
                    id: vi.clone(),
                    vi,
                    en,
                });
            }
        }
        // Overlaps: keep the earliest, then the longest.
        found.sort_by(|a, b| a.start.cmp(&b.start).then(b.end.cmp(&a.end)));
        let mut out: Vec<Found> = Vec::new();
        for f in found {
            if out.last().is_none_or(|last| f.start >= last.end) {
                out.push(f);
            }
        }
        out
    }

    fn place_only(&self, raw: &str, target: &str) -> Option<String> {
        let s = text::nfc(raw);
        let found = self.find(&s);
        let first = found.first()?;
        // A name that is also something else is a place on its own only with an administrative word.
        if found.len() == 1 {
            let span = &s[first.start..first.end];
            let no_admin = first.vi == first.id
                && ![" District", " City", " Province"]
                    .iter()
                    .any(|end| first.en.ends_with(end));
            if no_admin
                && (self.data.ambiguous.contains(&first.id)
                    || (self.unmarked(span) && self.data.ambiguous_unmarked.contains(&first.id))
                    || starts_district(span))
            {
                return None;
            }
        }
        if found.iter().all(|f| starts_district(&s[f.start..f.end])) {
            return None;
        }
        let mut out = String::new();
        let mut last = 0;
        for f in &found {
            let gap = &s[last..f.start];
            if self.p.letter_or_number.find(gap).is_some() {
                return None;
            }
            // An unmarked name gets its marks only when its letters have one reading.
            let numbered = ["Quận ", "Phường "].iter().any(|word| {
                f.id.strip_prefix(word)
                    .is_some_and(|n| n.starts_with(|c: char| c.is_ascii_digit()))
            });
            if target == "vi"
                && self.unmarked(&s[f.start..f.end])
                && !numbered
                && !self.data.one_reading_vi.contains(&f.id)
            {
                return None;
            }
            out.push_str(gap);
            out.push_str(if target == "vi" { &f.vi } else { &f.en });
            last = f.end;
        }
        let tail = &s[last..];
        if self.p.letter_or_number.find(tail).is_some() {
            return None;
        }
        out.push_str(tail);
        Some(out)
    }
}

/// A text that is nothing but place names and punctuation, spelled for `target` with no engine; `None` for any other text.
#[must_use]
pub fn place_only_translation(text: &str, target: &str) -> Option<String> {
    // A location line is short; a description never is place-only, and is not scanned.
    if (target != "en" && target != "vi") || text::utf16_len(text) > 120 {
        return None;
    }
    PLACES.as_ref()?.place_only(text, target)
}

/// Does this text name a place? No cap: no request's text is to be given to it uncapped.
#[must_use]
pub fn has_place_name(text: &str) -> bool {
    PLACES
        .as_ref()
        .is_some_and(|p| !p.find(&text::nfc(text)).is_empty())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use serde_json::{Value, json};

    use super::*;

    /// One case a line: the text, what `findPlaces` found (UTF-16 offsets in the NFC text), then `placeOnlyTranslation`
    /// in English and Vietnamese.
    const RECORDED: [&str; 4] = [
        include_str!("../tests/fixtures/shared-lib_i18n-1-places-1.jsonl"),
        include_str!("../tests/fixtures/shared-lib_i18n-1-places-2.jsonl"),
        include_str!("../tests/fixtures/shared-lib_i18n-1-places-3.jsonl"),
        include_str!("../tests/fixtures/shared-lib_i18n-1-places-4.jsonl"),
    ];

    /// An ocean's name and places inside one pair of braces: the spans that are no places overlap there.
    const OVERLAPPING: &str =
        include_str!("../tests/fixtures/shared-lib_i18n-1-places-overlap.jsonl");

    #[test]
    fn overlapping_exclusions_as_typescript() {
        assert_eq!(compare(OVERLAPPING.lines()), 250);
    }

    #[test]
    #[ignore = "needs the full recording in I18N_PLACES_OVERLAP_RECORDING"]
    fn full_overlapping_recording_as_typescript() {
        let path = std::env::var("I18N_PLACES_OVERLAP_RECORDING").unwrap();
        let recorded = std::fs::read_to_string(path).unwrap();
        assert_eq!(compare(recorded.lines()), 20_000);
    }

    #[test]
    fn answers_as_typescript() {
        let places = PLACES.as_ref().unwrap();
        assert_eq!(places.data.terms.len(), 138);
        assert_eq!(places.by_spelling.len(), 268);
        assert_eq!(places.by_folded.len(), 17);
        assert_eq!(places.by_marked_lower.len(), 28);
        let seen = compare(RECORDED.iter().flat_map(|file| file.lines()));
        assert_eq!(seen, 2500);
        assert_eq!(place_only_translation("Thủ Đức", "ko"), None);
    }

    fn compare<'a>(lines: impl Iterator<Item = &'a str>) -> usize {
        let places = PLACES.as_ref().unwrap();
        let mut seen = 0;
        let mut wrong = Vec::new();
        for line in lines {
            let c: Value = serde_json::from_str(line).unwrap();
            let s = c[0].as_str().unwrap();
            let nfc = text::nfc(s);
            let spans: Vec<Value> = places
                .find(&nfc)
                .iter()
                .map(|f| {
                    let at = |byte: usize| text::utf16_len(&nfc[..byte]);
                    json!([at(f.start), at(f.end), f.vi, f.en, f.id])
                })
                .collect();
            assert_eq!(has_place_name(s), !spans.is_empty(), "{s}");
            let got = json!([
                s,
                spans,
                place_only_translation(s, "en"),
                place_only_translation(s, "vi")
            ]);
            if got != c {
                wrong.push(format!("{c} got {got}"));
            }
            seen += 1;
        }
        assert!(
            wrong.is_empty(),
            "{} of {seen}: {:#?}",
            wrong.len(),
            &wrong[..wrong.len().min(15)]
        );
        seen
    }

    #[test]
    fn long_hostile_texts_end() {
        let started = std::time::Instant::now();
        assert!(has_place_name(&format!(
            "{}! Hòa Bình",
            "a".repeat(200_000)
        )));
        assert!(has_place_name(&format!(
            "{}{}",
            "Thái Bình Dương ".repeat(5000),
            "Thủ Đức ".repeat(5000)
        )));
        // A debug build: the bound only catches a quadratic or worse walk.
        assert!(started.elapsed().as_secs() < 60, "{:?}", started.elapsed());
    }
}
