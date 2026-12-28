//! `src/lib/teachers/search-floor.ts`; unit `shared:lib/teachers#10`, note `shared-lib_teachers-10.md`.
//!
//! Whether search engines may have a teacher's profile. The page, the sitemap and the storefront all ask [`teacher_search_verdict`], so
//! that no submitted address says `noindex`.

#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use js_compat::text::{is_space, trim};
use regress::Regex;

use crate::teachers_search_words::{Script, cuts_by_cost, cuts_by_lookahead};

/// Words about oneself that make a page worth finding. A public video does too.
pub const ABOUT_WORDS_FLOOR: usize = 30;

struct Letters {
    any: Regex,
    letter_or_number: Regex,
    /// The scripts written without spaces between words. Korean has them.
    unspaced: Regex,
    digit: Regex,
    mark: Regex,
    han_kana: Regex,
    han: Regex,
    kana: Regex,
    hangul: Regex,
    thai: Regex,
    lao: Regex,
    khmer: Regex,
    myanmar: Regex,
}

/// `None` only if one does not compile, and a test says they do.
static LETTERS: LazyLock<Option<Letters>> = LazyLock::new(|| {
    let re = |source: &str| Regex::with_flags(source, "u").ok();
    Some(Letters {
        any: re(r"\p{L}")?,
        letter_or_number: re(r"[\p{L}\p{N}]")?,
        unspaced: re(
            r"[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Thai}\p{Script=Lao}\p{Script=Khmer}\p{Script=Myanmar}]",
        )?,
        digit: re(r"\p{Nd}")?,
        // The signs that show nothing go with the letter before them too, but for U+200B.
        mark: re(
            r"[\p{M}\xad\u061c\u180e\u200c-\u200f\u202a-\u202e\u2060-\u2064\u2066-\u206f\uff9e\uff9f]",
        )?,
        han_kana: re(
            r"[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\u3031-\u3035\u309b\u309c\u30a0\u30fc\uff70]",
        )?,
        han: re(r"\p{Script=Han}")?,
        kana: re(r"[\p{Script=Katakana}\u3031-\u3035\u309b\u309c\u30a0\u30fc\uff70]")?,
        hangul: re(r"\p{Script=Hangul}")?,
        thai: re(r"\p{Script=Thai}")?,
        lao: re(r"\p{Script=Lao}")?,
        khmer: re(r"\p{Script=Khmer}")?,
        myanmar: re(r"\p{Script=Myanmar}")?,
    })
});

fn has(which: impl Fn(&Letters) -> &Regex, text: &str) -> bool {
    LETTERS
        .as_ref()
        .is_some_and(|letters| which(letters).find(text).is_some())
}

/// What a character is to the rules that cut words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Letter,
    /// A letter of a script whose words only a word list can tell apart.
    Listed(Script),
    HanKana,
    Hangul,
    Digit,
    Underscore,
    /// Between two letters or two digits it cuts nothing.
    Point,
    /// The same between letters only,
    Dot,
    /// and between digits only.
    Comma,
    Other,
}

impl Kind {
    fn of(l: &Letters, c: char) -> Self {
        let mut buffer = [0; 4];
        let text = c.encode_utf8(&mut buffer);
        let is = |re: &Regex| re.find(text).is_some();
        match c {
            '_'
            | '\u{203f}'
            | '\u{2040}'
            | '\u{2054}'
            | '\u{fe33}'
            | '\u{fe34}'
            | '\u{fe4d}'..='\u{fe4f}'
            | '\u{ff3f}' => Self::Underscore,
            '.' | '\'' | '‘' | '’' | '\u{2024}' | '\u{fe52}' | '\u{ff07}' | '\u{ff0e}' => {
                Self::Point
            }
            '·' | '\u{387}' | '\u{55f}' | '\u{5f4}' | '\u{2027}' | '\u{fe13}' => Self::Dot,
            ',' | ';' | '\u{37e}' | '\u{589}' | '\u{60c}' | '\u{60d}' | '\u{66c}' | '\u{7f8}'
            | '\u{2044}' | '\u{fe50}' | '\u{fe54}' | '\u{ff0c}' | '\u{ff1b}' => Self::Comma,
            _ if c.is_ascii_alphabetic() => Self::Letter,
            _ if c.is_ascii() && !c.is_ascii_digit() => Self::Other,
            _ if is(&l.digit) => Self::Digit,
            _ if is(&l.han_kana) => Self::HanKana,
            _ if !is(&l.letter_or_number) => Self::Other,
            // "½" and "²" are numbers and no words; "Ⅳ" is one.
            _ if !is(&l.any) && !matches!(c, '\u{16ee}'..='\u{16f0}' | '\u{2160}'..='\u{2188}') => {
                Self::Other
            }
            _ if is(&l.thai) => Self::Listed(Script::Thai),
            _ if is(&l.lao) => Self::Listed(Script::Lao),
            _ if is(&l.khmer) => Self::Listed(Script::Khmer),
            _ if is(&l.myanmar) => Self::Listed(Script::Myanmar),
            _ if is(&l.hangul) => Self::Hangul,
            _ => Self::Letter,
        }
    }

