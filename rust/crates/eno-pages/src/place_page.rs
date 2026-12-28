//! The answer to the page of a category in a place (`src/app/[lang]/c/[category]/[district]/page.tsx`); unit `gap-pages#2`, note
//! `gap-pages-2.md`. The checkout page is not on eno.vn and not here.

#![warn(unused, clippy::all, clippy::todo)]

use eno_db::DbTime;
use eno_guard::ApiError;
pub use eno_listings::category_place::{PlaceAnswer, PlaceView};
use eno_listings::category_place::{PlaceQuery, PlaceSource, Places};

/// The longest name of a place that is looked for.
const PLACE_MAX: usize = 200;

/// The JSON for Next, whose page renders it: "not found" is an answer like the others, so that a missing route is never taken for a missing
/// place.
///
/// # Errors
/// An internal error; the page then keeps its last render.
pub async fn place_page<S: PlaceSource>(
    places: &Places<S>,
    asked: &PlaceQuery,
    now: DbTime,
) -> Result<String, ApiError> {
    let answer = if asked.place.chars().count() > PLACE_MAX {
        PlaceAnswer::NotFound
    } else {
        places.load(asked, now).await.map_err(|error| {
            tracing::error!(%error, "[place-page] the read failed");
            ApiError::internal()
        })?
    };
    js_compat::json::stringify(&answer).map_err(|error| {
        tracing::error!(%error, "[place-page] the answer could not be written");
        ApiError::internal()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_names_its_outcome() -> Result<(), serde_json::Error> {
        let place = "d2".to_owned();
        for (answer, json) in [
            (PlaceAnswer::NotFound, r#"{"outcome":"not_found"}"#),
            (
                PlaceAnswer::Redirect { place },
                r#"{"outcome":"redirect","place":"d2"}"#,
            ),
            (
                PlaceAnswer::PastLast { last_page: 7 },
                r#"{"outcome":"past_last","lastPage":7}"#,
            ),
        ] {
            assert_eq!(js_compat::json::stringify(&answer)?, json);
        }
        Ok(())
    }
}
