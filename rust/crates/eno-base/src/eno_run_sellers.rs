//! `src/lib/eno-run-sellers.ts`; unit `shared:lib#15`, note `shared-lib-15.md`.
#![warn(unused, clippy::all, clippy::todo)]

use crate::eno_run_partners::ENO_RUN_PARTNERS;

/// The shops of `ENO_RUN_PARTNERS`, in their order, without their owners.
pub const ENO_RUN_SELLER_IDS: [&str; 4] = [
    ENO_RUN_PARTNERS[0].seller_id,
    ENO_RUN_PARTNERS[1].seller_id,
    ENO_RUN_PARTNERS[2].seller_id,
    ENO_RUN_PARTNERS[3].seller_id,
];

/// `isShopLinkSeller`: listings of these shops link out to the shop and can earn a commission, although their `affiliateUrl` is NULL. Every
/// rule about either asks this too. ⛔ Not a permission: it looks at neither the owner nor `officialPartner`.
#[must_use]
pub fn is_shop_link_seller(seller_id: Option<&str>) -> bool {
    seller_id.is_some_and(|id| ENO_RUN_SELLER_IDS.contains(&id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::expat_guides::recorded;

    #[test]
    fn as_in_typescript() {
        let cases = recorded::<Option<String>, bool>("shop_link");
        assert_eq!(cases.iter().filter(|(_, answer)| *answer).count(), 4);
        for (id, answer) in cases {
            assert_eq!(is_shop_link_seller(id.as_deref()), answer, "{id:?}");
        }
    }
}
