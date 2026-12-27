//! The only way out of the Rust service to another server. A call has a deadline, a largest answer and, unless it goes to a service of
//! our own network, only public addresses to go to, wherever a redirect or a name server points.

mod address;
mod call;
mod names;

use std::{error::Error as _, io, net::SocketAddr, time::Duration};

pub use address::is_public;
pub use call::Call;
use reqwest::{
    Client, Response,
    dns::{Addrs, Name, Resolve, Resolving},
    header::{ACCEPT, HeaderMap, HeaderValue, USER_AGENT},
    redirect::{Attempt, Policy},
};
use tokio::time::{Instant, timeout_at};

/// What Bun's `fetch` calls itself. The TypeScript app sends it wherever its code names no agent, and the services know it.
const DEFAULT_AGENT: &str = "Bun/1.5.0";
/// As `fetch` counts them.
const MAX_REDIRECTS: usize = 20;
const CONNECT_LIMIT: Duration = Duration::from_secs(10);

/// Never names the address asked for: a key can be in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Failure {
    #[error("no answer in time")]
    Timeout,
    /// No connection, a refused redirect, or an address that is not public.
    #[error("not reached")]
    Unreachable,
    #[error("the answer broke off")]
    Cut,
    #[error("the answer is too large")]
    TooLarge,
    #[error("the answer is not JSON")]
    NotJson,
    /// The call itself cannot be written: a header with a line break, for example.
    #[error("not a valid call")]
    BadCall,
}

/// How long the whole call may take, body included, and the most bytes its body may have, unpacked.
#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub time: Duration,
    pub bytes: usize,
}

impl Bounds {
    #[must_use]
    pub const fn new(time: Duration, bytes: usize) -> Self {
        Self { time, bytes }
    }
}

/// What a service that closes the connection without an answer means for the call.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HangUp {
    /// The call has failed. Each call has a connection of its own, so none finds one that the service gave up while it was idle, and one
    /// call is never more than one question: what our limits count is what the service gets.
    #[default]
    Fails,
    /// Connections are kept, and the question is asked once more. Only for a service of our own, where nobody counts questions.
    AsksAgain,
}

#[derive(Clone, Debug)]
pub struct Fetch {
    client: Client,
    hang_up: HangUp,
}

impl Fetch {
    /// For services on the internet. They count our questions, or charge for them: always [`HangUp::Fails`].
    pub fn public() -> Result<Self, String> {
        Self::build(HangUp::Fails, |builder| {
            builder
                .dns_resolver(PublicOnly)
                .redirect(Policy::custom(follow_public))
        })
    }

    /// For a service of our own network, at an address from our own configuration. Follows no redirect.
    pub fn inside(hang_up: HangUp) -> Result<Self, String> {
        Self::build(hang_up, |builder| builder.redirect(Policy::none()))
    }

    fn build(
        hang_up: HangUp,
        rules: impl FnOnce(reqwest::ClientBuilder) -> reqwest::ClientBuilder,
    ) -> Result<Self, String> {
        let mut headers = HeaderMap::new();
        headers.insert(ACCEPT, HeaderValue::from_static("*/*"));
        headers.insert(USER_AGENT, HeaderValue::from_static(DEFAULT_AGENT));
        let builder = Client::builder()
            .default_headers(headers)
            .referer(false)
            .no_proxy()
            .retry(reqwest::retry::never())
            .connect_timeout(CONNECT_LIMIT);
        let builder = match hang_up {
            HangUp::Fails => builder.pool_max_idle_per_host(0),
            HangUp::AsksAgain => builder,
        };
        rules(builder)
            .build()
            .map(|client| Self { client, hang_up })
            .map_err(|error| format!("the client for outgoing calls: {error}"))
    }

