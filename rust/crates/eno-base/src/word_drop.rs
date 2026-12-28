//! `src/lib/word-drop.ts`; unit `area:listings#4`, note `area-listings-4.md`.
//!
//! Which words a search that found nothing may lose, and in what order. Never a word that chooses the scope (intent, condition, city,
//! `-exclusion`), the rarest first, never a query without a word of four letters. A device model is kept whole whatever stands around it.
//! The word lists and patterns are the private constants of the TypeScript, byte for byte.

#![warn(unused, clippy::all, clippy::todo)]

use std::collections::HashSet;
use std::sync::LazyLock;

use js_compat::text::{is_space, nfc, trim_start};
use regress::Regex;

use crate::feed_model::model_for;
use crate::fold::fold;
use crate::search_synonyms::{city_word_mask, condition_word_mask, intent_word_mask};

/// At most this many shorter queries are tried.
const WORD_DROP_MAX_TRIES: usize = 2;
/// At most this many droppable words, each counted once.
const WORD_DROP_MAX_WORDS: usize = 4;

/// A pattern written in this file; a test compiles every one, so the `None` is never met.
type Pattern = LazyLock<Option<Regex>>;

static LETTER: Pattern = LazyLock::new(|| Regex::with_flags(r"\p{L}", "u").ok());
static NOT_THE_DEVICE_PHRASE: Pattern = LazyLock::new(|| {
    Regex::new(r"(^|[^a-z0-9])(gia (do|treo|kep|ke)|ban phim|cuong luc|tai nghe|chan de|de ke|vo (lung|may))(?=[^a-z0-9]|$)").ok()
});
/// English names an accessory after its device. Only words no phone's own title ends on.
static ACCESSORY_AFTER: Pattern = LazyLock::new(|| {
    Regex::new(r"(^|\s)(cases?|covers?|bumper|protector|strap|holder|stand|skin|tempered)(?=\s|$)")
        .ok()
});
static COMES_WITH: Pattern = LazyLock::new(|| {
    Regex::new(r"(^|\s)(with|and|plus|free|incl|includes|including|kem|tang|full)(?=\s|$)").ok()
});
/// "How much is it": two of these words spell an accessory once folded.
static PRICE_WORDS: Pattern =
    LazyLock::new(|| Regex::new(r"(^|\s)(gia\s+)?bao\s+nhieu(\s+tien)?(?=\s|$)").ok());
static SPEC: Pattern = LazyLock::new(|| {
    Regex::new(r"^(?:[1-9]|1\d|2[0-4]|32|64|128|256|512|1024|9[5-9]|100)(?:gb|tb|g|t)?$|^\d{2}mm$")
        .ok()
});
/// "MacBook Air 13-inch M2": the size sits inside the name.
static SCREEN_SIZE: Pattern =
    LazyLock::new(|| Regex::new(r#"\b\d{1,2}([.,]\d)?[\s-]*(inch|")"#).ok());

fn matches(pattern: &Pattern, text: &str) -> bool {
    pattern.as_ref().is_some_and(|re| re.find(text).is_some())
}

fn replace_all(pattern: &Pattern, text: &str, with: &str) -> String {
    pattern
        .as_ref()
        .map_or_else(|| text.to_owned(), |re| re.replace_all(text, with))
}

/// Words that say the search is not for the device itself: an accessory, a part or a repair. Folded.
static NOT_THE_DEVICE: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    [
        "case",
        "cases",
        "cover",
        "covers",
        "bumper",
        "protector",
        "glass",
        "film",
        "charger",
        "cable",
        "adapter",
        "strap",
        "band",
        "battery",
        "screen",
        "display",
        "lens",
        "part",
        "parts",
        "repair",
        "replacement",
        "fix",
        "box",
        "stand",
        "holder",
        "keyboard",
        "pencil",
        "pen",
        "spen",
        "op",
        "bao",
        "kinh",
        "dan",
        "sac",
        "cap",
        "day",
        "pin",
        "man",
        "sua",
        "thay",
        "hop",
        "linh",
        "kien",
        "phu",
        "but",
        "loa",
        "headphone",
        "headphones",
        "earphone",
        "earphones",
        "airpods",
        "mount",
        "dock",
        "hub",
        "skin",
        "tempered",
    ]
    .into_iter()
    .collect()
});

