//! The addresses of names. Every call has a connection of its own, so each one needs its name's address; an answer of the name server that
//! is lost costs the system's lookup five seconds. So an answer is kept for half a minute, as Bun keeps it, a lookup without one is asked
//! again after a second, and while there is none, or an error, the last known addresses serve for an hour.
//!
//! The system's lookup holds a thread until it gives up, whoever has stopped waiting. So a name is looked up once for all who wait for
//! it, in a task that nobody's leaving ends, and there is a limit to the lookups at a time.

use std::{
    collections::HashMap,
    future::Future,
    io,
    net::SocketAddr,
    sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore, watch},
    task::JoinSet,
    time::{Instant, timeout},
};

const FRESH: Duration = Duration::from_secs(30);
const LAST_KNOWN: Duration = Duration::from_secs(60 * 60);
const ASK_AGAIN: Duration = Duration::from_secs(1);
const QUESTIONS: usize = 3;
/// After this long the last known addresses serve, if there are any. The lookup goes on for the calls after this one.
const PATIENCE: Duration = Duration::from_millis(1500);
/// Names can come from visitors' links, so there is a limit to what is kept and to what is asked at a time (threads of 512).
const NAMES_KEPT: usize = 500;
const OPEN_QUESTIONS: usize = 256;

pub(crate) static NAMES: LazyLock<Arc<Names>> = LazyLock::new(Arc::default);

type Found = Result<Vec<SocketAddr>, String>;

pub(crate) struct Names {
    state: Mutex<State>,
    questions: Arc<Semaphore>,
}

#[derive(Default)]
struct State {
    known: HashMap<String, (Instant, Vec<SocketAddr>)>,
    open: HashMap<String, watch::Receiver<Option<Found>>>,
}

impl Default for Names {
    fn default() -> Self {
        Self {
            state: Mutex::default(),
            questions: Arc::new(Semaphore::new(OPEN_QUESTIONS)),
        }
    }
}

