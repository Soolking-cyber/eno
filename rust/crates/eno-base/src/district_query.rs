//! `src/lib/district-query.ts`; unit `shared:lib#11`, note `shared-lib-11.md`.
//!
//! A district typed into the search box becomes the district filter. The words alone decide, so that the feed, the counts, the
//! suggestions and the alerts read the same text in the same way. ⛔ The browser runs the TypeScript to split its chips: both must give one
//! answer. `queryChips` is the browser's and stays there.
//!
//! What is refused, and why, stands in the TypeScript: quantities ("7 triệu"), accents of another word ("quần 7"), a shorthand without a
//! word about a place to live ("Q7" is also a car), a surname before a name, two districts at once, and Thảo Điền, a ward.

#![warn(unused, clippy::all, clippy::todo)]

use std::{ops::Range, sync::LazyLock};

use indexmap::IndexMap;
use js_compat::text::{is_space, nfc, nfd, to_lower_case, trim, utf16_len};
use regress::Regex;
use serde::Deserialize;

/// The district that a search names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DistrictInference {
    /// What `?district=` takes.
    pub slug: &'static str,
    /// The words of the district as they were typed.
    pub phrase: String,
    /// The search without them; empty when nothing is left.
    pub rest: String,
}

/// An entry of `DISTRICTS`, the picker's list.
#[derive(Debug, Deserialize)]
pub struct District {
    pub slug: String,
    pub name: String,
    #[serde(rename = "nameEn")]
    pub name_en: String,
    /// `match`: how listings spell it. Only `all` has none.
    #[serde(rename = "match", default)]
    pub spellings: Vec<String>,
}

static DISTRICTS: LazyLock<Vec<District>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contract/listings-districts.json"))
        .inspect_err(|error| tracing::error!(%error, "listings-districts.json"))
        .unwrap_or_default()
});

/// `DISTRICTS`, in the picker's order, `all` first.
#[must_use]
pub fn districts() -> &'static [District] {
    &DISTRICTS
}

/// The entry of a slug, `all` included.
#[must_use]
pub fn district(slug: &str) -> Option<&'static District> {
    districts().iter().find(|d| d.slug == slug)
}

/// Text in lower case without accents, and for each of its bytes the character it came from.
struct Folded {
    text: String,
    map: Vec<usize>,
    chars: Vec<char>,
}

impl Folded {
    fn new(input: &str) -> Self {
        let chars: Vec<char> = nfc(input).chars().collect();
        let mut text = String::new();
        let mut map = Vec::new();
        for (i, c) in chars.iter().enumerate() {
            if is_space(*c) {
                text.push(' ');
            } else {
                let plain = nfd(&lower(*c));
                text.extend(plain.chars().filter(|c| !is_mark(*c)).map(|c| match c {
                    'đ' => 'd',
                    c => c,
                }));
            }
            map.resize(text.len(), i);
        }
        Self { text, map, chars }
    }

    /// The characters under a part of the text, which is not empty.
    fn under(&self, part: &Range<usize>) -> Range<usize> {
        let at = |byte: usize| self.map.get(byte).copied();
        let last = part.end.checked_sub(1).and_then(at);
        match (at(part.start), last) {
            (Some(first), Some(last)) => first..last + 1,
            _ => 0..0,
        }
    }

    fn original(&self, part: &Range<usize>) -> String {
        self.chars
            .get(self.under(part))
            .unwrap_or_default()
            .iter()
            .collect()
    }
}

fn lower(c: char) -> String {
    to_lower_case(c.encode_utf8(&mut [0; 4]))
}

fn is_mark(c: char) -> bool {
    ('\u{300}'..='\u{36f}').contains(&c)
}

/// A letter's base and its accents; `đ` is `d` with a stroke.
fn decompose(c: char) -> (Option<char>, Vec<char>) {
    let lower = lower(c);
    if lower == "đ" {
        return (Some('d'), vec!['đ']);
    }
    let apart = nfd(&lower);
    let mut apart = apart.chars();
    (apart.next(), apart.collect())
}

