//! `src/lib/title-model.ts`: the brand and model a phone, laptop or watch title names, for a listing that was filed without them.
//!
//! A table of known lines, never a guess: a title that names none of them gives `None` and the listing stays as it is. "HP laptop" and
//! "Samsung phone" name no model, and neither does a case, a spare screen or a keyboard, which names the device it fits.
//!
//! Spelled as the catalogue spells it, because the filter matches the text: the brand is left out ("Find N6", "Watch GT 5 Pro") and stays
//! only where the model is a bare number ("Honor 400"). 4G and 5G, sizes and storage are left out.

use std::sync::LazyLock;

use js_compat::text::{is_space, nfc, trim};
use regress::{Match, Regex};

use crate::feed_model::model_for;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TitleModel {
    pub brand_slug: &'static str,
    pub model: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Phone,
    Laptop,
    Watch,
}
use Kind::{Laptop, Phone, Watch};

impl Kind {
    fn of(subcategory_slug: &str) -> Option<Self> {
        match subcategory_slug {
            "phones-tablets" => Some(Phone),
            "laptops-pcs" => Some(Laptop),
            "smartwatch" => Some(Watch),
            _ => None,
        }
    }
}

/// Flags `iu`. No `\b`: to JavaScript "ố" is no letter, so `\bốp` never matched a Vietnamese case.
const NOT_DEVICE: &str = r"(^|[^\p{L}\p{N}])(screen model|spare|replacement|keyboard|case|cover|protector|charger|cable|strap only|dock|stand|(?:battery|strap|band|glass|film|screen) for|fits|for iphone|for ipad|for galaxy|ốp|bao da|bàn phím|cáp|sạc|dán|cường lực)(?=[^\p{L}\p{N}]|$)";
/// Flags `iu`. Words that mean an accessory only when they come before the device: "Dây đeo Garmin Forerunner 265", while "Galaxy Watch
/// Ultra, orange strap" is the watch.
const ACCESSORY_FIRST: &str = r"(^|[^\p{L}\p{N}])(straps?|battery|screen|lens|glass|dây|quai|kính|màn hình|pin|vỏ|linh kiện|hộp)(?=[^\p{L}\p{N}]|$)";
/// Flag `i`, on what follows the model. A "+" or a tier word the rule did not read is another product ("realme 12 Pro+", "vivo Y500 Max"),
/// and a unit means the number was memory ("Victus 16 GB").
const UNREAD_TIER: &str =
    r"^(\+|\s?[gt]b\b|\s+(pro|max|plus|ultra|fe|lite|mini|flip|fold|neo|turbo)\b)";
/// Flag `i`: where the name `model_for` found begins.
const KNOWN_LINE: &str = "iphone|ipad|macbook|apple watch|galaxy|redmi|xiaomi";

/// What a rule found. Every group is ASCII; one that took no part is empty.
struct Found<'a> {
    text: &'a str,
    groups: Match,
}

impl Found<'_> {
    fn at(&self, group: usize) -> &str {
        let range = self.groups.group(group);
        range
            .and_then(|range| self.text.get(range))
            .unwrap_or_default()
    }

    fn upper(&self, group: usize) -> String {
        self.at(group).to_ascii_uppercase()
    }

    fn tidy(&self, group: usize) -> String {
        tidy(self.at(group))
    }

    /// The group after a space, or nothing.
    fn opt(&self, group: usize) -> String {
        match self.at(group) {
            "" => String::new(),
            some => format!(" {}", tidy(some)),
        }
    }
}

type Name = fn(&Found) -> String;

