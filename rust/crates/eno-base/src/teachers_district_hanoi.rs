//! `src/lib/teachers/district-hanoi.ts`; unit `shared:lib/teachers#1`, note `shared-lib_teachers-1.md`.
//!
//! Hà Nội's 12 inner districts. The list is part of the cover areas of `rust/contract/teacher-places.json`, in the stored order.

use std::sync::LazyLock;

use crate::teachers_cover::{COVER_AREAS, CoverArea};
use crate::teachers_places::HANOI;

pub static HANOI_DISTRICTS: LazyLock<Vec<&'static CoverArea>> = LazyLock::new(|| {
    COVER_AREAS
        .iter()
        .filter(|a| a.city == HANOI && !a.city_wide)
        .collect()
});

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_table_of_the_typescript() {
        let ours: Vec<_> = HANOI_DISTRICTS
            .iter()
            .map(|d| json!({ "key": d.key, "en": d.en, "vi": d.vi }))
            .collect();
        let recorded = crate::teachers_cover::recorded("coverConstants");
        assert_eq!(json!(ours), recorded[0]["out"][5]);
    }
}