/// Can `typed` be a spelling of `target`, perhaps with fewer accents? White space and dots do not count.
fn accents_compatible(typed: &str, target: &str) -> bool {
    let letters = |s: &str| -> Vec<char> {
        let kept = |c: &char| !is_space(*c) && *c != '.';
        nfc(s).chars().filter(kept).collect()
    };
    let (typed, target) = (letters(typed), letters(target));
    typed.len() == target.len()
        && typed.iter().zip(&target).all(|(typed, target)| {
            let (typed, typed_marks) = decompose(*typed);
            let (target, target_marks) = decompose(*target);
            typed == target && typed_marks.iter().all(|mark| target_marks.contains(mark))
        })
}

fn accents(s: &str) -> usize {
    s.chars().filter(|c| !decompose(*c).1.is_empty()).count()
}

fn has_accent(s: &str) -> bool {
    accents(s) > 0
}

/// Every run of white space one space, in text that is folded or in lists.
fn single_spaced(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if !is_space(c) {
            out.push(c);
        } else if !out.ends_with(' ') {
            out.push(' ');
        }
    }
    out
}

fn fold_plain(s: &str) -> String {
    trim(&single_spaced(&Folded::new(s).text)).to_owned()
}

/// Every spelling of `inner` is one of `outer`'s: d2 within thu-duc.
fn narrows(inner: &str, outer: &str) -> bool {
    let of = |slug| district(slug).map_or(&[][..], |d| &d.spellings);
    let (inner, outer) = (of(inner), of(outer));
    !inner.is_empty() && inner.iter().all(|m| outer.contains(m))
}

