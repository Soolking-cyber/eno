//! `src/lib/coffee-sync.ts`; unit `area:cron-coffee-prices#1`, note `area-cron-coffee-prices-1.md`.

use serde_json::Value;
use std::collections::HashMap;
use std::collections::HashSet;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct SheetTypeError {}

#[derive(Clone, Debug)]
pub struct SheetRow {
    pub id: String,
    pub title: String,
    pub price: Option<f64>,
    pub expires: Option<String>,
    pub effective: Option<String>,
    pub stock: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkipReason {
    NoRow,
    NoPrice,
    Expired,
    OutOfStock,
    Unchanged,
    ImplausibleMove,
    NoListing,
    NoCurrentPrice,
    NotLive,
    NotYetEffective,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PlanItem {
    Update {
        listing_id: &'static str,
        from: f64,
        to: f64,
        sheet_price: f64,
        row_id: &'static str,
    },
    Skip {
        listing_id: &'static str,
        reason: SkipReason,
        detail: Option<String>,
    },
}

pub fn marked_up(p: f64) -> f64 {
    todo!()
}

pub fn sheet_number(raw: &str) -> Option<f64> {
    todo!()
}

pub fn is_out_of_stock(stock: Option<&str>) -> bool {
    todo!()
}

pub fn parse_sheet(json: &Value) -> Result<Option<Vec<SheetRow>>, SheetTypeError> {
    todo!()
}

pub fn plan_sync(
    rows: &[SheetRow],
    current: &HashMap<String, Option<f64>>,
    today: &str,
    not_live: &HashSet<String>,
) -> Vec<PlanItem> {
    todo!()
}
