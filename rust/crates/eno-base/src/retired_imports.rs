//! `src/lib/retired-imports.ts`; unit `shared:lib#47`, note `shared-lib-47.md`.
//!
//! Which AccessTrade campaigns may be imported. The table is `contract/retired-imports.json`, exported from the TypeScript and never edited
//! by hand. `SUPERSPORTS_RETIRED` is used by a script only and stays there.
#![warn(unused, clippy::all, clippy::todo)]

use std::{collections::HashMap, sync::LazyLock};

use js_compat::text::trim;
use serde::Deserialize;

/// Where a campaign's used goods are read when its datafeed has none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CampaignSource {
    /// The shop's own pages. Such a campaign is never read as a datafeed, and a datafeed campaign never as pages.
    Crawl,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportableCampaign {
    /// Whose decision put it here.
    pub why: String,
    /// A row the shop does not call second-hand is skipped, never created as new. True for every campaign today.
    pub used_only: bool,
    pub source: Option<CampaignSource>,
    /// Every write is refused unless its storefront is one eno runs, so that no public link to the shop can appear.
    #[serde(default)]
    pub chat_only: bool,
    /// The second part of a tracking link's path; a datafeed campaign has none here.
    pub campaign_id: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Campaigns {
    retired: HashMap<String, String>,
    importable: HashMap<String, ImportableCampaign>,
    /// The refusal of any other campaign, with `{slug}` for its name.
    unlisted: String,
}

fn read_campaigns() -> serde_json::Result<Campaigns> {
    serde_json::from_str(include_str!("../../../contract/retired-imports.json"))
}

/// The file is compiled in and a test reads it, so the empty table, which refuses everything, is never used.
static CAMPAIGNS: LazyLock<Campaigns> = LazyLock::new(|| {
    read_campaigns().unwrap_or_else(|error| {
        tracing::error!(%error, "retired-imports.json");
        Campaigns::default()
    })
});

/// Why a campaign is refused; `None` when it may be imported.
#[must_use]
pub fn retired_import_reason(campaign: Option<&str>) -> Option<String> {
    let slug = trim(campaign.unwrap_or_default());
    let retired = CAMPAIGNS.retired.get(slug).cloned();
    retired.or_else(|| {
        let known = CAMPAIGNS.importable.contains_key(slug);
        (!known).then(|| CAMPAIGNS.unlisted.replacen("{slug}", slug, 1))
    })
}

/// The entry of a campaign that may be imported.
#[must_use]
pub fn importable_campaign(campaign: Option<&str>) -> Option<&'static ImportableCampaign> {
    CAMPAIGNS.importable.get(trim(campaign?))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn as_typescript() {
        let table = read_campaigns().unwrap();
        assert!(table.importable.values().all(|c| c.used_only));
        assert_eq!(table.unlisted.matches("{slug}").count(), 1);
        type Case = (Option<String>, Option<String>, Option<ImportableCampaign>);
        let cases = include_str!("../tests/fixtures/shared-lib-47-campaigns.json");
        let cases: Vec<Case> = serde_json::from_str(cases).unwrap();
        assert!(cases.iter().filter(|case| case.2.is_some()).count() > 5);
        for (campaign, reason, entry) in cases {
            let campaign = campaign.as_deref();
            assert_eq!(retired_import_reason(campaign), reason, "{campaign:?}");
            assert_eq!(
                importable_campaign(campaign),
                entry.as_ref(),
                "{campaign:?}"
            );
        }
    }
}
