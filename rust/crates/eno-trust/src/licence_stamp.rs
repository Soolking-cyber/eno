//! `src/lib/licence-stamp.ts`; unit `shared:lib#26`, note `shared-lib-26.md`.
//!
//! e-Visa and Legal & permits listings go live only after eno has compared the provider's name and licence number with the papers (owner,
//! 2026-10-14). The approval is a stamp in `Listing.verificationMethod`: a hash over the shop, the aisle and the two values, so whatever
//! changes one of them ends it by itself.
//!
//! ⛔ No answer may ever show `verificationMethod`, `verifiedAt`, `verifiedBy` or `verificationNotes`. ⛔ Only the admin's approval writes a
//! stamp; everybody else clears it, and that means all four columns to NULL (`LICENCE_STAMP_CLEARED`).
#![warn(unused, clippy::all, clippy::todo)]

use std::fmt::Write;

use eno_base::provider_licence::{
    ProviderLicence, normalize_legal_name, normalize_licence_no, provider_licence_from_input,
    provider_licence_of, provider_licence_problems,
};
use eno_base::review_seat_accounts::{BadAlias, REVIEW_SEAT_HELD_NOTE};
use eno_base::taxonomy::{
    LICENCE_CHECK_SUBCATEGORIES, VISA_CATEGORY_SLUG, attribute_bag, is_licence_check_slot,
};
use eno_db::sqlx::Postgres;
use eno_db::sqlx::QueryBuilder;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::licence_whitelist::{LICENCE_WHITELIST, is_licence_whitelisted};

/// Every stamp starts with this. An old value of the column never does.
pub const LICENCE_STAMP_PREFIX: &str = "licence:v1:";

/// `verificationNotes` of a listing the licence check itself took down. The approval publishes only such a one: it must not undo what a
/// moderator did. Every write that publishes a listing drops the mark.
pub const LICENCE_HELD_NOTE: &str = "licence:held";

/// The transition of one partner's older listings, until `until`. ⛔ Nothing that publishes may ask for this.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grandfather {
    pub seller_id: &'static str,
    pub handle: &'static str,
    pub subcategory_slug: &'static str,
    /// The day in Vietnam at whose start it ends.
    pub until: &'static str,
}

pub const LICENCE_GRANDFATHER: Grandfather = Grandfather {
    seller_id: "b6b7b817-6af9-4d37-a762-cf54f6ec74e6",
    handle: "vietkite",
    subcategory_slug: "visa-legal",
    until: "2026-10-15",
};

/// 00:00 in Vietnam on `until`; a test holds the two together.
const GRANDFATHER_ENDS_MS: i64 = 1_791_997_200_000;

/// Where a listing stands with the check.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LicenceState {
    /// Outside the two aisles.
    NotAisle,
    /// eno's own desk, or a shop of the whitelist.
    Exempt,
    Approved,
    Grandfathered,
    /// Both values are there and can be accepted: an admin's turn.
    Pending,
    /// A value is absent or cannot be accepted: the seller's turn.
    Missing,
}

/// What every decision here reads of a listing.
#[derive(Clone, Copy, Debug)]
pub struct LicenceRow<'a> {
    pub category_slug: &'a str,
    pub subcategory_slug: Option<&'a str>,
    pub seller_id: &'a str,
    /// The JSON text of the column.
    pub attributes: Option<&'a str>,
    pub verification_method: Option<&'a str>,
}

impl LicenceRow<'_> {
    fn attributes(&self) -> Value {
        self.attributes.map_or(Value::Null, Value::from)
    }

    fn stated(&self) -> Option<ProviderLicence> {
        provider_licence_of(&self.attributes())
    }

    fn exempt(&self, desk: bool) -> bool {
        desk || is_licence_whitelisted(Some(self.seller_id), self.subcategory_slug)
    }
}

