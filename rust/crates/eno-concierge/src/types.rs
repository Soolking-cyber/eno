//! `src/lib/concierge/types.ts`; unit `area:concierge#6`, note `area-concierge-6.md`.
//!
//! Others also import `NO_ACTION`.

use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageCard {
    pub id: String,
    pub title: String,
    pub price: String,
    pub place: String,
    pub facts: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConciergeAction {
    pub kind: String,
    pub mode: String,
    pub category: String,
    pub subcategory: String,
    pub filters: Vec<Value>,
    pub search: String,
    pub target: String,
}
