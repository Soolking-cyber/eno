//! `src/lib/ads/creative-gate.ts`; unit `shared:lib/ads#2`, note `shared-lib_ads-2.md`.

use eno_core::cx::Cx;
use eno_db::DbError;

pub fn creative_ads_open(env: &dyn Fn(&str) -> Option<String>) -> bool {
    todo!()
}

pub async fn creative_ads_allowed(cx: &Cx, profile_id: Option<&str>) -> Result<bool, DbError> {
    todo!()
}

pub const CREATIVE_ADS_TESTING_NOTE: &str =
    "Your own ads are in a private test; sales open to every shop after that test.";