/// The one district that several phrases name; a part named beside its whole wins. None when they are two places.
fn innermost(slugs: &[&'static str]) -> Option<&'static str> {
    let within_all = |s: &&&'static str| slugs.iter().all(|o| o == *s || narrows(s, o));
    slugs.iter().find(within_all).copied()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Words {
    surnames: Vec<String>,
    /// Folded: those that are no other word without their accents.
    bare_surnames: Vec<String>,
    /// Folded: names that are ordinary words without their accents.
    ambiguous_names: Vec<String>,
    place_words: Vec<String>,
    /// In these a word of `place_words` means something else.
    not_place_compounds: Vec<String>,
}

struct Name {
    slug: &'static str,
    /// The spelling with the most accents.
    target: &'static str,
}

/// Folded word to its spelling.
type Targets = IndexMap<String, String>;

struct Reader {
    /// `d7` at 7.
    numbered: IndexMap<u32, &'static str>,
    /// By folded name.
    named: IndexMap<String, Name>,
    ambiguous_names: Vec<String>,
    surnames: Targets,
    bare_surnames: Vec<String>,
    places: Targets,
    not_places: Targets,

    quantity_after: Regex,
    numbered_re: Regex,
    named_re: Regex,
    city_re: Regex,
    preposition_before: Regex,
    word_before: Regex,
    place_re: Regex,
    not_place_re: Regex,
    room_count_re: Regex,
    shorthand_brands: Regex,
    /// Pattern and replacement, in turn.
    tidy: Vec<(Regex, &'static str)>,
}

/// The longest first, a space for any white space.
fn alternation<'a>(keys: impl Iterator<Item = &'a String>) -> String {
    let mut keys: Vec<&String> = keys.collect();
    keys.sort_by_key(|key| std::cmp::Reverse(key.len()));
    let keys: Vec<String> = keys.iter().map(|key| key.replace(' ', r"\s+")).collect();
    keys.join("|")
}

fn targets(words: Vec<String>) -> Targets {
    words.into_iter().map(|w| (fold_plain(&w), w)).collect()
}

fn numbered() -> IndexMap<u32, &'static str> {
    let mut spellers: IndexMap<u32, Vec<&'static str>> = IndexMap::new();
    for d in districts() {
        for m in &d.spellings {
            let number = ["Quận ", "District "]
                .iter()
                .find_map(|word| m.strip_prefix(word))
                .and_then(|n| n.parse().ok());
            if let Some(number) = number {
                spellers.entry(number).or_default().push(&d.slug);
            }
        }
    }
    let narrowest = |slugs: Vec<&'static str>| innermost(&slugs).or(slugs.first().copied());
    spellers
        .into_iter()
        .filter_map(|(n, slugs)| Some((n, narrowest(slugs)?)))
        .collect()
}

fn named() -> IndexMap<String, Name> {
    let mut named: IndexMap<String, Name> = IndexMap::new();
    for d in districts() {
        for target in &d.spellings {
            if target.contains(|c: char| c.is_ascii_digit()) {
                continue;
            }
            let key = fold_plain(target);
            // A ward: as text it finds its own listings, the district would add all others.
            if key == "thao dien" {
                continue;
            }
            if named
                .get(&key)
                .is_none_or(|had| accents(target) > accents(had.target))
            {
                let slug = &d.slug;
                named.insert(key, Name { slug, target });
            }
        }
    }
    named
}

impl Reader {
    fn new() -> Result<Self, String> {
        let words: Words =
            serde_json::from_str(include_str!("../../../contract/district-words.json"))
                .map_err(|error| error.to_string())?;
        let re = |pattern: &str| Regex::new(pattern).map_err(|error| error.to_string());
        let whole = |p: String| format!("(^|[^a-z0-9])({p})(?![a-z0-9])");
        let named = named();
        let places = targets(words.place_words);
        let not_places = targets(words.not_place_compounds);
        Ok(Self {
            numbered: numbered(),
            ambiguous_names: words.ambiguous_names,
            surnames: targets(words.surnames),
            bare_surnames: words.bare_surnames,
            quantity_after: re(
                r"^(?:[.,]\d|\s*(?:trieu|tr|ty|ti|k|m2|km|cm|mm|m|kg|g|gb|tb|mb|inch|tuoi|x|%)(?![a-z0-9]))",
            )?,
            numbered_re: re(
                r"(^|[^a-z0-9])(quan|district|dist|q|d)(\s*\.\s*|\s*)(\d{1,2})(?![0-9a-z])",
            )?,
            named_re: re(&format!(
                r"(^|[^a-z0-9])(?:(quan|huyen|thanh\s+pho|tp|q|h)(\s*\.\s*|\s+))?({})(\s+(?:district|dist|city))?(?![a-z0-9])",
                alternation(named.keys())
            ))?,
            city_re: re(
                r"(^|[^a-z0-9])((?:thanh\s+pho|tp)\s*\.?\s*)?(ho\s+chi\s+minh(?:\s+city)?|hcmc|hcm|sai\s*gon|tphcm)(?![a-z0-9])",
            )?,
            preposition_before: re(
                r"(^|\s)(o|tai|in|at|near|around|gan|quanh|khu\s+vuc|khu)\s*[,.]?\s*$",
            )?,
            word_before: re(r"(^|[^a-z0-9])([a-z]+)\s+$")?,
            place_re: re(&whole(alternation(places.keys())))?,
            not_place_re: re(&whole(alternation(not_places.keys())))?,
            room_count_re: re(r"(^|[^a-z0-9])\d+\s*(?:pn|br|bed|bedroom|wc|phong\s+ngu)(?![a-z])")?,
            shorthand_brands: re(
                r"(^|[^a-z0-9])(?:audi|lg|nikon|roborock|dreame|torras|zhiyun|huawei|edifier)(?![a-z0-9])",
            )?,
            tidy: vec![
                (re(r"\(\s*\)")?, " "),
                (re(r"\s+")?, " "),
                (re(r"\s+([,;:])")?, "$1"),
                (re(r"([,;:])(\s*[,;:])+")?, "$1"),
                (re(r"^[\s,;:·|/\\\-–—.]+")?, ""),
                (re(r"[\s,;:·|/\\\-–—(]+$")?, ""),
            ],
            named,
            places,
            not_places,
        })
    }

    /// The word before `start` is a surname, so what follows is the name of a person or a street.
    fn after_surname(&self, f: &Folded, start: usize) -> bool {
        let Some(word) = f.text.get(..start).and_then(|before| {
            let found = self.word_before.find(before)?;
            found.group(2)
        }) else {
            return false;
        };
        let key = f.text.get(word.clone()).unwrap_or_default();
        let Some(target) = self.surnames.get(key) else {
            return false;
        };
        let typed = f.original(&word);
        accents_compatible(&typed, target)
            && (has_accent(&typed) || self.bare_surnames.iter().any(|bare| bare == key))
    }

    /// The words of `list` in `text`, which `pattern` finds and whose accents fit. `text` is `f.text`, or a masked copy as long.
    fn words_in<'a>(
        f: &'a Folded,
        text: &'a str,
        pattern: &'a Regex,
        list: &'a Targets,
    ) -> impl Iterator<Item = Range<usize>> + 'a {
        pattern.find_iter(text).filter_map(|m| {
            let word = m.group(2)?;
            let target = list.get(&single_spaced(text.get(word.clone())?))?;
            accents_compatible(&f.original(&word), target).then_some(word)
        })
    }

    /// Do these words speak of somewhere to live?
    fn has_place_context(&self, rest: &str) -> bool {
        let f = Folded::new(rest);
        if self.room_count_re.find(&f.text).is_some() {
            return true;
        }
        let mut text = f.text.clone();
        for word in Self::words_in(&f, &f.text, &self.not_place_re, &self.not_places) {
            text.replace_range(word.clone(), &" ".repeat(word.len()));
        }
        Self::words_in(&f, &text, &self.place_re, &self.places)
            .next()
            .is_some()
    }

    fn numbered_spans(&self, f: &Folded, spans: &mut Vec<Span>) {
        for m in self.numbered_re.find_iter(&f.text) {
            let (Some(prefix), Some(sep), Some(digits)) = (m.group(2), m.group(3), m.group(4))
            else {
                continue;
            };
            let part = |at: &Range<usize>| f.text.get(at.clone()).unwrap_or_default();
            if self
                .quantity_after
                .find(part(&(m.end()..f.text.len())))
                .is_some()
            {
                continue;
            }
            let number = part(&digits).parse().ok();
            let Some(slug) = number.and_then(|n: u32| self.numbered.get(&n)) else {
                continue;
            };
            let (word, sep) = (part(&prefix), part(&sep));
            // A lone d with a space is too often the đồng sign or an initial.
            if word == "d" && sep.contains(' ') {
                continue;
            }
            let typed = f.original(&prefix);
            let another_word = if word == "quan" {
                !accents_compatible(&typed, "quận")
            } else {
                has_accent(&typed)
            };
            if another_word {
                continue;
            }
            spans.push(Span {
                at: prefix.start..m.end(),
                slug: Some(slug),
                // "Q.7" is how an address is written, "Q7" may be a product.
                needs_context: word == "d" || word == "q" && !sep.contains('.'),
            });
        }
    }

    fn named_spans(&self, f: &Folded, spans: &mut Vec<Span>) {
        for m in self.named_re.find_iter(&f.text) {
            let (Some(lead), Some(name)) = (m.group(1), m.group(4)) else {
                continue;
            };
            let part = |at: &Range<usize>| f.text.get(at.clone()).unwrap_or_default();
            let key = single_spaced(part(&name));
            let Some(entry) = self.named.get(&key) else {
                continue;
            };
            let typed = f.original(&name);
            if !accents_compatible(&typed, entry.target) {
                continue;
            }
            let prefix = m.group(2);
            if let Some(prefix) = &prefix {
                let target = match part(prefix) {
                    "quan" => "quận",
                    "huyen" => "huyện",
                    word @ ("tp" | "q" | "h") => word,
                    _ => "thành phố",
                };
                let dotted = m.group(3).is_some_and(|sep| part(&sep).contains('.'));
                if !accents_compatible(&f.original(prefix), target) || target == "h" && !dotted {
                    continue;
                }
            } else if self.after_surname(f, lead.end) {
                continue;
            }
            let confident = prefix.is_some()
                || m.group(5).is_some()
                || has_accent(&typed)
                || !self.ambiguous_names.contains(&key);
            spans.push(Span {
                at: lead.end..m.end(),
                slug: Some(entry.slug),
                needs_context: !confident,
            });
        }
    }

    /// Where the preposition right before a district begins, or the district itself.
    fn with_preposition(&self, f: &Folded, start: usize) -> usize {
        let word = f
            .text
            .get(..start)
            .and_then(|before| self.preposition_before.find(before)?.group(2));
        let Some(word) = word else {
            return start;
        };
        let plain = single_spaced(f.text.get(word.clone()).unwrap_or_default());
        let target = match plain.as_str() {
            "o" => "ở",
            "tai" => "tại",
            "gan" => "gần",
            "khu vuc" => "khu vực",
            other => other,
        };
        if accents_compatible(&f.original(&word), target) {
            word.start
        } else {
            start
        }
    }

    /// Without the white space and the punctuation that a phrase leaves behind.
    fn tidy(&self, s: &str) -> String {
        let mut s = s.to_owned();
        for (pattern, with) in &self.tidy {
            s = pattern.replace_all(&s, with);
        }
        trim(&s).to_owned()
    }

    fn infer(&self, q: &str) -> Option<DistrictInference> {
        let raw = trim(q);
        if raw.is_empty() || utf16_len(raw) > 200 {
            return None;
        }
        let f = Folded::new(raw);
        let mut spans = Vec::new();
        self.numbered_spans(&f, &mut spans);
        self.named_spans(&f, &mut spans);
        let slugs: Vec<&'static str> = spans.iter().filter_map(|s| s.slug).collect();
        let slug = innermost(&slugs)?;
        let needs_context = spans.iter().all(|s| s.needs_context);

        // The city's name says nothing more beside a district.
        for m in self.city_re.find_iter(&f.text) {
            spans.push(Span {
                at: m.group(1).map_or(m.start(), |lead| lead.end)..m.end(),
                slug: None,
                needs_context: false,
            });
        }
        spans.sort_by_key(|s| s.at.start);
        let mut keep = vec![true; f.chars.len()];
        for s in &spans {
            let from = match s.slug {
                Some(_) => self.with_preposition(&f, s.at.start),
                None => s.at.start,
            };
            if let Some(gone) = keep.get_mut(f.under(&(from..s.at.end))) {
                gone.fill(false);
            }
        }
        let kept = f.chars.iter().zip(&keep).filter(|(_, keep)| **keep);
        let rest = self.tidy(&kept.map(|(c, _)| *c).collect::<String>());
        if needs_context
            && (!self.has_place_context(&rest)
                || self.shorthand_brands.find(&fold_plain(&rest)).is_some())
        {
            return None;
        }
        let answered = spans.iter().find(|s| s.slug == Some(slug))?;
        Some(DistrictInference {
            slug,
            phrase: trim(&f.original(&answered.at)).to_owned(),
            rest,
        })
    }
}

