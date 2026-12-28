//! `src/app/api/search/suggest/suggest-entities.ts`; unit `area:search#1`, note `area-search-1.md`.

use eno_base::text_relevance::ParsedQuery;
use indexmap::IndexMap;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct RankRow {}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScopeRow {
    pub category: String,
    pub subcategory: String,
    pub category_name: String,
    pub category_name_vi: String,
    pub sub_name: String,
    pub sub_name_vi: String,
    pub count: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScopeGroup {
    pub category_id: String,
    pub subcategory_slug: Option<String>,
    pub _count: Value,
}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct PickOpts {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Cat {}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LineCandidate {
    pub brand: String,
    pub line: String,
}

pub fn brand_rank<B>(b: Vec<B>, key: &str, live: &HashMap<String, i64>) -> Vec<B> {
    todo!()
}

pub fn line_key(value: &str) -> String {
    todo!()
}

pub fn line_candidates(value: &str, max: f64) -> Vec<LineCandidate> {
    todo!()
}

pub fn scope_query_ready(value: &str) -> bool {
    todo!()
}

pub fn has_marks(value: &str) -> bool {
    todo!()
}

pub fn aisle_evidence(value: &[RankRow], parsed_query: &ParsedQuery) -> IndexMap<String, u32> {
    todo!()
}

pub fn pick_scope(
    value: &[ScopeGroup],
    hash_map: &HashMap<String, Cat>,
    pick_opts: PickOpts,
) -> Option<ScopeRow> {
    todo!()
}