    /// Asks once and waits for the head of the answer. Any status is an answer: see [`Reply::ok`].
    pub async fn send(&self, call: Call, bounds: Bounds) -> Result<Reply, Failure> {
        let deadline = Instant::now() + bounds.time;
        let call = call.checked()?;
        let mut request = self
            .client
            .request(call.method, call.url.as_str())
            .headers(call.headers);
        if let Some(body) = call.body {
            request = request.body(body);
        }
        // Never a second time, whatever the client: a question sent with a body can cost money.
        let answer = timeout_at(deadline, request.send()).await;
        let response = answer.map_err(|_| Failure::Timeout)?.map_err(|error| {
            if error.is_builder() {
                Failure::BadCall
            } else {
                Failure::Unreachable
            }
        })?;
        Ok(Reply {
            response,
            deadline,
            most: bounds.bytes,
        })
    }

    /// `agent`: the name the TypeScript code gives itself, if it does.
    pub async fn get(
        &self,
        url: &str,
        agent: Option<&'static str>,
        bounds: Bounds,
    ) -> Result<Reply, Failure> {
        let deadline = Instant::now() + bounds.time;
        let send = async || {
            let mut request = self.client.get(url);
            if let Some(agent) = agent {
                request = request.header(USER_AGENT, HeaderValue::from_static(agent));
            }
            let answer = timeout_at(deadline, request.send()).await;
            answer.map_err(|_| Failure::Timeout)
        };
        let response = match send().await? {
            Err(error) if self.hang_up == HangUp::AsksAgain && hung_up(&error) => send().await?,
            answer => answer,
        };
        let response = response.map_err(|_| Failure::Unreachable)?;
        Ok(Reply {
            response,
            deadline,
            most: bounds.bytes,
        })
    }
}

/// The service closed the connection without a word. That is also what a kept connection looks like that the other side has given up.
fn hung_up(error: &reqwest::Error) -> bool {
    let mut cause = error.source();
    while let Some(error) = cause {
        if let Some(error) = error.downcast_ref::<hyper::Error>()
            && error.is_incomplete_message()
        {
            return true;
        }
        if let Some(error) = error.downcast_ref::<io::Error>() {
            return error.kind() == io::ErrorKind::ConnectionReset;
        }
        cause = error.source();
    }
    false
}

/// The head of an answer has arrived.
#[derive(Debug)]
pub struct Reply {
    response: Response,
    deadline: Instant,
    most: usize,
}

impl Reply {
    #[must_use]
    pub fn status(&self) -> u16 {
        self.response.status().as_u16()
    }

    /// `response.ok`
    #[must_use]
    pub fn ok(&self) -> bool {
        self.response.status().is_success()
    }

    #[must_use]
    pub fn headers(&self) -> &HeaderMap {
        self.response.headers()
    }

    /// `response.headers.get(name)`. None also for a value that is not plain text; of several, the first.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers().get(name)?.to_str().ok()
    }

    /// `response.json()`
    pub async fn json(self) -> Result<serde_json::Value, Failure> {
        let text = self.text().await?;
        js_compat::json::parse(&text).map_err(|_| Failure::NotJson)
    }

    /// The body as `response.text()` reads it: a byte-order mark is dropped, a broken byte becomes U+FFFD.
    pub async fn text(mut self) -> Result<String, Failure> {
        let mut body = Vec::new();
        loop {
            match timeout_at(self.deadline, self.response.chunk()).await {
                Err(_) => return Err(Failure::Timeout),
                Ok(Err(_)) => return Err(Failure::Cut),
                Ok(Ok(None)) => break,
                Ok(Ok(Some(chunk))) => {
                    if body.len() + chunk.len() > self.most {
                        return Err(Failure::TooLarge);
                    }
                    body.extend_from_slice(&chunk);
                }
            }
        }
        let body = body
            .strip_prefix(b"\xef\xbb\xbf".as_slice())
            .unwrap_or(&body);
        Ok(String::from_utf8_lossy(body).into_owned())
    }
}