impl Names {
    pub(crate) async fn find<F, R>(
        self: &Arc<Self>,
        name: &str,
        look_up: F,
    ) -> io::Result<Vec<SocketAddr>>
    where
        F: Fn(String) -> R + Send + Sync + 'static,
        R: Future<Output = io::Result<Vec<SocketAddr>>> + Send + 'static,
    {
        let (known, open, start) = {
            let mut state = self.state();
            let known = state.known.get(name).cloned();
            if let Some((at, addresses)) = &known
                && at.elapsed() < FRESH
            {
                return Ok(addresses.clone());
            }
            match state.open.get(name) {
                Some(open) => (known, open.clone(), None),
                None => {
                    let (tell, open) = watch::channel(None);
                    state.open.insert(name.to_owned(), open.clone());
                    (known, open, Some(tell))
                }
            }
        };
        // Not under the lock: a runtime that is closing drops the task here and now, and with it the `Lookup`, which takes the lock.
        if let Some(tell) = start {
            let lookup = Lookup {
                names: Arc::clone(self),
                name: name.to_owned(),
            };
            tokio::spawn(async move {
                let found = ask(&lookup.names.questions, &lookup.name, look_up).await;
                lookup.end(&found);
                tell.send_replace(Some(found));
            });
        }
        let old = known.filter(|(at, _)| at.elapsed() < LAST_KNOWN);
        match old {
            None => wait(open).await,
            Some((_, old)) => Ok(timeout(PATIENCE, wait(open))
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or(old)),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl State {
    fn keep(&mut self, name: &str, addresses: &[SocketAddr]) {
        if self.known.len() >= NAMES_KEPT && !self.known.contains_key(name) {
            // A name in use is asked for again and again, so it is never the oldest for long.
            let oldest = self.known.iter().min_by_key(|(_, (at, _))| *at);
            if let Some(oldest) = oldest.map(|(name, _)| name.clone()) {
                self.known.remove(&oldest);
            }
        }
        self.known
            .insert(name.to_owned(), (Instant::now(), addresses.to_vec()));
    }
}

/// A lookup that runs. However it ends, the next call may start another one.
struct Lookup {
    names: Arc<Names>,
    name: String,
}

impl Lookup {
    fn end(&self, found: &Found) {
        // An error keeps the last known addresses, and their time.
        if let Ok(addresses) = found {
            self.names.state().keep(&self.name, addresses);
        }
    }
}

impl Drop for Lookup {
    fn drop(&mut self) {
        self.names.state().open.remove(&self.name);
    }
}

async fn wait(mut answer: watch::Receiver<Option<Found>>) -> io::Result<Vec<SocketAddr>> {
    match answer.wait_for(Option::is_some).await.as_deref() {
        Ok(Some(found)) => found.clone().map_err(io::Error::other),
        _ => Err(io::Error::other("the lookup ended without an answer")),
    }
}

/// The first answer wins. A question that is still open after a second is asked once more beside it; an error is an answer, too.
async fn ask<F, R>(questions: &Arc<Semaphore>, name: &str, look_up: F) -> Found
where
    F: Fn(String) -> R,
    R: Future<Output = io::Result<Vec<SocketAddr>>> + Send + 'static,
{
    let mut open = JoinSet::new();
    let put = |open: &mut JoinSet<_>, place: OwnedSemaphorePermit| {
        let question = look_up(name.to_owned());
        // In a task of its own: a winner beside it ends this one's waiting, not the system's lookup. The place belongs to that lookup: it
        // is free when the lookup's thread is.
        let run = tokio::spawn(async move {
            let answer = question.await;
            drop(place);
            answer
        });
        open.spawn(run);
    };
    match Arc::clone(questions).acquire_owned().await {
        Ok(place) => put(&mut open, place),
        Err(error) => return Err(error.to_string()),
    }
    let answer = loop {
        if let Ok(answer) = timeout(ASK_AGAIN, open.join_next()).await {
            break answer;
        }
        // Only when there is plenty of room: names nobody answers for must not keep the others out by being asked again, and an answer
        // that has come never waits for a place.
        if open.len() < QUESTIONS
            && questions.available_permits() > OPEN_QUESTIONS / 2
            && let Ok(place) = Arc::clone(questions).try_acquire_owned()
        {
            put(&mut open, place);
        }
    };
    match answer {
        Some(Ok(Ok(Ok(addresses)))) => Ok(addresses),
        Some(Ok(Ok(Err(error)))) => Err(error.to_string()),
        _ => Err("the lookup ended without an answer".to_owned()),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use tokio::time::{advance, sleep};

    use super::*;

    fn at(last: u8) -> Vec<SocketAddr> {
        vec![SocketAddr::from(([203, 0, 113, last], 0))]
    }

    const LATE: Duration = Duration::from_secs(5);

    /// What question n is answered (the last one from then on), and after how long.
    type Answers = &'static [(Duration, Result<u8, ()>)];
    const NOW: Duration = Duration::ZERO;

    async fn find(
        names: &Arc<Names>,
        asked: &Arc<AtomicUsize>,
        answers: Answers,
    ) -> Result<Vec<SocketAddr>, String> {
        let asked = Arc::clone(asked);
        let look_up = move |_| {
            let n = asked.fetch_add(1, Ordering::SeqCst).min(answers.len() - 1);
            async move {
                sleep(answers[n].0).await;
                answers[n]
                    .1
                    .map(at)
                    .map_err(|()| io::Error::other("no such name"))
            }
        };
        let found = names.find("a.example", look_up).await;
        found.map_err(|error| error.to_string())
    }

    fn fresh() -> (Arc<Names>, Arc<AtomicUsize>, Instant) {
        (Arc::default(), Arc::default(), Instant::now())
    }

    #[tokio::test(start_paused = true)]
    async fn an_answer_serves_for_a_while() {
        let (names, asked, _) = fresh();
        assert_eq!(find(&names, &asked, &[(NOW, Ok(1))]).await, Ok(at(1)));
        advance(FRESH - Duration::from_secs(1)).await;
        assert_eq!(find(&names, &asked, &[(NOW, Ok(2))]).await, Ok(at(1)));
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        advance(Duration::from_secs(2)).await;
        assert_eq!(find(&names, &asked, &[(NOW, Ok(2))]).await, Ok(at(2)));
    }

    #[tokio::test(start_paused = true)]
    async fn a_lost_answer_costs_a_second() {
        let (names, asked, start) = fresh();
        let answers: Answers = &[(LATE, Err(())), (NOW, Ok(1))];
        assert_eq!(find(&names, &asked, answers).await, Ok(at(1)));
        assert!(start.elapsed() < ASK_AGAIN + Duration::from_millis(10));
        assert_eq!(asked.load(Ordering::SeqCst), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn an_error_is_told_at_once_and_not_kept() {
        let (names, asked, start) = fresh();
        assert!(find(&names, &asked, &[(NOW, Err(()))]).await.is_err());
        assert!(start.elapsed() < Duration::from_millis(10));
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        assert_eq!(find(&names, &asked, &[(NOW, Ok(1))]).await, Ok(at(1)));
    }

    #[tokio::test(start_paused = true)]
    async fn many_who_wait_are_one_lookup() {
        let (names, asked, _) = fresh();
        let mut all = JoinSet::new();
        for _ in 0..200 {
            let (names, asked) = (Arc::clone(&names), Arc::clone(&asked));
            all.spawn(async move { find(&names, &asked, &[(LATE, Ok(1))]).await });
        }
        while let Some(found) = all.join_next().await {
            assert_eq!(found.unwrap(), Ok(at(1)));
        }
        assert_eq!(asked.load(Ordering::SeqCst), QUESTIONS);
    }

    #[tokio::test(start_paused = true)]
    async fn without_an_answer_the_last_known_serve_for_an_hour() {
        const SILENT: Answers = &[(LATE, Err(()))];
        const ERROR: Answers = &[(NOW, Err(()))];
        for no_answer in [SILENT, ERROR] {
            let (names, asked, _) = fresh();
            find(&names, &asked, &[(NOW, Ok(1))]).await.unwrap();
            advance(FRESH * 60).await;
            let start = Instant::now();
            assert_eq!(find(&names, &asked, no_answer).await, Ok(at(1)));
            assert!(start.elapsed() <= PATIENCE + Duration::from_millis(10));
            // It was not taken for an answer: after the hour nothing is left.
            advance(FRESH * 60).await;
            assert!(find(&names, &asked, no_answer).await.is_err());
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_answer_that_comes_late_serves_the_next_call() {
        let (names, asked, _) = fresh();
        find(&names, &asked, &[(NOW, Ok(1))]).await.unwrap();
        advance(FRESH).await;
        assert_eq!(find(&names, &asked, &[(LATE, Ok(2))]).await, Ok(at(1)));
        sleep(LATE).await;
        assert_eq!(find(&names, &asked, &[(NOW, Err(()))]).await, Ok(at(2)));
    }

    #[tokio::test(start_paused = true)]
    async fn a_lookup_keeps_its_place_until_it_ends() {
        let (names, asked, _) = fresh();
        const ANSWERS: Answers = &[(Duration::from_secs(50), Err(())), (NOW, Ok(1))];
        find(&names, &asked, ANSWERS).await.unwrap();
        assert_eq!(names.questions.available_permits(), OPEN_QUESTIONS - 1);
        sleep(LATE * 11).await;
        assert_eq!(names.questions.available_permits(), OPEN_QUESTIONS);
        assert!(names.state().open.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn an_answer_is_taken_when_there_is_no_room_to_ask_again() {
        let (names, asked, start) = fresh();
        let all = u32::try_from(OPEN_QUESTIONS).unwrap() - 1;
        let _taken = names.questions.acquire_many(all).await.unwrap();
        assert_eq!(find(&names, &asked, &[(LATE, Ok(1))]).await, Ok(at(1)));
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        assert!(start.elapsed() < LATE + Duration::from_millis(10));
    }

    #[test]
    fn a_runtime_that_closes_is_not_held_up() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let (names, asked, _) = fresh();
        runtime.block_on(async {
            let waits = find(&names, &asked, &[(LATE, Ok(1))]);
            assert!(timeout(Duration::from_millis(20), waits).await.is_err());
        });
        drop(runtime);
        assert!(names.state().open.is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn the_oldest_name_makes_room() {
        let (names, _, _) = fresh();
        for n in 0..=NAMES_KEPT {
            advance(Duration::from_millis(1)).await;
            names.state().keep(&n.to_string(), &at(1));
        }
        let state = names.state();
        assert_eq!(state.known.len(), NAMES_KEPT);
        assert!(!state.known.contains_key("0") && state.known.contains_key("1"));
    }
}
