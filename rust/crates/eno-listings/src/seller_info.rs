//! `src/lib/seller-info.ts`; unit `shared:lib#50`, note `shared-lib-50.md`. Only the pages call it.
#![warn(unused, clippy::all, clippy::todo)]

use eno_db::DbTime;
use serde::Serialize;

/// The instant from which a saved identity was promised to be shown. None: the display is off.
pub const SELLER_INFO_NOTICE_SINCE: Option<&str> = None;

/// What the reader does on the source site.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceAction {
    Buy,
    Rent,
    Apply,
    Any,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Holder {
    Company,
    Person,
}

/// The "Seller information" block.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum SellerInfoProps {
    #[serde(rename_all = "camelCase")]
    Business {
        holder: Holder,
        legal_name: Option<String>,
        legal_address: Option<String>,
        tax_code: Option<String>,
    },
    Source {
        source: String,
        action: SourceAction,
    },
}

/// The identity columns of the raw seller row. No `Debug`: they are personal data.
#[derive(Clone)]
pub struct SellerIdentityRow {
    pub legal_name: Option<String>,
    pub legal_address: Option<String>,
    pub tax_code: Option<String>,
    /// Read only to tell a company from a person: it never reaches the block.
    pub id_number: Option<String>,
    pub identity_updated_at: Option<DbTime>,
}

#[derive(Clone)]
pub struct SellerInfoInput {
    pub linked_shop: bool,
    pub is_business: bool,
    pub storefront_name: String,
    pub identity: SellerIdentityRow,
    /// `listingType` of the linked rows the page holds.
    pub linked_listing_types: Vec<Option<String>>,
}

/// The verb under a linked shop's "Source" row: one only where every row asks for the same.
pub fn source_action_for(listing_types: &[Option<String>]) -> SourceAction {
    let mut kinds = listing_types.iter().map(|t| match t.as_deref() {
        Some("job") => SourceAction::Apply,
        Some("rent") => SourceAction::Rent,
        _ => SourceAction::Buy,
    });
    let Some(first) = kinds.next() else {
        return SourceAction::Any;
    };
    if kinds.all(|kind| kind == first) {
        first
    } else {
        SourceAction::Any
    }
}

/// A business registration has 10 or 13 digits; anything else, also nothing, is a person, which publishes less.
pub fn seller_identity_holder(id_number: Option<&str>) -> Holder {
    let digits = id_number.unwrap_or_default().chars();
    match digits.filter(char::is_ascii_digit).count() {
        10 | 13 => Holder::Company,
        _ => Holder::Person,
    }
}

/// Was this identity saved under the notice that says it is shown?
pub fn seller_identity_publishable(updated_at: Option<DbTime>, since: Option<&str>) -> bool {
    let (Some(at), Some(since)) = (updated_at, since.filter(|s| !s.is_empty())) else {
        return false;
    };
    // A text `Date.parse` makes nothing of is NaN there: nothing is at or after it.
    js_compat::date::parse(since).is_ok_and(|from| from.is_finite() && at.millis() as f64 >= from)
}

/// The one builder for both pages. None: render nothing.
pub fn build_seller_info(input: &SellerInfoInput, since: Option<&str>) -> Option<SellerInfoProps> {
    if input.linked_shop {
        return Some(SellerInfoProps::Source {
            source: input.storefront_name.clone(),
            action: source_action_for(&input.linked_listing_types),
        });
    }
    let identity = &input.identity;
    if !input.is_business || !seller_identity_publishable(identity.identity_updated_at, since) {
        return None;
    }
    let holder = seller_identity_holder(identity.id_number.as_deref());
    let of_a_company = |v: &Option<String>| v.clone().filter(|_| holder == Holder::Company);
    Some(SellerInfoProps::Business {
        holder,
        legal_name: identity.legal_name.clone(),
        legal_address: of_a_company(&identity.legal_address),
        tax_code: of_a_company(&identity.tax_code),
    })
}

#[cfg(test)]
#[path = "seller_info_tests.rs"]
mod tests;
