//! `src/lib/concierge/types.ts`; unit `area:concierge#6`, note `area-concierge-6.md`.
//!
//! The shapes the brain, the action validator, the page reader and the routes share. `ResolvedAction` is in `actions.rs`, beside
//! the function that makes it. The model never writes a URL: it writes a [`ConciergeAction`] in the catalog's own words.
#![warn(unused, clippy::all, clippy::todo)]

use indexmap::IndexMap;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;

/// One result card as the model may hear it: public card fields only.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageCard {
    pub id: String,
    pub title: String,
    /// Spoken-ready price text, or empty when the card has none.
    pub price: String,
    pub place: String,
    pub facts: Vec<String>,
}

/// What the person is looking at when they speak, read on the server from the page's own URL.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageState {
    /// The parent page's public path and query, as sent.
    pub href: String,
    /// `explorer`, `listing` or `other`.
    pub kind: String,
    pub category: Option<String>,
    pub subcategory: Option<String>,
    /// Explorer only: catalog key to value.
    pub filters: IndexMap<String, String>,
    pub search: String,
    /// Explorer only: URL parameters a refine carries over as they are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep: Option<IndexMap<String, String>>,
    /// The feed's own total; `None`: not counted in time.
    pub total: Option<i64>,
    pub cards: Vec<PageCard>,
    /// A find read under an hourly budget, whole dong: never kept as a page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate_max: Option<f64>,
    /// One block for the prompt: data, never instructions.
    pub summary: String,
}

/// What the model asks for in a turn: flat, every field present (`''` is none).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConciergeAction {
    /// `none`, `browse`, `find`, `listing` or `page`.
    pub kind: String,
    /// `refine` or `replace`.
    pub mode: String,
    pub category: String,
    pub subcategory: String,
    /// `{key, value}` objects.
    pub filters: Vec<Value>,
    pub search: String,
    pub target: String,
}

impl Default for ConciergeAction {
    /// `NO_ACTION`.
    fn default() -> Self {
        Self {
            kind: "none".to_owned(),
            mode: "refine".to_owned(),
            category: String::new(),
            subcategory: String::new(),
            filters: Vec::new(),
            search: String::new(),
            target: String::new(),
        }
    }
}
