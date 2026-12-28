//! `src/lib/accesstrade-removal.ts`; unit `shared:lib#1`, note `shared-lib-1.md`.
//!
//! The owner's 2026-10-13 removal of AccessTrade products. Others also import `ACCESSTRADE_SOURCED_SELLERS`, `CAMPAIGN_SELLER_IDS`.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::affiliate_commission::is_commission_link;
use eno_base::eno_run_partners::is_eno_run_partner;

/// (seller id, why it stays).
pub const ACCESSTRADE_KEPT_SELLERS: &[(&str, &str)] = &[(
    "cmt6v9x4o00004fq4v6qokman",
    "VinWonders — owner 2026-10-13: \"Keep VinWonders\" (tickets book through AccessTrade short links)",
)];

/// (seller id, label): the storefronts whose catalogue came from AccessTrade. Any live row of theirs goes, whatever its link says.
pub const ACCESSTRADE_SOURCED_SELLERS: &[(&str, &str)] = &[
    (
        "cmt78nvif0000gpq48kvzmxjw",
        "CellphoneS (campaign cellphones_cps)",
    ),
    (
        "cmtr9qva90000glq44fkjs18b",
        "Điện Thoại Vui (campaign dienthoaivui)",
    ),
    (
        "cmwgyb5m10000rjq4xxjkwwaz",
        "Hoàng Hà Mobile (campaign hoanghamobile, crawled)",
    ),
    (
        "cmwgyb5sl0001rjq4yuj9b2sq",
        "ShopDunk (campaign shopdunk_web, crawled)",
    ),
    ("cmtu2fppp000008q44x4pvrz2", "Tiki (campaign tiki_creator)"),
    ("cmtba6iyc00006iq4m6qkwjjf", "BỀN COMPUTER (campaign ben)"),
    (
        "cmu52jkld0000czq443snv0jh",
        "SuperSports (AccessTrade checkout links)",
    ),
];

/// (campaign, seller id): the storefront each used-only campaign writes, by id.
pub const CAMPAIGN_SELLER_IDS: &[(&str, &str)] = &[
    ("cellphones_cps", "cmt78nvif0000gpq48kvzmxjw"),
    ("dienthoaivui", "cmtr9qva90000glq44fkjs18b"),
    ("hoanghamobile", "cmwgyb5m10000rjq4xxjkwwaz"),
    ("shopdunk_web", "cmwgyb5sl0001rjq4yuj9b2sq"),
];

/// The cheap SQL prefilter of the removal script.
pub const ACCESSTRADE_URL_PREFILTER: [&str; 3] = ["isclix.com", "shorten.asia", "accesstrade.vn"];

/// Why a row is not removed, or None when it is. Only an ownerless storefront's row is ever removed, or one eno itself runs.
#[must_use]
pub fn access_trade_keep_reason(
    seller_id: &str,
    affiliate_url: Option<&str>,
    owner_id: Option<&str>,
    official_partner: Option<bool>,
) -> Option<&'static str> {
    if owner_id.is_some() && !is_eno_run_partner(Some(seller_id), owner_id, official_partner) {
        return Some("a person owns this storefront — never touched by an operator sweep");
    }
    if let Some((_, why)) = ACCESSTRADE_KEPT_SELLERS
        .iter()
        .find(|(id, _)| *id == seller_id)
    {
        return Some(why);
    }
    if ACCESSTRADE_SOURCED_SELLERS
        .iter()
        .any(|(id, _)| *id == seller_id)
    {
        return None;
    }
    (!is_commission_link(affiliate_url)).then_some("not an AccessTrade link")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const RECORDED: &str = include_str!("../tests/fixtures/accesstrade_removal.jsonl");

    fn pairs(map: &[(&str, &str)]) -> Value {
        map.iter().map(|(a, b)| json!([a, b])).collect()
    }

    #[test]
    fn the_tables_and_every_reason_are_those_of_typescript() {
        let mut lines = RECORDED
            .lines()
            .map(|l| serde_json::from_str::<Value>(l).unwrap());
        let tables = lines.next().unwrap();
        assert_eq!(pairs(ACCESSTRADE_KEPT_SELLERS), tables["kept"]);
        assert_eq!(pairs(ACCESSTRADE_SOURCED_SELLERS), tables["sourced"]);
        assert_eq!(pairs(CAMPAIGN_SELLER_IDS), tables["campaigns"]);
        assert_eq!(json!(ACCESSTRADE_URL_PREFILTER), tables["prefilter"]);
        let mut cases = 0;
        for case in lines {
            let row = &case[0];
            let got = access_trade_keep_reason(
                row["sellerId"].as_str().unwrap(),
                row["affiliateUrl"].as_str(),
                row["ownerId"].as_str(),
                row["officialPartner"].as_bool(),
            );
            assert_eq!(json!(got), case[1], "{row}");
            cases += 1;
        }
        assert!(cases > 100);
    }
}
