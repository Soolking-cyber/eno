//! `src/lib/category-id.ts`: a category filter by its id. Through the category's slug Postgres must join, and then it cannot read the
//! listings in the order of an index: it reads and sorts every live row of the category.

#![warn(unused, clippy::all, clippy::todo)]

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use eno_base::listing_where::{Column, ListingWhere, Scalar, Test};
use eno_db::{Db, DbError};

/// The ids found so far, by slug. One for the process: a category's id never changes. An unknown slug is not kept, so that a category
/// added later is found.
#[derive(Clone, Debug, Default)]
pub struct CategoryIds {
    found: Arc<Mutex<HashMap<String, String>>>,
}

impl CategoryIds {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn found(&self) -> MutexGuard<'_, HashMap<String, String>> {
        self.found.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// ⚠️ An unknown slug keeps the filter by slug, which matches nothing. Without a filter it would match everything.
///
/// # Errors
/// When the query fails.
pub async fn category_where(
    db: &Db,
    cache: &CategoryIds,
    slug: &str,
) -> Result<ListingWhere, DbError> {
    let by_id = |id: String| ListingWhere::Is(Column::CategoryId, Test::Equals(Scalar::Text(id)));
    if let Some(id) = cache.found().get(slug) {
        return Ok(by_id(id.clone()));
    }
    let id = sqlx::query_scalar::<_, String>(r#"SELECT id FROM "Category" WHERE slug = $1"#)
        .bind(slug)
        .fetch_optional(db)
        .await?
        .filter(|id| !id.is_empty());
    Ok(match id {
        Some(id) => {
            cache.found().insert(slug.to_owned(), id.clone());
            by_id(id)
        }
        None => ListingWhere::CategorySlug(vec![slug.to_owned()]),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::brand::tests::Run;

    #[tokio::test]
    #[ignore = "needs a throwaway database"]
    async fn only_a_found_id_is_kept() {
        let run = Run::start().await;
        run.sql(
            r#"TRUNCATE "Category" CASCADE;
               INSERT INTO "Category"(id, slug, name, "nameVi", icon, color) VALUES ('c1', 'jobs', 'n', 'n', 'i', 'c')"#,
        )
        .await;
        let ids = CategoryIds::new();
        let is =
            |id: &str| ListingWhere::Is(Column::CategoryId, Test::Equals(Scalar::Text(id.into())));
        let slug = |slug: &str| ListingWhere::CategorySlug(vec![slug.to_owned()]);
        let ask = async |of: &str| category_where(&run.db, &ids, of).await;
        assert_eq!(ask("jobs").await.unwrap(), is("c1"));
        assert_eq!(ask("new").await.unwrap(), slug("new"));
        assert_eq!(ask("").await.unwrap(), slug(""));
        run.sql(
            r#"DELETE FROM "Category";
               INSERT INTO "Category"(id, slug, name, "nameVi", icon, color) VALUES ('c2', 'new', 'n', 'n', 'i', 'c')"#,
        )
        .await;
        assert_eq!(ask("jobs").await.unwrap(), is("c1"));
        assert_eq!(ask("new").await.unwrap(), is("c2"));
        run.sql(r#"ALTER TABLE "Category" RENAME TO "Category_away""#)
            .await;
        let failed = ask("other").await;
        let kept = ask("new").await;
        run.sql(r#"ALTER TABLE "Category_away" RENAME TO "Category""#)
            .await;
        assert!(failed.is_err());
        assert_eq!(kept.unwrap(), is("c2"));
    }
}