    const fn letter(self) -> bool {
        matches!(self, Self::Letter | Self::Listed(_))
    }

    /// Whether neighbours of this kind are looked at together.
    const fn runs(self) -> bool {
        !matches!(self, Self::Point | Self::Dot | Self::Comma | Self::Other)
    }
}

/// A run in stretches of one kind, each with the marks on its letters.
fn stretches<'a>(l: &Letters, run: &'a str) -> Vec<(Kind, &'a str)> {
    let mut found: Vec<(Kind, usize)> = Vec::new();
    let mut after_mark = false;
    let mut last = '\0';
    let kana = |c: char| l.kana.find(c.encode_utf8(&mut [0; 4])).is_some();
    for (at, c) in run.char_indices() {
        if !c.is_ascii() && l.mark.find(c.encode_utf8(&mut [0; 4])).is_some() {
            if found.is_empty() {
                found.push((Kind::Other, at));
            }
            after_mark = true;
            continue;
        }
        let kind = Kind::of(l, c);
        let goes_on = found.last().is_some_and(|(last, _)| *last == kind)
            && kind.runs()
            // After a mark only Katakana goes on with Katakana.
            && !(after_mark
                && (kind == Kind::Hangul
                    || kind == Kind::HanKana && !(kana(last) && kana(c))));
        if !goes_on {
            found.push((kind, at));
        }
        after_mark = false;
        last = c;
    }
    let ends = found.iter().skip(1).map(|(_, at)| *at);
    let ends: Vec<usize> = ends.chain([run.len()]).collect();
    let cut = |((kind, from), to): ((Kind, usize), usize)| (kind, &run[from..to]);
    found.into_iter().zip(ends).map(cut).collect()
}

/// The cuts the word lists make: in each part of the stretch that `inside` keeps together.
fn cuts(text: &str, inside: impl Fn(char) -> bool, count: impl Fn(&[char]) -> usize) -> usize {
    let letters: Vec<char> = text.chars().collect();
    letters.split(|c| !inside(*c)).map(count).sum()
}

