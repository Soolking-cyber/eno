//! `src/lib/offer-lines.ts`; unit `shared:lib#35`, note `shared-lib-35.md`.
//!
//! The lines about an offer that are stored in both languages at once: one place for those who write them and those who read them back.
//! `offerLineKind` has only a browser caller and stays TypeScript (decision 9).
#![warn(unused, clippy::all, clippy::todo)]

use std::borrow::Cow;

use js_compat::intl::{Locale, format_number};

use crate::vnd::MoneyLocale;

pub const OFFER_ACCEPTED_LINE: &str = "✅ Đã chấp nhận · Offer accepted";
pub const OFFER_DECLINED_LINE: &str = "❌ Đã từ chối · Offer declined";
pub const OFFER_MADE_LINE: &str = "Trả giá · Offered";

/// An offer line with its amount grouped for the reader: `3.000.000 đ` for Vietnamese. Any other text comes back as it is, and so does
/// what follows the amount. Nothing has to end after `đ`: `3,000 đồng` is read as an amount too.
pub fn localize_offer_line(text: &str, l: MoneyLocale) -> Cow<'_, str> {
    let Some((head, digits, rest)) = parts(text) else {
        return Cow::Borrowed(text);
    };
    let locale = match l {
        MoneyLocale::En => Locale::En,
        MoneyLocale::Vi => Locale::Vi,
    };
    let amount = format_number(js_compat::number::from_text(&digits), locale, 0, 0);
    Cow::Owned(format!("{head}{amount} đ{rest}"))
}

/// The line up to its amount, the amount's digits, and what comes after ` đ`.
fn parts(text: &str) -> Option<(&str, String, &str)> {
    let after = [OFFER_ACCEPTED_LINE, OFFER_DECLINED_LINE]
        .iter()
        .find_map(|line| text.strip_prefix(line)?.strip_prefix(" — "))
        .or_else(|| text.strip_prefix(OFFER_MADE_LINE)?.strip_prefix(' '))?;
    let end = after.find(|c: char| !c.is_ascii_digit() && c != ',')?;
    let (amount, rest) = after.split_at(end);
    let rest = rest.strip_prefix(" đ")?;
    let mut groups = amount.split(',');
    let grouped = groups
        .next()
        .is_some_and(|first| (1..=3).contains(&first.len()))
        && groups.all(|group| group.len() == 3);
    let head = &text[..text.len() - after.len()];
    grouped.then(|| (head, amount.replace(',', ""), rest))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// `[text, vi, en]`; null where TypeScript gave the text back unchanged.
    fn replay(cases: &str) -> usize {
        for line in cases.lines() {
            let (text, vi, en): (String, Option<String>, Option<String>) =
                serde_json::from_str(line).unwrap();
            for (locale, expected) in [(MoneyLocale::Vi, vi), (MoneyLocale::En, en)] {
                let expected = expected.as_deref().unwrap_or(&text);
                assert_eq!(localize_offer_line(&text, locale), expected, "{text:?}");
            }
        }
        cases.lines().count()
    }

    #[test]
    fn as_in_typescript() {
        let cases = include_str!("../tests/fixtures/shared-lib-35-lines.jsonl");
        assert!(replay(cases) > 400);
    }

    /// `SHARED_LIB_35_FULL`: the folder with the unpacked recordings (`oracle/full/*.gz`).
    #[test]
    #[ignore = "needs the full recording"]
    fn the_full_recording() {
        let folder = std::env::var("SHARED_LIB_35_FULL").unwrap();
        let cases = std::fs::read_to_string(format!("{folder}/lines.jsonl")).unwrap();
        assert!(replay(&cases) > 30_000);
    }
}
