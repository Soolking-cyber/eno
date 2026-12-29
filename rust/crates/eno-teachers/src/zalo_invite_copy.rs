//! `src/lib/teachers/zalo-invite-copy.ts`; unit `area:cron-cover-zalo-invite#1`, note `area-cron-cover-zalo-invite-1.md`.
//!
//! The owner's approved words for the one-time "Zalo for urgent cover" invite. They are exported
//! (`rust/contract/zalo-invite.json`); only the first name is put in here.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use js_compat::text::{is_space, utf16_truncate};
use regress::Regex;
use serde::Deserialize;

pub const ZALO_INVITE_TYPE: &str = "teacher_zalo_invite";

/// Where the name goes in [`Words::first`] and [`Words::later`].
const NAME: &str = "{name}";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Words {
    pub title: String,
    pub chat_body: String,
    pub bell_body: String,
    /// The message to a teacher the desk never wrote to.
    first: String,
    later: String,
}

/// `None` only if the file is broken; it is compiled in, and a test reads it.
pub static WORDS: LazyLock<Option<Words>> =
    LazyLock::new(|| serde_json::from_str(include_str!("../../../contract/zalo-invite.json")).ok());

/// What a name may keep: `[\p{L}\p{M}'-]`.
static NAME_LETTER: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::with_flags(r"^[\p{L}\p{M}'-]$", "u").ok());

/// The first word of the full name, letters only, at most 30 UTF-16 units; empty when there is none.
fn greeted(first_name: &str) -> String {
    // `split(/\s+/)[0]`: a name that starts with a space has an empty first word.
    let word = first_name.split(is_space).next().unwrap_or_default();
    let kept: String = word
        .chars()
        .filter(|letter| {
            let mut bytes = [0; 4];
            NAME_LETTER
                .as_ref()
                .is_some_and(|keep| keep.find(letter.encode_utf8(&mut bytes)).is_some())
        })
        .collect();
    utf16_truncate(&kept, 30)
}

/// `composeCoverZaloInvite`. `None` only if the exported words cannot be read.
#[must_use]
pub fn compose_cover_zalo_invite(first_name: Option<&str>, first: bool) -> Option<String> {
    let words = WORDS.as_ref()?;
    let text = if first { &words.first } else { &words.later };
    let name = greeted(first_name.unwrap_or_default());
    let name = if name.is_empty() {
        name
    } else {
        format!(" {name}")
    };
    Some(text.replacen(NAME, &name, 1))
}
