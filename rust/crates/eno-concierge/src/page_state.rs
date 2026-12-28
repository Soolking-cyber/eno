//! `src/lib/concierge/page-state.ts`; unit `area:concierge#5`, note `area-concierge-5.md`.

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct PageState {}

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct PageReader {}

pub const FIND_CARDS: usize = 10;

#[derive(Clone, Debug)]
pub struct PageOpts<'a> {
    pub lang: &'a str,
    pub timeout_ms: Option<u64>,
    pub cards: Option<usize>,
    pub rate_max: Option<f64>,
    pub hidden: &'a [String],
}

impl PageReader {
    pub async fn page_state_for(&self, href: &str, o: PageOpts<'_>) -> PageState {
        todo!()
    }
    pub fn remember_page_state(&self, state: &PageState, lang: Option<&str>, hidden: &[String]) {
        todo!()
    }
}
