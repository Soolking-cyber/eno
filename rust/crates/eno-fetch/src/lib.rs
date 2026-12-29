//! The only way out of the Rust service to another server. A call has a deadline, a largest answer and, unless it goes to a service of
//! our own network, only public addresses to go to, wherever a redirect or a name server points.
//!
//! Two kinds of client, and a call cannot change the kind: [`Fetch::public`] for everything on the internet, also addresses strangers
//! wrote, and [`Fetch::inside`] for the few addresses our own configuration names.

mod address;
mod call;
mod names;
mod redirect;
mod reply;
pub mod socket;
pub mod storage;

use std::{error::Error as _, fmt, io, time::Duration};

pub use address::is_public;
pub use call::{Call, Part, Redirects};
use reqwest::{
    Client, Response,
    dns::{Addrs, Name, Resolve, Resolving},
    header::{ACCEPT, HeaderMap, HeaderValue, USER_AGENT},
};
use tokio::time::{Instant, timeout_at};
use url::Url;

pub use reply::Reply;
pub use reqwest::{Method, header};

/// What Bun's `fetch` calls itself. The TypeScript app sends it wherever its code names no agent, and the services know it.
const DEFAULT_AGENT: &str = "Bun/1.5.0";
const CONNECT_LIMIT: Duration = Duration::from_secs(10);

/// Never names the address asked for: a key can be in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Failure {
    #[error("no answer in time")]
    Timeout,
    /// The address, or one a redirect or a name server led to, is not one this client may ask. For [`Fetch::public`]: not https, with a
    /// login in it, or not public.
    #[error("not an allowed address")]
    Refused,
    /// No connection came about, so the service has not seen the question. Only then may a question that changes something be sent
    /// another way.
    #[error("no connection")]
    NotConnected,
    /// The connection ended before an answer. The service may have acted on the question.
    #[error("not reached")]
    Unreachable,
    #[error("the answer broke off")]
    Cut,
    #[error("the answer is too large")]
    TooLarge,
    #[error("the answer is not JSON")]
    NotJson,
    /// More redirects than the call allows, one to an address that is none, or any where it allows none.
    #[error("a redirect that is not followed")]
    Redirected,
    /// The call itself cannot be written: a header with a line break, for example.
    #[error("not a valid call")]
    BadCall,
    /// The file the answer was to be saved in.
    #[error("the answer could not be stored")]
    NotStored,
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
    /// Connections are kept, and a GET or HEAD is asked once more. Only for a service of our own, where nobody counts questions.
    AsksAgain,
}

/// Which addresses a client may ask.
#[derive(Clone)]
enum Reach {
    Public,
    /// Scheme, host and port of each, from our own configuration.
    Inside(Vec<url::Origin>),
    /// Any first address, public ones after a redirect.
    #[cfg(test)]
    PublicAfterFirst,
}

#[derive(Clone)]
pub struct Fetch {
    client: Client,
    hang_up: HangUp,
    reach: Reach,
}

/// An internal address is nothing for a log.
impl fmt::Debug for Fetch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Fetch")
            .field("hang_up", &self.hang_up)
            .finish_non_exhaustive()
    }
}

impl Fetch {
    /// For services on the internet. They count our questions, or charge for them: always [`HangUp::Fails`].
    ///
    /// Holds to the rules of `src/lib/ssrf.ts`: https only, no login in the address, and no name that has even one address that is not
    /// public. So it is also the client for an address a stranger wrote.
    pub fn public() -> Result<Self, String> {
        Self::build(HangUp::Fails, Reach::Public, |builder| {
            builder.dns_resolver(PublicOnly)
        })
    }

    /// For services of our own network, at exactly these addresses (scheme, host and port count; a path is ignored). They come from our
    /// own configuration, never from a request or a row. Any other address, also one a redirect names, is [`Failure::Refused`].
    pub fn inside(hang_up: HangUp, addresses: &[&str]) -> Result<Self, String> {
        let origins = addresses.iter().map(|address| {
            let url = Url::parse(address).map_err(|_| "an internal address is not a URL")?;
            if matches!(url.scheme(), "http" | "https") && url.has_host() && !has_login(&url) {
                Ok(url.origin())
            } else {
                Err("an internal address must be http(s)://host, without a login".to_owned())
            }
        });
        let origins = origins.collect::<Result<Vec<_>, String>>()?;
        if origins.is_empty() {
            return Err("a client for internal calls needs an address".to_owned());
        }
        Self::build(hang_up, Reach::Inside(origins), |builder| builder)
    }

