//! `src/lib/concierge/i18n/lexicon.ts`; unit `area:concierge#4`, note `area-concierge-4.md`.
//!
//! What the guide says in fixed words, and the word lists that screen its speech and read what a person asks for, in its nine languages
//! besides English. The TypeScript file is generated, so nothing is written here by hand: `rust/contract/concierge-lexicon.json` is its export.
//!
//! A pattern is the source of a JavaScript expression with flag `u` and nothing else (`regress`, never the crate `regex`), and it is not what
//! runs: `i18n_index` first maps Traditional Chinese to Simplified in it and puts the boundary round it.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

/// What may stand beside a match.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Boundary {
    /// Anything: Chinese, Japanese and Thai have no spaces between words.
    None,
    /// No letter, mark or digit on either side.
    Word,
    /// None on the left; Korean particles attach on the right.
    Start,
}

/// One entry of a word list, for text that went through `norm`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LexiconEntry {
    pub pattern: String,
    pub boundary: Boundary,
    /// What it catches, in English, for whoever maintains it. No code reads it.
    pub means: String,
}

/// The fixed lines of one language, sent and spoken as they are. `offerTaken` is not among them: it is `OFFER_TAKEN` of `index.ts`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Lines {
    pub refused: String,
    pub partial: String,
    pub moved: String,
    pub empty: String,
    pub empty_after: String,
    pub empty_chip: String,
    pub rate_empty: String,
    pub rate_fallback: String,
    pub looking: Vec<String>,
    pub opening: String,
    pub not_offered: String,
    pub no_trips: String,
    pub no_payments: String,
    pub offer_yes: String,
    pub offer_no: String,
}

/// What a person asks for that eno.vn does not offer.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Asks {
    pub visa: Vec<LexiconEntry>,
    pub trip: Vec<LexiconEntry>,
    pub pay: Vec<LexiconEntry>,
    /// The card network ("pay with Visa"), taken out of the text, one entry after another, before the visa asks are read.
    pub card: Vec<LexiconEntry>,
}