/// The words that may be dropped beside a model are a list, not "everything else".
static DESCRIBES: LazyLock<HashSet<&'static str>> = LazyLock::new(|| {
    concat!(
        "black white blue red green yellow purple pink gold golden silver gray grey orange violet lavender mint sage teal cream beige bronze brown navy cyan coral rose ",
        "titanium titan natural desert cosmic midnight starlight sierra alpine graphite phantom cobalt icy ice jet space pacific ultramarine deep light dark sky mist cloud shadow product ",
        "aluminium aluminum steel stainless ceramic ",
        "mau den trang xanh do vang tim hong bac xam cam nau kem be la duong reu ngoc dam nhat tu nhien sa mac vu tru ",
        "used new second hand secondhand like likenew preowned pre owned refurbished unlocked sealed good condition ",
        "cu moi zin keng dep tot nguyen seal lock quoc te chinh hang vn vna ll za a ",
        "phone phones smartphone mobile laptop tablet watch dien thoai di dong may tinh bang dong ho ",
        "price cheap cheapest best buy for sale how much is the in vietnam viet nam gia re nhat bao nhieu tien mua ban o dau ",
        "gb tb ram rom ssd inch mm 5g 4g lte esim sim dual wifi cellular gps ",
        "apple samsung galaxy xiaomi iphone ipad macbook",
    )
    .split(' ')
    .collect()
});

const TIER: [&str; 7] = ["pro", "max", "plus", "ultra", "fe", "lite", "mini"];

fn words_of(raw: &str) -> Vec<String> {
    nfc(raw)
        .split(is_space)
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

fn pieces(folded: &str) -> impl Iterator<Item = &str> {
    folded.split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit()))
}

fn fits_the_device(folded: &str) -> bool {
    matches(&NOT_THE_DEVICE_PHRASE, folded) || pieces(folded).any(|w| NOT_THE_DEVICE.contains(w))
}

fn flat(s: &str) -> String {
    pieces(&fold(s)).collect()
}

/// The letters of a word, `\p{L}`, one string each.
fn letters(word: &str) -> Vec<&str> {
    LETTER.as_ref().map_or_else(Vec::new, |re| {
        re.find_iter(word)
            .filter_map(|m| word.get(m.range()))
            .collect()
    })
}

/// The words of a raw query, and which of them the drop may remove: none, when the drop does not apply to the query.
#[must_use]
pub fn droppable_words(raw: &str) -> (Vec<String>, Vec<bool>) {
    let words = words_of(raw);
    let refs: Vec<&str> = words.iter().map(String::as_str).collect();
    let condition = condition_word_mask(&refs);
    let intent = intent_word_mask(&refs).0;
    let city = city_word_mask(&refs);
    let at = |mask: &[bool], i: usize| mask.get(i).copied().unwrap_or(false);
    let droppable: Vec<bool> = refs
        .iter()
        .enumerate()
        .map(|(i, w)| !at(&condition, i) && !at(&intent, i) && !at(&city, i) && !w.starts_with('-'))
        .collect();
    let candidates: Vec<Vec<&str>> = refs
        .iter()
        .zip(&droppable)
        .filter(|(_, d)| **d)
        .map(|(w, _)| letters(w))
        .collect();
    // Vietnamese is written in syllables: with marks, or without them and mostly short words.
    let vietnamese = candidates.iter().flatten().any(|l| !l.is_ascii());
    // A letter past the BMP counts twice in JavaScript, but such a word is `vietnamese` already.
    let syllables = candidates.iter().filter(|w| w.len() >= 4).count() * 2 < candidates.len();
    if vietnamese || syllables || candidates.len() > WORD_DROP_MAX_WORDS {
        let none = vec![false; words.len()];
        return (words, none);
    }
    (words, droppable)
}

