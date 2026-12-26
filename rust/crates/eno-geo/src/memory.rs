use std::{
    hash::Hash,
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

use indexmap::IndexMap;

/// Answers this process has given, as the TypeScript routes keep them in a `Map`: at most `most`, the one stored first goes first,
/// each for `life`. The two servers do not share it, and need not: it only saves a call.
pub(crate) struct Memory<K, V> {
    kept: Mutex<IndexMap<K, (Instant, V)>>,
    most: usize,
    life: Option<Duration>,
}

impl<K: Hash + Eq, V: Clone> Memory<K, V> {
    pub(crate) fn new(most: usize, life: Option<Duration>) -> Self {
        Self {
            kept: Mutex::default(),
            most,
            life,
        }
    }

    pub(crate) fn get<Q: Hash + indexmap::Equivalent<K> + ?Sized>(&self, key: &Q) -> Option<V> {
        let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        let (since, value) = kept.get(key)?;
        self.life
            .is_none_or(|life| since.elapsed() < life)
            .then(|| value.clone())
    }

    pub(crate) fn put(&self, key: K, value: V) {
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        if kept.len() >= self.most {
            kept.shift_remove_index(0);
        }
        kept.insert(key, (Instant::now(), value));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_one_stored_goes_first_and_an_old_one_is_not_given() {
        let memory = Memory::new(2, None);
        for n in 1..=3 {
            memory.put(n, n * 10);
        }
        assert_eq!(
            (memory.get(&1), memory.get(&2), memory.get(&3)),
            (None, Some(20), Some(30))
        );
        let short = Memory::new(2, Some(Duration::ZERO));
        short.put(1, 10);
        assert_eq!(short.get(&1), None);
    }
}
