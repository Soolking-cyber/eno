//! `src/app/[lang]/c/[category]/load-category.ts`; unit `gap-lib#1`, note `gap-lib-1.md`.
//!
//! `getCategoryRow` is `category_row`, `categoryExists` its `is_some()`. React's per-render `cache()` is not ported.
#![warn(unused, clippy::all, clippy::todo)]

use eno_core::edition_scope::{EditionScope, RequestMemo};
use eno_db::Db;

use crate::c_category_category_data::{CategoryRow, category_row, live_count};
use crate::teacher_shelf::ReadError;

/// The category and how many live listings it has; `None` for no such category, and then nothing is counted.
///
/// # Errors
/// [`ReadError`]: the scope or the database.
pub async fn load_category(
    db: &Db,
    scope: &EditionScope,
    memo: Option<&RequestMemo>,
    slug: &str,
) -> Result<Option<(CategoryRow, i64)>, ReadError> {
    let Some(category) = category_row(db, slug).await? else {
        return Ok(None);
    };
    let scope = scope.scoped_listing(memo, true).await?;
    let live = live_count(db, &scope, &category.id).await?;
    Ok(Some((category, live)))
}
