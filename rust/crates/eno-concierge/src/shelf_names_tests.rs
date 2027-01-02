#![allow(clippy::unwrap_used)]

use std::sync::atomic::{AtomicU32, Ordering};

use eno_base::lang_pinned::VI_PILOT;

use super::*;

fn names(word: &str) -> Names {
    [("Apartment".to_owned(), word.to_owned())]
        .into_iter()
        .collect()
}

struct Reads {
    shelf: ShelfNames,
    begun: Arc<AtomicU32>,
}

impl Reads {
    fn new() -> Self {
        Self {
            shelf: ShelfNames::default(),
            begun: Arc::default(),
        }
    }

    /// Asks as the route does, with its 400 ms.
    async fn ask(&self, takes: u64, says: Result<Names, String>) -> Option<Arc<Names>> {
        let begun = Arc::clone(&self.begun);
        let read = async move {
            begun.fetch_add(1, Ordering::Relaxed);
            tokio::time::sleep(Duration::from_millis(takes)).await;
            says
        };
        let asked = self.shelf.get("ko", read);
        let names = tokio::time::timeout(Duration::from_millis(400), asked).await;
        names.ok().flatten()
    }

    fn begun(&self) -> u32 {
        self.begun.load(Ordering::Relaxed)
    }
}

#[tokio::test(start_paused = true)]
async fn a_late_read_serves_the_next_question() {
    let reads = Reads::new();
    assert!(reads.ask(1_000, Ok(names("one"))).await.is_none());
    // The same read, not another one.
    assert!(reads.ask(1_000, Ok(names("two"))).await.is_none());
    tokio::time::sleep(Duration::from_millis(500)).await;
    let got = reads.ask(1_000, Ok(names("three"))).await.unwrap();
    assert_eq!((*got).clone(), names("one"));
    assert_eq!(reads.begun(), 1);
}

#[tokio::test(start_paused = true)]
async fn old_names_serve_until_the_new_ones_are_there() {
    let reads = Reads::new();
    assert_eq!(*reads.ask(1, Ok(names("one"))).await.unwrap(), names("one"));
    tokio::time::sleep(FRESH - Duration::from_secs(1)).await;
    assert_eq!(*reads.ask(1, Ok(names("two"))).await.unwrap(), names("one"));
    assert_eq!(reads.begun(), 1);
    tokio::time::sleep(Duration::from_secs(2)).await;
    // Read again in the background; one that fails keeps the old names for another quarter of an hour.
    let failed = Err("no database".to_owned());
    assert_eq!(*reads.ask(1, failed).await.unwrap(), names("one"));
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(
        *reads.ask(1, Ok(names("three"))).await.unwrap(),
        names("one")
    );
    assert_eq!(reads.begun(), 2);
    tokio::time::sleep(FRESH).await;
    assert_eq!(
        *reads.ask(1, Ok(names("four"))).await.unwrap(),
        names("one")
    );
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(
        *reads.ask(1, Ok(names("five"))).await.unwrap(),
        names("four")
    );
    assert_eq!(reads.begun(), 3);
}

#[tokio::test(start_paused = true)]
async fn a_first_read_that_fails_or_panics_is_forgotten() {
    let reads = Reads::new();
    assert!(reads.ask(1, Err("no".to_owned())).await.is_none());
    let broken = async { Err(std::env::var("NO_SUCH_SETTING").unwrap()) };
    let broken = reads.shelf.get("ko", broken);
    assert!(broken.await.is_none());
    assert_eq!(*reads.ask(1, Ok(names("one"))).await.unwrap(), names("one"));
}

#[test]
fn half_a_dictionary_is_none() {
    let dict = |n: usize| -> HashMap<String, String> {
        (0..n)
            .map(|i| (format!("text {i}"), "x".to_owned()))
            .chain([("Apartment".to_owned(), "아파트".to_owned())])
            .collect()
    };
    assert!(chosen("ko", dict(48), 100).is_err());
    let got = chosen("ko", dict(49), 100).unwrap();
    // A folder's own file fills in for a missing row, and no row but a shelf's is kept.
    let mut want = names("아파트");
    want.insert("Motorbike".to_owned(), "오토바이".to_owned());
    assert_eq!(got, want);
    let mut with_row = dict(49);
    with_row.insert("Motorbike".to_owned(), "바이크".to_owned());
    assert_eq!(chosen("ko", with_row, 100).unwrap()["Motorbike"], "바이크");
    assert!(UI_STRINGS.len() > 1_000);
    for folder in VI_PILOT.folders.iter() {
        let code = folder.language().as_str();
        assert!(OF_THE_FOLDER.contains_key(code), "{code}");
    }
    assert!(chosen("ko", HashMap::new(), 0).is_err());
}