    /// Like [`Fetch::inside`] for one address, but every connection goes to this Unix socket. What is written there has arrived at once, so
    /// a test under a clock of its own has nothing on the way that the clock does not know of.
    #[cfg(all(unix, any(test, feature = "test-util")))]
    pub fn through(socket: &std::path::Path, address: &str) -> Result<Self, String> {
        let origin = Url::parse(address).map_err(|_| "not a URL")?.origin();
        let reach = Reach::Inside(vec![origin]);
        Self::build(HangUp::Fails, reach, |builder| builder.unix_socket(socket))
    }

    fn build(
        hang_up: HangUp,
        reach: Reach,
        rules: impl FnOnce(reqwest::ClientBuilder) -> reqwest::ClientBuilder,
    ) -> Result<Self, String> {
        let mut headers = HeaderMap::new();
        headers.insert(ACCEPT, HeaderValue::from_static("*/*"));
        headers.insert(USER_AGENT, HeaderValue::from_static(DEFAULT_AGENT));
        let builder = Client::builder()
            .default_headers(headers)
            .referer(false)
            .no_proxy()
            // `send` follows them itself, so that every address passes `allows`.
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .connect_timeout(CONNECT_LIMIT);
        let builder = match hang_up {
            HangUp::Fails => builder.pool_max_idle_per_host(0),
            HangUp::AsksAgain => builder,
        };
        rules(builder)
            .build()
            .map(|client| Self {
                client,
                hang_up,
                reach,
            })
            .map_err(|error| format!("the client for outgoing calls: {error}"))
    }

    /// `agent`: the name the TypeScript code gives itself, if it does.
    pub async fn get(
        &self,
        url: &str,
        agent: Option<&'static str>,
        bounds: Bounds,
    ) -> Result<Reply, Failure> {
        let mut call = Call::get(url);
        if let Some(agent) = agent {
            call = call.agent(agent);
        }
        self.send(call, bounds).await
    }

    /// Asks once and waits for the head of the answer. Any status is an answer: see [`Reply::ok`].
    pub async fn send(&self, call: Call, bounds: Bounds) -> Result<Reply, Failure> {
        let deadline = Instant::now() + bounds.time;
        let (mut question, follow) = call.into_question()?;
        let mut followed = 0;
        loop {
            if !self.allows(&question.url, followed) {
                return Err(Failure::Refused);
            }
            let response = self.ask(&question, deadline).await.map_err(|error| {
                // The first server has seen the question, whatever became of the redirect.
                if followed > 0 && error == Failure::NotConnected {
                    Failure::Unreachable
                } else {
                    error
                }
            })?;
            let next = match follow {
                Redirects::HandBack => None,
                // With or without an address, as `redirect: 'error'`.
                Redirects::Fail if redirect::is_one(response.status()) => {
                    return Err(Failure::Redirected);
                }
                Redirects::Fail | Redirects::Follow(_) => {
                    redirect::next(response.status(), response.headers(), &question.url)?
                }
            };
            let Some(next) = next else {
                return Ok(Reply::new(response, question.url, deadline, bounds.bytes));
            };
            followed += 1;
            if !matches!(follow, Redirects::Follow(most) if followed <= most) {
                return Err(Failure::Redirected);
            }
            // Dropping the answer closes its connection: an endless body of a redirect costs nothing.
            question = question.redirected(response.status(), next);
        }
    }

    async fn ask(&self, question: &call::Question, deadline: Instant) -> Result<Response, Failure> {
        let send = async || {
            let mut request = self
                .client
                .request(question.method.clone(), question.url.clone())
                .headers(question.headers.clone());
            if let Some(body) = &question.body {
                request = request.body(body.clone());
            }
            timeout_at(deadline, request.send())
                .await
                .map_err(|_| Failure::Timeout)
        };
        let repeatable = matches!(question.method, Method::GET | Method::HEAD);
        match send().await? {
            Err(error) if self.hang_up == HangUp::AsksAgain && repeatable && hung_up(&error) => {
                // It may have seen the first question.
                send().await?.map_err(|error| match failure(&error) {
                    Failure::NotConnected => Failure::Unreachable,
                    other => other,
                })
            }
            answer => answer.map_err(|error| failure(&error)),
        }
    }

