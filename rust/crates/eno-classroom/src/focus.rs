//! `src/lib/classroom/focus.ts`; unit `shared:lib/classroom#2`, note `shared-lib_classroom-2.md`.
//!
//! "Working on": the mistakes of one learner that come back (`ClassroomEnrollment.focusItems`). A report adds what it found and credits what
//! the learner got right; right twice since it last came up wrong, an item is fixed. Nothing here touches the database.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::cmp::Ordering;
use std::collections::HashSet;

use eno_db::DbTime;
use indexmap::IndexMap;
use js_compat::order::{Collation, LocaleOrder, compare_utf16};
use js_compat::text;
use serde::{Deserialize, Serialize};
use serde_json::Value;

const MAX_ITEMS: usize = 20;
const FIXED_AFTER: i64 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FocusKind {
    Grammar,
    Vocabulary,
    Pronunciation,
}

impl FocusKind {
    pub const ALL: [Self; 3] = [Self::Grammar, Self::Vocabulary, Self::Pronunciation];

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Grammar => "grammar",
            Self::Vocabulary => "vocabulary",
            Self::Pronunciation => "pronunciation",
        }
    }

    /// Exactly one of the three words.
    #[must_use]
    pub fn of(value: Option<&Value>) -> Option<Self> {
        let word = value?.as_str()?;
        Self::ALL.into_iter().find(|kind| kind.as_str() == word)
    }
}

/// The field order is that of the stored JSON.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FocusItem {
    /// The kind and the label in one spelling: `grammar:past tense -ed`.
    pub key: String,
    pub kind: FocusKind,
    pub label: String,
    /// In how many sessions it came up.
    pub count: i64,
    /// How often it was right since it last came up.
    pub right_streak: i64,
    pub last_seen: String,
    pub fixed: bool,
}

/// `replace(/\s+/g, ' ').trim()`
pub(crate) fn collapse(s: &str) -> String {
    let words: Vec<&str> = s
        .split(text::is_space)
        .filter(|word| !word.is_empty())
        .collect();
    words.join(" ")
}

fn norm(s: &str) -> String {
    text::utf16_truncate(&collapse(&text::to_lower_case(s)), 80)
}

/// The label as it is kept. Cut first, then trimmed.
fn label_of(s: &str) -> String {
    text::trim(&text::utf16_truncate(s, 80)).to_owned()
}

fn key_of(kind: FocusKind, label: &str) -> String {
    format!("{}:{}", kind.as_str(), norm(label))
}

/// `Number.isInteger`: `2.0` is one, `"2"` is not.
pub(crate) fn integer(value: Option<&Value>) -> Option<i64> {
    let value = value?;
    value.as_i64().or_else(|| {
        value
            .as_f64()
            .filter(|n| n.fract() == 0.0)
            .map(|n| n as i64)
    })
}

/// What is stored, made valid; the stored key is not read.
#[must_use]
pub fn parse_focus_items(v: &Value) -> Vec<FocusItem> {
    let item = |o: &Value| {
        let kind = FocusKind::of(o.get("kind"))?;
        let label = label_of(o.get("label")?.as_str()?);
        if label.is_empty() {
            return None;
        }
        Some(FocusItem {
            key: key_of(kind, &label),
            kind,
            label,
            count: integer(o.get("count")).unwrap_or(1),
            right_streak: integer(o.get("rightStreak")).unwrap_or(0),
            last_seen: o
                .get("lastSeen")
                .and_then(Value::as_str)
                .unwrap_or("1970-01-01T00:00:00.000Z")
                .to_owned(),
            fixed: o.get("fixed") == Some(&Value::Bool(true)),
        })
    };
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(item)
        .take(MAX_ITEMS)
        .collect()
}

/// `b.lastSeen.localeCompare(a.lastSeen)`
fn latest_first() -> impl Fn(&FocusItem, &FocusItem) -> Ordering {
    let order = LocaleOrder::new(Collation::Default);
    move |a, b| match &order {
        Some(order) => order.compare(&b.last_seen, &a.last_seen),
        None => compare_utf16(&b.last_seen, &a.last_seen),
    }
}

/// One report's findings merged in. `found` came up again and is open again; a line of `right_again` ("kind: label") is credited. An item
/// nobody spoke of keeps its credit. Over the limit the fixed ones go first, then the open ones seen longest ago, never a new finding.
#[must_use]
pub fn merge_focus(
    items: Vec<FocusItem>,
    found: &[(FocusKind, String)],
    right_again: &[String],
    now: DbTime,
) -> Vec<FocusItem> {
    let mut by_key: IndexMap<String, FocusItem> = items
        .into_iter()
        .map(|item| (item.key.clone(), item))
        .collect();
    let mut seen = HashSet::new();
    for (kind, label) in found {
        let label = label_of(label);
        if norm(&label).is_empty() {
            continue;
        }
        let key = key_of(*kind, &label);
        if !seen.insert(key.clone()) {
            continue;
        }
        let item = by_key.entry(key.clone()).or_insert_with(|| FocusItem {
            key,
            kind: *kind,
            label,
            count: 0,
            right_streak: 0,
            last_seen: String::new(),
            fixed: false,
        });
        item.count = item.count.saturating_add(1);
        item.right_streak = 0;
        item.fixed = false;
        item.last_seen = now.to_string();
    }
    let right: HashSet<String> = right_again
        .iter()
        .filter_map(|line| key_of_line(line))
        .collect();
    for item in by_key.values_mut() {
        if !item.fixed && !seen.contains(&item.key) && right.contains(&item.key) {
            item.right_streak = item.right_streak.saturating_add(1);
            item.fixed = item.right_streak >= FIXED_AFTER;
        }
    }
    let latest_first = latest_first();
    let mut all: Vec<FocusItem> = by_key.into_values().collect();
    all.sort_by(|a, b| {
        let (new_a, new_b) = (seen.contains(&a.key), seen.contains(&b.key));
        new_b
            .cmp(&new_a)
            .then(a.fixed.cmp(&b.fixed))
            .then_with(|| latest_first(a, b))
    });
    all.truncate(MAX_ITEMS);
    all.sort_by(|a, b| {
        a.fixed
            .cmp(&b.fixed)
            .then(b.count.cmp(&a.count))
            .then_with(|| latest_first(a, b))
    });
    all
}

/// `/^\s*(grammar|vocabulary|pronunciation)\s*:\s*(.+)$/i`: the key of the line, `None` without a known kind and a label.
fn key_of_line(line: &str) -> Option<String> {
    let line = text::trim_start(line);
    let (kind, rest) = FocusKind::ALL.into_iter().find_map(|kind| {
        let (word, rest) = line.split_at_checked(kind.as_str().len())?;
        word.eq_ignore_ascii_case(kind.as_str())
            .then_some((kind, rest))
    })?;
    let label = text::trim_start(text::trim_start(rest).strip_prefix(':')?);
    let one_line = !label.contains(['\n', '\r', '\u{2028}', '\u{2029}']);
    (one_line && !label.is_empty()).then(|| key_of(kind, label))
}

/// The open items as `kind: label`, most frequent first, at most `n`.
#[must_use]
pub fn working_on_lines(v: &Value, n: usize) -> Vec<String> {
    let latest_first = latest_first();
    let mut open = parse_focus_items(v);
    open.retain(|item| !item.fixed);
    open.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| latest_first(a, b)));
    open.iter()
        .take(n)
        .map(|item| format!("{}: {}", item.kind.as_str(), item.label))
        .collect()
}

#[cfg(test)]
#[path = "focus_tests.rs"]
mod tests;