/// `Intl.Segmenter` as Bun has it, for a run with a script written without spaces. The rules are ICU's: "ครูIELTS" is one word, "老师IELTS" is two.
fn mixed_words(l: &Letters, run: &str) -> usize {
    let is = |re: &Regex, c: char| re.find(c.encode_utf8(&mut [0; 4])).is_some();
    let stretches = stretches(l, run);
    let kind_at = |i: Option<usize>| i.and_then(|i| stretches.get(i)).map(|(kind, _)| *kind);
    let is_kana = |c: Option<char>| c.is_some_and(|c| is(&l.kana, c));
    let mut count = 0;
    // Whether the next letter or digit belongs to the word before it.
    let mut open = false;
    for (i, (kind, text)) in stretches.iter().enumerate() {
        let (before, after) = (kind_at(i.checked_sub(1)), kind_at(Some(i + 1)));
        let between = |what: fn(Kind) -> bool| before.is_some_and(what) && after.is_some_and(what);
        let mut letters = text.chars().filter(|c| !is(&l.mark, *c));
        match kind {
            Kind::HanKana => {
                let (first, second) = (letters.next(), letters.next());
                let last = letters.next_back().or(second).or(first);
                // A repeat mark or a part of a sign, all alone, is no word.
                let nothing = second.is_none()
                    && first.is_some_and(|c| {
                        matches!(c, '々' | '〻' | '\u{16fe3}')
                            || is(&l.han, c) && !is(&l.letter_or_number, c)
                    });
                let goes_on = open && before == Some(Kind::Underscore) && is_kana(first);
                let listed = |c: char| {
                    matches!(c, '\u{ff9e}' | '\u{ff9f}')
                        || is(&l.han_kana, c)
                            && !matches!(
                                c,
                                '\u{3031}'..='\u{3035}' | '\u{309b}' | '\u{309c}' | '\u{30a0}'
                            )
                };
                count += usize::from(!nothing && !goes_on) + cuts(text, listed, cuts_by_cost);
                open = after == Some(Kind::Underscore) && is_kana(last);
            }
            Kind::Hangul => {
                // ICU takes a syllable with an accent for no word.
                count += usize::from(!text.chars().any(|c| is(&l.mark, c)));
                open = false;
            }
            Kind::Letter | Kind::Digit => {
                count += usize::from(!open);
                open = true;
            }
            Kind::Listed(script) => {
                let own = match script {
                    Script::Thai => &l.thai,
                    Script::Lao => &l.lao,
                    Script::Khmer => &l.khmer,
                    Script::Myanmar => &l.myanmar,
                };
                let mark = |c: char| is(&l.mark, c);
                let found = |part: &[char]| cuts_by_lookahead(*script, part, mark);
                // A mark of this script on a digit before it is looked up with the letters.
                let digits = i.checked_sub(1).and_then(|i| stretches.get(i));
                let digits = digits.map_or("", |(_, before)| *before);
                let marks = digits.trim_end_matches(|c| is(own, c) && mark(c));
                let marks = digits.get(marks.len()..).filter(|_| open).unwrap_or("");
                let together = format!("{marks}{text}");
                count += usize::from(!open) + cuts(&together, |c| is(own, c), found);
                open = true;
            }
            Kind::Underscore => {
                let joins = after.is_some_and(|kind| kind.letter() || kind == Kind::Digit);
                // "__" is a word all alone.
                if !open && (joins || letters.nth(1).is_some()) {
                    count += 1;
                    open = true;
                }
            }
            Kind::Point => {
                open = open && (between(Kind::letter) || between(|kind| kind == Kind::Digit));
            }
            Kind::Dot => open = open && between(Kind::letter),
            Kind::Comma => open = open && between(|kind| kind == Kind::Digit),
            Kind::Other => open = false,
        }
    }
    count
}

/// Words as a reader counts them: "5-10" is one, "•" is none, and Chinese is cut with a word list.
#[must_use]
pub fn word_count(t: Option<&str>) -> usize {
    let count = |run: &str| {
        if run.is_ascii() {
            return usize::from(run.bytes().any(|b| b.is_ascii_alphanumeric()));
        }
        if !has(|l| &l.letter_or_number, run) {
            0
        } else if has(|l| &l.unspaced, run) {
            LETTERS.as_ref().map_or(1, |l| mixed_words(l, run))
        } else {
            1
        }
    };
    t.unwrap_or_default().split(is_space).map(count).sum()
}

/// A name that hides the person ("Jo**"), or holds no letter at all.
#[must_use]
pub fn is_masked_name(n: Option<&str>) -> bool {
    let name = trim(n.unwrap_or_default());
    name.contains('*') || !has(|l| &l.any, name)
}

/// The video everybody may see: none when the teacher sends it on request. An empty address is kept as it is.
#[must_use]
pub fn teacher_public_video<'a>(
    on_request: Option<bool>,
    tp_url: Option<&'a str>,
    listing: Option<&'a str>,
) -> Option<&'a str> {
    if on_request == Some(true) {
        None
    } else {
        tp_url.or(listing)
    }
}

/// `teacherSearchFacts`; `public_video` is [`teacher_public_video`]'s answer.
#[derive(Clone, Copy, Debug)]
pub struct SearchFacts<'a> {
    pub name: &'a str,
    pub bio: Option<&'a str>,
    pub public_video: Option<&'a str>,
    pub hide_from_search: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchReason {
    NoProfile,
    MaskedName,
    OptedOut,
    Thin,
}

impl SearchReason {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NoProfile => "no-profile",
            Self::MaskedName => "masked-name",
            Self::OptedOut => "opted-out",
            Self::Thin => "thin",
        }
    }
}

