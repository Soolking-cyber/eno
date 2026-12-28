//! `src/lib/sfnt.ts`; unit `area:page-og#2`, note `area-page-og-2.md`.

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct SfntError {}

pub fn woff2_to_sfnt(woff2: &[u8]) -> Result<Vec<u8>, SfntError> {
    todo!()
}

#[derive(Clone, Debug)]
pub struct FontMetrics {
    pub units_per_em: u16,
}

impl FontMetrics {
    pub fn advance(&self, s: &str) -> Option<u16> {
        todo!()
    }
}

pub fn font_metrics(sfnt: &[u8]) -> Result<FontMetrics, SfntError> {
    todo!()
}