/// ⛔ Stored in listings: a stamp must come out as the TypeScript made it. Spaces and split accents in the values do not count.
#[must_use]
pub fn licence_stamp_for(seller: &str, sub: Option<&str>, v: &ProviderLicence) -> String {
    let name = normalize_legal_name(&Value::from(v.legal_name.as_str()));
    let number = normalize_licence_no(&Value::from(v.licence_no.as_str()));
    let parts = ["v1", seller, sub.unwrap_or_default(), &name, &number].join("\0");
    let mut stamp = LICENCE_STAMP_PREFIX.to_owned();
    for byte in Sha256::digest(parts) {
        // Writing into a String cannot fail.
        let _ = write!(stamp, "{byte:02x}");
    }
    stamp
}

/// Whether the licence check lets this listing be public. `desk`: the shop is eno's own.
#[must_use]
pub fn licence_cleared(r: &LicenceRow<'_>, desk: bool) -> bool {
    if !is_licence_check_slot(r.category_slug, r.subcategory_slug) || r.exempt(desk) {
        return true;
    }
    r.stated().is_some_and(|v| {
        let stamp = licence_stamp_for(r.seller_id, r.subcategory_slug, &v);
        r.verification_method == Some(stamp.as_str())
    })
}

/// `l` and `l.` both name the table `l`. The alias is our own text, never a visitor's.
fn prefix(alias: &str) -> String {
    let dot = if alias.is_empty() || alias.ends_with('.') {
        ""
    } else {
        "."
    };
    format!("{alias}{dot}")
}

