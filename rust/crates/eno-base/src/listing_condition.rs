//! `src/lib/listing-condition.ts`; unit `shared:lib#26`, note `shared-lib-26.md`.
//!
//! `Listing.condition` is free text, so "used" is: something stands there, and it is not new-ish. ⚠️ Without the first half every service
//! and every job would be used.
#![warn(unused, clippy::all, clippy::todo)]

use eno_db::sqlx::Postgres;
use eno_db::sqlx::QueryBuilder;
use js_compat::text::{is_space, nfc, to_lower_case, trim};
use serde::Serialize;

/// One of the three words a seller picks. The keys go out in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    /// As it is stored.
    pub value: &'static str,
    pub label: &'static str,
    pub label_vi: &'static str,
}

pub const CONDITION_CHOICES: [Choice; 3] = [
    Choice {
        value: "new",
        label: "New",
        label_vi: "Mới",
    },
    Choice {
        value: "like_new",
        label: "Like new",
        label_vi: "Như mới",
    },
    Choice {
        value: "used",
        label: "Used",
        label_vi: "Đã dùng",
    },
];

/// The two halves browse knows. `like_new` is filed under `New`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Condition {
    New,
    Used,
}

/// ⛔ Any other word is no filter, never "used": it comes from the address as the visitor wrote it.
#[must_use]
pub fn condition_filter(c: Option<&str>) -> Option<Condition> {
    match c {
        Some("new" | "like_new") => Some(Condition::New),
        Some("used") => Some(Condition::Used),
        _ => None,
    }
}

/// `conditionWhere`, in brackets. `alias` is the table's name in the query, with or without its dot, or nothing; it is our own text.
pub fn push_condition(qb: &mut QueryBuilder<Postgres>, alias: &str, condition: Condition) {
    let dot = if alias.is_empty() || alias.ends_with('.') {
        ""
    } else {
        "."
    };
    let column = format!("{alias}{dot}condition");
    let newish = format!("({column} ILIKE '%new%' OR {column} ILIKE '%mới%')");
    match condition {
        Condition::New => qb.push(newish),
        Condition::Used => qb.push(format!("({column} IS NOT NULL AND NOT {newish})")),
    };
}

/// A seller's word for one of the three becomes its stored value. Any other text stays as written, trimmed.
#[must_use]
pub fn canonical_condition(raw: &str) -> String {
    let text = trim(raw);
    let mut key = String::with_capacity(text.len());
    let mut in_gap = false;
    for c in to_lower_case(&nfc(text)).chars() {
        let gap = is_space(c) || matches!(c, '_' | '-');
        if !gap {
            key.push(c);
        } else if !in_gap {
            key.push(' ');
        }
        in_gap = gap;
    }
    match key.as_str() {
        "new" | "brand new" | "mới" => "new",
        "like new" | "used like new" | "như mới" => "like_new",
        "used" | "đã dùng" | "đã qua sử dụng" => "used",
        _ => text,
    }
    .to_owned()
}

/// The choice a stored value names, or none for the seller's own words.
#[must_use]
pub fn condition_choice(raw: Option<&str>) -> Option<&'static Choice> {
    let value = canonical_condition(raw?);
    CONDITION_CHOICES.iter().find(|c| c.value == value)
}
