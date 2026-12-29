//! How the words of a question are read where all their matches are wanted and not the first few.
//!
//! Under row security Postgres plans every `LIKE` for a rare word (`Candidates` of the suggestions): it collects the word's rows from the index of the texts
//! and applies the narrower conditions after that. For a common word the other conditions choose the rows here.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::Arc;

use eno_base::listing_where::{Column, ListingOrder, ListingWhere, OrderColumn, Scalar, Test};
use eno_core::edition_scope::ScopeError;
use eno_db::sqlx::{self, QueryBuilder};
use eno_db::{Db, DbError};

use crate::feed_query::{FeedError, memo::Memo};
use crate::routes::search_suggest::{LOWERED, SAMPLE, push_sampled};

fn has_words(filter: &ListingWhere) -> bool {
    match filter {
        ListingWhere::And(parts) | ListingWhere::Or(parts) => parts.iter().any(has_words),
        ListingWhere::Not(inner) => has_words(inner),
        ListingWhere::Is(column, _) => *column == Column::SearchText,
        ListingWhere::CategorySlug(_) => false,
    }
}

/// The same condition, whose words no index is asked for: right beside a condition that leaves few rows, such as a list of ids.
#[must_use]
pub fn read_from_rows(filter: ListingWhere) -> ListingWhere {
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

/// The same condition, over rows that have their titles in lower case too.
#[must_use]
pub fn read_lowered(filter: ListingWhere) -> ListingWhere {
    let all = |parts: Vec<ListingWhere>| parts.into_iter().map(read_lowered).collect();
    match filter {
        ListingWhere::And(parts) => ListingWhere::And(all(parts)),
        ListingWhere::Or(parts) => ListingWhere::Or(all(parts)),
        ListingWhere::Not(inner) => ListingWhere::Not(Box::new(read_lowered(*inner))),
        ListingWhere::Is(column, test) => {
            let any_case = matches!(
                test,
                Test::Contains { any_case: true, .. }
                    | Test::StartsWith { any_case: true, .. }
                    | Test::EndsWith { any_case: true, .. }
            );
            let lower = LOWERED.iter().find(|(of, _)| any_case && *of == column);
            ListingWhere::Is(lower.map_or(column, |(_, lower)| *lower), test)
        }
        other => other,
    }
}

/// Of [`SAMPLE`] live rows, how many hold for the words of a filter, for the rest of it, and for both.
#[derive(Clone, Copy, Debug, sqlx::FromRow)]
struct Shares {
    words: i64,
    rest: i64,
    both: i64,
}

/// About as many live rows as there are; only the order of magnitude matters.
const LIVE: i64 = 20_000;

/// The conditions that all must hold.
fn conditions(filter: &ListingWhere) -> Vec<&ListingWhere> {
    match filter {
        ListingWhere::And(parts) => parts.iter().flat_map(conditions).collect(),
        // The rows a page before has shown: they say nothing about the words, and the list is long.
        ListingWhere::Is(Column::Id, Test::NotIn(_)) => Vec::new(),
        _ => vec![filter],
    }
}

/// A condition an index can choose the rows by, without the words.
fn chooses(filter: &ListingWhere) -> bool {
    matches!(
        filter,
        ListingWhere::CategorySlug(_)
            | ListingWhere::Is(
                Column::CategoryId | Column::SellerId | Column::BuildingKey | Column::BrandSlug,
                Test::Equals(_) | Test::In(_),
            )
            | ListingWhere::Is(Column::BuildingKey, Test::NotNull)
    )
}

/// Only rows that the index of an order holds.
fn asks_live(filter: &ListingWhere) -> bool {
    let has = |column, value| {
        let test = Test::Equals(value);
        conditions(filter)
            .iter()
            .any(|part| matches!(part, ListingWhere::Is(c, t) if *c == column && *t == test))
    };
    has(Column::Verified, Scalar::Flag(true))
        && has(Column::Status, Scalar::Text("active".to_owned()))
}

/// How the words of a filter are read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// Collected from the index of the texts.
    Index,
    /// From the rows that the other conditions choose.
    Rows,
    /// From all live rows as they come in the order, until there are enough.
    Walk,
}

/// What decides how the words of a filter are read. None: it has no words.
#[derive(Clone, Debug)]
struct Question {
    words: ListingWhere,
    rest: ListingWhere,
    chosen: bool,
    live: bool,
}

impl Question {
    fn of(filter: &ListingWhere) -> Option<Self> {
        let (words, rest): (Vec<_>, Vec<_>) = conditions(filter)
            .into_iter()
            .partition(|part| has_words(part));
        let all = |parts: &[&ListingWhere]| {
            ListingWhere::And(parts.iter().map(|part| (*part).clone()).collect())
        };
        (!words.is_empty()).then(|| Self {
            words: all(&words),
            rest: all(&rest),
            chosen: rest.iter().any(|part| chooses(part)),
            live: asks_live(filter),
        })
    }

    async fn shares(&self, db: &Db) -> Result<Shares, DbError> {
        let mut q = QueryBuilder::new("SELECT count(*) FILTER (WHERE ");
        self.words.push_sql(&mut q, "l");
        q.push(") AS words, count(*) FILTER (WHERE ");
        self.rest.push_sql(&mut q, "l");
        q.push(") AS rest, count(*) FILTER (WHERE ");
        self.words.push_sql(&mut q, "l");
        q.push(" AND ");
        self.rest.push_sql(&mut q, "l");
        q.push(") AS both");
        push_sampled(&mut q, &[&self.words, &self.rest]);
        Ok(q.build_query_as().fetch_one(db).await?)
    }

