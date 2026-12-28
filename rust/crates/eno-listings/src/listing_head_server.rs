//! `src/lib/listing-head.server.ts`; unit `gap-lib#2`, note `gap-lib-2.md`.
//!
//! The titles of a shop's other live items at the same price that begin as this one does: the only ones whose cut `<title>` could equal
//! this one's. One read, and only for a title the page shows as it is stored.

#![warn(unused, clippy::all, clippy::todo)]

use eno_base::{
    log::{ErrorInfo, log_error},
    meta_description::clip_title,
    serp_width::TITLE_MAX_PX,
};
use eno_core::edition_scope::{EditionScope, RequestMemo};
use eno_db::{Db, float15};
use indexmap::IndexSet;
use serde_json::{Map, Value};

/// How much of the shown title the others must begin with, in UTF-16 units.
const HEAD_CHARS: usize = 24;

#[derive(Clone, Debug)]
pub struct HeadRow<'a> {
    pub id: &'a str,
    pub seller_id: &'a str,
    pub price: f64,
    pub title: &'a str,
    pub title_vi: Option<&'a str>,
}

/// The column the shown title is stored in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeadField {
    Title,
    TitleVi,
}

/// `title` first, also when both are equal. None: the shown title is a translation of a machine, with nothing to compare.
#[must_use]
pub fn head_field(l: &HeadRow<'_>, shown: &str, vi: bool) -> Option<HeadField> {
    if shown == l.title {
        Some(HeadField::Title)
    } else if vi && Some(shown) == l.title_vi {
        Some(HeadField::TitleVi)
    } else {
        None
    }
}

/// The shown title cut to 24 units and to the width of a result, without the "…" of the cut (or the one the title ends in itself).
#[must_use]
pub fn head_start(shown: &str) -> String {
    let mut start = clip_title(shown, HEAD_CHARS, TITLE_MAX_PX);
    if start.ends_with('…') {
        start.pop();
    }
    start
}

macro_rules! same_head_sql {
    ($column:literal) => {
        concat!(
            r#"SELECT title, "titleVi" FROM "Listing"
               WHERE "sellerId" = $1 AND price = $2 AND verified AND status = 'active' AND id <> $3
                 AND "#,
            $column,
            r#" LIKE $4
                 AND ($5::text[] IS NULL OR "sellerId" = ANY($5))
                 AND ($6::text[] IS NULL OR "sellerId" <> ALL($6))
                 AND ($7::text IS NULL OR "categoryId" <> $7)
               ORDER BY id LIMIT 20"#
        )
    };
}

/// `sameHeadTitles`. A failed read, of the edition's scope too, is logged and answers nothing: the title stays as it was.
pub async fn same_head_titles(
    db: &Db,
    scope: &EditionScope,
    memo: Option<&RequestMemo>,
    l: &HeadRow<'_>,
    shown: &str,
    vi: bool,
) -> Vec<String> {
    let Some(field) = head_field(l, shown, vi) else {
        return Vec::new();
    };
    match read(db, scope, memo, l, field, &head_start(shown)).await {
        Ok(rows) => {
            let titles: IndexSet<String> = rows
                .into_iter()
                .filter_map(|(title, title_vi)| match field {
                    HeadField::Title => Some(title),
                    HeadField::TitleVi => title_vi,
                })
                .filter(|title| !title.is_empty() && title != shown)
                .collect();
            titles.into_iter().collect()
        }
        Err(error) => {
            let mut context = Map::new();
            context.insert(
                "op".to_owned(),
                Value::String("listing.sameHeadTitles".to_owned()),
            );
            log_error(
                ErrorInfo {
                    name: Some("Error".to_owned()),
                    message: error.to_string(),
                    stack: None,
                },
                context,
            );
            Vec::new()
        }
    }
}

async fn read(
    db: &Db,
    scope: &EditionScope,
    memo: Option<&RequestMemo>,
    l: &HeadRow<'_>,
    field: HeadField,
    start: &str,
) -> Result<Vec<(String, Option<String>)>, Box<dyn std::error::Error + Send + Sync>> {
    let scope = scope.scoped_listing(memo, false).await?;
    let seller = scope.seller.as_ref();
    let sql = match field {
        HeadField::Title => same_head_sql!("title"),
        HeadField::TitleVi => same_head_sql!(r#""titleVi""#),
    };
    // ⛔ `%`, `_` and `\` of the title stay what they are to LIKE, as Prisma's `startsWith` leaves them.
    let rows = sqlx::query_as(sql)
        .bind(l.seller_id)
        // TypeScript holds the 15 digits that the server's text answer has.
        .bind(float15(l.price))
        .bind(l.id)
        .bind(format!("{start}%"))
        .bind(seller.and_then(|seller| seller.r#in.as_deref()))
        .bind(seller.and_then(|seller| seller.not_in.as_deref()))
        .bind(scope.category_not.as_deref())
        .fetch_all(db)
        .await?;
    Ok(rows)
}

#[cfg(test)]
#[path = "listing_head_server_tests.rs"]
mod tests;
