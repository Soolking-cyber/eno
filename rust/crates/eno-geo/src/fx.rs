//! `GET /api/fx`: what one dong is worth in other currencies.

use std::{
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use axum::{body::Bytes, extract::State, http::StatusCode, response::Response};
use eno_fetch::Bounds;
use js_compat::value::truthy;
use serde::Serialize;
use serde_json::{Value, json};
use tokio::{task::JoinHandle, time::Instant};

use crate::{
    Geo,
    outline::{field, given},
    reply::{NO_STORE, cached, text},
};

/// How long Next's data cache keeps the service's answer.
const FRESH: Duration = Duration::from_secs(21_600);
/// TypeScript sets no limit and waits as long as the service does.
const BOUNDS: Bounds = Bounds {
    time: Duration::from_secs(10),
    bytes: 1 << 20,
};

/// How long the service is left alone after one failure, after the second in a row, and after every further one.
const PAUSES: [Duration; 3] = [
    Duration::from_secs(3),
    Duration::from_secs(30),
    Duration::from_secs(300),
];

/// The body of a good answer; none when the service gave no rates.
type Rates = Option<Bytes>;

/// Good rates, and when to ask for new ones.
#[derive(Clone)]
struct Kept {
    due: Instant,
    rates: Bytes,
}

/// Set by every question that brought nothing to keep; empty again after one that did.
#[derive(Default)]
struct Rest {
    failures: usize,
    until: Option<Instant>,
    /// Rates that came with another status than 200: for the visitors of this pause only.
    rates: Rates,
}

pub(crate) struct Fx {
    geo: Arc<Geo>,
    kept: Mutex<Option<Kept>>,
    rest: Mutex<Rest>,
    renewing: AtomicBool,
    /// While nothing is kept only one question is out, as with Next.
    first: tokio::sync::Mutex<()>,
}

/// Lets the next visitor renew again however the renewal ends, by a panic too.
struct Renewal(Arc<Fx>);

impl Drop for Renewal {
    fn drop(&mut self) {
        self.0.renewing.store(false, Ordering::Release);
    }
}

impl Fx {
    pub(crate) fn new(geo: &Arc<Geo>) -> Arc<Self> {
        Arc::new(Self {
            geo: geo.clone(),
            kept: Mutex::default(),
            rest: Mutex::default(),
            renewing: AtomicBool::new(false),
            first: tokio::sync::Mutex::default(),
        })
    }

    fn kept(&self) -> Option<Kept> {
        let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.clone()
    }

    /// Asks the service. Rates are kept if they came with a 200. Next keeps any 200, so an answer without rates would take the place of
    /// good ones for six hours there.
    async fn ask(&self) -> (Rates, bool) {
        let url = format!("{}/v6/latest/VND", self.geo.services.fx);
        let failed = |error| tracing::warn!(%error, "exchange rates");
        let Ok(reply) = self.geo.out.get(&url, None, BOUNDS).await.map_err(failed) else {
            return (None, false);
        };
        let status = reply.status();
        let Ok(body) = reply.text().await.map_err(failed) else {
            return (None, false);
        };
        let Some(rates) = read(&body) else {
            tracing::warn!(status, "exchange rates: an answer without rates");
            return (None, false);
        };
        if status == 200 {
            let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
            *kept = Some(Kept {
                due: Instant::now() + FRESH,
                rates: rates.clone(),
            });
        }
        (Some(rates), status == 200)
    }

    fn rest(&self) -> MutexGuard<'_, Rest> {
        self.rest.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// During a pause: what it has for visitors.
    fn resting(&self) -> Option<Rates> {
        let rest = self.rest();
        let on = rest.until.is_some_and(|until| Instant::now() < until);
        on.then(|| rest.rates.clone())
    }

    /// Asks, and pauses if that brings nothing to keep.
    async fn question(&self) -> Rates {
        let pause = {
            let mut rest = self.rest();
            let pause = PAUSES[rest.failures.min(PAUSES.len() - 1)];
            // Written down before the question, so that the pause also follows one that never ends well.
            *rest = Rest {
                failures: rest.failures + 1,
                until: Some(Instant::now() + pause),
                rates: None,
            };
            pause
        };
        let (rates, kept) = self.ask().await;
        let mut rest = self.rest();
        if kept {
            *rest = Rest::default();
        } else {
            rest.until = Some(Instant::now() + pause);
            rest.rates.clone_from(&rates);
        }
        rates
    }

    /// Visitors who come while the first question is out wait for its answer.
    async fn first(&self) -> Rates {
        let _one = self.first.lock().await;
        if let Some(kept) = self.kept() {
            return Some(kept.rates);
        }
        match self.resting() {
            Some(rates) => rates,
            None => self.question().await,
        }
    }

    async fn visit(self: &Arc<Self>) -> Rates {
        // An old answer is given at once and renewed for the next visitor.
        if let Some(Kept { due, rates }) = self.kept() {
            if Instant::now() >= due {
                drop(self.renew());
            }
            return Some(rates);
        }
        // In a task of its own: what a visitor who leaves has asked for is kept for the next one.
        let fx = self.clone();
        let asked = tokio::spawn(async move { fx.first().await });
        asked.await.unwrap_or_default()
    }

    /// The old answer stays if this fails, and the next visitor after the pause tries again.
    fn renew(self: &Arc<Self>) -> Option<JoinHandle<()>> {
        if self.renewing.swap(true, Ordering::AcqRel) {
            return None;
        }
        let renewal = Renewal(self.clone());
        // Only now: a renewal that ended a moment ago has left a pause or new rates.
        let fresh = self.kept().is_some_and(|kept| Instant::now() < kept.due);
        if fresh || self.resting().is_some() {
            return None;
        }
        Some(tokio::spawn(async move {
            renewal.0.question().await;
        }))
    }
}

fn read(body: &str) -> Rates {
    #[derive(Serialize)]
    struct Body<'a> {
        base: &'a str,
        rates: &'a Value,
        updated: &'a Value,
    }
    let answer = js_compat::json::parse(body).ok()?;
    let rates = field(&answer, "rates").filter(|rates| truthy(Some(rates)))?;
    if field(&answer, "result")?.as_str() != Some("success") {
        return None;
    }
    let never = json!(0);
    let body = Body {
        base: "VND",
        rates,
        updated: given(field(&answer, "time_last_update_unix")).unwrap_or(&never),
    };
    js_compat::json::stringify(&body).ok().map(Bytes::from)
}

