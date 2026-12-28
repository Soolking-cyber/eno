//! `src/lib/saved-search-where.ts`; unit `area:cron-saved-search-alerts#1`, note `area-cron-saved-search-alerts-1.md`.

use crate::saved_search::SavedSearchParams;
use eno_base::attr_match::AttrClause;
use eno_base::attr_match::RangeClause;
use eno_core::cx::Cx;
use eno_core::cx::Error;
use eno_core::district_slug::DistrictScope;
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct Done {
    pub ok: bool,
    pub searches: usize,
    pub notified: u32,
    pub pushed: u32,
}

#[derive(Clone, Debug)]
pub enum SavedClause {
    Verified,
    Active,
    CategorySlug(String),
    Subcategory(String),
    SubcategoryIn(&'static [&'static str]),
    Brand(String),
    Model(String),
    ListingType(String),
    ConditionNew,
    ConditionUsed,
    Price { gte: Option<f64>, lte: Option<f64> },
    SearchText(String),
    District(DistrictScope),
    Attr(AttrClause),
    Range(RangeClause),
}

pub async fn build_listing_where(
    cx: &Cx,
    p: &SavedSearchParams,
) -> Result<Vec<SavedClause>, Error> {
    todo!()
}
