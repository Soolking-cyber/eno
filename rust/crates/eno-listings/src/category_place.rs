//! What `src/app/[lang]/c/[category]/[district]/page.tsx` and its test read; unit `gap-pages#2`, note `gap-pages-2.md`.

use eno_base::guides_registry::Lang;
use eno_base::rental_cities::RentalCity;
use eno_core::cx::Cx;
use eno_core::cx::Error;
use serde::Deserialize;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct WardName {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct PlaceAnswer {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Category {}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaceQuery {
    pub category: String,
    pub place: String,
    #[serde(default)]
    pub page: Option<String>,
    pub title_lang: Option<String>,
}

pub async fn resolve_place(st: &Cx, category: &str, raw: &str) -> Result<String, Error> {
    todo!()
}

pub async fn load_place(
    st: &Cx,
    cat: &Category,
    slug: &str,
    page: u32,
    title_lang: Option<Lang>,
) -> Result<PlaceAnswer, Error> {
    todo!()
}

pub fn top_wards(groups: &[(Option<String>, i64)], max: usize) -> Vec<WardName> {
    todo!()
}

pub fn live_rental_bands(prices: &[(f64, i64)]) -> Vec<&'static str> {
    todo!()
}

pub fn dominant_rental_city(groups: &[(Option<String>, i64)]) -> Option<&'static RentalCity> {
    todo!()
}
