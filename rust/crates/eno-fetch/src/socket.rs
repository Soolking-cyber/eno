//! A WebSocket to a service on the internet, as Bun's `new WebSocket(url, protocols)` opens and keeps one (RFC 6455). The connection is
//! made by the same client as every other call, so the same rules say where it may go.
//!
//! It offers no compression, which Bun does: a server may not compress unless it was offered.

use std::time::Duration;

use bytes::{Bytes, BytesMut};
use js_compat::base64;
use reqwest::{
    StatusCode, Upgraded,
    header::{CONNECTION, HeaderMap, HeaderValue, UPGRADE},
};
use sha1::{Digest, Sha1};
use tokio::{
    io::{AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadHalf},
    sync::mpsc,
    time::timeout,
};
use url::Url;

use crate::{Failure, Fetch, failure};

/// The most bytes one message may have.
const LARGEST: usize = 16 * 1024 * 1024;
/// How long the server may leave one frame unread. Then the socket is given up, so that nothing piles up behind it.
const WRITE_LIMIT: Duration = Duration::from_secs(30);

const VERSION: &str = "sec-websocket-version";
const KEY: &str = "sec-websocket-key";
const ACCEPT: &str = "sec-websocket-accept";
const PROTOCOL: &str = "sec-websocket-protocol";

const CONTINUED: u8 = 0;
const TEXT: u8 = 1;
const BINARY: u8 = 2;
const CLOSE: u8 = 8;
const PING: u8 = 9;
const PONG: u8 = 10;

const BROKE_THE_RULES: u16 = 1002;
const NOT_TEXT: u16 = 1007;
const TOO_LARGE: u16 = 1009;

/// `event.data`
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    Text(String),
    Binary(Vec<u8>),
}

enum Out {
    Text(String),
    Binary(Vec<u8>),
    Pong(Bytes),
    /// The code and nothing else, or nothing at all.
    Close(Option<u16>),
}

/// The sending side. What it is given is written in order, by a task of its own; on a closed socket it does nothing.
#[derive(Clone, Debug)]
pub struct Talker(mpsc::UnboundedSender<Out>);

impl Talker {
    /// `ws.send(text)`
    pub fn text(&self, text: String) {
        self.say(Out::Text(text));
    }

    /// `ws.send(bytes)`
    pub fn binary(&self, bytes: Vec<u8>) {
        self.say(Out::Binary(bytes));
    }

    /// `ws.close()`: after what is still to be written.
    pub fn close(&self) {
        self.say(Out::Close(None));
    }

    fn say(&self, out: Out) {
        // The other end is gone when the socket is closed.
        let _ = self.0.send(out);
    }
}

/// The receiving side. Dropping it, together with the last [`Talker`], closes the connection.
#[derive(Debug)]
pub struct Listener {
    from: ReadHalf<Upgraded>,
    held: BytesMut,
    /// The message whose last piece has not come: its kind and what there is of it.
    begun: Option<(u8, Vec<u8>)>,
    talker: Talker,
    over: bool,
}

