//! `src/lib/linked-seller.ts`; unit `shared:lib#26`, note `shared-lib-26.md`. `cardHidesTrust` belongs to the pages and stays there.
//!
//! A shop without an owner has a trust number nobody earned, so none is shown. If its listings lead to another site, it is a "linked shop".
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::eno_run_sellers::is_shop_link_seller;
use eno_base::import_sellers::is_import_seller;
use js_compat::value::truthy;
use serde_json::Value;

/// ⛔ The partner badge claims a signed agreement. What leads to another site never shows it, whatever is stored.
#[must_use]
pub fn partner_shown(p: Option<bool>, links_out: bool) -> bool {
    p == Some(true) && !links_out
}

#[must_use]
pub fn is_unrated_storefront(owner: Option<&str>, partner: bool) -> bool {
    owner.is_none() && !partner
}

/// `s`: `id`, `ownerId`, `officialPartner`.
#[must_use]
pub fn is_linked_shop(s: &Value, carries_linked_listings: bool) -> bool {
    let id = s.get("id").and_then(Value::as_str);
    // eno holds the login of these, so they have an owner, and still lead away.
    if is_shop_link_seller(id) {
        return true;
    }
    let owned = s.get("ownerId").is_some_and(|owner| !owner.is_null());
    !owned
        && !truthy(s.get("officialPartner"))
        && (carries_linked_listings || id.is_some_and(is_import_seller))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// What the TypeScript answered (`w/shared-lib-26/oracle/pure.ts`): every combination.
    #[test]
    fn as_the_typescript() {
        let lines = include_str!("../tests/fixtures/shared-lib-26-linked.jsonl").lines();
        let mut seen = 0;
        for line in lines {
            let c: Value = serde_json::from_str(line).unwrap();
            let flag = |i: usize| c[i].as_bool().unwrap();
            let got = match c[0].as_str().unwrap() {
                "partner" => partner_shown(c[1].as_bool(), flag(2)),
                "unrated" => is_unrated_storefront(c[1].as_str(), flag(2)),
                _ => is_linked_shop(&c[1], flag(2)),
            };
            assert_eq!(got, flag(3), "{line}");
            seen += 1;
        }
        assert_eq!(seen, 108);
    }
}