/// Looks a name up and keeps the public addresses only. The connection is made to exactly these, so a name that changes its
/// address between a check and the call gains nothing.
struct PublicOnly;

impl Resolve for PublicOnly {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let found = names::NAMES
                .find(name.as_str(), |name| async move {
                    Ok(tokio::net::lookup_host((name, 0)).await?.collect())
                })
                .await?;
            let public: Vec<SocketAddr> =
                found.into_iter().filter(|at| is_public(at.ip())).collect();
            if public.is_empty() {
                return Err(io::Error::other("no public address").into());
            }
            Ok(Box::new(public.into_iter()) as Addrs)
        })
    }
}

/// An address written as numbers never reaches the resolver, so it is refused here.
fn follow_public(attempt: Attempt<'_>) -> reqwest::redirect::Action {
    if attempt.previous().len() > MAX_REDIRECTS {
        return attempt.error("too many redirects");
    }
    let to = attempt.url();
    if to.scheme() == "https" && to.domain().is_some() {
        attempt.follow()
    } else {
        attempt.error("a redirect to an address that is not allowed")
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    use super::*;

    const BOUNDS: Bounds = Bounds {
        time: Duration::from_millis(400),
        bytes: 1000,
    };

    /// Answers every connection with these bytes, waits, and closes.
    async fn server(answer: String, open: Duration) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let answer = answer.clone();
                tokio::spawn(async move {
                    let mut asked = [0; 2048];
                    let _ = stream.read(&mut asked).await;
                    let _ = stream.write_all(answer.as_bytes()).await;
                    tokio::time::sleep(open).await;
                });
            }
        });
        port
    }

    async fn text(answer: &str, open: Duration) -> Result<String, Failure> {
        let url = format!(
            "http://127.0.0.1:{}/",
            server(answer.to_owned(), open).await
        );
        let reply = Fetch::inside(HangUp::Fails)
            .unwrap()
            .get(&url, None, BOUNDS)
            .await?;
        reply.text().await
    }

    #[tokio::test]
    async fn an_answer_is_bounded_in_time_and_size() {
        let hold = Duration::from_secs(5);
        let now = Duration::ZERO;
        let ok = "HTTP/1.1 200 OK\r\n";
        assert_eq!(
            text(&format!("{ok}Content-Length: 2\r\n\r\nhi"), now).await,
            Ok("hi".to_owned())
        );
        assert_eq!(text("", hold).await, Err(Failure::Timeout));
        assert_eq!(
            text(&format!("{ok}Content-Length: 9\r\n\r\nhi"), hold).await,
            Err(Failure::Timeout)
        );
        assert_eq!(
            text(&format!("{ok}Content-Length: 9\r\n\r\nhi"), now).await,
            Err(Failure::Cut)
        );
        assert_eq!(
            text("nonsense\r\n\r\n", now).await,
            Err(Failure::Unreachable)
        );
        let long = "x".repeat(1001);
        assert_eq!(
            text(&format!("{ok}Connection: close\r\n\r\n{long}"), now).await,
            Err(Failure::TooLarge)
        );
    }

    /// Answers one question on each connection, promising nothing about the next, and hangs up on a second one. Counts the questions.
    async fn counting(answer: &'static str) -> (String, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let count = Arc::new(AtomicUsize::new(0));
        let counted = count.clone();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let counted = counted.clone();
                tokio::spawn(async move {
                    for reply in [answer, ""] {
                        if !matches!(stream.read(&mut [0; 2048]).await, Ok(1..)) {
                            return;
                        }
                        counted.fetch_add(1, Ordering::SeqCst);
                        if reply.is_empty() {
                            return;
                        }
                        let _ = stream.write_all(reply.as_bytes()).await;
                    }
                });
            }
        });
        (url, count)
    }

    #[tokio::test]
    async fn one_call_is_one_question_unless_the_service_is_our_own() {
        for (answer, ours) in [("", 2), ("nonsense\r\n\r\n", 1)] {
            for (fetch, asked) in [
                (Fetch::public(), 1),
                (Fetch::inside(HangUp::default()), 1),
                (Fetch::inside(HangUp::AsksAgain), ours),
            ] {
                let (url, count) = counting(answer).await;
                let got = fetch.unwrap().get(&url, None, BOUNDS).await;
                assert_eq!(got.unwrap_err(), Failure::Unreachable, "{answer}");
                tokio::time::sleep(Duration::from_millis(50)).await;
                assert_eq!(count.load(Ordering::SeqCst), asked, "{answer}");
            }
        }
    }

    /// A question with a body can cost money: no kind of client sends it a second time.
    #[tokio::test]
    async fn a_call_with_a_body_is_sent_once() {
        for fetch in [
            Fetch::public(),
            Fetch::inside(HangUp::Fails),
            Fetch::inside(HangUp::AsksAgain),
        ] {
            let (url, count) = counting("").await;
            let call = Call::post(url).json("text");
            let got = fetch.unwrap().send(call, BOUNDS).await;
            assert_eq!(got.unwrap_err(), Failure::Unreachable);
            tokio::time::sleep(Duration::from_millis(50)).await;
            assert_eq!(count.load(Ordering::SeqCst), 1);
        }
    }

    /// A connection the service has given up fails no call: one kind of client keeps none, the other asks again.
    #[tokio::test]
    async fn the_next_call_does_not_fail_on_an_old_connection() {
        for (fetch, asked) in [
            (Fetch::public(), 2),
            (Fetch::inside(HangUp::Fails), 2),
            (Fetch::inside(HangUp::AsksAgain), 3),
        ] {
            let (url, count) = counting("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nhi").await;
            let fetch = fetch.unwrap();
            for _ in 0..2 {
                let reply = fetch.get(&url, None, BOUNDS).await.unwrap();
                assert_eq!(reply.text().await, Ok("hi".to_owned()));
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            assert_eq!(count.load(Ordering::SeqCst), asked);
        }
    }

    #[tokio::test]
    async fn a_name_that_leads_into_our_own_network_is_not_asked() {
        let port = server(
            "HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n".into(),
            Duration::ZERO,
        )
        .await;
        let url = format!("http://localhost:{port}/");
        let refused = Fetch::public().unwrap().get(&url, None, BOUNDS).await;
        assert_eq!(refused.unwrap_err(), Failure::Unreachable);
        // The same server answers where names are not filtered, so it is the filter that refused.
        assert!(
            Fetch::inside(HangUp::Fails)
                .unwrap()
                .get(&url, None, BOUNDS)
                .await
                .is_ok()
        );
    }

    #[tokio::test]
    async fn a_redirect_goes_to_a_public_name_over_https_or_nowhere() {
        // The first call is let through by its address in numbers, which only our own configuration can hold.
        let secret = server(
            "HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n".into(),
            Duration::ZERO,
        )
        .await;
        for to in [
            format!("http://127.0.0.1:{secret}/"),
            format!("https://127.0.0.1:{secret}/"),
            format!("http://localhost:{secret}/"),
            format!("https://localhost:{secret}/"),
            "http://169.254.169.254/latest/meta-data/".to_owned(),
            "https://[::1]/".to_owned(),
        ] {
            let answer =
                format!("HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\n\r\n");
            let url = format!("http://127.0.0.1:{}/", server(answer, Duration::ZERO).await);
            let refused = Fetch::public().unwrap().get(&url, None, BOUNDS).await;
            assert_eq!(refused.unwrap_err(), Failure::Unreachable, "{to}");
            let kept = Fetch::inside(HangUp::Fails)
                .unwrap()
                .get(&url, None, BOUNDS)
                .await;
            assert_eq!(kept.unwrap().status(), 302, "{to}");
        }
    }
}
