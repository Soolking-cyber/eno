//! `src/lib/district-match.ts`; unit `shared:lib#10`, note `shared-lib-10.md`.
//!
//! How a spelling of the picker's list is looked for in a listing: the filter, and [`text_matches`], its twin for one text. ⛔ "Quận 1" is
//! also the start of "Quận 10", "Quận 11" and "Quận 12", so a spelling that ends in a digit counts only where the number ends too.

#![warn(unused, clippy::all, clippy::todo)]

use crate::{
    district_query::{district, districts},
    listing_where::{Column, ListingWhere, Test},
};

/// What may stand after a number and end it. Anything else counts too, in a text where no digit follows the spelling anywhere.
const DELIMITERS: [&str; 15] = [
    " ", ",", ")", ".", ";", "/", "-", ":", "|", "(", "–", "—", "\u{a0}", "\n", "\t",
];

const DIGITS: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];

fn ends_in_digit(m: &str) -> bool {
    m.ends_with(|c: char| c.is_ascii_digit())
}

fn contains(column: Column, text: String) -> ListingWhere {
    let any_case = false;
    ListingWhere::Is(column, Test::Contains { text, any_case })
}

/// `districtFieldClauses`: the ways in which one column names the spelling.
fn field_clauses(column: Column, m: &str) -> Vec<ListingWhere> {
    if !ends_in_digit(m) {
        return vec![contains(column, m.to_owned())];
    }
    // First the way that answers most rows: the district is the spelling and nothing else.
    let mut clauses = vec![ListingWhere::Is(
        column,
        Test::EndsWith {
            text: m.to_owned(),
            any_case: false,
        },
    )];
    clauses.extend(DELIMITERS.map(|d| contains(column, format!("{m}{d}"))));
    let longer = DIGITS.map(|d| contains(column, format!("{m}{d}")));
    clauses.push(ListingWhere::And(vec![
        contains(column, m.to_owned()),
        ListingWhere::Not(Box::new(ListingWhere::Or(longer.into()))),
    ]));
    clauses
}

/// `districtMatchWhere`: any of the spellings, in the district or in the location.
#[must_use]
pub fn match_where(spellings: &[&str]) -> ListingWhere {
    let columns = [Column::District, Column::Location];
    let each = |clauses: fn(Column, &str) -> Vec<ListingWhere>| {
        let of = |m: &&str| columns.map(|column| clauses(column, m));
        ListingWhere::Or(spellings.iter().flat_map(of).flatten().collect())
    };
    let named = each(field_clauses);
    if !spellings.iter().any(|m| ends_in_digit(m)) {
        return named;
    }
    // The plain search first: it changes no answer, and nearly every row fails it at a fraction of the price.
    let plain = each(|column, m| vec![contains(column, m.to_owned())]);
    ListingWhere::And(vec![plain, named])
}

/// `districtTextMatches`: the answer of [`match_where`] for one text and one spelling.
#[must_use]
pub fn text_matches(hay: &str, m: &str) -> bool {
    if !hay.contains(m) {
        return false;
    }
    let goes_on = |next: &str| hay.contains(&format!("{m}{next}"));
    !ends_in_digit(m)
        || hay.ends_with(m)
        || DELIMITERS.iter().any(|d| goes_on(d))
        || !DIGITS.iter().any(|d| goes_on(d))
}

/// `SEARCH_WIDENED_DISTRICTS`: in a search Districts 2 and 9 also mean Thủ Đức, which took them in in 2021. Not on their own pages.
#[must_use]
pub fn search_widened(slug: &str) -> Option<&'static str> {
    matches!(slug, "d2" | "d9").then_some("thu-duc")
}

/// `longerDistrictSpellings`: the spellings of other places that begin with one of this place's, "Quận 10" for `d1`.
#[must_use]
pub fn longer_spellings(slug: &str) -> Vec<&'static str> {
    let own = district(slug).map_or(&[][..], |d| &d.spellings);
    let begins_as_ours = |other: &str| {
        own.iter()
            .any(|m| other.len() > m.len() && other.starts_with(m.as_str()))
    };
    let mut longer: Vec<&'static str> = Vec::new();
    for other in districts().iter().filter(|d| d.slug != slug) {
        for m in &other.spellings {
            if begins_as_ours(m) && !longer.contains(&m.as_str()) {
                longer.push(m);
            }
        }
    }
    longer
}

#[cfg(test)]
#[path = "district_match_tests.rs"]
mod tests;