/// `Ok`: search engines may have the page. Else it says `noindex, follow` (`teacherRobots`).
///
/// # Errors
/// The first reason that keeps it out.
pub fn teacher_search_verdict(f: Option<&SearchFacts<'_>>) -> Result<(), SearchReason> {
    let facts = f.ok_or(SearchReason::NoProfile)?;
    if is_masked_name(Some(facts.name)) {
        Err(SearchReason::MaskedName)
    } else if facts.hide_from_search == Some(true) {
        Err(SearchReason::OptedOut)
    } else if facts.public_video.is_some_and(|url| !url.is_empty())
        || word_count(facts.bio) >= ABOUT_WORDS_FLOOR
    {
        Ok(())
    } else {
        Err(SearchReason::Thin)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    /// `oracle/pure.ts` recorded them. With `TEACHERS_10_FULL` (a folder) the whole recording, unpacked.
    fn recorded() -> Value {
        let text = std::env::var("TEACHERS_10_FULL").map_or_else(
            |_| include_str!("../tests/fixtures/shared-lib_teachers-10-floor.json").to_owned(),
            |folder| std::fs::read_to_string(format!("{folder}/floor.json")).unwrap(),
        );
        // Half an emoji is U+FFFD in Rust (decision 24).
        serde_json::from_str(&js_compat::json::mend_surrogates(&text)).unwrap()
    }

    #[test]
    fn counts_and_names_as_the_typescript() {
        assert!(LETTERS.is_some());
        let cases = recorded();
        let mut wrong = Vec::new();
        for case in cases["words"].as_array().unwrap() {
            let count = word_count(case[0].as_str());
            if json!(count) != case[1] {
                wrong.push(format!("{case}: {count}"));
            }
            assert_eq!(is_masked_name(case[0].as_str()), case[2], "{case}");
        }
        let some: Vec<_> = wrong.iter().take(40).collect();
        assert!(wrong.is_empty(), "{} wrong: {some:#?}", wrong.len());
    }

    /// Every letter and number of the unspaced scripts, alone.
    #[test]
    fn single_letters_count_as_in_bun() {
        let cases = recorded();
        let letters = LETTERS.as_ref().unwrap();
        let mut none = Vec::new();
        for c in '\0'..=char::MAX {
            let mut buffer = [0; 4];
            let text = c.encode_utf8(&mut buffer);
            if letters.unspaced.find(text).is_some()
                && letters.letter_or_number.find(text).is_some()
                && word_count(Some(text)) != 1
            {
                none.push(u32::from(c));
            }
        }
        assert_eq!(json!(none), cases["noWordAlone"]);
    }

    #[test]
    fn videos_and_verdicts_as_the_typescript() {
        let cases = recorded();
        for case in cases["videos"].as_array().unwrap() {
            let got = teacher_public_video(case[0].as_bool(), case[1].as_str(), case[2].as_str());
            assert_eq!(json!(got), case[3], "{case}");
        }
        for case in cases["verdicts"].as_array().unwrap() {
            let facts = case[0].as_object().map(|f| SearchFacts {
                name: f["name"].as_str().unwrap(),
                bio: f["bio"].as_str(),
                public_video: f["publicVideo"].as_str(),
                hide_from_search: f["hideFromSearch"].as_bool(),
            });
            let got = match teacher_search_verdict(facts.as_ref()) {
                Ok(()) => json!({ "indexable": true, "reason": null }),
                Err(reason) => json!({ "indexable": false, "reason": reason.as_str() }),
            };
            assert_eq!(got, case[1], "{case}");
        }
    }

    /// Every character there is, as Bun's tables have it.
    #[test]
    fn letters_as_bun_knows_them() {
        let cases = recorded();
        let ranges = |re: &Regex| {
            let mut out: Vec<(u32, u32)> = Vec::new();
            for c in '\0'..=char::MAX {
                if re.find(c.encode_utf8(&mut [0; 4])).is_none() {
                    continue;
                }
                match out.last_mut() {
                    Some(last) if last.1 + 1 == u32::from(c) => last.1 += 1,
                    _ => out.push((u32::from(c), u32::from(c))),
                }
            }
            json!(out)
        };
        let letters = LETTERS.as_ref().unwrap();
        assert_eq!(ranges(&letters.any), cases["letter"], "letter");
        assert_eq!(
            ranges(&letters.letter_or_number),
            cases["letterOrNumber"],
            "letter or number"
        );
        assert_eq!(ranges(&letters.unspaced), cases["unspaced"], "unspaced");
    }
}
