//! `src/lib/classroom/backgrounds.ts`; unit `shared:lib/classroom#1`, note `shared-lib_classroom-1.md`.
//!
//! The room behind the avatar. The names a person reads (`BACKGROUND_LABEL`) are only shown by the browser and stay in TypeScript.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use js_compat::url::encode_component;
use serde_json::Value;

use crate::constants::words;

words! {
    /// `BACKGROUNDS`. `plain` is the screen's own colour and has no picture.
    Background {
        Classroom = "classroom",
        Study = "study",
        Library = "library",
        Tutoring = "tutoring",
        Kids = "kids",
        Cafe = "cafe",
        Plain = "plain",
    }
}

pub const DEFAULT_BACKGROUND: Background = Background::Classroom;

#[must_use]
pub fn is_background(v: &Value) -> bool {
    v.as_str().and_then(Background::of).is_some()
}

fn picture(b: Background, ending: &str) -> Option<String> {
    (b != Background::Plain).then(|| format!("/classroom/backgrounds/{}{ending}", b.as_str()))
}

#[must_use]
pub fn background_image(b: Background) -> Option<String> {
    picture(b, ".webp")
}

/// The small one for the teacher's picker.
#[must_use]
pub fn background_thumb(b: Background) -> Option<String> {
    picture(b, "-thumb.webp")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoomSize {
    Full,
    Thumb,
}

/// Where a room a teacher uploaded is served. That route checks who asks.
#[must_use]
pub fn uploaded_room_url(id: &str, size: RoomSize) -> String {
    let query = match size {
        RoomSize::Full => "",
        RoomSize::Thumb => "?size=thumb",
    };
    format!(
        "/api/classroom/backgrounds/{}/image{query}",
        encode_component(id)
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn as_the_typescript_has_them() {
        let mut seen = 0;
        for line in include_str!("../tests/fixtures/shared-lib_classroom-1-small.jsonl").lines() {
            let case: Value = js_compat::json::parse(line).unwrap();
            match case[0].as_str().unwrap() {
                "backgrounds" => assert_eq!(case[1], json!([Background::ALL, DEFAULT_BACKGROUND])),
                "background" => {
                    let b = Background::of(case[1].as_str().unwrap()).unwrap();
                    assert_eq!(case[2], json!([background_image(b), background_thumb(b)]));
                }
                "isBackground" => assert_eq!(case[2], is_background(&case[1]), "{line}"),
                "roomUrl" => {
                    let id = case[1].as_str().unwrap();
                    let ours = [RoomSize::Full, RoomSize::Thumb].map(|s| uploaded_room_url(id, s));
                    assert_eq!(case[2], json!(ours));
                }
                _ => continue,
            }
            seen += 1;
        }
        assert!(seen > 30, "{seen}");
    }
}