/// Words that name a district, or the city when there is no slug.
struct Span {
    /// In the folded text, never empty.
    at: Range<usize>,
    slug: Option<&'static str>,
    /// Counts only beside words about a place to live.
    needs_context: bool,
}

static READER: LazyLock<Option<Reader>> = LazyLock::new(|| {
    Reader::new()
        .inspect_err(|error| tracing::error!(%error, "district-query"))
        .ok()
});

fn has_place_context(rest: &str) -> bool {
    READER.as_ref().is_some_and(|r| r.has_place_context(rest))
}

fn has_digit(s: &str) -> bool {
    s.contains(|c: char| c.is_ascii_digit())
}

/// `inferDistrictFromQuery`
#[must_use]
pub fn infer_district_from_query(q: Option<&str>) -> Option<DistrictInference> {
    READER.as_ref()?.infer(q?)
}

/// Nothing but the district, or the district beside words about somewhere to live. The other shape is a district beside a product.
#[must_use]
pub fn is_place_search(i: &DistrictInference) -> bool {
    i.rest.is_empty() || has_place_context(&i.rest)
}

/// Whether a chosen district takes this phrase out of the words: only a numbered one. A name stays, it may be a product's.
#[must_use]
pub fn stripped_under_explicit_district(i: &DistrictInference) -> bool {
    has_digit(&i.phrase)
}

