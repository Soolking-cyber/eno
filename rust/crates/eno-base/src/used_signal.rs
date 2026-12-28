//! `src/lib/used-signal.ts`; unit `shared:lib#63`, note `shared-lib-63.md`.
//!
//! Does a shop's title or address say that the thing is second-hand? The importers on this Mac run the TypeScript: both must give one
//! answer. The patterns are its own, in JavaScript's syntax. They have no step limit: cap a text that comes from a visitor.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use js_compat::{text::nfc, text::to_lower_case, url::decode_component};
use regress::Regex;

use crate::utils::no_odd_letters;

const NOT_A_CONDITION: &str = r"\b2nd\s+(?:edition|gen(?:eration)?|reprint)\b";
const USED_URL: &str = r"(?<!(?:dung|cong|chung|dan|nguyen))-cu(?:-(?:dep|tray|xuoc|da-kich|dkh|ch|chinh|doi-bao-hanh|ko|esim|pin|9\d|\d+(?:gb|tb)|\d{5,})(?=-|\.html|$)|\.html|$)|like-?new";

fn used_text() -> String {
    let b = r"(?<![\p{L}\p{N}])";
    let e = r"(?![\p{L}\p{N}])";
    // "pin 90 giờ" is a running time, not the state of a battery.
    let not_a_duration =
        r"(?!\s*(?:giờ|tiếng|phút|ngày|h|hrs?|hours?|mins?|minutes?|mah)(?![\p{L}]))";
    [
        format!("{b}cũ{e}"),
        "qua sử dụng".to_owned(),
        "like ?new".to_owned(),
        format!("{b}2nd{e}"),
        "second.?hand".to_owned(),
        format!(
            r"(?<!(?:be|is|are|was|were|been|being|can|commonly|widely|often|easily|mostly|frequently|rarely|never|not)\s){b}used{e}(?!\s+(?:for|with|to|in|on|by|as|when|after|while|at|from|under|if|together){e})"
        ),
        r"(?<!(?:kệ|tủ|quầy|bàn|giá|mô hình)\s)trưng bày".to_owned(),
        "refurb".to_owned(),
        "máy đẹp".to_owned(),
        format!("{b}cpo{e}"),
        format!("{b}pin (?:100|[89][0-9]){e}{not_a_duration}"),
        format!("{b}battery (?:100|[89][0-9]){e}{not_a_duration}"),
        "sạc [0-9]+ lần".to_owned(),
        "charge cycles".to_owned(),
    ]
    .join("|")
}

struct Rules {
    used_text: Regex,
    not_a_condition: Regex,
    used_url: Regex,
}

/// `None` only if one does not compile; a test says they do.
static RULES: LazyLock<Option<Rules>> = LazyLock::new(|| {
    Some(Rules {
        used_text: Regex::with_flags(&used_text(), "iu").ok()?,
        not_a_condition: Regex::with_flags(NOT_A_CONDITION, "iu").ok()?,
        used_url: Regex::with_flags(USED_URL, "i").ok()?,
    })
});

#[must_use]
pub fn text_says_used(t: Option<&str>) -> bool {
    let (Some(rules), Some(t)) = (RULES.as_ref(), t) else {
        return false;
    };
    let t = rules.not_a_condition.replace_all(&nfc(t), " ");
    rules.used_text.find(&t).is_some()
}

#[must_use]
pub fn url_says_used(u: Option<&str>) -> bool {
    let (Some(rules), Some(u)) = (RULES.as_ref(), u) else {
        return false;
    };
    let u = nfc(u);
    let u = decode_component(&u).unwrap_or(u);
    rules
        .used_url
        .find(&no_odd_letters(&to_lower_case(&u)))
        .is_some()
}

#[must_use]
pub fn is_used_title(title: Option<&str>, title_vi: Option<&str>, url: Option<&str>) -> bool {
    text_says_used(title) || text_says_used(title_vi) || url_says_used(url)
}
