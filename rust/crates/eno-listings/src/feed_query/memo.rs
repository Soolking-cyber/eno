//! `countCache`, `existsCache` and `subCountCache` of `feed-query.ts`: an answer over a filter, used for a minute, and one query for all who
//! ask the same at the same time.

use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use eno_base::listing_where::ListingWhere;
use eno_db::BoxFuture;
use futures_util::future::{FutureExt, Shared};
use indexmap::IndexMap;
use tokio::time::Instant;

use super::FeedError;
use crate::question::Mark;

const TTL: Duration = Duration::from_secs(60);
const MOST: usize = 500;

type Answer<T> = Shared<BoxFuture<'static, Result<T, FeedError>>>;

struct Shelf<T> {
    /// The first is the next to go.
    kept: IndexMap<Mark, (Instant, T)>,
    running: HashMap<Mark, Answer<T>>,
}

pub(crate) struct Memo<T>(Arc<Mutex<Shelf<T>>>);

impl<T> std::fmt::Debug for Memo<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Memo")
    }
}

impl<T> Default for Memo<T> {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(Shelf {
            kept: IndexMap::new(),
            running: HashMap::new(),
        })))
    }
}

fn lock<T>(shelf: &Mutex<Shelf<T>>) -> MutexGuard<'_, Shelf<T>> {
    shelf.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Takes the question out of the running ones, also when its task panics.
struct Running<T> {
    shelf: Arc<Mutex<Shelf<T>>>,
    key: Mark,
}

impl<T> Drop for Running<T> {
    fn drop(&mut self) {
        // The answer is dropped after the lock is free.
        let _done = lock(&self.shelf).running.remove(&self.key);
    }
}

impl<T: Clone + Send + Sync + 'static> Memo<T> {
    /// The answer for `key`; `read` only when there is none. `renew`: being asked for keeps it on the shelf.
    pub(crate) async fn get(
        &self,
        key: &ListingWhere,
        renew: bool,
        read: impl Future<Output = Result<T, FeedError>> + Send + 'static,
    ) -> Result<T, FeedError> {
        let answer = self.ask(key, renew, read);
        answer.await
    }

    fn ask(
        &self,
        key: &ListingWhere,
        renew: bool,
        read: impl Future<Output = Result<T, FeedError>> + Send + 'static,
    ) -> Answer<T> {
        let key = Mark::of(key);
        let mut shelf = lock(&self.0);
        if let Some((at, value)) = shelf.kept.get(&key)
            && at.elapsed() < TTL
        {
            let (at, value) = (*at, value.clone());
            if renew {
                shelf.kept.shift_remove(&key);
                shelf.kept.insert(key, (at, value.clone()));
            }
            return async move { Ok(value) }.boxed().shared();
        }
        if let Some(running) = shelf.running.get(&key) {
            return running.clone();
        }
        let mine = Arc::clone(&self.0);
        // A task of its own: a visitor who goes away does not stop it for the others.
        let task = tokio::spawn(async move {
            let running = Running { shelf: mine, key };
            let value = read.await?;
            let mut shelf = lock(&running.shelf);
            shelf.kept.shift_remove(&running.key);
            shelf.kept.retain(|_, (at, _)| at.elapsed() < TTL);
            if shelf.kept.len() >= MOST {
                shelf.kept.shift_remove_index(0);
            }
            let new = (Instant::now(), value.clone());
            shelf.kept.insert(running.key, new);
            drop(shelf);
            Ok(value)
        });
        let answer = async move { task.await.unwrap_or(Err(FeedError::Stopped)) };
        let answer = answer.boxed().shared();
        shelf.running.insert(key, answer.clone());
        answer
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    fn key(n: usize) -> ListingWhere {
        ListingWhere::CategorySlug(vec![n.to_string()])
    }

    struct Asked(Memo<usize>, Arc<AtomicUsize>);

    impl Asked {
        async fn ask(&self, n: usize, fails: bool) -> Result<usize, FeedError> {
            let queries = Arc::clone(&self.1);
            let read = async move {
                tokio::task::yield_now().await;
                queries.fetch_add(1, Ordering::Relaxed);
                if fails {
                    Err(FeedError::Stopped)
                } else {
                    Ok(n)
                }
            };
            self.0.get(&key(n), true, read).await
        }

        fn queries(&self) -> usize {
            self.1.swap(0, Ordering::Relaxed)
        }
    }

    /// `feed-query.count.test.ts`, case by case.
    #[tokio::test(start_paused = true)]
    async fn a_count_is_asked_once_a_minute() {
        let me = Asked(Memo::default(), Arc::default());
        let (a, b) = tokio::join!(me.ask(1, false), me.ask(1, false));
        assert_eq!((a.unwrap(), b.unwrap(), me.queries()), (1, 1, 1));
        tokio::time::advance(Duration::from_secs(59)).await;
        me.ask(1, false).await.unwrap();
        assert_eq!(me.queries(), 0);
        tokio::time::advance(Duration::from_secs(1)).await;
        me.ask(1, false).await.unwrap();
        assert_eq!(me.queries(), 1);
        // A failure is nobody's answer but theirs who waited for it.
        assert!(me.ask(2, true).await.is_err());
        assert_eq!(me.ask(2, false).await.unwrap(), 2);
        assert_eq!(me.queries(), 2);
        // What is asked for again stays, the oldest goes.
        for n in 3..501 {
            me.ask(n, false).await.unwrap();
        }
        assert_eq!(me.queries(), 498);
        me.ask(1, false).await.unwrap();
        me.ask(501, false).await.unwrap();
        assert_eq!(me.queries(), 1);
        me.ask(1, false).await.unwrap();
        assert_eq!(me.queries(), 0);
        me.ask(2, false).await.unwrap();
        assert_eq!(me.queries(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn an_old_answer_goes_with_the_next_new_one() {
        let me = Asked(Memo::default(), Arc::default());
        for n in 0..5 {
            me.ask(n, false).await.unwrap();
        }
        tokio::time::advance(TTL).await;
        me.ask(5, false).await.unwrap();
        assert_eq!(lock(&me.0.0).kept.len(), 1);
    }
}
