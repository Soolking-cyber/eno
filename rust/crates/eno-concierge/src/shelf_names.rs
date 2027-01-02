//! `primeUiDict` of `src/lib/i18n/ui-dict.server.ts`, as far as the mascot needs it: the site's own names of the shelves in a language
//! that has a folder. Kept per process for 15 minutes; an older one goes on serving while it is read again.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    collections::HashMap,
    future::Future,
    sync::{Arc, LazyLock, Mutex, PoisonError},
    time::Duration,
};

use eno_ai::translate::cached_translations;
use eno_db::Db;
use tokio::{sync::watch, time::Instant};

use crate::understand::{Names, named_strings};

const FRESH: Duration = Duration::from_secs(15 * 60);

/// Every English text of the interface. A language with a row for less than half of them was read wrongly: no names then.
static UI_STRINGS: LazyLock<Vec<String>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contract/ui-strings.json"))
        .inspect_err(|error| tracing::error!(%error, "ui-strings.json"))
        .unwrap_or_default()
});

/// `folderCopy`, of it only the shelves: what a folder's own files say where the table has no row.
static OF_THE_FOLDER: LazyLock<HashMap<String, HashMap<String, String>>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contract/concierge-names.json"))
        .inspect_err(|error| tracing::error!(%error, "concierge-names.json"))
        .unwrap_or_default()
});

/// None while it is read; then the names, or nothing when the read failed.
type Landed = Option<Option<Arc<Names>>>;

struct Slot {
    at: Instant,
    kept: Option<Arc<Names>>,
    first: watch::Receiver<Landed>,
}

/// One for the process.
#[derive(Clone, Default)]
pub struct ShelfNames(Arc<Mutex<HashMap<&'static str, Slot>>>);

impl ShelfNames {
    /// The names in the language of this folder. None: they never came. A caller that stops waiting does not stop the read.
    pub async fn of(&self, db: &Db, folder: &'static str) -> Option<Arc<Names>> {
        let db = db.clone();
        self.get(folder, async move { load(&db, folder).await })
            .await
    }

    async fn get(
        &self,
        folder: &'static str,
        read: impl Future<Output = Result<Names, String>> + Send + 'static,
    ) -> Option<Arc<Names>> {
        let now = Instant::now();
        let mut first = {
            let mut slots = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(slot) = slots.get_mut(folder) {
                if let Some(kept) = slot.kept.clone() {
                    if now.duration_since(slot.at) >= FRESH {
                        slot.at = now;
                        self.start(folder, read, None);
                    }
                    return Some(kept);
                }
                slot.first.clone()
            } else {
                let (landed, first) = watch::channel(None);
                let slot = Slot {
                    at: now,
                    kept: None,
                    first: first.clone(),
                };
                slots.insert(folder, slot);
                self.start(folder, read, Some(landed));
                first
            }
        };
        let names = first.wait_for(Option::is_some).await.ok()?;
        names.clone().flatten()
    }

    /// `first`: nobody has these names yet, and a failure is forgotten at once. Later ones keep what is there.
    fn start(
        &self,
        folder: &'static str,
        read: impl Future<Output = Result<Names, String>> + Send + 'static,
        first: Option<watch::Sender<Landed>>,
    ) {
        let slots = self.clone();
        tokio::spawn(async move {
            // A task of its own: a read that panics is one that failed.
            let names = tokio::spawn(read).await;
            let names = names.unwrap_or_else(|error| Err(error.to_string()));
            let names = names
                .inspect_err(|error| tracing::error!(%error, folder, op = "concierge.names"))
                .ok()
                .map(Arc::new);
            {
                let mut slots = slots.0.lock().unwrap_or_else(PoisonError::into_inner);
                if names.is_some()
                    && let Some(slot) = slots.get_mut(folder)
                {
                    slot.at = Instant::now();
                    slot.kept.clone_from(&names);
                } else if first.is_some() {
                    slots.remove(folder);
                }
            }
            if let Some(first) = first {
                first.send_replace(Some(names));
            }
        });
    }
}

async fn load(db: &Db, folder: &str) -> Result<Names, String> {
    let rows = cached_translations(db, &UI_STRINGS, Some(&[folder]), true, false).await;
    let rows = rows.map_err(|error| error.to_string())?;
    let theirs = rows.into_iter().filter_map(|(en, mut by_lang)| {
        let theirs = by_lang.remove(folder)?;
        (!theirs.is_empty() && theirs != en).then_some((en, theirs))
    });
    chosen(folder, theirs.collect(), UI_STRINGS.len())
}

/// Of the whole dictionary the shelves. `all`: how many texts there are.
fn chosen(folder: &str, mut dict: HashMap<String, String>, all: usize) -> Result<Names, String> {
    if all == 0 || dict.len() * 2 < all {
        return Err(format!("{folder}: {} of {all} texts", dict.len()));
    }
    let own = OF_THE_FOLDER.get(folder);
    let names = named_strings().into_iter().filter_map(|en| {
        let theirs = dict
            .remove(&en)
            .or_else(|| own.and_then(|own| own.get(&en)).cloned())?;
        Some((en, theirs))
    });
    Ok(names.collect())
}

#[cfg(test)]
#[path = "shelf_names_tests.rs"]
mod tests;
