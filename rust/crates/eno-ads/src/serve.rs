//! `src/lib/ads/serve.ts`; unit `shared:lib/ads#4`, note `shared-lib_ads-4.md`.

use eno_db::DbTime;
use js_compat::url::Query;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;

/// Its methods belong to the unit.
pub trait HasId: Send + Sync {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct PickOpts {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct FeedWhere {}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdPick {
    pub listing: Option<Value>,
    pub creative: Option<Value>,
}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct AdServe {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdEventState {
    Running,
    Known,
    Unknown,
}

pub fn ad_eligible_request(q: &Query, offset: i64, histogram: bool) -> bool {
    todo!()
}

impl AdServe {
    pub async fn ad_event_state(&self, id: &str, now: DbTime) -> AdEventState {
        todo!()
    }
    pub async fn pick_ad(
        &self,
        feed: &FeedWhere,
        lang: Option<&str>,
        now: DbTime,
        o: PickOpts,
    ) -> AdPick {
        todo!()
    }
    pub fn invalidate(&self) {
        todo!()
    }
}

pub fn with_ad<T: HasId>(rows: Vec<T>, ad: Option<T>) -> Vec<T> {
    todo!()
}