/// `licenceClearedWhere`, in brackets: ⛔ the condition of every write that makes an existing listing public.
///
/// SQL cannot make the hash, so any stamp passes, and the caller asks [`licence_cleared`] first. This one is for an edit that takes the
/// stamp away in between. An empty `desk` lets nobody through as the desk.
pub fn push_licence_cleared(qb: &mut QueryBuilder<Postgres>, alias: &str, desk: &[String]) {
    let l = prefix(alias);
    qb.push(format!(
        r#"({l}"subcategorySlug" IS NULL OR {l}"subcategorySlug" <> ALL("#
    ))
    .push_bind(LICENCE_CHECK_SUBCATEGORIES.map(str::to_owned).to_vec())
    .push(")");
    if !desk.is_empty() {
        qb.push(format!(r#" OR {l}"sellerId" = ANY("#))
            .push_bind(desk.to_vec())
            .push(")");
    }
    qb.push(" OR ");
    push_licence_whitelist(qb, alias);
    qb.push(format!(
        r#" OR {l}"verificationMethod" LIKE '{LICENCE_STAMP_PREFIX}%')"#
    ));
}

/// `licenceWhitelistWhere`, in brackets: the listings of the whitelist.
pub fn push_licence_whitelist(qb: &mut QueryBuilder<Postgres>, alias: &str) {
    let l = prefix(alias);
    qb.push("(FALSE");
    for w in LICENCE_WHITELIST {
        qb.push(format!(r#" OR ({l}"sellerId" = "#))
            .push_bind(w.seller_id)
            .push(format!(r#" AND {l}"subcategorySlug" = ANY("#))
            .push_bind(w.aisles.iter().map(|a| (*a).to_owned()).collect::<Vec<_>>())
            .push("))");
    }
    qb.push(")");
}

/// `^(?:[A-Za-z_][A-Za-z0-9_]*\.)?$`
fn is_alias(alias: &str) -> bool {
    let name = |name: &str| {
        name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    };
    alias.is_empty() || alias.strip_suffix('.').is_some_and(name)
}

/// The same as text without parameters, for the jobs that cannot know the desk: its listings do not pass here.
///
/// # Errors
/// When `alias` is not a name with its dot, or nothing.
pub fn licence_cleared_sql(alias: &str) -> Result<String, BadAlias> {
    if !is_alias(alias) {
        return Err(BadAlias {
            function: "licenceClearedSql",
            alias: alias.to_owned(),
        });
    }
    let quoted = |words: &[&str]| {
        let words: Vec<String> = words.iter().map(|word| format!("'{word}'")).collect();
        words.join(",")
    };
    let aisles = quoted(&LICENCE_CHECK_SUBCATEGORIES);
    let whitelist: String = LICENCE_WHITELIST
        .iter()
        .map(|w| {
            let (id, aisles) = (w.seller_id, quoted(w.aisles));
            format!(
                r#" OR ({alias}"sellerId" = '{id}' AND {alias}"subcategorySlug" IN ({aisles}))"#
            )
        })
        .collect();
    Ok(format!(
        r#"({alias}"subcategorySlug" IS NULL OR {alias}"subcategorySlug" NOT IN ({aisles}){whitelist} OR {alias}"verificationMethod" LIKE '{LICENCE_STAMP_PREFIX}%')"#
    ))
}

/// `licenceHeldMark`: what a licence hold writes into `verificationNotes`, `None` as NULL. Its own mark only where the listing was live,
/// waited for the owner's identity or had the mark: else it would turn a moderator's takedown into a hold of its own. ⛔ Decide on the row
/// as the write sees it.
#[must_use]
pub fn licence_held_mark(
    verified: bool,
    identity_hold: bool,
    notes: Option<&str>,
) -> Option<&'static str> {
    if notes == Some(REVIEW_SEAT_HELD_NOTE) {
        return Some(REVIEW_SEAT_HELD_NOTE);
    }
    (verified || identity_hold || notes == Some(LICENCE_HELD_NOTE)).then_some(LICENCE_HELD_NOTE)
}

/// In milliseconds since 1970.
#[must_use]
pub const fn licence_grandfather_ends_at() -> i64 {
    GRANDFATHER_ENDS_MS
}

/// One of VietKite's live listings from before the check, untouched since. One value alone ends that.
#[must_use]
pub fn licence_grandfathered(r: &LicenceRow<'_>, verified: bool, now_ms: f64) -> bool {
    let any_value = || {
        let bag = attribute_bag(&r.attributes()).unwrap_or_default();
        provider_licence_from_input(&Value::Object(bag.into_iter().collect()))
            .is_some_and(|v| !v.legal_name.is_empty() || !v.licence_no.is_empty())
    };
    verified
        && r.seller_id == LICENCE_GRANDFATHER.seller_id
        && r.category_slug == VISA_CATEGORY_SLUG
        && r.subcategory_slug == Some(LICENCE_GRANDFATHER.subcategory_slug)
        && now_ms < GRANDFATHER_ENDS_MS as f64
        && !any_value()
}

#[must_use]
pub fn licence_state_of(
    r: &LicenceRow<'_>,
    verified: bool,
    desk: bool,
    now_ms: f64,
) -> LicenceState {
    state_with(r, verified, desk, now_ms, &|v, sub| {
        provider_licence_problems(Some(v), sub).is_empty()
    })
}

type Acceptable<'a> = &'a dyn Fn(&ProviderLicence, Option<&str>) -> bool;

fn state_with(
    r: &LicenceRow<'_>,
    verified: bool,
    desk: bool,
    now_ms: f64,
    acceptable: Acceptable<'_>,
) -> LicenceState {
    if !is_licence_check_slot(r.category_slug, r.subcategory_slug) {
        LicenceState::NotAisle
    } else if r.exempt(desk) {
        LicenceState::Exempt
    } else if licence_cleared(r, false) {
        LicenceState::Approved
    } else if licence_grandfathered(r, verified, now_ms) {
        LicenceState::Grandfathered
    } else if r
        .stated()
        .is_some_and(|v| acceptable(&v, r.subcategory_slug))
    {
        LicenceState::Pending
    } else {
        LicenceState::Missing
    }
}

#[cfg(test)]
#[path = "licence_stamp_tests.rs"]
mod tests;