    /// `first`: only so many matches are wanted, in an order that has an index; None: all of them.
    fn way(&self, shares: Shares, first: Option<usize>) -> Way {
        let sample = i64::try_from(SAMPLE).unwrap_or(i64::MAX);
        // The other conditions leave far fewer rows than the words do.
        let narrow = self.chosen && shares.rest.saturating_mul(2) < shares.words;
        // first / (both / sample) rows are walked.
        let before = |rows: i64| {
            first.is_some_and(|first| {
                let first = i64::try_from(first).unwrap_or(i64::MAX);
                let rows = rows.saturating_mul(LIVE) / sample;
                first.saturating_mul(sample) < rows.saturating_mul(shares.both)
            })
        };
        let soon = before(shares.words);
        // Words of most rows: the index of the texts leaves nothing out.
        let everywhere = shares.words.saturating_mul(3) >= sample.saturating_mul(2);
        if soon && self.live && !(narrow && !before(shares.rest)) {
            Way::Walk
        } else if narrow || soon || everywhere {
            Way::Rows
        } else {
            Way::Index
        }
    }
}

/// The words of the feed's reads, and for a minute how common they are. Cheap to clone.
#[derive(Clone, Debug)]
pub struct WordReads {
    db: Db,
    shares: Arc<Memo<Shares>>,
}

impl WordReads {
    #[must_use]
    pub fn new(db: Db) -> Self {
        let shares = Arc::default();
        Self { db, shares }
    }

    /// The way that suits how common the words are and how many matches are wanted, as they come in an order that has an index (`None`: all
    /// of them).
    ///
    /// # Errors
    /// The database's: a read that got no place or no time leaves none for the question itself either.
    pub async fn way(
        &self,
        filter: &ListingWhere,
        first: Option<usize>,
    ) -> Result<Way, ScopeError> {
        let Some(question) = Question::of(filter) else {
            return Ok(Way::Index);
        };
        let key = ListingWhere::And(vec![question.words.clone(), question.rest.clone()]);
        let (db, asked) = (self.db.clone(), question.clone());
        let read = async move { Ok(asked.shares(&db).await?) };
        match self.shares.get(&key, true, read).await {
            Ok(shares) => Ok(question.way(shares, first)),
            Err(FeedError::Scope(error)) => Err(error),
            Err(error) => {
                tracing::warn!(%error, "how common the words are could not be read");
                Ok(Way::Index)
            }
        }
    }

    /// The same condition, for a query that chooses its rows itself.
    ///
    /// # Errors
    /// Those of [`WordReads::way`].
    pub async fn suited(
        &self,
        filter: ListingWhere,
        first: Option<usize>,
    ) -> Result<ListingWhere, ScopeError> {
        Ok(match self.way(&filter, first).await? {
            Way::Index => filter,
            Way::Rows | Way::Walk => read_from_rows(filter),
        })
    }
}

/// `n` where the order starts with a column that no word goes along with; the matches of a word lie close together in the order of prices.
pub(crate) fn walked(order: &[ListingOrder], n: usize) -> Option<usize> {
    let first = order.first().map(|o| o.column);
    matches!(first, Some(OrderColumn::RankScore | OrderColumn::PostedAt)).then_some(n)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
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
    #[test]
    fn the_shares_choose_how_the_words_are_read() {
        let like = |text: &str| {
            let (text, any_case) = (text.to_owned(), false);
            ListingWhere::Is(Column::SearchText, Test::Contains { text, any_case })
        };
        let of =
            |column, id: &str| ListingWhere::Is(column, Test::Equals(Scalar::Text(id.to_owned())));
        let ask = |parts| Question::of(&ListingWhere::And(parts)).unwrap();
        let free = ask(vec![like("a"), of(Column::City, "b")]);
        let chosen = ask(vec![ListingWhere::And(vec![
            like("a"),
            of(Column::CategoryId, "b"),
        ])]);
        assert!(Question::of(&of(Column::City, "b")).is_none());
        let live = |question: Question| Question {
            live: true,
            ..question
        };
        let shares = |words, rest, both| Shares { words, rest, both };
        let (index, rows, walk) = (Way::Index, Way::Rows, Way::Walk);
        // A rare word is collected, also for one row.
        assert_eq!(free.way(shares(0, 150, 0), Some(24)), index);
        assert_eq!(free.way(shares(4, 150, 4), Some(600)), index);
        // A common one is walked to for a page, and collected for a count.
        assert_eq!(live(free.clone()).way(shares(36, 150, 36), Some(600)), walk);
        assert_eq!(free.way(shares(36, 150, 36), Some(600)), rows);
        assert_eq!(free.way(shares(36, 150, 36), Some(9_000)), index);
        assert_eq!(free.way(shares(90, 150, 90), None), index);
        // One that nearly every row has leaves nothing to an index.
        assert_eq!(free.way(shares(150, 150, 150), None), rows);
        // Only a condition with an index of its own chooses the rows instead.
        assert_eq!(chosen.way(shares(36, 7, 2), None), rows);
        assert_eq!(free.way(shares(36, 7, 2), None), index);
        assert_eq!(chosen.way(shares(36, 60, 30), None), index);
        // Its few rows are fewer than a walk to the last of so many matches.
        assert_eq!(live(chosen.clone()).way(shares(150, 7, 7), Some(600)), rows);
        assert_eq!(live(chosen).way(shares(150, 7, 7), Some(24)), walk);
        let asked = ListingWhere::And(vec![
            of(Column::Status, "active"),
            ListingWhere::Is(Column::Verified, Test::Equals(Scalar::Flag(true))),
        ]);
        assert!(asks_live(&asked) && !asks_live(&of(Column::Status, "active")));
    }
}
