//! `viewCounts` of `src/lib/concierge/page-state.ts`: what an explorer view holds, for the mascot's questions.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::{Arc, PoisonError};
use std::time::Duration;

use eno_base::lang_pinned::{VI_PILOT, strip_vi_prefix};
use indexmap::IndexMap;
use js_compat::url::stringify_query;
use tokio::sync::watch;
use tokio::time::Instant;

use super::{CACHE_MAX, CACHE_TIME, Lang, PageReader, feed_params, page_url, settle};
use crate::converse::Counts;

/// How long a question waits for its quick answers: past it the results stand without a question.
const COUNTS_BUDGET: Duration = Duration::from_millis(1_500);

/// None until the read has ended; then what it found.
type Landed = Option<Option<Arc<Counts>>>;
pub(super) type Cache = IndexMap<String, (Instant, watch::Receiver<Landed>)>;

impl PageReader {
    /// `None`: no such view, or not in time. The read goes on into the cache.
    pub async fn view_counts(&self, href: &str, lang: &str, prices: bool) -> Option<Counts> {
        let url = page_url(href)?;
        if strip_vi_prefix(url.path(), &VI_PILOT) != "/" {
            return None;
        }
        let search = url.query().filter(|q| !q.is_empty());
        let e = settle(&search.map_or_else(String::new, |q| format!("?{q}")));
        let lang = if lang == "vi" { Lang::Vi } else { Lang::En };
        let params = feed_params(&e, lang, 1);
        let pairs: Vec<(&str, &str)> = params.iter().collect();
        let key = format!("{} {prices}", stringify_query(&pairs));
        let now = Instant::now();
        let hit = {
            let cache = self.0.counts.lock().unwrap_or_else(PoisonError::into_inner);
            cache
                .get(&key)
                .filter(|(at, _)| now.duration_since(*at) < CACHE_TIME)
                .map(|(_, pending)| pending.clone())
        };
        let mut pending = match hit {
            Some(pending) => pending,
            None => {
                let (tx, rx) = watch::channel(None);
                {
                    let mut cache = self.0.counts.lock().unwrap_or_else(PoisonError::into_inner);
                    cache.shift_remove(&key);
                    cache.insert(key.clone(), (now, rx.clone()));
                    while cache.len() > CACHE_MAX {
                        cache.shift_remove_index(0);
                    }
                }
                let inner = Arc::clone(&self.0);
                tokio::spawn(async move {
                    // A task of its own: a read that panics is one that failed.
                    let source = Arc::clone(&inner);
                    let read =
                        tokio::spawn(async move { source.source.counts(params, prices).await });
                    let counts = match read.await.unwrap_or_else(|e| Err(e.to_string())) {
                        Ok(counts) => Some(Arc::new(counts)),
                        Err(error) => {
                            tracing::error!(%error, op = "concierge.view-counts");
                            None
                        }
                    };
                    // A read that failed is forgotten at once, so the next question asks again.
                    if counts.is_none() {
                        let mut cache = inner.counts.lock().unwrap_or_else(PoisonError::into_inner);
                        if cache.get(&key).is_some_and(|(at, _)| *at == now) {
                            cache.shift_remove(&key);
                        }
                    }
                    tx.send_replace(Some(counts));
                });
                rx
            }
        };
        let landed = tokio::time::timeout(COUNTS_BUDGET, pending.wait_for(Option::is_some)).await;
        let counts = landed.ok()?.ok()?.clone().flatten()?;
        Some((*counts).clone())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::{
        collections::HashMap,
        sync::atomic::{AtomicU32, Ordering},
    };

    use eno_db::BoxFuture;

    use super::super::{FeedView, PageSource, Query, RowExtra, SerializedListingCard};
    use super::*;

    /// The first read panics, the others count nothing in no time.
    #[derive(Default)]
    struct Broken(AtomicU32);

    impl PageSource for Broken {
        fn feed(&self, _: Query) -> BoxFuture<'_, Result<FeedView, String>> {
            Box::pin(async { Err(String::new()) })
        }

        fn correct(&self, _: String) -> BoxFuture<'_, Option<String>> {
            Box::pin(async { None })
        }

        fn listing(
            &self,
            _: String,
        ) -> BoxFuture<'_, Result<Option<(SerializedListingCard, RowExtra)>, String>> {
            Box::pin(async { Err(String::new()) })
        }

        fn rows(&self, _: Vec<String>) -> BoxFuture<'_, Result<HashMap<String, RowExtra>, String>> {
            Box::pin(async { Err(String::new()) })
        }

        fn counts(&self, _: Query, _: bool) -> BoxFuture<'_, Result<Counts, String>> {
            Box::pin(async {
                let first = self.0.fetch_add(1, Ordering::Relaxed) == 0;
                Ok((!first).then(Counts::default).unwrap())
            })
        }
    }

    #[tokio::test]
    async fn a_read_that_panics_is_forgotten_at_once() {
        let pages = PageReader::with_source(Arc::new(Broken::default()));
        let href = "/?category=rentals";
        assert!(pages.view_counts(href, "en", false).await.is_none());
        assert!(pages.view_counts(href, "en", false).await.is_some());
    }
}
