//! `src/lib/classroom/library-avatars.ts`; unit `shared:lib/classroom#2`, note `shared-lib_classroom-2.md`.
//!
//! The ready-made 3D avatars a teacher can pick: a list curated by hand, adults only. An id that is not here is refused. It comes from
//! `rust/contract/classroom-report.json`.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use serde::Deserialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct Label {
    pub en: &'static str,
    pub vi: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AvatarStyle {
    Realistic,
    Stylised,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct LibraryAvatar {
    /// The avatar's id at Spatius.
    pub id: &'static str,
    pub label: Label,
    /// A picture we host: `/classroom/avatars/<id>.webp`.
    pub preview: &'static str,
    pub style: AvatarStyle,
}

#[derive(Default, Deserialize)]
#[serde(bound(deserialize = "'de: 'static"))]
struct Contract {
    avatars: Vec<LibraryAvatar>,
}

fn read() -> serde_json::Result<Contract> {
    serde_json::from_str(include_str!("../../../contract/classroom-report.json"))
}

/// The file is compiled in and a test reads it, so the empty list is never served.
static AVATARS: LazyLock<Vec<LibraryAvatar>> = LazyLock::new(|| {
    read()
        .unwrap_or_else(|error| {
            tracing::error!(%error, "classroom-report.json");
            Contract::default()
        })
        .avatars
});

/// `LIBRARY_AVATARS`, in the order the wizard shows them.
#[must_use]
pub fn library_avatars() -> &'static [LibraryAvatar] {
    &AVATARS
}

#[must_use]
pub fn library_avatar_by_id(id: &str) -> Option<&'static LibraryAvatar> {
    AVATARS.iter().find(|avatar| avatar.id == id)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn as_the_typescript_has_them() {
        let mut seen = 0;
        for line in include_str!("../tests/fixtures/shared-lib_classroom-2-words.jsonl").lines() {
            let case: Value = js_compat::json::parse(line).unwrap();
            if case[0] == "avatars" {
                let ours: Vec<Value> = library_avatars()
                    .iter()
                    .map(|a| {
                        let style = match a.style {
                            AvatarStyle::Realistic => "realistic",
                            AvatarStyle::Stylised => "stylised",
                        };
                        json!({ "id": a.id, "label": { "en": a.label.en, "vi": a.label.vi }, "preview": a.preview, "style": style })
                    })
                    .collect();
                assert_eq!(Value::from(ours), case[1]);
                seen += 1;
            } else if case[0] == "avatar" {
                let found = library_avatar_by_id(case[1].as_str().unwrap());
                assert_eq!(json!(found.map(|a| a.label.en)), case[2], "{line}");
                seen += 1;
            }
        }
        assert_eq!(seen, 15);
    }
}