/// The shorter queries to try, in order. `counts[i]` is how many listings word `i` matches alone (only droppable words are read).
#[must_use]
pub fn word_drop_candidates(words: &[String], droppable: &[bool], counts: &[i64]) -> Vec<String> {
    let may_drop = |i: usize| droppable.get(i).copied().unwrap_or(false);
    let count = |i: usize| counts.get(i).copied().unwrap_or(0);
    let idx: Vec<usize> = (0..words.len()).filter(|&i| may_drop(i)).collect();
    if idx.len() < 2 {
        return Vec::new();
    }
    let mut keep: Vec<usize> = idx.iter().copied().filter(|&i| count(i) > 0).collect();
    let all = words.join(" ");
    let mut out: Vec<String> = Vec::new();
    let emit = |keep: &[usize], out: &mut Vec<String>| {
        // A shorter query is worth serving only if a word it keeps has four letters or more.
        let real = keep
            .iter()
            .any(|&i| words.get(i).is_some_and(|w| letters(w).len() >= 4));
        if !real {
            return;
        }
        let q = words
            .iter()
            .enumerate()
            .filter(|(i, _)| !may_drop(*i) || keep.contains(i))
            .map(|(_, w)| w.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        if q != all && !out.contains(&q) {
            out.push(q);
        }
    };
    if keep.len() < idx.len() {
        emit(&keep, &mut out);
    }
    while out.len() < WORD_DROP_MAX_TRIES && keep.len() >= 2 {
        // The smallest count; among equals the last word.
        let Some(rarest) = keep
            .iter()
            .copied()
            .min_by_key(|&i| (count(i), std::cmp::Reverse(i)))
        else {
            break;
        };
        keep.retain(|&i| i != rarest);
        emit(&keep, &mut out);
    }
    out.truncate(WORD_DROP_MAX_TRIES);
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelQuery {
    /// The typed words that spell the model, plus the scope words.
    pub q: String,
    /// The model alone, in the typed casing.
    pub device: String,
}

/// The run of typed words that spells `model`, as `from..to`.
fn run(words: &[String], model: Option<&str>) -> Option<(usize, usize)> {
    let want = flat(model.filter(|m| !m.is_empty())?);
    (0..words.len()).find_map(|i| {
        (i + 1..=words.len().min(i + 6))
            .find(|&j| flat(&words.get(i..j).unwrap_or_default().concat()) == want)
            .map(|j| (i, j))
    })
}

/// `^s\d{2}$`, any case.
fn is_s_number(w: &str) -> bool {
    matches!(w.as_bytes(), [b's' | b'S', a, b] if a.is_ascii_digit() && b.is_ascii_digit())
}

/// The model a search names, as its own shorter search; `None` when there is no model, nothing to drop, or the search asks for
/// something that fits the model or has any other word of its own. The caller serves `q` only when [`is_device`] says so.
#[must_use]
pub fn model_query(raw: &str) -> Option<ModelQuery> {
    let words = words_of(raw);
    if !(2..=20).contains(&words.len()) {
        return None;
    }
    if fits_the_device(&replace_all(&PRICE_WORDS, &fold(raw), " ")) {
        return None;
    }
    let mut at = run(&words, model_for(&words.join(" ")).as_deref());
    // "s25 ultra cũ giá bao nhiêu": Galaxy S phones are searched without the word Galaxy.
    if at.is_none()
        && let Some(s) = words.iter().position(|w| is_s_number(w))
    {
        let rest = words.get(s..).unwrap_or_default().join(" ");
        if let Some(model) = model_for(&format!("Galaxy {rest}")) {
            let short = model
                .strip_prefix("Galaxy")
                .filter(|r| r.starts_with(is_space))
                .map_or(model.as_str(), trim_start);
            at = run(&words, Some(short));
        }
    }
    let (from, mut to) = at?;
    // "xiaomi 14t pro": the importer's rule stops at 14T, and the Pro is another phone.
    while words
        .get(to)
        .is_some_and(|w| TIER.contains(&fold(w).as_str()))
    {
        to += 1;
    }
    let refs: Vec<&str> = words.iter().map(String::as_str).collect();
    let condition = condition_word_mask(&refs);
    let intent = intent_word_mask(&refs).0;
    let scope = |i: usize, w: &str| {
        condition.get(i).copied().unwrap_or(false)
            || intent.get(i).copied().unwrap_or(false)
            || w.starts_with('-')
    };
    let known = |w: &str| {
        pieces(&fold(w)).all(|x| x.is_empty() || DESCRIBES.contains(x) || matches(&SPEC, x))
    };
    let in_model = |i: usize| i >= from && i < to;
    if refs
        .iter()
        .enumerate()
        .any(|(i, w)| !in_model(i) && !scope(i, w) && !known(w))
    {
        return None;
    }
    let kept: Vec<&str> = refs
        .iter()
        .enumerate()
        .filter(|(i, w)| in_model(*i) || scope(*i, w))
        .map(|(_, w)| *w)
        .collect();
    (kept.len() < words.len()).then(|| ModelQuery {
        q: kept.join(" "),
        device: refs.get(from..to).unwrap_or_default().join(" "),
    })
}

/// `None`: the model is not in this title; else whether the title is of the device.
fn read_title(title: &str, want: &str) -> Option<bool> {
    let folded = replace_all(&SCREEN_SIZE, &fold(title), " ");
    let words: Vec<&str> = pieces(&folded).filter(|w| !w.is_empty()).collect();
    for i in 0..words.len() {
        let mut run = String::new();
        for (j, word) in words.iter().enumerate().skip(i) {
            if run.len() >= want.len() {
                break;
            }
            run.push_str(word);
            if run != want {
                continue;
            }
            let after = words.get(j + 1..).unwrap_or_default().join(" ");
            let fit = ACCESSORY_AFTER.as_ref().and_then(|re| re.find(&after));
            let accessory = fit
                .is_some_and(|m| !matches(&COMES_WITH, after.get(..m.start()).unwrap_or_default()));
            let before = words.get(..i).unwrap_or_default().join(" ");
            return Some(!fits_the_device(&before) && !accessory);
        }
    }
    None
}

/// Is this listing (`title`, `titleVi`) the device [`model_query`] named?
#[must_use]
pub fn is_device(device: &str, listing: Option<(Option<&str>, Option<&str>)>) -> bool {
    let want = flat(device);
    let Some((title, title_vi)) = listing else {
        return false;
    };
    if want.is_empty() {
        return false;
    }
    let said = [title, title_vi].map(|t| read_title(t.unwrap_or_default(), &want));
    said.contains(&Some(true)) && !said.contains(&Some(false))
}

#[cfg(test)]
#[path = "word_drop_tests.rs"]
mod tests;
