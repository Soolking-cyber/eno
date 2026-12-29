//! The two routes of a checkout under `/api/ads/ucp/` against what the TypeScript answered and left in the tables (`oracle/run.ts` of
//! `area-ads-1`). `ENO_AREA_ADS_DB="$(fleetdb area-ads-1)"` for the ignored one: it is emptied. It needs the
//! bodies of `ucp_checkout.rs` (shared:lib/ucp#2), with which it passed on 29 December.
#![allow(clippy::unwrap_used)]

use std::sync::Mutex;

use eno_ads::bank_config::{bank_config, bank_qr};

use super::*;
use crate::routes::ads_ucp_id_order;

#[path = "../../../eno-ads/src/routes/ads_tests_shared.rs"]
#[allow(dead_code)]
mod shared;

const RECORDED: &str = include_str!("../../tests/fixtures/area-ads-1.jsonl");

fn both(_: &Cx) -> Router<Cx> {
    routes().merge(ads_ucp_id_order::routes())
}

#[tokio::test]
async fn first_refusals_as_in_typescript() {
    let played = shared::refusals_as_recorded(RECORDED, both).await;
    assert!(played > 20, "{played}");
}

#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn answers_as_in_typescript() {
    let nothing = Mutex::default();
    let played = shared::answers_as_recorded("ENO_AREA_ADS_DB", RECORDED, both, &nothing).await;
    assert!(played > 50, "{played}");
}
