//! `src/lib/review-seat-accounts.ts`; unit `shared:lib#47`, note `shared-lib-47.md`.
//!
//! The logins eno gives to the review teams of the app stores ("seats"). A seat never reaches a teacher, and its listings are never public.
//! ⛔ The lawyer's review login is no seat: it owns a real shop. A test compares the list with `contract/seats-and-shelves.json`.
#![warn(unused, clippy::all, clippy::todo)]

use std::fmt;

use js_compat::text::{to_lower_case, trim};

/// Exact addresses, never a domain: the staff has the same one.
pub const STORE_REVIEW_SEAT_EMAILS: [&str; 4] = [
    "play-review@eno.forum",
    "app-review@eno.vn",
    "ai-review@eno.vn",
    "ai-review-2@eno.vn",
];

/// The mark on a listing a seat made. It only says why the listing waits; the rule is the owner.
pub const REVIEW_SEAT_HELD_NOTE: &str = "review-seat:held";

/// `REVIEW_SEAT_LISTING_COPY.en`: what a refused seat reads (403 `review_seat_listing`).
pub const REVIEW_SEAT_LISTING_EN: &str = "Listings from this account are not shown publicly.";
/// `REVIEW_SEAT_LISTING_COPY.vi`.
pub const REVIEW_SEAT_LISTING_VI: &str = "Tin đăng của tài khoản này không hiển thị công khai.";

/// Whether this is the address of a seat, whatever its case and the white space around it.
#[must_use]
pub fn is_review_seat_email(email: Option<&str>) -> bool {
    email.is_some_and(|email| {
        let email = to_lower_case(trim(email));
        STORE_REVIEW_SEAT_EMAILS.contains(&email.as_str())
    })
}

/// A table alias that may not stand in SQL text. `Display` gives the message of the TypeScript.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BadAlias {
    /// The TypeScript name of the function that refused it.
    pub function: &'static str,
    pub alias: String,
}

impl fmt::Display for BadAlias {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let alias = js_compat::json::stringify(&self.alias).map_err(|_| fmt::Error)?;
        write!(f, "{}: bad alias {alias}", self.function)
    }
}

impl std::error::Error for BadAlias {}

/// An alias with its dot (`l.`), or nothing: `^[a-z]\w*\.$`.
pub fn check_alias(function: &'static str, alias: &str) -> Result<(), BadAlias> {
    let name = |name: &str| {
        name.starts_with(|c: char| c.is_ascii_lowercase())
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    };
    if alias.is_empty() || alias.strip_suffix('.').is_some_and(name) {
        Ok(())
    } else {
        Err(BadAlias {
            function,
            alias: alias.to_owned(),
        })
    }
}

/// `address`: how the owner's address is read before it is compared.
fn no_seat_owns(alias: &str, address: &str) -> String {
    let table = if alias.is_empty() {
        r#""Listing"."#
    } else {
        alias
    };
    let seats = STORE_REVIEW_SEAT_EMAILS
        .map(|email| format!("'{email}'"))
        .join(", ");
    format!(
        r#"NOT EXISTS (SELECT 1 FROM "Seller" rs JOIN "Profile" rp ON rp.id = rs."ownerId" WHERE rs.id = {table}"sellerId" AND {address} IN ({seats}))"#
    )
}

/// `notAReviewSeatsListingSql`: no seat owns the listing at `alias`. A shop without an owner and an owner without an address pass. Only this
/// file's own addresses, plain ones, stand in the text.
pub fn not_a_review_seats_listing_sql(alias: &str) -> Result<String, BadAlias> {
    check_alias("notAReviewSeatsListingSql", alias)?;
    Ok(no_seat_owns(alias, "lower(btrim(rp.email))"))
}

/// `NOT_A_REVIEW_SEATS_LISTING`, the Prisma filter, as SQL. It differs from the one above in one thing, kept as it is: spaces around a
/// stored address are not taken off.
pub fn not_a_review_seats_listing_filter(alias: &str) -> Result<String, BadAlias> {
    check_alias("NOT_A_REVIEW_SEATS_LISTING", alias)?;
    Ok(no_seat_owns(alias, "lower(rp.email)"))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    #[test]
    fn the_list_and_texts_are_those_of_the_contract() {
        let file = include_str!("../../../contract/seats-and-shelves.json");
        let file: serde_json::Value = serde_json::from_str(file).unwrap();
        let ours = STORE_REVIEW_SEAT_EMAILS.map(|email| {
            let digest = Sha256::digest(email);
            digest
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        });
        assert_eq!(serde_json::json!(ours), file["reviewSeatsSha256"]);
        assert_eq!(REVIEW_SEAT_HELD_NOTE, file["reviewSeatHeldNote"]);
        assert_eq!(REVIEW_SEAT_LISTING_EN, file["reviewSeatListing"]["en"]);
        assert_eq!(REVIEW_SEAT_LISTING_VI, file["reviewSeatListing"]["vi"]);
        // They stand in SQL text: `^[a-z0-9.+-]+@[a-z0-9.-]+$`, which TypeScript checks on every call.
        for email in STORE_REVIEW_SEAT_EMAILS {
            let (name, domain) = email.split_once('@').unwrap();
            for part in [name, domain] {
                assert!(!part.is_empty());
                assert!(part.bytes().all(|b| b.is_ascii_lowercase()
                    || b.is_ascii_digit()
                    || matches!(b, b'.' | b'-')));
            }
        }
    }

    #[test]
    fn as_typescript() {
        #[derive(serde::Deserialize)]
        struct Recorded {
            emails: Vec<(Option<String>, bool)>,
            aliases: Vec<(String, Option<String>, Option<String>)>,
        }
        let recorded = include_str!("../tests/fixtures/shared-lib-47-seats.json");
        let recorded: Recorded = serde_json::from_str(recorded).unwrap();
        assert!(recorded.emails.iter().filter(|case| case.1).count() > 10);
        for (email, seat) in recorded.emails {
            assert_eq!(is_review_seat_email(email.as_deref()), seat, "{email:?}");
        }
        assert!(recorded.aliases.len() > 15);
        for (alias, sql, error) in recorded.aliases {
            let got = not_a_review_seats_listing_sql(&alias).map_err(|e| e.to_string());
            assert_eq!(got.clone().ok(), sql, "{alias}");
            assert_eq!(got.err(), error, "{alias}");
        }
    }
}
