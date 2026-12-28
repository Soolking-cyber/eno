//! `src/lib/core/teacher-shelf.ts`; unit `gap-lib#1`, note `gap-lib-1.md`.
//!
//! [`ReadError`] is the error of this unit's three files of the listings crate.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::i18n_langs::LANGS;
use eno_base::teachers_constants::{HOME_HIDDEN_TEACHER_LISTING_IDS, HOME_TEACHER_SHELF_TAKE};
use eno_base::types::SerializedListingCard;
use eno_core::edition_scope::{EditionScope, ListingScope, RequestMemo, ScopeError};
use eno_db::{Db, DbError, DbTime};
use indexmap::IndexMap;
use serde_json::Value;
use sqlx::{Postgres, QueryBuilder};

use crate::c_category_category_data::push_scope;
use crate::in_app_listing::push_in_app_only;
use crate::serialize::{BadImages, CARD_COLUMNS, CardRow, LISTING_FROM, serialize_listing_card};

#[derive(Debug)]
pub enum ReadError {
    Scope(ScopeError),
    Db(DbError),
    Images(BadImages),
}

impl From<ScopeError> for ReadError {
    fn from(error: ScopeError) -> Self {
        Self::Scope(error)
    }
}

impl From<DbError> for ReadError {
    fn from(error: DbError) -> Self {
        Self::Db(error)
    }
}

impl From<sqlx::Error> for ReadError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(error.into())
    }
}

impl From<BadImages> for ReadError {
    fn from(error: BadImages) -> Self {
        Self::Images(error)
    }
}

/// The home page's "Find a teacher" shelf: the first cards of `/c/teachers`' own order.
///
/// # Errors
/// [`ReadError`]. A stored `images` that is no list fails the whole shelf, as `serializeListingCard` does.
pub async fn home_teacher_shelf(
    db: &Db,
    scope: &EditionScope,
    memo: Option<&RequestMemo>,
    now: DbTime,
) -> Result<Vec<SerializedListingCard>, ReadError> {
    let Some(teachers) = scope
        .teachers_category_id()
        .await?
        .filter(|id| !id.is_empty())
    else {
        return Ok(Vec::new());
    };
    let scope = scope.scoped_listing(memo, true).await?;
    let rows = shelf_rows(db, &scope, &teachers).await?;
    let cards = rows
        .iter()
        .map(|row| serialize_listing_card(row, now))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(shelf_cards(cards))
}

/// The shelf's read: two spare rows, so that a profile without a photo does not leave the shelf a card short.
pub(crate) async fn shelf_rows(
    db: &Db,
    scope: &ListingScope,
    teachers: &str,
) -> Result<Vec<CardRow>, sqlx::Error> {
    let mut q = QueryBuilder::<Postgres>::new(format!(
        r#"SELECT {CARD_COLUMNS} FROM {LISTING_FROM} WHERE l."categoryId" = "#
    ));
    q.push_bind(teachers);
    q.push(r#" AND l.verified AND l.status = 'active' AND l.id <> ALL("#);
    q.push_bind(HOME_HIDDEN_TEACHER_LISTING_IDS.map(str::to_owned).to_vec());
    q.push(")");
    push_scope(&mut q, scope);
    q.push(" AND ");
    push_in_app_only(&mut q, "l");
    q.push(r#" ORDER BY l."rankScore" DESC, l.id DESC LIMIT "#);
    q.push_bind(HOME_TEACHER_SHELF_TAKE + 2);
    q.build_query_as().fetch_all(db).await
}

/// A card without its photo is a grey box with a name under it.
pub(crate) fn has_photo(images: &[Value]) -> bool {
    matches!(images.first(), Some(Value::String(url)) if !url.is_empty())
}

/// Cards with a photo, at most the shelf's number, each with its name as typed for every language.
fn shelf_cards(cards: Vec<SerializedListingCard>) -> Vec<SerializedListingCard> {
    let take = usize::try_from(HOME_TEACHER_SHELF_TAKE).unwrap_or_default();
    cards
        .into_iter()
        .filter(|card| has_photo(&card.images))
        .take(take)
        .map(|mut card| {
            card.title_vi = Some(card.title.clone());
            card.title_i18n = Some(name_in_every_language(&card.title));
            card
        })
        .collect()
}

/// The name as typed for every language but Vietnamese, whose slot is `titleVi`.
fn name_in_every_language(name: &str) -> IndexMap<String, String> {
    LANGS
        .iter()
        .map(|lang| lang.as_str())
        .filter(|lang| *lang != "vi")
        .map(|lang| (lang.to_owned(), name.to_owned()))
        .collect()
}

#[cfg(test)]
#[path = "teacher_shelf_tests.rs"]
mod tests;
