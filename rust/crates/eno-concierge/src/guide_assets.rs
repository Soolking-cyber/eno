//! `src/lib/concierge/guide-assets.ts`; unit `area:concierge#3`, note `area-concierge-3.md`.
//!
//! Others also import `GUIDE_FACE`.

use serde::Deserialize;
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GuideFaceConfig {
    pub model: String,
    pub portrait: String,
}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct GuideFace {}
