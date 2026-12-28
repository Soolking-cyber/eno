//! `src/lib/partner-return-policies.ts`; unit `shared:lib#37`, note `shared-lib-37.md`.
//!
//! The page on each partner shop's own site that states its returns. ⛔ Only the link: eno.vn never repeats a term, and says nothing for a
//! seller who is not in the list. The list is `contract/partner-shops.json`, exported from the TypeScript.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use serde::Deserialize;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PartnerReturnPolicy {
    pub seller_id: String,
    pub name: String,
    pub url: String,
}

fn read_policies() -> serde_json::Result<Vec<PartnerReturnPolicy>> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Shops {
        return_policies: Vec<PartnerReturnPolicy>,
    }
    serde_json::from_str::<Shops>(include_str!("../../../contract/partner-shops.json"))
        .map(|shops| shops.return_policies)
}

/// `PARTNER_RETURN_POLICIES`, in its order. The file is compiled in and a test reads it, so the empty list is never served.
pub static PARTNER_RETURN_POLICIES: LazyLock<Vec<PartnerReturnPolicy>> = LazyLock::new(|| {
    read_policies().unwrap_or_else(|error| {
        tracing::error!(%error, "partner-shops.json: return policies");
        Vec::new()
    })
});

#[must_use]
pub fn partner_return_policy(seller_id: Option<&str>) -> Option<&'static PartnerReturnPolicy> {
    let id = seller_id?;
    PARTNER_RETURN_POLICIES.iter().find(|p| p.seller_id == id)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::eno_run_partners::ENO_RUN_PARTNERS;
    use serde_json::{Value, json};

    /// Recorded by `oracle/pure.ts`: the list, and for each asked id the answer.
    #[test]
    fn the_list_and_the_answers_are_the_typescript_ones() {
        let recorded: Value = serde_json::from_str(include_str!(
            "../tests/fixtures/shared-lib-37-policies.json"
        ))
        .unwrap();
        let ours = read_policies().unwrap();
        let ours: Vec<Value> = ours
            .iter()
            .map(|p| json!([p.seller_id, p.name, p.url]))
            .collect();
        assert_eq!(json!(ours), recorded["list"]);
        let asked = recorded["asked"].as_array().unwrap();
        assert!(asked.len() > 10);
        for case in asked {
            let got = partner_return_policy(case[0].as_str());
            let got = got.map(|p| json!({ "name": p.name, "url": p.url }));
            assert_eq!(json!(got), case[1], "{}", case[0]);
        }
    }

    #[test]
    fn every_shop_eno_runs_has_one_under_its_name() {
        for shop in ENO_RUN_PARTNERS {
            let policy = partner_return_policy(Some(shop.seller_id)).unwrap();
            assert_eq!(policy.name, shop.name);
        }
        for policy in PARTNER_RETURN_POLICIES.iter() {
            let url = url::Url::parse(&policy.url).unwrap();
            assert_eq!(url.scheme(), "https");
            assert!(!url.host_str().unwrap().ends_with("eno.vn"));
        }
    }
}