impl Fetch {
    /// Opens a socket at a `wss://` address (`ws://` for a service of our own network) with these subprotocols; as for a browser, the
    /// server must name one of them. No time limit of its own beyond that for the connection: the caller sets one.
    pub async fn socket(
        &self,
        url: &str,
        protocols: &[&str],
    ) -> Result<(Talker, Listener), Failure> {
        let url = match (url.strip_prefix("wss://"), url.strip_prefix("ws://")) {
            (Some(rest), _) => format!("https://{rest}"),
            (_, Some(rest)) => format!("http://{rest}"),
            _ => return Err(Failure::Refused),
        };
        let url = Url::parse(&url).map_err(|_| Failure::Refused)?;
        if !self.allows(&url, 0) {
            return Err(Failure::Refused);
        }
        if !protocols.iter().all(|name| is_token(name)) {
            return Err(Failure::BadCall);
        }
        let mut nonce = [0; 16];
        getrandom::fill(&mut nonce).map_err(|_| Failure::BadCall)?;
        let key = base64::encode(&nonce);
        let mut request = self
            .client
            .get(url)
            .header(CONNECTION, "Upgrade")
            .header(UPGRADE, "websocket")
            .header(VERSION, "13")
            .header(KEY, &key);
        if !protocols.is_empty() {
            let mut names =
                HeaderValue::from_str(&protocols.join(", ")).map_err(|_| Failure::BadCall)?;
            // A key can be among them.
            names.set_sensitive(true);
            request = request.header(PROTOCOL, names);
        }
        let response = request.send().await.map_err(|error| failure(&error))?;
        if response.status() != StatusCode::SWITCHING_PROTOCOLS
            || !agreed(response.headers(), &key, protocols)
        {
            return Err(Failure::Unreachable);
        }
        let connection = response.upgrade().await.map_err(|_| Failure::Unreachable)?;
        let (from, to) = tokio::io::split(connection);
        let (say, said) = mpsc::unbounded_channel();
        tokio::spawn(write(to, said, WRITE_LIMIT));
        let talker = Talker(say);
        let listener = Listener {
            from,
            held: BytesMut::new(),
            begun: None,
            talker: talker.clone(),
            over: false,
        };
        Ok((talker, listener))
    }
}

/// What a subprotocol may be made of.
fn is_token(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
}

/// Whether the server's 101 is an answer to this question.
fn agreed(headers: &HeaderMap, key: &str, protocols: &[&str]) -> bool {
    let is = |name: &str, wanted: &str| {
        headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.trim().eq_ignore_ascii_case(wanted))
    };
    let upgrades = headers.get_all(CONNECTION).iter().any(|value| {
        value.to_str().is_ok_and(|value| {
            value
                .split(',')
                .any(|word| word.trim().eq_ignore_ascii_case("upgrade"))
        })
    });
    let accepted = headers
        .get(ACCEPT)
        .is_some_and(|value| value.as_bytes() == accept_for(key).as_bytes());
    let mut chosen = headers.get_all(PROTOCOL).iter();
    let protocol = match (chosen.next(), chosen.next()) {
        (None, _) => protocols.is_empty(),
        (Some(name), None) => protocols.iter().any(|asked| asked.as_bytes() == name),
        (Some(_), Some(_)) => false,
    };
    upgrades && is(UPGRADE.as_str(), "websocket") && accepted && protocol
}

