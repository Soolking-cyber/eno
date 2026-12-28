//! The languages a post teaches or a teacher names, what a title says of the role, and whether a post is written in Vietnamese.

use js_compat::text::{nfc, trim};

use super::pattern::{Pattern, Units, cut, group, padded, units};
use super::places::plain_place_names;
use super::{fold_post, patterns as p};

static LANGUAGE_TAUGHT: [&Pattern; 5] = [
    &p::LANGUAGE_TAUGHT_1,
    &p::LANGUAGE_TAUGHT_2,
    &p::LANGUAGE_TAUGHT_3,
    &p::LANGUAGE_TAUGHT_4,
    &p::LANGUAGE_TAUGHT_5,
];

/// `VI_LANGUAGE_NAME`: Vietnamese names a teacher may write, folded.
const VI_LANGUAGE_NAMES: [(&str, &str); 10] = [
    (" tieng trung ", "chinese"),
    (" tieng hoa ", "chinese"),
    (" tieng han ", "korean"),
    (" tieng nhat ", "japanese"),
    (" tieng phap ", "french"),
    (" tieng duc ", "german"),
    (" tieng tay ban nha ", "spanish"),
    (" tieng nga ", "russian"),
    (" tieng thai ", "thai"),
    (" tieng viet ", "vietnamese"),
];

/// `VI_ONLY_WORDS`: without the words that English has too (can, day, gap) and the syllables that are mostly places (quan, hoc, cau).
const VI_ONLY_WORDS: &str = "tuyen giao vien luong trieu lop nguoi duoc khong nhung cua voi lien thoi gian yeu kinh nghiem uu sinh truong ngay thang buoi chieu viec tieng nhan hoac cac mot nhieu hien tai dia gio tuan tro giang dang ky ung muon minh chung chi bang cap ho so phu huynh";

static MARKS: Pattern = Pattern::with_flags(
    "[ăâđêôơưàáạảãằắặẳẵầấậẩẫèéẹẻẽềếệểễìíịỉĩòóọỏõồốộổỗờớợởỡùúụủũừứựửữỳýỵỷỹ]",
    "i",
);
static LETTERS: Pattern = Pattern::with_flags(r"\p{L}", "u");
static WORDS: Pattern = Pattern::new("[a-z]+");

fn canonical(word: &str) -> &str {
    match word {
        "mandarin" | "cantonese" => "chinese",
        "espanol" => "spanish",
        "francais" => "french",
        "deutsch" => "german",
        _ => word,
    }
}

pub fn add(out: &mut Vec<String>, name: &str) {
    if !out.iter().any(|there| there == name) {
        out.push(name.to_owned());
    }
}

/// The text without "không cần bản ngữ", which is the opposite of a cue for foreigners.
fn without_negated_cues(t: &Units) -> Vec<u16> {
    p::NEGATED_CUE.blank(t)
}

/// `readLanguages`: none when the post is about English, or recruits a native or foreign teacher.
pub fn read_languages(t: &Units) -> Vec<String> {
    let mut out = Vec::new();
    if p::ENGLISH_TAUGHT.test(t) || p::FOREIGNER_CUE.test(&without_negated_cues(t)) {
        return out;
    }
    for pattern in LANGUAGE_TAUGHT {
        for m in pattern.all(t) {
            if let Some(word) = group(t, &m, 1) {
                add(&mut out, canonical(&word));
            }
        }
    }
    out
}

/// `languageNames`: every language a teacher names, else the words as written, folded; nothing for a blank entry.
pub fn language_names(raw: &str) -> Vec<String> {
    let t = padded(&p::NOT_LETTERS.blank(&units(&fold_post(raw))));
    let t = String::from_utf16_lossy(&t);
    let mut out = Vec::new();
    for (vi, name) in VI_LANGUAGE_NAMES {
        if t.contains(vi) {
            add(&mut out, name);
        }
    }
    let t = trim(&t);
    for word in t.split(' ') {
        if p::LANGUAGE_WORD.test(&units(word)) {
            add(&mut out, canonical(word));
        }
    }
    if out.is_empty() && !t.is_empty() {
        out.push(t.to_owned());
    }
    out
}

