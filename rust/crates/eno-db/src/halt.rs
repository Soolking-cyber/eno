//! What stopped the page reads of one request, for a layer around its handler: a handler turns every error into the same answer.

use std::{cell::Cell, future::Future};

use crate::{DbError, DbErrorKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Halt {
    /// A read got no place in the pool. Nothing was asked of Postgres, so another server may be asked.
    NoPlace,
    /// A statement ran until its time was over. The same question would be as dear elsewhere.
    TooLong,
}

tokio::task_local! {
    static SEEN: Cell<Option<Halt>>;
}

/// `work`, and what stopped a read in it. ⚠️ Not what a task of its own ran into: whoever turns its error into an answer calls
/// [`DbError::note`].
pub async fn watch<F: Future>(work: F) -> (F::Output, Option<Halt>) {
    let watched = async move { (work.await, SEEN.with(Cell::get)) };
    SEEN.scope(Cell::new(None), watched).await
}

/// A read of this request got no place. The next ones are not made to wait for one: whoever answers instead asks them all again.
pub(crate) fn gave_up() -> bool {
    SEEN.try_with(|seen| seen.get() == Some(Halt::NoPlace))
        .unwrap_or(false)
}

fn note(halt: Halt) {
    // Outside of a watched request nobody asks.
    let _ = SEEN.try_with(|seen| {
        if seen.get() != Some(Halt::TooLong) {
            seen.set(Some(halt));
        }
    });
}

impl DbError {
    /// Tells [`watch`] about an error that came out of another task.
    pub fn note(&self) {
        match self.kind() {
            DbErrorKind::PoolTimeout | DbErrorKind::TooManyConnections => note(Halt::NoPlace),
            DbErrorKind::StatementTimeout => note(Halt::TooLong),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_dear_read_weighs_more_than_a_missing_place() {
        let halted = async |kinds: &[DbErrorKind]| {
            let work = async {
                for kind in kinds {
                    DbError::of(*kind).note();
                }
            };
            watch(work).await.1
        };
        let (place, dear) = (DbErrorKind::PoolTimeout, DbErrorKind::StatementTimeout);
        assert_eq!(halted(&[DbErrorKind::NotFound]).await, None);
        assert_eq!(halted(&[place]).await, Some(Halt::NoPlace));
        assert_eq!(halted(&[place, dear]).await, Some(Halt::TooLong));
        assert_eq!(halted(&[dear, place]).await, Some(Halt::TooLong));
        DbError::of(place).note();
    }
}
