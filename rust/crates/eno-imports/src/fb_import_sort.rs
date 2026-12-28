//! `src/lib/fb-import/sort.ts`; unit `shared:lib/fb-import#1`, note `shared-lib_fb-import-1.md`.

use eno_base::guides_registry::Lang;
use eno_base::taxonomy::FacetDef;
use eno_core::cx::Cx;
use eno_db::DbError;
use serde_json::Value;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Chips {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Shelf {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Field {}

/// The note gives no type for `district`.
#[derive(Clone, Debug)]
pub struct Area {
    pub district: Option<String>,
    pub city: Option<String>,
}

pub fn import_categories() -> &'static [&'static str] {
    todo!()
}

/// The note gives no type for `stopped_by`.
#[derive(Clone, Debug)]
pub struct SortRun {
    pub sorted: i64,
    pub stopped_by: String,
}

pub async fn sort_pending_items(ctx: &Cx, limit: f64) -> Result<SortRun, DbError> {
    todo!()
}

pub async fn translate_text(ctx: &Cx, text: &str, field: Field, lang: Lang) -> Option<String> {
    todo!()
}

pub fn valid_shelf(value: &Value) -> Option<Shelf> {
    todo!()
}

pub fn valid_chips(value: &Value, facets: &[FacetDef], ranges: &Value) -> Chips {
    todo!()
}

pub fn text_problem(title: &str, description: &str) -> Option<&'static str> {
    todo!()
}