fn accept_for(key: &str) -> String {
    let mut hash = Sha1::new();
    hash.update(key);
    hash.update("258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
    base64::encode(&hash.finalize())
}

async fn write(
    mut to: impl AsyncWrite + Unpin,
    mut said: mpsc::UnboundedReceiver<Out>,
    limit: Duration,
) {
    while let Some(out) = said.recv().await {
        let last = matches!(out, Out::Close(_));
        let frame = match out {
            Out::Text(text) => frame(TEXT, text.as_bytes()),
            Out::Binary(bytes) => frame(BINARY, &bytes),
            Out::Pong(body) => frame(PONG, &body),
            Out::Close(code) => match code {
                Some(code) => frame(CLOSE, &code.to_be_bytes()),
                None => frame(CLOSE, &[]),
            },
        };
        let Some(frame) = frame else { break };
        let written = timeout(limit, async {
            to.write_all(&frame).await?;
            to.flush().await
        });
        if !matches!(written.await, Ok(Ok(()))) || last {
            break;
        }
    }
    // It may be closed already.
    let _ = timeout(limit, to.shutdown()).await;
}

/// One whole message, masked as every frame of a client must be. None only without a source of random numbers.
fn frame(kind: u8, body: &[u8]) -> Option<Vec<u8>> {
    let mut mask = [0; 4];
    getrandom::fill(&mut mask).ok()?;
    let mut frame = Vec::with_capacity(body.len() + 14);
    frame.push(0x80 | kind);
    match (u8::try_from(body.len()), u16::try_from(body.len())) {
        (Ok(size @ 0..126), _) => frame.push(0x80 | size),
        (_, Ok(size)) => {
            frame.push(0x80 | 126);
            frame.extend(size.to_be_bytes());
        }
        _ => {
            frame.push(0x80 | 127);
            frame.extend((body.len() as u64).to_be_bytes());
        }
    }
    frame.extend(mask);
    frame.extend(body.iter().zip(mask.iter().cycle()).map(|(b, m)| b ^ m));
    Some(frame)
}

/// The next frame in what has arrived.
enum Read {
    Partial,
    Frame { last: bool, kind: u8, body: Bytes },
    Broken(u16),
}

fn read_frame(held: &mut BytesMut) -> Read {
    let [first, second, ..] = **held else {
        return Read::Partial;
    };
    let (last, kind, short) = (first & 0x80 != 0, first & 0x0f, second & 0x7f);
    let control = kind >= CLOSE;
    // Reserved bits, a masked frame from a server, an unknown kind, a control frame that is long or in pieces.
    if first & 0x70 != 0
        || second & 0x80 != 0
        || !matches!(kind, CONTINUED | TEXT | BINARY | CLOSE | PING | PONG)
        || (control && (!last || short > 125))
    {
        return Read::Broken(BROKE_THE_RULES);
    }
    let (head, size) = match short {
        126 => match held.get(2..4).and_then(|s| s.try_into().ok()) {
            Some(size) => (4, u64::from(u16::from_be_bytes(size))),
            None => return Read::Partial,
        },
        127 => match held.get(2..10).and_then(|s| s.try_into().ok()) {
            Some(size) => (10, u64::from_be_bytes(size)),
            None => return Read::Partial,
        },
        size => (2, u64::from(size)),
    };
    let Some(size) = usize::try_from(size).ok().filter(|size| *size <= LARGEST) else {
        return Read::Broken(TOO_LARGE);
    };
    if held.len() < head + size {
        return Read::Partial;
    }
    let mut body = held.split_to(head + size).freeze();
    let body = body.split_off(head);
    Read::Frame { last, kind, body }
}

impl Listener {
    /// The next message; None once the socket is closed, for whatever reason. A wait that is given up loses nothing.
    pub async fn next(&mut self) -> Option<Message> {
        while !self.over {
            match read_frame(&mut self.held) {
                Read::Frame { last, kind, body } => {
                    if let Some(message) = self.take(last, kind, body) {
                        return Some(message);
                    }
                }
                Read::Broken(code) => self.end(Some(code)),
                Read::Partial => {
                    if !matches!(self.from.read_buf(&mut self.held).await, Ok(1..)) {
                        self.end(None);
                    }
                }
            }
        }
        None
    }

    fn end(&mut self, code: Option<u16>) {
        self.over = true;
        self.talker.say(Out::Close(code));
    }

    fn take(&mut self, last: bool, kind: u8, body: Bytes) -> Option<Message> {
        match kind {
            PING => self.talker.say(Out::Pong(body)),
            PONG => {}
            CLOSE => {
                let code = body.get(..2).and_then(|code| code.try_into().ok());
                self.end(code.map(u16::from_be_bytes));
            }
            _ => {
                let (kind, mut whole) = match (kind, self.begun.take()) {
                    (CONTINUED, Some(begun)) => begun,
                    (TEXT | BINARY, None) => (kind, Vec::new()),
                    _ => {
                        self.end(Some(BROKE_THE_RULES));
                        return None;
                    }
                };
                if whole.len() + body.len() > LARGEST {
                    self.end(Some(TOO_LARGE));
                    return None;
                }
                whole.extend_from_slice(&body);
                if !last {
                    self.begun = Some((kind, whole));
                } else if kind == BINARY {
                    return Some(Message::Binary(whole));
                } else if let Ok(text) = String::from_utf8(whole) {
                    return Some(Message::Text(text));
                } else {
                    self.end(Some(NOT_TEXT));
                }
            }
        }
        None
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use tokio::{
        net::{TcpListener, TcpStream},
        time::sleep,
    };

    use super::*;
    use crate::HangUp;

    /// A server that answers the handshake with what `head` makes of the right accept value, then sends `then` byte by byte or at once.
    /// The second value is what the client sent: its question, then its frames.
    async fn server(
        head: impl Fn(&str) -> String + Send + 'static,
        then: Vec<u8>,
        slowly: bool,
    ) -> (Fetch, String, mpsc::UnboundedReceiver<Vec<u8>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = listener.local_addr().unwrap();
        let (tell, told) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut asked = Vec::new();
            while !asked.ends_with(b"\r\n\r\n") {
                assert_ne!(stream.read_buf(&mut asked).await.unwrap(), 0);
            }
            let text = String::from_utf8(asked.clone()).unwrap();
            let key = text
                .lines()
                .find_map(|line| line.strip_prefix("sec-websocket-key: "));
            let answer = head(&accept_for(key.unwrap()));
            tell.send(asked).unwrap();
            stream.write_all(answer.as_bytes()).await.unwrap();
            if slowly {
                for byte in then {
                    stream.write_all(&[byte]).await.unwrap();
                    stream.flush().await.unwrap();
                    tokio::task::yield_now().await;
                }
            } else {
                stream.write_all(&then).await.unwrap();
            }
            while let Some(body) = client_frame(&mut stream).await {
                let _ = tell.send(body);
            }
        });
        let url = format!("ws://{at}/x?y=1");
        let fetch = Fetch::inside(HangUp::Fails, &[&format!("http://{at}")]).unwrap();
        (fetch, url, told)
    }

    /// The first byte of a frame and its unmasked body.
    async fn client_frame(from: &mut TcpStream) -> Option<Vec<u8>> {
        let first = from.read_u8().await.ok()?;
        let second = from.read_u8().await.ok()?;
        assert_eq!(second & 0x80, 0x80, "a client masks");
        let size = match second & 0x7f {
            126 => usize::from(from.read_u16().await.ok()?),
            127 => usize::try_from(from.read_u64().await.ok()?).unwrap(),
            size => usize::from(size),
        };
        let mut mask = [0; 4];
        from.read_exact(&mut mask).await.ok()?;
        let mut body = vec![0; size];
        from.read_exact(&mut body).await.ok()?;
        let plain = body.iter().zip(mask.iter().cycle()).map(|(b, m)| b ^ m);
        Some([first].into_iter().chain(plain).collect())
    }

    fn sent(first: u8, body: &[u8]) -> Vec<u8> {
        let mut frame = vec![first];
        match body.len() {
            size @ 0..126 => frame.push(size.try_into().unwrap()),
            size => {
                frame.push(126);
                frame.extend(u16::try_from(size).unwrap().to_be_bytes());
            }
        }
        frame.extend(body);
        frame
    }

    fn head(accept: &str, protocol: &str) -> String {
        format!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n{protocol}\r\n"
        )
    }

    const ECHOED: &str = "Sec-WebSocket-Protocol: soniox-api-key\r\n";
    const ASKED: [&str; 2] = ["soniox-api-key", "KEY123"];

    /// Every answer here was put to Bun 1.5.0 too (`oracle/ws.ts`), which opened or refused as this test says.
    #[tokio::test]
    async fn a_socket_opens_only_for_the_right_answer() {
        type Head = fn(&str) -> String;
        let cases: [(Head, bool); 12] = [
            (|a| head(a, ECHOED), true),
            (|a| head(a, "Sec-WebSocket-Protocol: KEY123\r\n"), true),
            (|a| head(a, ""), false),
            (|a| head(a, "Sec-WebSocket-Protocol: zzz\r\n"), false),
            (
                |a| head(a, "Sec-WebSocket-Protocol: soniox-api-key, KEY123\r\n"),
                false,
            ),
            (|a| head(&format!("x{a}"), ECHOED), false),
            (|_| head("", ECHOED), false),
            (
                |a| head(a, ECHOED).replace("Upgrade: websocket\r\n", ""),
                false,
            ),
            (
                |a| head(a, ECHOED).replace("Connection: Upgrade\r\n", ""),
                false,
            ),
            (
                |_| "HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n".into(),
                false,
            ),
            (
                |_| "HTTP/1.1 401 No\r\nContent-Length: 0\r\n\r\n".into(),
                false,
            ),
            (
                |_| {
                    "HTTP/1.1 302 F\r\nLocation: http://127.0.0.1:1/\r\nContent-Length: 0\r\n\r\n"
                        .into()
                },
                false,
            ),
        ];
        for (n, (answer, opens)) in cases.into_iter().enumerate() {
            let (fetch, url, mut told) = server(answer, Vec::new(), false).await;
            let opened = fetch.socket(&url, &ASKED).await;
            assert_eq!(opened.is_ok(), opens, "case {n}");
            let asked = String::from_utf8(told.recv().await.unwrap()).unwrap();
            assert!(asked.starts_with("GET /x?y=1 HTTP/1.1\r\n"), "{asked}");
            for line in [
                "connection: Upgrade\r\n",
                "upgrade: websocket\r\n",
                "sec-websocket-version: 13\r\n",
                "sec-websocket-protocol: soniox-api-key, KEY123\r\n",
            ] {
                assert!(asked.contains(line), "{asked}");
            }
        }
    }

    #[tokio::test]
    async fn an_address_or_a_name_that_is_none_is_refused() {
        let fetch = Fetch::public().unwrap();
        for url in ["ws://example.com/", "wss://127.0.0.1/", "https://a.b/", ""] {
            let opened = fetch.socket(url, &[]).await;
            assert_eq!(opened.err(), Some(Failure::Refused), "{url}");
        }
        let opened = fetch.socket("wss://example.com/", &["a b"]).await;
        assert_eq!(opened.err(), Some(Failure::BadCall));
    }

    /// The frames, what Bun hands on, and the frame Bun answers with, all from `oracle/ws.ts`.
    #[tokio::test]
    async fn frames_are_read_as_bun_reads_them() {
        let text = |s: &str| Message::Text(s.into());
        let close = |code: u16| [vec![0x88], code.to_be_bytes().to_vec()].concat();
        let after = sent(0x81, b"after");
        let long = "x".repeat(300);
        let cases = [
            (
                [sent(0x81, b"a"), sent(0x88, b""), after.clone()].concat(),
                vec![text("a")],
                vec![vec![0x88]],
            ),
            (sent(0x88, &[3, 232]), vec![], vec![close(1000)]),
            (
                [sent(0x82, "é".as_bytes()), sent(0x81, b""), sent(0x88, b"")].concat(),
                vec![Message::Binary("é".into()), text("")],
                vec![vec![0x88]],
            ),
            (
                [
                    sent(0x01, b"ab"),
                    sent(0x89, b"p"),
                    sent(0x80, b"cd"),
                    sent(0x88, b""),
                ]
                .concat(),
                vec![text("abcd")],
                vec![b"\x8ap".to_vec(), vec![0x88]],
            ),
            (
                [sent(0x81, long.as_bytes()), sent(0x88, b"")].concat(),
                vec![text(&long)],
                vec![vec![0x88]],
            ),
            (
                vec![0x81, 0x82, 1, 2, 3, 4, 0x60, 0x60],
                vec![],
                vec![close(1002)],
            ),
            (sent(0xc1, b"ab"), vec![], vec![close(1002)]),
            (sent(0xa1, b"ab"), vec![], vec![close(1002)]),
            (sent(0x83, b"ab"), vec![], vec![close(1002)]),
            (sent(0x81, b"a\xffb"), vec![], vec![close(1007)]),
            (sent(0x80, b"ab"), vec![], vec![close(1002)]),
            (
                [sent(0x01, b"ab"), after.clone()].concat(),
                vec![],
                vec![close(1002)],
            ),
            (sent(0x89, &[0; 130]), vec![], vec![close(1002)]),
            (sent(0x09, b"q"), vec![], vec![close(1002)]),
        ];
        for (n, (frames, heard, answered)) in cases.into_iter().enumerate() {
            for slowly in [false, true] {
                let (fetch, url, mut told) =
                    server(|a| head(a, ECHOED), frames.clone(), slowly).await;
                let (_talker, mut listener) = fetch.socket(&url, &ASKED).await.unwrap();
                let mut got = Vec::new();
                while let Some(message) = listener.next().await {
                    got.push(message);
                }
                assert_eq!(got, heard, "case {n}");
                told.recv().await.unwrap();
                for frame in &answered {
                    assert_eq!(told.recv().await.as_ref(), Some(frame), "case {n}");
                }
            }
        }
    }

    #[tokio::test]
    async fn what_is_said_arrives_in_order_and_then_the_close() {
        let (fetch, url, mut told) = server(|a| head(a, ECHOED), Vec::new(), false).await;
        let (talker, listener) = fetch.socket(&url, &ASKED).await.unwrap();
        let sizes = [1, 125, 126, 65_535, 65_536, 200_000];
        for size in sizes {
            talker.text("ế".repeat(size)[..size / 3 * 3].to_owned());
        }
        talker.close();
        talker.text("never".into());
        told.recv().await.unwrap();
        for size in sizes {
            let frame = told.recv().await.unwrap();
            assert_eq!((frame[0], frame.len() - 1), (0x81, size / 3 * 3));
        }
        assert_eq!(told.recv().await, Some(vec![0x88]));
        assert_eq!(told.recv().await, None);
        drop(listener);
    }

    #[tokio::test]
    async fn a_wait_given_up_loses_nothing_and_a_dropped_socket_closes() {
        let frames = sent(0x81, "slowly".repeat(20).as_bytes());
        let (fetch, url, mut told) = server(|a| head(a, ECHOED), frames, true).await;
        let (talker, mut listener) = fetch.socket(&url, &ASKED).await.unwrap();
        let message = loop {
            if let Ok(message) = timeout(Duration::from_micros(50), listener.next()).await {
                break message;
            }
        };
        assert_eq!(message, Some(Message::Text("slowly".repeat(20))));
        drop((talker, listener));
        told.recv().await.unwrap();
        let gone = timeout(Duration::from_secs(5), told.recv()).await;
        assert_eq!(gone, Ok(None));
        sleep(Duration::ZERO).await;
    }

    #[test]
    fn a_message_beyond_the_bound_is_refused_before_it_is_read() {
        let mut head = BytesMut::from(&[0x81, 127][..]);
        head.extend((LARGEST as u64 + 1).to_be_bytes());
        assert!(matches!(read_frame(&mut head), Read::Broken(TOO_LARGE)));
        let mut head = BytesMut::from(&[0x81, 127, 0xff, 0xff, 0xff, 0xff, 0, 0, 0, 0][..]);
        assert!(matches!(read_frame(&mut head), Read::Broken(TOO_LARGE)));
    }

    #[test]
    fn the_answer_to_a_key_is_that_of_the_standard() {
        assert_eq!(
            accept_for("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
    }

    #[tokio::test]
    async fn a_server_that_stops_reading_is_given_up() {
        let (to, mut server) = tokio::io::duplex(8);
        let (say, said) = mpsc::unbounded_channel();
        let talker = Talker(say);
        for _ in 0..3 {
            talker.text("x".repeat(100));
        }
        let writer = write(to, said, Duration::from_millis(50));
        assert!(timeout(Duration::from_secs(5), writer).await.is_ok());
        // Nothing takes what is said now, and the server sees the end after what fitted.
        assert!(talker.0.is_closed());
        let mut got = Vec::new();
        server.read_to_end(&mut got).await.unwrap();
        assert_eq!(got.len(), 8);
    }
}
