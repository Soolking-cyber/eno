//! The recorded TypeScript answers (`oracle/pure.ts`).
#![allow(clippy::unwrap_used)]

use serde_json::{Value, json};

use super::*;
use crate::secondhand_showcase::tests::{cases, js};

fn time(v: &Value) -> Option<DbTime> {
    let ms = js_compat::date::parse(v.as_str()?).unwrap();
    DbTime::from_millis(ms as i64)
}

#[test]
fn a_holder_is_told_alike() {
    for (_, args, want) in cases(&["holder"]) {
        assert_eq!(
            js(&seller_identity_holder(args[0].as_str())),
            want["ok"],
            "{args}"
        );
    }
}

#[test]
fn the_block_is_built_alike() {
    for (_, args, want) in cases(&["info"]) {
        let s = &args[0];
        let id = &s["identity"];
        let text = |v: &Value| v.as_str().map(str::to_owned);
        let input = SellerInfoInput {
            linked_shop: s["linkedShop"].as_bool().unwrap(),
            is_business: s["isBusiness"].as_bool().unwrap(),
            storefront_name: text(&s["storefrontName"]).unwrap(),
            identity: SellerIdentityRow {
                legal_name: text(&id["legalName"]),
                legal_address: text(&id["legalAddress"]),
                tax_code: text(&id["taxCode"]),
                id_number: text(&id["idNumber"]),
                identity_updated_at: time(&id["identityUpdatedAt"]),
            },
            linked_listing_types: s["linkedListingTypes"]
                .as_array()
                .unwrap()
                .iter()
                .map(text)
                .collect(),
        };
        let got = build_seller_info(&input, args[1].as_str());
        assert_eq!(js(&got), want["ok"], "{args}");
    }
    assert_eq!(json!(SELLER_INFO_NOTICE_SINCE), Value::Null);
}