/// Whether the plain words may answer when the district finds nothing. Not for a lone number, whose word is in every listing of the city,
/// and not beside words about somewhere to live.
#[must_use]
pub fn has_plain_text_fallback(i: &DistrictInference) -> bool {
    if i.rest.is_empty() {
        !has_digit(&i.phrase)
    } else {
        !has_place_context(&i.rest)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // a test that cannot read its recording fails
mod tests {
    use super::*;

    type Case = (String, Option<(String, String, String, bool, bool, bool)>);

    /// Recorded by `w/shared-lib-11/oracle/query.ts`, a line for each search.
    fn check(lines: &str) -> usize {
        let mut wrong = Vec::new();
        let mut checked = 0;
        for line in lines.lines() {
            let (q, want): Case = serde_json::from_str(line).unwrap();
            let got = infer_district_from_query(Some(&q)).map(|i| {
                let judged = (
                    is_place_search(&i),
                    stripped_under_explicit_district(&i),
                    has_plain_text_fallback(&i),
                );
                let slug = i.slug.to_owned();
                (slug, i.phrase, i.rest, judged.0, judged.1, judged.2)
            });
            if got != want {
                wrong.push(format!("{q:?}\n  got  {got:?}\n  want {want:?}"));
            }
            checked += 1;
        }
        let first = &wrong[..wrong.len().min(10)];
        assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), first.join("\n"));
        checked
    }

    #[test]
    fn as_in_typescript() {
        let cases = include_str!("../tests/fixtures/shared-lib-11-query.jsonl");
        assert!(check(cases) > 1000);
        assert_eq!(infer_district_from_query(None), None);
    }

    /// `SHARED_LIB_11_QUERY`: `oracle/full/query.jsonl.gz`, unpacked.
    #[test]
    #[ignore = "needs the full recording in SHARED_LIB_11_QUERY"]
    fn the_full_recording_as_in_typescript() {
        let path = std::env::var("SHARED_LIB_11_QUERY").unwrap();
        assert!(check(&std::fs::read_to_string(path).unwrap()) > 59_000);
    }

    /// The patterns try again from many places; the 200 characters keep that small.
    #[test]
    fn hostile_text_is_read_at_once() {
        let started = std::time::Instant::now();
        let gap = " ".repeat(190);
        for q in [
            format!("q{gap}x"),
            format!("thanh{gap}x"),
            format!("ở{gap}q7"),
            format!("a{gap}quận 7"),
            "q . ".repeat(50),
            "thanh pho ".repeat(20),
            "o ".repeat(96) + "quận 7",
            "quận 7,".repeat(28),
            ", ".repeat(96) + "quận 7",
            "1".repeat(190) + " q7",
        ] {
            assert!(utf16_len(&q) <= 200);
            let _ = infer_district_from_query(Some(&q));
        }
        assert!(started.elapsed().as_secs() < 3, "{:?}", started.elapsed());
    }

    #[test]
    fn every_district_is_found_by_its_own_names() {
        assert_eq!(districts().len(), 25);
        for d in districts().iter().filter(|d| d.slug != "all") {
            for name in [&d.name, &d.name_en] {
                let found = infer_district_from_query(Some(name)).unwrap();
                assert_eq!(found.slug, d.slug, "{name}");
            }
        }
    }

    /// [`innermost`] and the numbers stand on this: two entries that share a spelling lie one within the other.
    #[test]
    fn entries_with_a_common_spelling_are_nested() {
        for a in districts() {
            for b in districts() {
                if a.spellings.iter().any(|m| b.spellings.contains(m)) {
                    assert!(narrows(&a.slug, &b.slug) || narrows(&b.slug, &a.slug));
                }
            }
        }
        assert!(!narrows("nowhere", "d1") && !narrows("all", "d1"));
        assert_eq!(READER.as_ref().unwrap().numbered.len(), 12);
    }
}
