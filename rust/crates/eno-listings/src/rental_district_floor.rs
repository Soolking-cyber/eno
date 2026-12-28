//! `src/lib/rental-district-floor.ts`; unit `gap-lib#2`, note `gap-lib-2.md`.
//!
//! Which `/c/rentals/<slug>` pages hold too few places to be linked. Each slug is counted with that page's own filter: the live places of
//! the rentals category, the edition's scope with teachers allowed, and the district's scope.
//! ⛔ FAILS CLOSED: after any failure every slug asked about comes back, so no page links to what may be a 404.

#![warn(unused, clippy::all, clippy::todo)]

use eno_base::{
    index_floor::is_indexable_count,
    listing_where::{Column, ListingWhere, Scalar, Test},
    rental_places::RENTAL_PLACES_SQL,
};
use eno_core::{
    district_slug::DistrictDirectory,
    edition_scope::{EditionScope, ListingScope, RequestMemo},
};
use eno_db::Db;
use futures_util::future::try_join_all;
use indexmap::IndexSet;
use sqlx::{Postgres, QueryBuilder};
use tokio::sync::Semaphore;

/// Counts at the same time, so that one page does not take the whole pool.
const COUNTS_AT_ONCE: usize = 4;

type Failure = Box<dyn std::error::Error + Send + Sync>;

/// `rentalDistrictsBelowFloor`: the asked slugs under the floor, each once, in the order asked.
pub async fn rental_districts_below_floor(
    db: &Db,
    scope: &EditionScope,
    memo: Option<&RequestMemo>,
    dirs: &DistrictDirectory,
    slugs: impl IntoIterator<Item = String>,
    who: &'static str,
) -> Vec<String> {
    let asked: IndexSet<String> = slugs.into_iter().collect();
    let asked: Vec<String> = asked.into_iter().collect();
    if asked.is_empty() {
        return asked;
    }
    match counts(db, scope, memo, dirs, &asked).await {
        Ok(Some(counts)) => asked
            .into_iter()
            .zip(counts)
            .filter(|(_, count)| !is_indexable_count(*count))
            .map(|(slug, _)| slug)
            .collect(),
        Ok(None) => asked,
        Err(error) => {
            tracing::warn!(
                "[{who}] district link check failed; district links render as text this time: {error}"
            );
            asked
        }
    }
}

/// The places of each slug's page; None without a rentals category.
async fn counts(
    db: &Db,
    scope: &EditionScope,
    memo: Option<&RequestMemo>,
    dirs: &DistrictDirectory,
    slugs: &[String],
) -> Result<Option<Vec<i64>>, Failure> {
    let category: Option<String> =
        sqlx::query_scalar(r#"SELECT id FROM "Category" WHERE slug = 'rentals'"#)
            .fetch_optional(db)
            .await?;
    let Some(category) = category else {
        return Ok(None);
    };
    let scope = scope.scoped_listing(memo, true).await?;
    let places = Semaphore::new(COUNTS_AT_ONCE);
    let each = slugs.iter().map(|slug| async {
        let Some(district) = dirs.scope(memo, slug).await? else {
            return Ok::<i64, Failure>(0);
        };
        let _place = places.acquire().await?;
        count(db, &category, &scope, &district).await
    });
    Ok(Some(try_join_all(each).await?))
}

async fn count(
    db: &Db,
    category: &str,
    scope: &ListingScope,
    district: &ListingWhere,
) -> Result<i64, Failure> {
    let seller = scope.seller.as_ref();
    let mut sql = QueryBuilder::<Postgres>::new(
        r#"SELECT count(*) FROM "Listing" WHERE verified AND status = 'active' AND "categoryId" = "#,
    );
    sql.push_bind(category.to_owned());
    sql.push(" AND ").push(RENTAL_PLACES_SQL);
    if let Some(only) = seller.and_then(|seller| seller.r#in.clone()) {
        sql.push(r#" AND "sellerId" = ANY("#)
            .push_bind(only)
            .push(")");
    }
    if let Some(out) = seller.and_then(|seller| seller.not_in.clone()) {
        sql.push(r#" AND "sellerId" <> ALL("#)
            .push_bind(out)
            .push(")");
    }
    if let Some(out) = scope.category_not.clone() {
        sql.push(r#" AND "categoryId" <> "#).push_bind(out);
    }
    sql.push(" AND ");
    push_district(&mut sql, district)?;
    Ok(sql.build_query_scalar().fetch_one(db).await?)
}

/// A district's scope as SQL. Only the columns and tests that such a scope is made of; anything else is a failure, never a wider count.
fn push_district(sql: &mut QueryBuilder<Postgres>, filter: &ListingWhere) -> Result<(), Failure> {
    match filter {
        ListingWhere::And(all) => push_all(sql, all, " AND ", "TRUE"),
        ListingWhere::Or(any) => push_all(sql, any, " OR ", "FALSE"),
        ListingWhere::Not(inner) => {
            sql.push("NOT (");
            push_district(sql, inner)?;
            sql.push(")");
            Ok(())
        }
        ListingWhere::Is(column, test) => push_test(sql, *column, test),
        ListingWhere::CategorySlug(_) => Err("not a district filter: category".into()),
    }
}

fn push_all(
    sql: &mut QueryBuilder<Postgres>,
    parts: &[ListingWhere],
    between: &'static str,
    empty: &'static str,
) -> Result<(), Failure> {
    if parts.is_empty() {
        sql.push(empty);
        return Ok(());
    }
    sql.push("(");
    for (i, part) in parts.iter().enumerate() {
        if i > 0 {
            sql.push(between);
        }
        push_district(sql, part)?;
    }
    sql.push(")");
    Ok(())
}

fn push_test(sql: &mut QueryBuilder<Postgres>, column: Column, test: &Test) -> Result<(), Failure> {
    let column = match column {
        Column::District => "district",
        Column::Location => "location",
        other => return Err(format!("not a district filter: {other:?}").into()),
    };
    sql.push(column);
    // `%` and `_` of the text stay wildcards, as Prisma leaves them.
    let mut like = |pattern: String, any_case: bool| {
        sql.push(if any_case { " ILIKE " } else { " LIKE " })
            .push_bind(pattern);
    };
    match test {
        Test::Null => {
            sql.push(" IS NULL");
        }
        Test::Contains { text, any_case } => like(format!("%{text}%"), *any_case),
        Test::EndsWith { text, any_case } => like(format!("%{text}"), *any_case),
        Test::In(values) => {
            let texts = values
                .iter()
                .map(|value| match value {
                    Scalar::Text(text) => Ok(text.clone()),
                    other => Err(Failure::from(format!("not a district name: {other:?}"))),
                })
                .collect::<Result<Vec<_>, _>>()?;
            sql.push(" = ANY(").push_bind(texts).push(")");
        }
        other => return Err(format!("not a district filter: {other:?}").into()),
    }
    Ok(())
}

#[cfg(test)]
#[path = "rental_district_floor_tests.rs"]
mod tests;