/// Flag `i`. The first match wins, so a longer line stands before the shorter one it contains.
#[rustfmt::skip]
const RULES: &[(Kind, &str, &str, Name)] = &[
    (Phone, "samsung", r"\bsamsung\s+(?:galaxy\s+)?tab\s+([as]\d{1,2})(\s?\+|\s+(?:fe|lite|plus|ultra)\b)?(?![a-z0-9])", |m| format!("Galaxy Tab {}{}", m.upper(1), if trim(m.at(2)) == "+" { " Plus".to_owned() } else { m.opt(2) })),
    (Phone, "xiaomi", r"\bredmi\s+(pad\s+\d|a\d{1,2})(\s+pro)?\b", |m| format!("Redmi {}{}", m.tidy(1), m.opt(2))),
    (Phone, "xiaomi", r"\bpoco\s+([a-z]\d{1,2})(\s+(?:pro|ultra))?\b", |m| format!("Poco {}{}", m.upper(1), m.opt(2))),
    (Phone, "xiaomi", r"\bxiaomi\s+pad\s+(\d)(\s+(?:pro|ultra))?\b", |m| format!("Pad {}{}", m.at(1), m.opt(2))),
    (Phone, "oppo", r"\boppo\b.*?\breno\s?(\d{1,2})(\s+(?:pro|f))?\b", |m| format!("Reno{}{}", m.at(1), m.opt(2))),
    (Phone, "oppo", r"\boppo\b.*?\bfind\s+([nx]\d{1,2})(\s+(?:ultra|pro|flip|fold|s))?\b", |m| format!("Find {}{}", m.upper(1), m.opt(2))),
    (Phone, "oppo", r"\boppo\b.*?\b(a\d{1,2}[a-z]?)(\s+(?:pro|x))?\b", |m| format!("{}{}", m.tidy(1), m.opt(2))),
    (Phone, "honor", r"\bhonor\s+(pad\s+x?\d{1,2}[a-z]?|x\d{1,2}[a-z]?)(\s+(?:pro|plus))?\b", |m| format!("{}{}", m.tidy(1), m.opt(2))),
    (Phone, "honor", r"\bhonor\s+(\d{2,3})(?!\s?[gt]b|\d)(\s+(?:pro|lite))?\b", |m| format!("Honor {}{}", m.at(1), m.opt(2))),
    (Phone, "sony", r"\bxperia\s+(1|5|10)\s+(ii|iii|iv|v|vi|vii|viii)\b", |m| format!("Xperia {} {}", m.at(1), m.upper(2))),
    (Phone, "huawei", r"\bhuawei\s+matepad\s+(12)\s+x\b", |_| "MatePad 12 X".to_owned()),
    (Phone, "vivo", r"\bvivo\s+([vxy]\d{2,3}[a-z]?)(\s+(?:lite|pro|plus|ultra|fe))?\b", |m| format!("{}{}", m.tidy(1), m.opt(2))),
    (Phone, "nubia", r"\bnubia\s+air\b", |_| "Nubia Air".to_owned()),
    (Phone, "realme", r"\brealme\s+(?![45]g\b)(\d{1,2}[a-z]?)(\s+(?:pro|t))?\b(?!\s?[gt]b)", |m| format!("Realme {}{}", m.at(1), m.opt(2))),
    (Phone, "tecno", r"\btecno\s+(camon|spark|pova\s+curve)\s+(\d{1,2})(\s+pro)?\b", |m| format!("{} {}{}", m.tidy(1), m.at(2), m.opt(3))),
    (Phone, "tcl", r"\btcl\s+(\d{2,3})(\s?se|\s+nxtpaper)?\b(?!\s?[gt]b)", |m| format!("TCL {}{}", m.at(1), match m.at(2) { "" => "", s if s.to_ascii_lowercase().contains("se") => " SE", _ => " NXTPAPER" })),
    (Phone, "itel", r"\bitel\s+(it\d{4}|p\d{2})(\s+plus)?\b", |m| format!("{}{}", if m.upper(1).starts_with("IT") { m.at(1).to_ascii_lowercase() } else { m.upper(1) }, m.opt(2))),
    (Phone, "lenovo", r"\blenovo\s+idea\s+tab(\s+pro)?\b", |m| format!("Idea Tab{}", m.opt(1))),
    (Laptop, "apple", r"\bmacbook\s+neo\b", |_| "MacBook Neo".to_owned()),
    (Laptop, "apple", r"\bmac\s+mini\s+(m\d)(\s+pro)?\b", |m| format!("Mac mini {}{}", m.upper(1), m.opt(2))),
    (Laptop, "thinkpad", r"\bthinkpad\s+(x1\s+(?:carbon|yoga)|[etxlp]\d{2}s?)(\s+gen\s+\d{1,2})?\b", |m| format!("ThinkPad {}{}", m.tidy(1), m.opt(2))),
    (Laptop, "lenovo", r"\bideapad\s+slim\s+(\d)\b", |m| format!("IdeaPad Slim {}", m.at(1))),
    (Laptop, "lenovo", r"\bideapad\s+(\d)\b", |m| format!("IdeaPad {}", m.at(1))),
    (Laptop, "lenovo", r"\bloq\s+(essential\s+)?(15|17)", |m| format!("LOQ{} {}", if m.at(1).is_empty() { "" } else { " Essential" }, m.at(2))),
    (Laptop, "lenovo", r"\byoga\s+duet\s+(\d)\b", |m| format!("Yoga Duet {}", m.at(1))),
    (Laptop, "lenovo", r"\blenovo\s+(v1[4-7])\s+(g\d)\b", |m| format!("{} {}", m.upper(1), m.upper(2))),
    (Laptop, "dell", r"\bdell\b.*?\b(latitude|precision|vostro)\s+(?!20[12]\d\b)(\d{4})\b", |m| format!("{} {}", m.tidy(1), m.at(2))),
    (Laptop, "dell", r"\bdell\b.*?\binspiron\s+(\d{2})\s+(?:laptop\s+)?(?!20[12]\d\b)(\d{4})\b", |m| format!("Inspiron {} {}", m.at(1), m.at(2))),
    (Laptop, "dell", r"\bdell\b.*?\binspiron\s+(?!20[12]\d\b)(\d{4})\b", |m| format!("Inspiron {}", m.at(1))),
    (Laptop, "dell", r"\bdell\b.*?\bxps\s+(\d{2})\s+(?!20[12]\d\b)(\d{4})\b", |m| format!("XPS {} {}", m.at(1), m.at(2))),
    (Laptop, "dell", r"\bdell\b.*?\b(dc1[56]250)\b", |m| m.upper(1)),
    (Laptop, "hp", r"\bhp\s+(250r?)\s+(g\d{1,2})\b", |m| format!("HP {} {}", m.upper(1), m.upper(2))),
    (Laptop, "hp", r"\belitebook\s+(\d{3})\s+(g\d{1,2})\b", |m| format!("EliteBook {} {}", m.at(1), m.upper(2))),
    (Laptop, "hp", r"\b(pavilion|victus)\s+(1[3-7])\b", |m| format!("{} {}", m.tidy(1), m.at(2))),
    (Laptop, "hp", r"\bomnibook\s+(\d)(\s+aero)?(?:\s+(1[3-7]))?", |m| format!("OmniBook {}{}{}", m.at(1), m.opt(2), m.opt(3))),
    (Laptop, "hp", r"\benvy\s+x360\s+(1[3-7])\b", |m| format!("Envy x360 {}", m.at(1))),
    (Laptop, "hp", r"\bhp\s+(1[45]s?)[\s-](?:fd|fq|ep|dq)\d{4}", |m| format!("HP {}", m.at(1).to_ascii_lowercase())),
    (Laptop, "asus", r"\btuf\s+gaming\s+([af]1[4-8])\b", |m| format!("TUF Gaming {}", m.upper(1))),
    (Laptop, "asus", r"\brog\s+strix\s+(g\d{2})\b", |m| format!("ROG Strix {}", m.upper(1))),
    (Laptop, "asus", r"\bvivobook\s+go\s+(1[3-7])\b", |m| format!("Vivobook Go {}", m.at(1))),
    (Laptop, "asus", r"\bvivobook\s+(1[3-7]x?)\b", |m| format!("Vivobook {}", m.upper(1))),
    (Laptop, "asus", r"\bzenbook\s+(s\s+)?(1[3-7])\b", |m| format!("Zenbook {}{}", if m.at(1).is_empty() { "" } else { "S " }, m.at(2))),
    (Laptop, "acer", r"\baspire\s+(go|lite)\s+(1[3-7])\b", |m| format!("Aspire {} {}", m.tidy(1), m.at(2))),
    (Laptop, "acer", r"\baspire\s+([357])\b", |m| format!("Aspire {}", m.at(1))),
    (Laptop, "acer", r"\bnitro\s+v(?:\s+(?:1[3-7]|anv)|\b)", |_| "Nitro V".to_owned()),
    (Laptop, "msi", r"\bmsi\b.*?\b(modern|bravo|cyborg|katana)\s+(1[4-7])\b", |m| format!("{} {}", m.tidy(1), m.at(2))),
    (Laptop, "microsoft", r"\bsurface\s+laptop\s+(go\s+\d|go|\d)\b", |m| format!("Surface Laptop {}", m.tidy(1))),
    (Laptop, "microsoft", r#"\bsurface\s+pro\s+(\d{1,2})(\+)?(?!\d|\.\d|[\s-]*(?:inch|in\b|"))"#, |m| format!("Surface Pro {}{}", m.at(1), m.at(2))),
    (Laptop, "huawei", r"\bmatebook\s+(1[3-6])\b", |m| format!("MateBook {}", m.at(1))),
    (Laptop, "lg", r"\blg\s+gram\b", |_| "Gram".to_owned()),
    (Watch, "samsung", r"\bgalaxy\s+watch\s?ultra\s?2\b(?!\d)", |_| "Galaxy Watch Ultra 2".to_owned()),
    (Watch, "samsung", r"\bgalaxy\s+watch\s+(ultra|fe)\b", |m| format!("Galaxy Watch {}", m.tidy(1))),
    (Watch, "garmin", r"\bgarmin\s+(forerunner)\s+(\d{2,3})(s?)\b", |m| format!("Forerunner {}{}", m.at(2), m.upper(3))),
    (Watch, "garmin", r"\bgarmin\s+instinct\s+(\d)(s|x)?\b", |m| format!("Instinct {}{}", m.at(1), m.upper(2))),
    (Watch, "garmin", r"\bgarmin\s+venu\s+sq\s+(\d)\b", |m| format!("Venu Sq {}", m.at(1))),
    (Watch, "garmin", r"\bgarmin\s+venu\s+(\d)(s)?\b", |m| format!("Venu {}{}", m.at(1), m.upper(2))),
    (Watch, "garmin", r"\bgarmin\s+lily\s+(\d)\b", |m| format!("Lily {}", m.at(1))),
    (Watch, "huawei", r"\bhuawei\b.*?\bultimate\s+(\d)\b", |m| format!("Watch Ultimate {}", m.at(1))),
    (Watch, "huawei", r"\bhuawei\b.*?\bfit\s+(\d)(\s+pro)?\b", |m| format!("Watch Fit {}{}", m.at(1), m.opt(2))),
    (Watch, "huawei", r"\bhuawei\b.*?\bgt\s?(\d)(\s+pro)?\b", |m| format!("Watch GT {}{}", m.at(1), m.opt(2))),
    (Watch, "huawei", r"\bhuawei\s+band\s+(\d{1,2})\b", |m| format!("Band {}", m.at(1))),
    (Watch, "amazfit", r"\bamazfit\s+(active|balance|cheetah|t-?rex)\s+(\d)(\s+pro)?\b", |m| format!("{} {}{}", if m.upper(1).starts_with('T') { "T-Rex".to_owned() } else { m.tidy(1) }, m.at(2), m.opt(3))),
    (Watch, "coros", r"\bcoros\s+(pace|apex|vertix)\s+(\d)(\s+pro)?\b", |m| format!("{} {}{}", m.tidy(1), m.at(2), m.opt(3))),
    (Watch, "oppo", r"\boppo\s+watch\s+(x\d?)\b", |m| format!("Watch {}", m.upper(1))),
    (Watch, "xiaomi", r"\bredmi\s+watch\s+(\d)(\s+(?:active|lite))?\b", |m| format!("Redmi Watch {}{}", m.at(1), m.opt(2))),
    (Watch, "xiaomi", r"\bxiaomi\s+watch\s+(s?\d)(\s+pro)?\b", |m| format!("Watch {}{}", m.upper(1), m.opt(2))),
    (Watch, "xiaomi", r"\bxiaomi\s+(?:smart\s+|mi\s+)?band\s+(\d{1,2})(\s+(?:pro|active))?\b", |m| format!("Smart Band {}{}", m.at(1), m.opt(2))),
];

struct Reader {
    not_device: Regex,
    accessory_first: Regex,
    unread_tier: Regex,
    known_line: Regex,
    rules: Vec<Regex>,
}

static READER: LazyLock<Option<Reader>> = LazyLock::new(|| Reader::new().ok());

impl Reader {
    fn new() -> Result<Self, regress::Error> {
        let i = |pattern: &str| Regex::with_flags(pattern, "i");
        Ok(Self {
            not_device: Regex::with_flags(NOT_DEVICE, "iu")?,
            accessory_first: Regex::with_flags(ACCESSORY_FIRST, "iu")?,
            unread_tier: i(UNREAD_TIER)?,
            known_line: i(KNOWN_LINE)?,
            rules: RULES
                .iter()
                .map(|(_, _, pattern, _)| i(pattern))
                .collect::<Result<_, _>>()?,
        })
    }

    fn read(
        &self,
        title: &str,
        kind: Kind,
        model_for: impl Fn(&str) -> Option<String>,
    ) -> Option<TitleModel> {
        let t = one_line(title);
        if self.not_device.find(&t).is_some() {
            return None;
        }
        let ascii = without_lookalikes(&t);
        let accessory = |end: usize| {
            let before = t.get(..end).unwrap_or_default();
            self.accessory_first.find(before).is_some()
        };
        for ((subs, brand_slug, _, name), pattern) in RULES.iter().zip(&self.rules) {
            if *subs != kind {
                continue;
            }
            let Some(groups) = pattern.find(&ascii) else {
                continue;
            };
            let rest = ascii.get(groups.end()..).unwrap_or_default();
            // No name beats a wrong one, so the later rules are not asked either.
            if accessory(groups.start()) || self.unread_tier.find(rest).is_some() {
                return None;
            }
            let found = Found {
                text: &ascii,
                groups,
            };
            return Some(TitleModel {
                brand_slug,
                model: name(&found),
            });
        }
        let known = model_for(&t)?;
        let starts = |names: &[&str]| names.iter().any(|name| known.starts_with(name));
        let brand_slug = if starts(&["iPhone", "iPad", "MacBook", "Apple Watch"]) {
            "apple"
        } else if starts(&["Galaxy"]) {
            "samsung"
        } else if starts(&["Redmi", "Xiaomi"]) {
            "xiaomi"
        } else {
            return None;
        };
        if accessory(self.known_line.find(&ascii)?.start()) {
            return None;
        }
        // A phone under watches, or the reverse, is a misfiled row: leave it alone.
        let filed_right = (kind == Watch) == known.contains("Watch")
            && (kind == Laptop) == known.starts_with("MacBook");
        filed_right.then_some(TitleModel {
            brand_slug,
            model: known,
        })
    }
}

/// NFC, the three long hyphens as "-", and every run of white space as one space.
fn one_line(title: &str) -> String {
    let mut out = String::with_capacity(title.len());
    for c in nfc(title).chars() {
        match c {
            '\u{2011}' | '\u{2013}' | '\u{2014}' => out.push('-'),
            c if is_space(c) => {
                if !out.ends_with(' ') {
                    out.push(' ');
                }
            }
            c => out.push(c),
        }
    }
    out
}

/// JavaScript without the flag `u` never takes a letter outside ASCII for one of ASCII; `regress` takes `ſ` and `ı` for `s` and `i`. A
/// character of the same length that no pattern names stands in for them, so every place stays the same. (NFC already made the Kelvin
/// sign a K.)
fn without_lookalikes(t: &str) -> String {
    t.replace(['\u{17f}', '\u{131}'], "\u{e9}")
}

/// "pro max" becomes "Pro Max", "fe" "FE", "x9d" "X9d": a code keeps its capital and its small suffix.
fn word(w: &str) -> String {
    const CAPITALS: [&str; 15] = [
        "s", "fe", "se", "xl", "ii", "iii", "iv", "vi", "vii", "viii", "oled", "xps", "loq", "rog",
        "tuf",
    ];
    if CAPITALS.iter().any(|c| w.eq_ignore_ascii_case(c)) {
        return w.to_ascii_uppercase();
    }
    let digits = w.trim_start_matches(|c: char| c.is_ascii_alphabetic());
    let letters = &w[..w.len() - digits.len()];
    // `^[a-z]{1,2}\d+[a-z]?$`
    let suffix = digits.trim_start_matches(|c: char| c.is_ascii_digit());
    let is_code = matches!(letters.len(), 1 | 2)
        && suffix.len() < digits.len()
        && suffix.len() <= 1
        && suffix.chars().all(|c| c.is_ascii_alphabetic());
    if is_code {
        return letters.to_ascii_uppercase() + &digits.to_ascii_lowercase();
    }
    // A word that starts with a digit stays as it is.
    if letters.is_empty() {
        return w.to_owned();
    }
    let (first, rest) = w.split_at(1);
    first.to_ascii_uppercase() + &rest.to_ascii_lowercase()
}

fn tidy(s: &str) -> String {
    let words = s.split(|c| is_space(c) || c == '-');
    let words: Vec<String> = words.filter(|w| !w.is_empty()).map(word).collect();
    words.join(" ")
}

/// The brand and model that a title filed under `subcategory_slug` names.
pub fn title_model(title: &str, subcategory_slug: Option<&str>) -> Option<TitleModel> {
    let kind = Kind::of(subcategory_slug?)?;
    READER.as_ref()?.read(title, kind, model_for)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::cell::RefCell;
    use std::time::{Duration, Instant};

    use serde::Deserialize;

    use super::*;

    #[derive(Deserialize)]
    struct Recorded {
        patterns: Patterns,
        cases: Vec<Case>,
    }

    /// The text of the patterns, read out of the TypeScript file.
    #[derive(Deserialize)]
    struct Patterns {
        rules: Vec<(String, String, String)>,
        words: Vec<(String, String)>,
    }

    /// Title, subcategory, the title as `modelFor` got it when that is another text, what `modelFor` said, brand, model.
    #[derive(Deserialize)]
    struct Case(
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
    );

    fn recorded() -> Recorded {
        // The whole recording (oracle/full/titles.json.gz, unpacked) can be run in place of the part kept here.
        let text = std::env::var("ENO_TITLE_MODEL_FULL").map_or_else(
            |_| include_str!("../tests/fixtures/area-cron-haga-sync-4-titles.json").to_owned(),
            |path| std::fs::read_to_string(path).unwrap(),
        );
        serde_json::from_str(&text).unwrap()
    }

    /// `model_for` is another file's: here it answers as recorded, and must be asked for the recorded text.
    #[test]
    fn names_what_the_typescript_names() {
        let reader = READER.as_ref().unwrap();
        let cases = recorded().cases;
        assert!(cases.len() > 400);
        for Case(title, sub, one_line, known, brand, model) in cases {
            let asked = RefCell::new(None);
            let model_for = |t: &str| {
                *asked.borrow_mut() = Some(t.to_owned());
                known.clone()
            };
            let kind = sub.as_deref().and_then(Kind::of);
            let read = kind.and_then(|kind| reader.read(&title, kind, model_for));
            let read = read.map(|r| (r.brand_slug.to_owned(), r.model));
            assert_eq!(read, brand.zip(model), "{title:?} {sub:?}");
            if let Some(asked) = asked.into_inner() {
                assert_eq!(asked, one_line.unwrap_or(title));
            }
        }
    }

    #[test]
    fn the_patterns_are_those_of_the_typescript() {
        let patterns = recorded().patterns;
        let rules: Vec<_> = RULES
            .iter()
            .map(|(kind, brand, pattern, _)| {
                let kind = format!("{kind:?}").to_lowercase();
                (kind, (*brand).to_owned(), (*pattern).to_owned())
            })
            .collect();
        assert_eq!(rules, patterns.rules);
        let words = [
            (NOT_DEVICE, "iu"),
            (ACCESSORY_FIRST, "iu"),
            (UNREAD_TIER, "i"),
        ];
        assert_eq!(
            words.map(|(a, b)| (a.to_owned(), b.to_owned())).to_vec(),
            patterns.words
        );
    }

    #[test]
    fn asks_nothing_about_another_shelf() {
        for sub in [None, Some(""), Some("phone-cases"), Some("constructor")] {
            assert_eq!(title_model("iPhone 13 128GB", sub), None);
        }
    }

    /// The sync cuts a title to 140 characters (`TITLE_MAX`) before it asks. The time grows with the square of the length.
    #[test]
    fn hostile_titles_are_read_quickly() {
        let reader = READER.as_ref().unwrap();
        for unit in [
            " ",
            "a",
            "1",
            "ố",
            "-",
            "oppo ",
            "oppo a",
            "oppo reno find ",
            "dell ",
            "dell inspiron 15 ",
            "dell inspiron 2024 ",
            "msi modern ",
            "huawei ",
            "huawei fit gt ultimate ",
            "samsung galaxy tab ",
            "surface pro 1 - ",
            "strap ",
            "case",
        ] {
            let title: String = unit.chars().cycle().take(140).collect();
            for kind in [Phone, Laptop, Watch] {
                let from = Instant::now();
                let _ = reader.read(&title, kind, |_| None);
                let took = from.elapsed();
                assert!(took < Duration::from_secs(1), "{unit:?} {kind:?}: {took:?}");
            }
        }
    }

    #[test]
    fn names_the_same_with_the_real_model_for() {
        for Case(title, sub, _, _, brand, model) in recorded().cases {
            let read = title_model(&title, sub.as_deref());
            let read = read.map(|r| (r.brand_slug.to_owned(), r.model));
            assert_eq!(read, brand.zip(model), "{title:?} {sub:?}");
        }
    }
}