pub(crate) async fn get(State(fx): State<Arc<Fx>>) -> Response {
    let rates = fx.visit().await;
    match rates {
        Some(body) => text(
            StatusCode::OK,
            cached("public, max-age=3600, s-maxage=21600, stale-while-revalidate=86400"),
            body,
        ),
        // The page then shows prices in dong. Never cached.
        None => text(
            StatusCode::OK,
            cached(NO_STORE),
            Bytes::from_static(b"{\"base\":\"VND\",\"rates\":{},\"updated\":0}"),
        ),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::atomic::AtomicUsize;

    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    use super::*;
    use crate::Services;

    /// A service that always says this, or nothing at all, and counts how often it was asked.
    async fn service(says: Option<&'static str>) -> (Arc<Fx>, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(AtomicUsize::new(0));
        let counted = asked.clone();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let _ = stream.read(&mut [0; 2048]).await;
                counted.fetch_add(1, Ordering::SeqCst);
                tokio::spawn(async move {
                    let Some(body) = says else {
                        return std::future::pending::<()>().await;
                    };
                    let length = body.len();
                    let answer =
                        format!("HTTP/1.1 200 OK\r\nContent-Length: {length}\r\n\r\n{body}");
                    let _ = stream.write_all(answer.as_bytes()).await;
                });
            }
        });
        let geo = Geo::new(Services::fake(&base).unwrap()).unwrap();
        (Fx::new(&geo), asked)
    }

    async fn until(asked: &AtomicUsize, times: usize) {
        while asked.load(Ordering::SeqCst) < times {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    const SORRY: &str = r#"{"result":"error"}"#;

    #[tokio::test]
    async fn an_answer_without_rates_is_forgotten_after_the_pause_and_never_replaces_good_ones() {
        let (fx, asked) = service(Some(SORRY)).await;
        assert_eq!(fx.first().await, None);
        assert_eq!(fx.first().await, None);
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        assert!(fx.kept().is_none());

        let good = Kept {
            due: Instant::now(),
            rates: Bytes::from_static(b"good"),
        };
        *fx.kept.lock().unwrap() = Some(good);
        assert_eq!(fx.ask().await, (None, false));
        assert_eq!(fx.kept().unwrap().rates, "good");
    }

    #[tokio::test]
    async fn a_first_question_that_ends_badly_is_followed_by_the_pause() {
        let (fx, asked) = service(None).await;
        let asking = fx.clone();
        let task = tokio::spawn(async move { asking.first().await });
        until(&asked, 1).await;
        // What a panic leaves behind too: the lock is free, and nothing after the question has run.
        task.abort();
        assert!(task.await.is_err());
        let next = tokio::time::timeout(Duration::from_secs(1), fx.first()).await;
        assert_eq!(next, Ok(None));
        assert_eq!(asked.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_renewal_that_ends_badly_does_not_stop_the_next_one() {
        let (fx, asked) = service(None).await;
        let task = fx.renew().unwrap();
        until(&asked, 1).await;
        assert!(fx.renew().is_none());
        task.abort();
        assert!(task.await.is_err());
        assert!(fx.renew().is_none());
        later(PAUSES[0]).await;
        assert!(fx.renew().is_some());
    }

    /// Moves the clock. It runs on while a question is out, or the time limits of that would be over at once.
    async fn later(time: Duration) {
        tokio::time::pause();
        tokio::time::advance(time).await;
        tokio::time::resume();
    }

    /// A visitor every second for an hour.
    #[tokio::test]
    async fn a_service_that_fails_is_asked_14_times_an_hour_at_most() {
        for good in [None, Some(Bytes::from_static(b"good"))] {
            let (fx, asked) = service(Some(SORRY)).await;
            *fx.kept.lock().unwrap() = good.clone().map(|rates| Kept {
                due: Instant::now(),
                rates,
            });
            for _ in 0..3600 {
                let rates = fx.visit().await;
                assert_eq!(rates, good);
                // A renewal goes on beside the visitor's answer.
                while fx.renewing.load(Ordering::SeqCst) {
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
                later(Duration::from_secs(1)).await;
            }
            let asked = asked.load(Ordering::SeqCst);
            assert!((10..=14).contains(&asked), "{asked}");
        }
    }

    #[tokio::test]
    async fn the_pause_is_short_again_after_a_success() {
        let (bad, _) = service(Some(SORRY)).await;
        let (good, _) = service(Some(r#"{"result":"success","rates":{"USD":1}}"#)).await;
        for fx in [&bad, &good] {
            fx.rest().failures = 2;
            fx.question().await;
        }
        assert_eq!(bad.rest().failures, 3);
        later(PAUSES[1]).await;
        assert!(bad.resting().is_some());
        assert_eq!(good.rest().failures, 0);
        assert!(good.resting().is_none());
        // A visitor who saw the old rates a moment ago does not ask again.
        assert!(good.renew().is_none());
        assert!(!good.renewing.load(Ordering::SeqCst));
    }
}
