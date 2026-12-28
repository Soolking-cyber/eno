//! How the words of a question are read where all their matches are wanted and not the first few.
//!
//! Under row security Postgres plans every `LIKE` for a rare word ([`Candidates`]): it collects the word's rows from the index of the texts
//! and applies the narrower conditions after that. For a common word the other conditions choose the rows here.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::listing_where::{Column, ListingWhere};
use eno_db::Db;

use crate::routes::search_suggest::Candidates;

fn has_words(filter: &ListingWhere) -> bool {
    match filter {
        ListingWhere::And(parts) | ListingWhere::Or(parts) => parts.iter().any(has_words),
        ListingWhere::Not(inner) => has_words(inner),
        ListingWhere::Is(column, _) => *column == Column::SearchText,
        ListingWhere::CategorySlug(_) => false,
    }
}

/// The same condition, whose words no index is asked for.
fn read_from_rows(filter: ListingWhere) -> ListingWhere {
    let all = |parts: Vec<ListingWhere>| parts.into_iter().map(read_from_rows).collect();
    match filter {
        ListingWhere::And(parts) => ListingWhere::And(all(parts)),
        ListingWhere::Or(parts) => ListingWhere::Or(all(parts)),
        ListingWhere::Not(inner) => ListingWhere::Not(Box::new(read_from_rows(*inner))),
        ListingWhere::Is(Column::SearchText, test) => {
            ListingWhere::Is(Column::SearchTextOfRow, test)
        }
        other => other,
    }
}

/// `filters`, which are all to hold, with their words read the way that suits how common they are. The rows are the same either way.
pub async fn suited(db: &Db, filters: Vec<ListingWhere>) -> Vec<ListingWhere> {
    let words: Vec<_> = filters.iter().filter(|f| has_words(f)).cloned().collect();
    if words.is_empty() {
        return filters;
    }
    match Candidates(db.clone())
        .is_common(&ListingWhere::And(words))
        .await
    {
        Ok(true) => filters.into_iter().map(read_from_rows).collect(),
        Ok(false) => filters,
        Err(error) => {
            tracing::warn!(%error, "how common the words are could not be read");
            filters
        }
    }
}

#[cfg(test)]
mod tests {
    use eno_base::listing_where::Test;
    use eno_db::sqlx::QueryBuilder;

    use super::*;

    #[test]
    fn only_the_words_are_kept_from_the_index() {
        let like = |column| {
            let text = "a".to_owned();
            let any_case = false;
            ListingWhere::Is(column, Test::Contains { text, any_case })
        };
        let filter = ListingWhere::Or(vec![
            ListingWhere::Not(Box::new(like(Column::SearchText))),
            like(Column::City),
        ]);
        assert!(has_words(&filter) && !has_words(&like(Column::City)));
        let mut sql = QueryBuilder::new("");
        read_from_rows(filter).push_sql(&mut sql, "l");
        assert_eq!(
            sql.sql(),
            r#"(NOT (l."searchText" || '' LIKE $1) OR l."city" LIKE $2)"#
        );
    }
}
