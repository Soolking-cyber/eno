//! What the page of a category in a place reads, not the checkout page; unit `gap-pages#2`, note `gap-pages-2.md`.

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct PlaceView {}

#[derive(Clone, Debug)]
pub enum PlaceAnswer {
    NotFound,
    Redirect { place: String },
    PastLast { last_page: u32 },
    Found(Box<PlaceView>),
}
