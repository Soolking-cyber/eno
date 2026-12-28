//! `src/lib/classroom/persona.ts`; unit `shared:lib/classroom#4`, note `shared-lib_classroom-4.md`.
//!
//! The avatar's character: the chips a teacher picks and the bounds of the persona text.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use js_compat::text::{trim, utf16_truncate};
use serde::Serialize;
use serde_json::Value;

use crate::backgrounds::{Background, DEFAULT_BACKGROUND};
use crate::constants::words;

/// What a chip is called.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Label {
    pub en: &'static str,
    pub vi: &'static str,
}

/// A list of words with the English and Vietnamese name of each: `TONE_LABEL` and the like.
macro_rules! chips {
    ($(#[$about:meta])* $name:ident { $($variant:ident = $word:literal : $en:literal, $vi:literal;)+ }) => {
        words! { $(#[$about])* $name { $($variant = $word),+ } }

        impl $name {
            #[must_use]
            pub const fn label(self) -> Label {
                match self {
                    $(Self::$variant => Label { en: $en, vi: $vi }),+
                }
            }
        }
    };
}

chips! {
    /// `TONES`
    Tone {
        Warm = "warm": "Warm & patient", "Ấm áp & kiên nhẫn";
        Cheerful = "cheerful": "Cheerful & fun", "Vui vẻ & hài hước";
        Calm = "calm": "Calm & clear", "Điềm tĩnh & rõ ràng";
        Direct = "direct": "Direct & focused", "Thẳng thắn & tập trung";
    }
}

chips! {
    /// `PACES`
    Pace {
        Slow = "slow": "Slow & simple", "Chậm & đơn giản";
        Natural = "natural": "Natural speed", "Tốc độ tự nhiên";
    }
}

chips! {
    /// `TOPICS`
    Topic {
        DailyLife = "daily-life": "Daily life", "Cuộc sống hằng ngày";
        School = "school": "School", "Trường học";
        Work = "work": "Work", "Công việc";
        Travel = "travel": "Travel", "Du lịch";
        Food = "food": "Food", "Ẩm thực";
        Music = "music": "Music", "Âm nhạc";
        Movies = "movies": "Movies", "Phim ảnh";
        Sport = "sport": "Sport", "Thể thao";
        Games = "games": "Games", "Trò chơi";
        Animals = "animals": "Animals", "Động vật";
        Nature = "nature": "Nature", "Thiên nhiên";
        Technology = "technology": "Technology", "Công nghệ";
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Traits {
    pub tone: Tone,
    pub pace: Pace,
    pub topics: Vec<Topic>,
    /// The room behind the avatar.
    pub background: Background,
}

pub const MAX_TOPICS: usize = 5;
/// The avatar's display name.
pub const AVATAR_NAME_MAX: i64 = 40;
/// The tutor card's "best for" line.
pub const BEST_FOR_MAX: i64 = 80;
/// The persona text the tutor plays.
pub const PERSONA_MAX: i64 = 1200;

const DEFAULT_TOPICS: [Topic; 3] = [Topic::DailyLife, Topic::Food, Topic::Travel];

/// `DEFAULT_TRAITS`
#[must_use]
pub fn default_traits() -> Traits {
    Traits {
        tone: Tone::Warm,
        pace: Pace::Natural,
        topics: DEFAULT_TOPICS.to_vec(),
        background: DEFAULT_BACKGROUND,
    }
}

/// Any stored or submitted value as valid traits: unknown entries dropped, defaults filled.
#[must_use]
pub fn parse_traits(value: &Value) -> Traits {
    let word = |name| value.get(name).and_then(Value::as_str);
    let fallback = default_traits();
    let topics = match value.get("topics").and_then(Value::as_array) {
        Some(list) => {
            let mut topics = Vec::new();
            for topic in list.iter().filter_map(|t| t.as_str().and_then(Topic::of)) {
                if topics.len() < MAX_TOPICS && !topics.contains(&topic) {
                    topics.push(topic);
                }
            }
            topics
        }
        None => fallback.topics,
    };
    Traits {
        tone: word("tone").and_then(Tone::of).unwrap_or(fallback.tone),
        pace: word("pace").and_then(Pace::of).unwrap_or(fallback.pace),
        topics,
        background: word("background")
            .and_then(Background::of)
            .unwrap_or(fallback.background),
    }
}

/// Line ends made `\n`, runs of spaces and tabs one space, never more than one empty line, trimmed, at most `max` UTF-16 units.
/// What is not a text is empty.
#[must_use]
pub fn clean_text(value: &Value, max: usize) -> String {
    let Some(text) = value.as_str() else {
        return String::new();
    };
    let mut out = String::with_capacity(text.len());
    let mut breaks = 0;
    let mut spaced = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' | '\n' => {
                if c == '\r' {
                    chars.next_if_eq(&'\n');
                }
                spaced = false;
                breaks += 1;
                if breaks <= 2 {
                    out.push('\n');
                }
            }
            ' ' | '\t' => {
                breaks = 0;
                if !spaced {
                    out.push(' ');
                }
                spaced = true;
            }
            _ => {
                breaks = 0;
                spaced = false;
                out.push(c);
            }
        }
    }
    utf16_truncate(trim(&out), max)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn characters_are_as_in_typescript() {
        let mut seen = 0;
        for line in include_str!("../tests/fixtures/shared-lib_classroom-4-persona.jsonl").lines() {
            let case: Value = js_compat::json::parse(line).unwrap();
            let [name, args, want] = [&case[0], &case[1], &case[2]];
            let ours = match name.as_str().unwrap() {
                "parseTraits" => json!(parse_traits(&args[0])),
                "cleanText" => json!(clean_text(
                    &args[0],
                    usize::try_from(args[1].as_u64().unwrap()).unwrap()
                )),
                "labels" => {
                    let chip =
                        |w: &str, l: Label| (w.to_owned(), json!({ "en": l.en, "vi": l.vi }));
                    let tones: serde_json::Map<_, _> = Tone::ALL
                        .iter()
                        .map(|t| chip(t.as_str(), t.label()))
                        .collect();
                    let paces: serde_json::Map<_, _> = Pace::ALL
                        .iter()
                        .map(|t| chip(t.as_str(), t.label()))
                        .collect();
                    let topics: serde_json::Map<_, _> = Topic::ALL
                        .iter()
                        .map(|t| chip(t.as_str(), t.label()))
                        .collect();
                    json!([
                        tones,
                        paces,
                        topics,
                        default_traits(),
                        MAX_TOPICS,
                        AVATAR_NAME_MAX,
                        BEST_FOR_MAX,
                        PERSONA_MAX
                    ])
                }
                _ => continue,
            };
            assert_eq!(&ours, want, "{line}");
            seen += 1;
        }
        assert!(seen > 250, "{seen}");
    }
}
