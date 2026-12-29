//! How many requests are answered at once for one visitor. A limit per minute does not say it: a whole minute's worth may come in one moment,
//! and then the places of the database are all taken.

use std::{
    collections::HashMap,
    fmt,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use axum::{
    Extension,
    body::{Body, Bytes},
    extract::{Request, State},
    http::{Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use futures_util::stream;
use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore},
    time::timeout,
};

use crate::{ClientIp, bare_500, rate_key_for_ip};

type Visitors = Arc<Mutex<HashMap<String, Arc<Semaphore>>>>;

/// Cheap to clone; one for the process.
#[derive(Clone)]
pub struct Turns {
    /// For everybody together, where there is such a limit.
    all: Option<Arc<Semaphore>>,
    each: usize,
    wait: Duration,
    /// Only those who search or wait now.
    visitors: Visitors,
}

impl fmt::Debug for Turns {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Turns")
    }
}

/// A place, free again when it is dropped.
#[derive(Debug)]
pub struct Place {
    _all: Option<OwnedSemaphorePermit>,
    _own: Own,
}

#[derive(Debug)]
struct Own {
    turn: Option<OwnedSemaphorePermit>,
    line: Option<Arc<Semaphore>>,
    visitor: String,
    visitors: Visitors,
}

impl Drop for Own {
    fn drop(&mut self) {
        self.turn = None;
        let mut visitors = self.visitors.lock().unwrap_or_else(PoisonError::into_inner);
        self.line = None;
        // Nobody else can take it out of the map now.
        let last = visitors.get(&self.visitor);
        if last.is_some_and(|line| Arc::strong_count(line) == 1) {
            visitors.remove(&self.visitor);
        }
    }
}

impl Turns {
    /// `each` for one visitor. Whoever comes then waits at most `wait` for a place.
    #[must_use]
    pub fn new(each: usize, wait: Duration) -> Self {
        Self {
            all: None,
            each,
            wait,
            visitors: Visitors::default(),
        }
    }

    /// And no more than `all` for everybody together.
    #[must_use]
    pub fn of_all(self, all: usize) -> Self {
        Self {
            all: Some(Arc::new(Semaphore::new(all))),
            ..self
        }
    }

    /// `None` when there was no place in time. `visitor`: the key of the limits, so of IPv6 the network.
    pub async fn enter(&self, visitor: &str) -> Option<Place> {
        let mut own = self.own(visitor);
        let line = own.line.clone()?;
        // The own turn first: whoever sends many never waits for more than one of the places of all.
        let place = async {
            own.turn = Some(line.acquire_owned().await.ok()?);
            let all = match self.all.clone() {
                Some(all) => Some(all.acquire_owned().await.ok()?),
                None => None,
            };
            Some(Place {
                _all: all,
                _own: own,
            })
        };
        timeout(self.wait, place).await.ok().flatten()
    }

    fn own(&self, visitor: &str) -> Own {
        let mut visitors = self.visitors.lock().unwrap_or_else(PoisonError::into_inner);
        let line = visitors
            .entry(visitor.to_owned())
            .or_insert_with(|| Arc::new(Semaphore::new(self.each)));
        Own {
            turn: None,
            line: Some(line.clone()),
            visitor: visitor.to_owned(),
            visitors: self.visitors.clone(),
        }
    }
}

/// A layer: each GET and HEAD in its visitor's turn.
///
/// The turn lasts until the work is done, also when the visitor has left: their next request would otherwise start beside it. A GET that gets
/// no turn is not answered here at all, and nginx asks Next instead (eno-rs-location.conf). ⛔ So only for addresses whose GET Next has too,
/// and around everything that counts or reads.
pub async fn in_turn(
    State(turns): State<Turns>,
    Extension(ClientIp(ip)): Extension<ClientIp>,
    request: Request,
    next: Next,
) -> Response {
    let method = request.method();
    if method != Method::GET && method != Method::HEAD {
        return next.run(request).await;
    }
    let asks = method == Method::GET;
    let Some(place) = turns.enter(&rate_key_for_ip(&ip)).await else {
        // Of a HEAD the server would send the head alone, so it cannot hang up.
        return if asks {
            hung_up()
        } else {
            StatusCode::TOO_MANY_REQUESTS.into_response()
        };
    };
    let work = tokio::spawn(async move {
        let answer = next.run(request).await;
        drop(place);
        answer
    });
    match work.await {
        Ok(answer) => answer,
        Err(failure) => match failure.try_into_panic() {
            // For the layer that turns a panic into an answer.
            Ok(panic) => std::panic::resume_unwind(panic),
            Err(_) => bare_500(),
        },
    }
}