/// The part of a title that names the teacher, or its first, before " at ".
fn title_role(title: &str) -> Vec<u16> {
    let title = units(title);
    let folded = |part: &Units| units(&fold_post(&String::from_utf16_lossy(part)));
    let mut parts = Vec::new();
    let mut from = 0;
    for m in p::TITLE_SEPARATOR.all(&title) {
        parts.push(folded(cut(&title, from, m.start())));
        from = m.end();
    }
    parts.push(folded(cut(&title, from, title.len())));
    let role = parts.iter().find(|part| p::ROLE_WORD.test(part));
    let Some(role) = role.or(parts.first()) else {
        return Vec::new();
    };
    let end = p::TITLE_AT.first(role).map_or(role.len(), |m| m.start());
    cut(role, 0, end).to_vec()
}

/// `titleNamesOtherSubject`: the role is for an academic subject that no teacher's profile can hold, with no English, STEM or language beside it.
pub fn title_names_other_subject(title: &str) -> bool {
    let role = title_role(title);
    let rest = || p::EMPLOYER_PHRASE.blank(&p::OTHER_ACADEMIC_TITLE.blank(&role));
    p::OTHER_ACADEMIC_TITLE.test(&role)
        && !p::TEACHABLE_TITLE.test(&rest())
        && title_languages(title).is_empty()
}

/// `titleLanguages`: the other language whose teacher the title asks for.
pub fn title_languages(title: &str) -> Vec<String> {
    let role = p::EMPLOYER_PHRASE.blank(&title_role(title));
    let mut out = Vec::new();
    if p::ENGLISH_NAMED.test(&role) {
        return out;
    }
    for m in p::TITLE_LANGUAGE_ROLE.all(&role) {
        if let Some(word) = group(&role, &m, 1).or_else(|| group(&role, &m, 2)) {
            add(&mut out, canonical(&word));
        }
    }
    out
}

/// `titleAsksNationality`: "[Expat only] English Teacher".
pub fn title_asks_nationality(title: &str) -> bool {
    p::FOREIGNERS_ONLY_TITLE.test(&units(&fold_post(title)))
}

/// "(Vietnamese candidates ONLY) Full-time Lecturer".
pub fn title_takes_vietnamese_only(title: &str) -> bool {
    p::VIETNAMESE_ONLY.test(&units(&fold_post(title)))
}

/// `titleIsVietnameseOnly`: a Vietnamese role with no English one beside it and no cue for foreigners.
pub fn title_is_vietnamese_only(title: &str) -> bool {
    let t = without_negated_cues(&units(&fold_post(title)));
    p::VI_ROLE.test(&t) && !p::ROLE_WORD_EN.test(&t) && !p::FOREIGNER_CUE.test(&t)
}

/// `vietnameseWithoutForeignerCue`, on the text as it was written.
pub fn vietnamese_without_foreigner_cue(text: &str) -> bool {
    let t = without_negated_cues(&units(&fold_post(text)));
    written_in_vietnamese(text, &t) && !p::FOREIGNER_CUE.test(&t)
}

/// By its accents or, typed without them, by how many of its words only Vietnamese has. A place name is one word, not its syllables:
/// else every "Ho Chi Minh" counted as three.
fn written_in_vietnamese(text: &str, folded: &Units) -> bool {
    let text = units(&nfc(text));
    let letters = LETTERS.count_characters(&text);
    if letters > 0 && share(MARKS.all(&text).count(), letters) >= 0.06 {
        return true;
    }
    let vietnamese = |word: &str| VI_ONLY_WORDS.split(' ').any(|w| w == word);
    let mut rest = padded(&p::NOT_WORD.blank(folded));
    let (mut words, mut vi) = (0, 0);
    for place in plain_place_names() {
        rest = place.replace(&rest, |name| {
            words += 1;
            if String::from_utf16_lossy(name).split(' ').any(vietnamese) {
                vi += 1;
            }
            units(" ")
        });
    }
    for m in WORDS.all(&rest) {
        words += 1;
        if group(&rest, &m, 0).is_some_and(|word| vietnamese(&word)) {
            vi += 1;
        }
    }
    vi >= 4 && share(vi, words) >= 0.2
}

#[expect(clippy::cast_precision_loss, reason = "counts of a text")]
fn share(part: usize, whole: usize) -> f64 {
    part as f64 / whole as f64
}