/// How a web address, an email and a phone number are said aloud.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Contact {
    pub dot_words: Vec<String>,
    pub at_words: Vec<String>,
    /// Ten lists; the place in the list is the digit.
    pub digit_words: Vec<Vec<String>>,
    /// Ten numerals, the place being the digit, or none where the language writes 0 to 9.
    pub native_digits: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LexiconLanguage {
    pub lines: Lines,
    /// What the guide must never say: visa and residence paperwork, planning a trip, `PayPal`.
    pub speech_ban: Vec<LexiconEntry>,
    pub asks: Asks,
    /// Whole short answers to the offer of licensed providers, not yet through `norm`.
    pub yes: Vec<String>,
    pub no: Vec<String>,
    pub contact: Contact,
    /// On a turn about teachers: words that make eno.vn a supplier or broker of them.
    pub counsel_words: Vec<LexiconEntry>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Languages {
    pub vi: LexiconLanguage,
    pub zh: LexiconLanguage,
    pub ko: LexiconLanguage,
    pub ja: LexiconLanguage,
    pub ru: LexiconLanguage,
    pub ms: LexiconLanguage,
    pub th: LexiconLanguage,
    pub fr: LexiconLanguage,
    pub hi: LexiconLanguage,
}

impl Languages {
    /// In the order of the TypeScript's keys. The lists of all languages run one after another, and for `card` the order changes the text.
    pub fn in_order(&self) -> [(&'static str, &LexiconLanguage); 9] {
        [
            ("vi", &self.vi),
            ("zh", &self.zh),
            ("ko", &self.ko),
            ("ja", &self.ja),
            ("ru", &self.ru),
            ("ms", &self.ms),
            ("th", &self.th),
            ("fr", &self.fr),
            ("hi", &self.hi),
        ]
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lexicon {
    /// `LEXICON`.
    #[serde(rename = "LEXICON")]
    pub languages: Languages,
    /// `EN_SPEECH_BAN`: English beside the bans of `guards.ts`.
    #[serde(rename = "EN_SPEECH_BAN")]
    pub en_speech_ban: Vec<LexiconEntry>,
}

fn read_lexicon() -> serde_json::Result<Lexicon> {
    serde_json::from_str(include_str!("../../../contract/concierge-lexicon.json"))
}

/// The file is compiled in and a test reads it, so the empty lexicon is never served.
static LEXICON: LazyLock<Lexicon> = LazyLock::new(|| {
    read_lexicon().unwrap_or_else(|error| {
        tracing::error!(%error, "concierge-lexicon.json");
        Lexicon::default()
    })
});

pub fn lexicon() -> &'static Lexicon {
    &LEXICON
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::fmt::Write;

    use regress::Regex;

    use super::*;

    /// Written by `oracle/x.ts` from the TypeScript module, not from the exported file.
    #[derive(Deserialize)]
    struct Recorded {
        /// Path, boundary, length in UTF-16 units, FNV-1a of the pattern, a NUL and the meaning.
        entries: Vec<(String, Boundary, usize, String)>,
        words: Vec<(String, String)>,
    }

    fn fnv(text: &str) -> String {
        let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        });
        format!("{hash:016x}")
    }

    /// Every entry with its path, in the order of the TypeScript's keys.
    fn entries() -> Vec<(String, &'static LexiconEntry)> {
        let mut all = Vec::new();
        let mut add = |path: String, list: &'static [LexiconEntry]| {
            all.extend(
                list.iter()
                    .enumerate()
                    .map(|(i, e)| (format!("{path}.{i}"), e)),
            );
        };
        for (l, language) in lexicon().languages.in_order() {
            add(format!("{l}.speechBan"), &language.speech_ban);
            add(format!("{l}.asks.visa"), &language.asks.visa);
            add(format!("{l}.asks.trip"), &language.asks.trip);
            add(format!("{l}.asks.pay"), &language.asks.pay);
            add(format!("{l}.asks.card"), &language.asks.card);
            add(format!("{l}.counselWords"), &language.counsel_words);
        }
        add("en".to_owned(), &lexicon().en_speech_ban);
        all
    }

    fn words() -> Vec<(String, String)> {
        let mut all = Vec::new();
        let mut list = |path: String, words: &[String]| {
            if words.is_empty() {
                all.push((path.clone(), "(empty)".to_owned()));
            }
            for (i, word) in words.iter().enumerate() {
                all.push((format!("{path}.{i}"), word.clone()));
            }
        };
        for (l, language) in lexicon().languages.in_order() {
            // As the page gets them: the names and their order come from Serialize.
            let lines = serde_json::to_value(&language.lines).unwrap();
            for (name, line) in lines.as_object().unwrap() {
                match line.as_str() {
                    Some(line) => {
                        list(format!("{l}.lines.{name}"), &[line.to_owned()]);
                    }
                    None => list(
                        format!("{l}.lines.{name}"),
                        &serde_json::from_value::<Vec<String>>(line.clone()).unwrap(),
                    ),
                }
            }
            list(format!("{l}.yes"), &language.yes);
            list(format!("{l}.no"), &language.no);
            list(format!("{l}.contact.dotWords"), &language.contact.dot_words);
            list(format!("{l}.contact.atWords"), &language.contact.at_words);
            for (digit, words) in language.contact.digit_words.iter().enumerate() {
                list(format!("{l}.contact.digitWords.{digit}"), words);
            }
            list(
                format!("{l}.contact.nativeDigits"),
                &language.contact.native_digits,
            );
        }
        all
    }

    #[test]
    fn the_file_is_read_whole() {
        let read = read_lexicon().unwrap();
        assert_eq!(read.en_speech_ban.len(), 3);
        assert_eq!(entries().len(), 452);
    }

    #[test]
    fn every_value_is_the_one_of_the_typescript() {
        let recorded: Recorded =
            serde_json::from_str(include_str!("../tests/fixtures/area-concierge-4.json")).unwrap();
        let ours: Vec<_> = entries()
            .into_iter()
            .map(|(path, e)| {
                let digest = fnv(&format!("{}\0{}", e.pattern, e.means));
                (path, e.boundary, e.pattern.encode_utf16().count(), digest)
            })
            .collect();
        assert_eq!(ours, recorded.entries);
        let single = |path: &str| path.contains(".lines.") && !path.contains(".looking.");
        let ours: Vec<_> = words()
            .into_iter()
            .map(|(path, word)| match path.strip_suffix(".0") {
                Some(short) if single(&path) => (short.to_owned(), word),
                _ => (path, word),
            })
            .collect();
        assert_eq!(ours, recorded.words);
    }

    /// A pattern at its boundary. The map to Simplified Chinese belongs to `i18n_index` and is left out on both sides.
    fn wrapped(entry: &LexiconEntry) -> String {
        let p = &entry.pattern;
        match entry.boundary {
            Boundary::None => format!("(?:{p})"),
            Boundary::Word => format!("(?<![^ ])(?:{p})(?![^ ])"),
            Boundary::Start => format!("(?<![^ ])(?:{p})"),
        }
    }

    type Hits = Vec<(usize, usize, usize)>;

    fn compare(rows: &[(String, Hits)]) -> usize {
        let regexes: Vec<Regex> = entries()
            .iter()
            .map(|(_, e)| Regex::with_flags(&wrapped(e), "u").unwrap())
            .collect();
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
        std::thread::scope(|scope| {
            for part in rows.chunks(rows.len().div_ceil(threads).max(1)) {
                let regexes = &regexes;
                scope.spawn(move || {
                    for (text, theirs) in part {
                        let ours: Hits = regexes
                            .iter()
                            .enumerate()
                            .flat_map(|(i, regex)| {
                                regex.find_iter(text).map(move |m| (i, m.start(), m.end()))
                            })
                            .collect();
                        assert_eq!(&ours, theirs, "{text:?}");
                    }
                });
            }
        });
        rows.iter().map(|(_, hits)| hits.len()).sum()
    }

    /// Every entry matches in at least one of these texts, at the bytes where Bun matches it.
    #[test]
    fn the_patterns_match_where_bun_matches() {
        let rows: Vec<(String, Hits)> = serde_json::from_str(include_str!(
            "../tests/fixtures/area-concierge-4-matches.json"
        ))
        .unwrap();
        for entry in 0..entries().len() {
            assert!(
                rows.iter()
                    .any(|(_, hits)| hits.iter().any(|h| h.0 == entry)),
                "{entry}"
            );
        }
        assert!(compare(&rows) > 452);
    }

    #[test]
    #[ignore = "the full recording: ENO_LEXICON_MATCHES names the unpacked oracle/full/matches.json.gz"]
    fn the_patterns_match_where_bun_matches_in_the_full_recording() {
        let path = std::env::var("ENO_LEXICON_MATCHES").unwrap();
        let rows: Vec<(String, Hits)> =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let hits = compare(&rows);
        println!("{} texts, {hits} matches, all equal", rows.len());
    }

    /// The three classes the patterns name, over every character there is.
    #[test]
    fn letters_marks_and_digits_are_those_of_bun() {
        let recorded: std::collections::BTreeMap<String, String> = serde_json::from_str(
            include_str!("../tests/fixtures/area-concierge-4-letters.json"),
        )
        .unwrap();
        let all: String = ('\0'..=char::MAX).collect();
        for (class, theirs) in &recorded {
            let regex = Regex::with_flags(&format!(r"\p{{{class}}}+"), "u").unwrap();
            let mut ours = String::new();
            for m in regex.find_iter(&all) {
                let run = &all[m.start()..m.end()];
                let first = run.chars().next().unwrap();
                let last = run.chars().next_back().unwrap();
                write!(ours, " {:x}-{:x}", u32::from(first), u32::from(last)).unwrap();
            }
            assert!(ours.trim_start() == theirs, "{class}: {ours}\n{theirs}");
        }
        assert_eq!(recorded.len(), 3);
    }

    /// The text is lower case when a list reads it, so a capital in a pattern would never match (`i18n.test.ts`).
    #[test]
    fn no_pattern_has_a_capital() {
        let escapes = Regex::with_flags(r"\\p\{[^}]*\}|\\[A-Za-z]", "u").unwrap();
        let capital = Regex::with_flags("[A-Z\u{C0}-\u{DE}\u{410}-\u{42F}]", "u").unwrap();
        for (path, entry) in entries() {
            let bare = escapes.replace_all(&entry.pattern, "");
            assert!(capital.find(&bare).is_none(), "{path}");
        }
    }
}