/// The connection ends without one byte of an answer, and nginx asks Next instead. ⛔ Not for a HEAD, of which the server would send the head: hyper sends the head only together with the start of the body, or after it.
#[must_use]
pub fn hung_up() -> Response {
    let nothing = stream::once(async { Err::<Bytes, _>("no turn: Next answers") });
    Response::new(Body::from_stream(nothing))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn turns() -> Turns {
        Turns::new(1, Duration::from_secs(8)).of_all(2)
    }

    fn known(room: &Turns) -> usize {
        room.visitors.lock().unwrap().len()
    }

    #[tokio::test(start_paused = true)]
    async fn one_for_a_visitor_and_two_for_all() {
        let room = turns();
        let a = room.enter("a").await.unwrap();
        // The second of a visitor waits, and keeps nobody else out meanwhile.
        let second = tokio::spawn({
            let room = room.clone();
            async move { room.enter("a").await }
        });
        tokio::task::yield_now().await;
        let b = room.enter("b").await.unwrap();
        assert!(room.enter("c").await.is_none());
        assert!(second.await.unwrap().is_none());
        assert_eq!(known(&room), 2);
        drop(b);
        assert!(room.enter("c").await.is_some());
        drop(a);
        assert_eq!(known(&room), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn a_batch_gets_its_turns() {
        let room = turns();
        let five = (0..5).map(|_| {
            let room = room.clone();
            tokio::spawn(async move {
                let place = room.enter("a").await;
                tokio::time::sleep(Duration::from_secs(1)).await;
                place.is_some()
            })
        });
        for one in five.collect::<Vec<_>>() {
            assert!(one.await.unwrap());
        }
        assert_eq!(known(&room), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn whoever_leaves_while_waiting_frees_the_line() {
        let room = turns();
        let a = room.enter("a").await.unwrap();
        let left = timeout(Duration::from_secs(1), room.enter("a")).await;
        assert!(left.is_err());
        drop(a);
        assert_eq!(known(&room), 0);
        assert!(room.enter("a").await.is_some());
    }

    async fn asked(address: std::net::SocketAddr, method: &str, ip: &str) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut to = tokio::net::TcpStream::connect(address).await.unwrap();
        let request =
            format!("{method} /x HTTP/1.1\r\nhost: x\r\nip: {ip}\r\nconnection: close\r\n\r\n");
        to.write_all(request.as_bytes()).await.unwrap();
        let mut answer = String::new();
        // A connection that was reset has no answer either.
        let _ = to.read_to_string(&mut answer).await;
        answer
    }

    /// On a real connection: whether hyper sends a head before the body fails is nothing an answer in memory shows.
    #[tokio::test]
    async fn who_gets_no_turn_gets_not_one_byte() {
        let gate = Arc::new(Semaphore::new(0));
        let slow = {
            let gate = gate.clone();
            async move || {
                gate.acquire().await.unwrap().forget();
                "done"
            }
        };
        let visitor = async |mut request: Request, next: Next| {
            let ip = request.headers()["ip"].to_str().unwrap().into();
            request.extensions_mut().insert(ClientIp(ip));
            next.run(request).await
        };
        let turns = Turns::new(1, Duration::from_millis(200));
        let app = axum::Router::new()
            .route("/x", axum::routing::get(slow))
            .layer(axum::middleware::from_fn_with_state(turns, in_turn))
            .layer(axum::middleware::from_fn(visitor));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await });

        // It leaves at once; its work goes on, and so does its turn.
        let left = timeout(Duration::from_millis(50), asked(address, "GET", "a")).await;
        assert!(left.is_err());
        assert_eq!(asked(address, "GET", "a").await, "");
        let head = asked(address, "HEAD", "a").await;
        assert!(head.starts_with("HTTP/1.1 429"), "{head}");
        gate.add_permits(1);
        tokio::time::sleep(Duration::from_millis(50)).await;
        gate.add_permits(2);
        for ip in ["a", "b"] {
            let answer = asked(address, "GET", ip).await;
            assert!(
                answer.starts_with("HTTP/1.1 200") && answer.ends_with("done"),
                "{answer}"
            );
        }
    }
}
