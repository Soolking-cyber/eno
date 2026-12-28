//! `src/app/api/cron/indexnow/collect.ts`; unit `area:cron-indexnow#1`, note `area-cron-indexnow-1.md`.

use eno_base::lang_pinned::ViPilot;
use eno_core::cx::Cx;
use std::collections::HashMap;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct SourceError {}

#[derive(Clone, Debug)]
pub struct Child {
    pub path: String,
    pub locs: usize,
}

#[derive(Clone, Debug)]
pub struct Collected {
    pub urls: HashMap<String, String>,
    pub frozen: Vec<String>,
    pub children: Vec<Child>,
}

pub async fn collect_sitemaps(ctx: &Cx, lists: &ViPilot) -> Result<Collected, SourceError> {
    todo!()
}