    fn allows(&self, url: &Url, _followed: usize) -> bool {
        match &self.reach {
            Reach::Public => address::allowed(url),
            Reach::Inside(origins) => !has_login(url) && origins.contains(&url.origin()),
            #[cfg(test)]
            Reach::PublicAfterFirst => _followed == 0 || address::allowed(url),
        }
    }
}

fn has_login(url: &Url) -> bool {
    !url.username().is_empty() || url.password().is_some()
}

/// A failure before the head of an answer.
fn failure(error: &reqwest::Error) -> Failure {
    let mut cause = error.source();
    while let Some(error) = cause {
        if error.downcast_ref::<NotPublic>().is_some() {
            return Failure::Refused;
        }
        cause = error.source();
    }
    if error.is_builder() {
        Failure::BadCall
    } else if error.is_connect() {
        Failure::NotConnected
    } else {
        Failure::Unreachable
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

/// A name that has an address in somebody's own network.
#[derive(Debug, thiserror::Error)]
#[error("a name with an address that is not public")]
struct NotPublic;

/// Looks a name up and refuses it if any of its addresses is not public. The connection is made to exactly the addresses seen here, so a
/// name that changes its address between a check and the call gains nothing.
struct PublicOnly;

impl Resolve for PublicOnly {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let found = names::NAMES
                .find(name.as_str(), |name| async move {
                    Ok(tokio::net::lookup_host((name, 0)).await?.collect())
                })
                .await?;
            if found.is_empty() {
                return Err(io::Error::from(io::ErrorKind::NotFound).into());
            }
            if !found.iter().all(|at| is_public(at.ip())) {
                return Err(NotPublic.into());
            }
            Ok(Box::new(found.into_iter()) as Addrs)
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(crate) mod tests {
    use std::sync::{
        Arc, Mutex,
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
        let reply = Fetch::inside(HangUp::Fails, &[&url])
            .unwrap()
            .get(&url, None, BOUNDS)
            .await?;
        reply.text().await
    }

    /// The client for the internet, but the first address may be this machine.
    fn public() -> Fetch {
        Fetch::build(HangUp::Fails, Reach::PublicAfterFirst, |builder| {
            builder.dns_resolver(PublicOnly)
        })
        .unwrap()
    }

    fn inside(hang_up: HangUp, url: &str) -> Fetch {
        Fetch::inside(hang_up, &[url]).unwrap()
    }

    /// The questions a server got, as they came.
    pub(crate) type Asked = Arc<Mutex<Vec<String>>>;

    /// Gives these answers one after another, each on its own connection, and keeps what was asked. Then it hangs up.
    pub(crate) async fn recording(answers: &[&str]) -> (String, Asked) {
        let answers: Vec<String> = answers.iter().map(|&text| text.to_owned()).collect();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let asked = Asked::default();
        let kept = asked.clone();
        tokio::spawn(async move {
            let mut answers = answers.into_iter();
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut got = Vec::new();
                loop {
                    let mut piece = [0; 4096];
                    let Ok(size @ 1..) = stream.read(&mut piece).await else {
                        break;
                    };
                    got.extend_from_slice(&piece[..size]);
                    let text = String::from_utf8_lossy(&got).to_lowercase();
                    let Some((head, _)) = text.split_once("\r\n\r\n") else {
                        continue;
                    };
                    let size = head.split("content-length: ").nth(1);
                    let size = size.and_then(|rest| rest.lines().next()?.parse().ok());
                    if got.len() >= head.len() + 4 + size.unwrap_or(0_usize) {
                        break;
                    }
                }
                kept.lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&got).into_owned());
                let _ = stream
                    .write_all(answers.next().unwrap_or_default().as_bytes())
                    .await;
            }
        });
        (url, asked)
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
                (None, 1),
                (Some(HangUp::default()), 1),
                (Some(HangUp::AsksAgain), ours),
            ] {
                let (url, count) = counting(answer).await;
                let fetch = fetch.map_or_else(public, |hang_up| inside(hang_up, &url));
                let got = fetch.get(&url, None, BOUNDS).await;
                assert_eq!(got.unwrap_err(), Failure::Unreachable, "{answer}");
                tokio::time::sleep(Duration::from_millis(50)).await;
                assert_eq!(count.load(Ordering::SeqCst), asked, "{answer}");
            }
        }
    }

    /// A connection the service has given up fails no call: one kind of client keeps none, the other asks again.
    #[tokio::test]
    async fn the_next_call_does_not_fail_on_an_old_connection() {
        for (fetch, asked) in [
            (None, 2),
            (Some(HangUp::Fails), 2),
            (Some(HangUp::AsksAgain), 3),
        ] {
            let (url, count) = counting("HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nhi").await;
            let fetch = fetch.map_or_else(public, |hang_up| inside(hang_up, &url));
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
        let refused = public().get(&url, None, BOUNDS).await;
        assert_eq!(refused.unwrap_err(), Failure::Refused);
        // The same server answers where names are not filtered, so it is the filter that refused.
        assert!(
            inside(HangUp::Fails, &url)
                .get(&url, None, BOUNDS)
                .await
                .is_ok()
        );
    }

    #[tokio::test]
    async fn a_redirect_goes_to_a_public_name_over_https_or_nowhere() {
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
            for fetch in [public(), inside(HangUp::Fails, &url)] {
                let refused = fetch.get(&url, None, BOUNDS).await;
                assert_eq!(refused.unwrap_err(), Failure::Refused, "{to}");
                let kept = Call::get(&url).redirects(Redirects::HandBack);
                assert_eq!(fetch.send(kept, BOUNDS).await.unwrap().status(), 302);
                let none = Call::get(&url).redirects(Redirects::Fail);
                let none = fetch.send(none, BOUNDS).await;
                assert_eq!(none.unwrap_err(), Failure::Redirected);
            }
        }
    }

    #[tokio::test]
    async fn the_client_for_the_internet_asks_no_other_first_address() {
        let (url, asked) = recording(&[]).await;
        for to in [
            url.clone(),
            url.replace("http://", "https://"),
            url.replace("127.0.0.1", "localhost")
                .replace("http://", "https://"),
            "https://user@example.com/".to_owned(),
            "/only/a/path".to_owned(),
        ] {
            let got = Fetch::public().unwrap().get(&to, None, BOUNDS).await;
            assert_eq!(got.unwrap_err(), Failure::Refused, "{to}");
        }
        let elsewhere = inside(HangUp::Fails, "http://127.0.0.1:1");
        let got = elsewhere.get(&url, None, BOUNDS).await;
        assert_eq!(got.unwrap_err(), Failure::Refused);
        assert!(asked.lock().unwrap().is_empty());
        for wrong in ["", "eno-photon:2322", "http://me@host", "file:///etc"] {
            assert!(Fetch::inside(HangUp::Fails, &[wrong]).is_err(), "{wrong}");
        }
        assert!(Fetch::inside(HangUp::Fails, &[]).is_err());
    }

    #[tokio::test]
    async fn a_redirected_post_becomes_a_get_and_keys_stay_with_their_server() {
        const DONE: &str = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nhi";
        let (second, at_second) = recording(&[DONE, DONE]).await;
        for (status, method, body) in [(302, "GET", false), (307, "POST", true)] {
            let away =
                format!("HTTP/1.1 {status} X\r\nLocation: {second}/b\r\nContent-Length: 0\r\n\r\n");
            let near =
                format!("HTTP/1.1 {status} X\r\nLocation: /near\r\nContent-Length: 0\r\n\r\n");
            let (first, at_first) = recording(&[&near, &away]).await;
            let fetch = Fetch::inside(HangUp::Fails, &[&first, &second]).unwrap();
            let call = Call::post(format!("{first}/a"))
                .json(&serde_json::json!({ "a": 1 }))
                .bearer("word")
                .secret("x-key", "word")
                .header("x-other", "stays");
            let reply = fetch.send(call, BOUNDS).await.unwrap();
            assert_eq!(reply.url(), format!("{second}/b"));
            assert_eq!(reply.text().await, Ok("hi".to_owned()));
            let first = at_first.lock().unwrap().clone();
            assert!(first[0].starts_with("POST /a ") && first[0].ends_with("{\"a\":1}"));
            assert!(first[1].starts_with(&format!("{method} /near ")));
            assert!(
                first[1].contains("authorization: Bearer word") && first[1].contains("x-key: word")
            );
            let last = at_second.lock().unwrap().last().unwrap().clone();
            assert!(last.starts_with(&format!("{method} /b ")) && last.contains("x-other: stays"));
            assert!(!last.contains("word"), "{last}");
            assert_eq!(last.contains("content-type: application/json"), body);
            assert_eq!(last.ends_with("{\"a\":1}"), body);
        }
    }

    #[tokio::test]
    async fn redirects_are_counted() {
        let again = "HTTP/1.1 302 Found\r\nLocation: /again\r\nContent-Length: 0\r\n\r\n";
        for (most, asked_times) in [(0, 1), (3, 4)] {
            let (url, asked) = recording(&[again; 9]).await;
            let call = Call::get(&url).redirects(Redirects::Follow(most));
            let got = inside(HangUp::Fails, &url).send(call, BOUNDS).await;
            assert_eq!(got.unwrap_err(), Failure::Redirected);
            assert_eq!(asked.lock().unwrap().len(), asked_times);
        }
        let nowhere = "HTTP/1.1 302 Found\r\nContent-Length: 0\r\n\r\n";
        for (follow, whole) in [(Redirects::Fail, false), (Redirects::Follow(3), true)] {
            let (url, _) = recording(&[nowhere]).await;
            let call = Call::get(&url).redirects(follow);
            let got = inside(HangUp::Fails, &url).send(call, BOUNDS).await;
            assert_eq!(got.is_ok(), whole);
        }
    }

    /// Only a question that was never put may be sent another way.
    #[tokio::test]
    async fn a_question_that_was_never_put_is_told_apart() {
        let gone = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", gone.local_addr().unwrap());
        drop(gone);
        let got = inside(HangUp::Fails, &url).get(&url, None, BOUNDS).await;
        assert_eq!(got.unwrap_err(), Failure::NotConnected);
        let away = format!("HTTP/1.1 303 X\r\nLocation: {url}\r\nContent-Length: 0\r\n\r\n");
        let (first, asked) = recording(&[&away]).await;
        let fetch = Fetch::inside(HangUp::Fails, &[&first, &url]).unwrap();
        let got = fetch.send(Call::post(&first), BOUNDS).await;
        assert_eq!(got.unwrap_err(), Failure::Unreachable);
        assert_eq!(asked.lock().unwrap().len(), 1);
        let (url, _) = recording(&[""]).await;
        let got = inside(HangUp::Fails, &url).get(&url, None, BOUNDS).await;
        assert_eq!(got.unwrap_err(), Failure::Unreachable);
    }

    /// A kept connection that breaks: a question that changes something is not repeated, whatever the client does with others.
    #[tokio::test]
    async fn a_post_is_never_asked_again() {
        let (url, asked) = recording(&[]).await;
        let fetch = inside(HangUp::AsksAgain, &url);
        let got = fetch.send(Call::post(&url), BOUNDS).await;
        assert_eq!(got.unwrap_err(), Failure::Unreachable);
        assert_eq!(asked.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn a_body_is_read_whole_in_part_or_into_a_file() {
        let long = "HTTP/1.1 200 OK\r\nX-Kind: a\r\nConnection: close\r\n\r\nabcdefgh";
        let (url, _) = recording(&[long; 4]).await;
        let fetch = inside(HangUp::Fails, &url);
        let ask = async |bytes| {
            let bounds = Bounds::new(BOUNDS.time, bytes);
            fetch.get(&url, None, bounds).await.unwrap()
        };
        assert_eq!(ask(5).await.first_text().await, Ok("abcde".to_owned()));
        assert_eq!(ask(5).await.header("x-kind"), Some("a"));
        let mut file = Vec::new();
        assert_eq!(ask(8).await.save(&mut file).await, Ok(8));
        assert_eq!(file, b"abcdefgh");
        assert_eq!(ask(7).await.save(&mut file).await, Err(Failure::TooLarge));
    }

    #[tokio::test]
    async fn a_stream_may_not_fall_silent() {
        let start = "HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nhi";
        let url = format!(
            "http://127.0.0.1:{}",
            server(start.into(), Duration::from_secs(5)).await
        );
        let bounds = Bounds::new(Duration::from_secs(60), 1000);
        let mut reply = inside(HangUp::Fails, &url)
            .get(&url, None, bounds)
            .await
            .unwrap();
        let idle = Duration::from_millis(80);
        assert_eq!(reply.chunk(idle).await, Ok(Some("hi".into())));
        assert_eq!(reply.chunk(idle).await, Err(Failure::Timeout));
    }

    #[tokio::test]
    async fn json_is_read_as_everywhere_else() {
        for (body, value) in [
            (
                r#"{"a":"\ud83d"}"#,
                Ok(serde_json::json!({ "a": "\u{fffd}" })),
            ),
            ("<html>", Err(Failure::NotJson)),
        ] {
            let text = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            let (url, _) = recording(&[&text]).await;
            let reply = inside(HangUp::Fails, &url).get(&url, None, BOUNDS).await;
            assert_eq!(reply.unwrap().json().await, value);
        }
    }
}
