//! Our own mail server, for the moments when Resend is down. One message, one connection, always encrypted.

use std::{
    fmt, io,
    sync::{Arc, OnceLock},
    time::Duration,
};

use js_compat::base64;
use rustls_platform_verifier::BuilderVerifierExt;
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::TcpStream,
    time::timeout,
};
use tokio_rustls::{
    TlsConnector,
    client::TlsStream,
    rustls::{ClientConfig, crypto::aws_lc_rs, pki_types::ServerName},
};

use super::mime::Envelope;

/// To connect, and again until the server has greeted.
const CONNECT: Duration = Duration::from_secs(5);
/// The longest silence afterwards.
const IDLE: Duration = Duration::from_secs(15);
/// What nodemailer calls itself on a machine whose name has no dot, as in our containers.
const NAME: &str = "[127.0.0.1]";
/// No honest reply is longer.
const LONGEST_REPLY: usize = 64 * 1024;

#[derive(Clone)]
pub(super) struct Relay {
    pub(super) host: String,
    /// `None` for a number that is no port.
    pub(super) port: Option<u16>,
    /// Encrypted from the first byte, otherwise STARTTLS. ⛔ Without either nothing is sent, the password least of all.
    pub(super) implicit_tls: bool,
    pub(super) user: String,
    pub(super) pass: String,
    /// `None`: the authorities the system trusts.
    pub(super) tls: Option<Arc<ClientConfig>>,
}

/// Where a delivery stopped, in nodemailer's words, and the server's number if it answered. No text of the server: it can name a person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Stopped {
    pub(super) step: &'static str,
    pub(super) code: Option<u16>,
}

impl fmt::Display for Stopped {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.code {
            Some(code) => write!(f, "{} {code}", self.step),
            None => f.write_str(self.step),
        }
    }
}

const fn at(step: &'static str) -> Stopped {
    Stopped { step, code: None }
}

/// Reading the system's authorities takes a moment, so once.
fn system_tls() -> Option<Arc<ClientConfig>> {
    static TLS: OnceLock<Option<Arc<ClientConfig>>> = OnceLock::new();
    let build = || {
        let provider = Arc::new(aws_lc_rs::default_provider());
        let builder = ClientConfig::builder_with_provider(provider);
        let builder = builder.with_safe_default_protocol_versions().ok()?;
        let builder = builder.with_platform_verifier().ok()?;
        Some(Arc::new(builder.with_no_client_auth()))
    };
    TLS.get_or_init(build).clone()
}

impl Relay {
    pub(super) async fn deliver(&self, mail: &Envelope) -> Result<(), Stopped> {
        let port = self.port.ok_or(at("CONN"))?;
        let tcp = TcpStream::connect((self.host.as_str(), port));
        let tcp = within(CONNECT, "CONN", tcp).await?;
        if self.implicit_tls {
            let mut session = Session::new(self.encrypt(tcp, "CONN").await?);
            session.answer("CONN", CONNECT, 2).await?;
            session.send(self, mail).await
        } else {
            let mut session = Session::new(tcp);
            session.answer("CONN", CONNECT, 2).await?;
            session.command("EHLO", &format!("EHLO {NAME}"), 2).await?;
            session.command("STARTTLS", "STARTTLS", 2).await?;
            // ⛔ Words that came before the encryption can be anybody's.
            if !session.unread.is_empty() {
                return Err(at("STARTTLS"));
            }
            let stream = self.encrypt(session.stream, "STARTTLS").await?;
            Session::new(stream).send(self, mail).await
        }
    }

    async fn encrypt(
        &self,
        tcp: TcpStream,
        step: &'static str,
    ) -> Result<TlsStream<TcpStream>, Stopped> {
        let tls = self.tls.clone().or_else(system_tls).ok_or(at(step))?;
        let host = ServerName::try_from(self.host.clone()).map_err(|_| at(step))?;
        within(CONNECT, step, TlsConnector::from(tls).connect(host, tcp)).await
    }
}

async fn within<T>(
    limit: Duration,
    step: &'static str,
    work: impl Future<Output = io::Result<T>>,
) -> Result<T, Stopped> {
    match timeout(limit, work).await {
        Ok(Ok(done)) => Ok(done),
        Ok(Err(_)) | Err(_) => Err(at(step)),
    }
}

struct Session<S> {
    stream: S,
    unread: Vec<u8>,
}

impl<S: AsyncRead + AsyncWrite + Unpin> Session<S> {
    const fn new(stream: S) -> Self {
        let unread = Vec::new();
        Self { stream, unread }
    }

    /// From the greeting inside the encryption to the server's yes.
    async fn send(&mut self, relay: &Relay, mail: &Envelope) -> Result<(), Stopped> {
        let offers = self.command("EHLO", &format!("EHLO {NAME}"), 2).await?;
        let (user, pass) = (&relay.user, &relay.pass);
        match login(&offers) {
            Some(Login::Plain) => {
                let word = base64::encode(format!("\0{user}\0{pass}").as_bytes());
                self.command("AUTH PLAIN", &format!("AUTH PLAIN {word}"), 2)
                    .await?;
            }
            Some(Login::Login) => {
                self.command("AUTH LOGIN", "AUTH LOGIN", 3).await?;
                self.command("AUTH LOGIN", &base64::encode(user.as_bytes()), 3)
                    .await?;
                self.command("AUTH LOGIN", &base64::encode(pass.as_bytes()), 2)
                    .await?;
            }
            None => return Err(at("AUTH")),
        }
        self.command("MAIL FROM", &format!("MAIL FROM:<{}>", mail.from), 2)
            .await?;
        self.command("RCPT TO", &format!("RCPT TO:<{}>", mail.to), 2)
            .await?;
        self.command("DATA", "DATA", 3).await?;
        self.write("DATA", stuffed(&mail.message).as_bytes())
            .await?;
        self.answer("DATA", IDLE, 2).await?;
        // The message is delivered, whatever becomes of the goodbye.
        let _ = self.write("QUIT", b"QUIT\r\n").await;
        Ok(())
    }

    /// Sends a line and wants an answer that begins with the digit `wanted`.
    async fn command(
        &mut self,
        step: &'static str,
        line: &str,
        wanted: u16,
    ) -> Result<Vec<String>, Stopped> {
        self.write(step, format!("{line}\r\n").as_bytes()).await?;
        self.answer(step, IDLE, wanted).await
    }

    async fn write(&mut self, step: &'static str, bytes: &[u8]) -> Result<(), Stopped> {
        for piece in bytes.chunks(16 * 1024) {
            within(IDLE, step, self.stream.write_all(piece)).await?;
        }
        within(IDLE, step, self.stream.flush()).await
    }

    /// The lines of one reply, without their numbers.
    async fn answer(
        &mut self,
        step: &'static str,
        idle: Duration,
        wanted: u16,
    ) -> Result<Vec<String>, Stopped> {
        let mut lines = Vec::new();
        let mut size = 0;
        loop {
            let line = self.line(step, idle).await?;
            size += line.len();
            let code = line.get(..3).and_then(|code| code.parse::<u16>().ok());
            let Some(code) = code.filter(|_| size <= LONGEST_REPLY) else {
                return Err(at(step));
            };
            lines.push(line.get(4..).unwrap_or_default().trim().to_owned());
            if line.as_bytes().get(3) == Some(&b'-') {
                continue;
            }
            return if code / 100 == wanted {
                Ok(lines)
            } else {
                let code = Some(code);
                Err(Stopped { step, code })
            };
        }
    }

    async fn line(&mut self, step: &'static str, idle: Duration) -> Result<String, Stopped> {
        loop {
            if let Some(end) = self.unread.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = self.unread.drain(..=end).collect();
                return Ok(String::from_utf8_lossy(&line).trim_end().to_owned());
            }
            let mut piece = [0; 4096];
            let size = within(idle, step, self.stream.read(&mut piece)).await?;
            if size == 0 || self.unread.len() > LONGEST_REPLY {
                return Err(at(step));
            }
            self.unread.extend_from_slice(&piece[..size]);
        }
    }
}

enum Login {
    Plain,
    Login,
}

/// As nodemailer chooses; a server that names no way at all is asked with PLAIN.
fn login(offers: &[String]) -> Option<Login> {
    let ways: Vec<String> = offers
        .iter()
        .map(|line| line.to_ascii_uppercase())
        .filter_map(|line| {
            line.strip_prefix("AUTH")?
                .strip_prefix([' ', '='])
                .map(str::to_owned)
        })
        .flat_map(|ways| {
            ways.split([' ', '='])
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .collect();
    let offers = |way: &str| ways.iter().any(|offered| offered == way);
    if offers("PLAIN") {
        Some(Login::Plain)
    } else if offers("LOGIN") {
        Some(Login::Login)
    } else {
        ways.is_empty().then_some(Login::Plain)
    }
}

/// A line that is a single dot would end the message: every dot at the start of a line is doubled.
fn stuffed(message: &str) -> String {
    let message = message.strip_suffix("\r\n").unwrap_or(message);
    let first = if message.starts_with('.') { "." } else { "" };
    format!("{first}{}\r\n.\r\n", message.replace("\r\n.", "\r\n.."))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(super) mod tests {
    use std::sync::Mutex;

    use tokio::net::TcpListener;
    use tokio_rustls::{
        TlsAcceptor,
        rustls::{
            RootCertStore, ServerConfig,
            pki_types::{CertificateDer, PrivatePkcs8KeyDer},
        },
    };

    use super::*;

    const CA: &[u8] = include_bytes!("../../tests/fixtures/shared-lib-30-localhost-ca.der");
    const CERTIFICATE: &[u8] = include_bytes!("../../tests/fixtures/shared-lib-30-localhost.der");
    /// Of this test's own certificate for localhost, good for nothing else.
    const KEY: &[u8] = include_bytes!("../../tests/fixtures/shared-lib-30-localhost-key.der");

    #[derive(Clone, Default)]
    pub(in super::super) struct Script {
        pub(in super::super) implicit_tls: bool,
        pub(in super::super) auth: &'static str,
        /// The command that is refused with 550.
        pub(in super::super) refuses: &'static str,
        /// More words in the packet that agrees to STARTTLS.
        pub(in super::super) injects: bool,
    }

    /// The lines a server got, encrypted or not.
    pub(in super::super) type Heard = Arc<Mutex<Vec<String>>>;

    async fn talk<T: AsyncRead + AsyncWrite + Unpin>(
        stream: T,
        script: &Script,
        heard: &Heard,
        greet: bool,
    ) -> Option<T> {
        let mut session = Session::new(stream);
        if greet {
            session.write("", b"220 localhost\r\n").await.ok()?;
        }
        let mut data = false;
        while let Ok(line) = session.line("", IDLE).await {
            heard.lock().unwrap().push(line.clone());
            if data {
                data = line != ".";
                if data {
                    continue;
                }
            }
            let word = line.split([' ', ':']).next().unwrap_or_default();
            let answer = match word {
                word if !script.refuses.is_empty() && line.starts_with(script.refuses) => {
                    format!("550 no {word}\r\n")
                }
                "EHLO" => format!("250-localhost\r\n250-SIZE 100\r\n250 {}\r\n", script.auth),
                "STARTTLS" => {
                    let more = if script.injects {
                        "250 AUTH PLAIN\r\n"
                    } else {
                        ""
                    };
                    session
                        .write("", format!("220 go\r\n{more}").as_bytes())
                        .await
                        .ok()?;
                    return Some(session.stream);
                }
                "DATA" => {
                    data = true;
                    "354 go\r\n".to_owned()
                }
                "AUTH" if line == "AUTH LOGIN" => {
                    session.write("", b"334 VXNlcm5hbWU6\r\n").await.ok()?;
                    let user = session.line("", IDLE).await.ok()?;
                    session.write("", b"334 UGFzc3dvcmQ6\r\n").await.ok()?;
                    let pass = session.line("", IDLE).await.ok()?;
                    heard.lock().unwrap().extend([user, pass]);
                    "235 ok\r\n".to_owned()
                }
                "QUIT" => return None,
                _ => "250 ok\r\n".to_owned(),
            };
            session.write("", answer.as_bytes()).await.ok()?;
        }
        None
    }

    /// A mail server on this machine, and the relay that trusts it.
    pub(in super::super) async fn server(script: Script) -> (Relay, Heard) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let provider = Arc::new(aws_lc_rs::default_provider());
        let mut roots = RootCertStore::empty();
        roots.add(CertificateDer::from(CA)).unwrap();
        let trust = ClientConfig::builder_with_provider(provider.clone())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        let relay = Relay {
            host: "localhost".into(),
            port: Some(listener.local_addr().unwrap().port()),
            implicit_tls: script.implicit_tls,
            user: "no-reply@eno.vn".into(),
            pass: "pw".into(),
            tls: Some(Arc::new(trust)),
        };
        let key = PrivatePkcs8KeyDer::from(KEY).into();
        let identity = ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![CertificateDer::from(CERTIFICATE)], key)
            .unwrap();
        let acceptor = TlsAcceptor::from(Arc::new(identity));
        let heard = Heard::default();
        let kept = heard.clone();
        tokio::spawn(async move {
            while let Ok((mut tcp, _)) = listener.accept().await {
                if !script.implicit_tls {
                    let Some(open) = talk(tcp, &script, &kept, true).await else {
                        continue;
                    };
                    tcp = open;
                }
                kept.lock().unwrap().push("(TLS)".into());
                if let Ok(stream) = acceptor.accept(tcp).await {
                    talk(stream, &script, &kept, script.implicit_tls).await;
                }
            }
        });
        (relay, heard)
    }

    fn mail() -> Envelope {
        Envelope {
            from: "no-reply@eno.vn".into(),
            to: "u@example.com".into(),
            message: "Subject: s\r\n\r\n.\r\n..a\r\nb\r\n".into(),
        }
    }

    const PLAIN: &str = "AUTH PLAIN AG5vLXJlcGx5QGVuby52bgBwdw==";
    const TAIL: [&str; 10] = [
        "MAIL FROM:<no-reply@eno.vn>",
        "RCPT TO:<u@example.com>",
        "DATA",
        "Subject: s",
        "",
        "..",
        "...a",
        "b",
        ".",
        "QUIT",
    ];

    async fn heard_all(heard: &Heard) -> Vec<String> {
        // The goodbye is not waited for.
        for _ in 0..100 {
            if heard
                .lock()
                .unwrap()
                .last()
                .is_some_and(|line| line == "QUIT")
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        heard.lock().unwrap().clone()
    }

    #[tokio::test]
    async fn a_message_goes_out_encrypted() {
        let ehlo = "EHLO [127.0.0.1]";
        let login = ["AUTH LOGIN", "bm8tcmVwbHlAZW5vLnZu", "cHc="];
        for (implicit_tls, auth, words) in [
            (true, "AUTH LOGIN PLAIN", vec![PLAIN]),
            (false, "AUTH LOGIN PLAIN", vec![PLAIN]),
            (false, "AUTH=LOGIN", login.to_vec()),
            (true, "8BITMIME", vec![PLAIN]),
        ] {
            let script = Script {
                implicit_tls,
                auth,
                ..Script::default()
            };
            let (relay, heard) = server(script).await;
            assert_eq!(relay.deliver(&mail()).await, Ok(()));
            let mut expected = if implicit_tls {
                vec![]
            } else {
                vec![ehlo, "STARTTLS"]
            };
            expected.extend(["(TLS)", ehlo]);
            expected.extend(words);
            expected.extend(TAIL);
            assert_eq!(heard_all(&heard).await, expected);
        }
    }

    #[tokio::test]
    async fn a_refusal_names_the_step() {
        for (refuses, step) in [
            ("EHLO", "EHLO"),
            ("STARTTLS", "STARTTLS"),
            ("AUTH", "AUTH PLAIN"),
            ("MAIL", "MAIL FROM"),
            ("RCPT", "RCPT TO"),
            ("DATA", "DATA"),
            (".", "DATA"),
        ] {
            let (relay, _) = server(Script {
                refuses,
                ..Script::default()
            })
            .await;
            let code = Some(550);
            assert_eq!(relay.deliver(&mail()).await, Err(Stopped { step, code }));
        }
        let (relay, _) = server(Script {
            auth: "AUTH CRAM-MD5",
            ..Script::default()
        })
        .await;
        assert_eq!(relay.deliver(&mail()).await, Err(at("AUTH")));
        let relay = Relay {
            port: None,
            ..relay
        };
        assert_eq!(relay.deliver(&mail()).await, Err(at("CONN")));
    }

    #[tokio::test]
    async fn a_server_that_cannot_prove_its_name_gets_no_password() {
        for implicit_tls in [true, false] {
            let step = if implicit_tls { "CONN" } else { "STARTTLS" };
            let (mut relay, heard) = server(Script {
                implicit_tls,
                ..Script::default()
            })
            .await;
            relay.tls = None;
            assert_eq!(relay.deliver(&mail()).await, Err(at(step)));
            assert!(
                !heard
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|line| line.contains("AUTH"))
            );
        }
        let (relay, heard) = server(Script {
            injects: true,
            ..Script::default()
        })
        .await;
        assert_eq!(relay.deliver(&mail()).await, Err(at("STARTTLS")));
        assert!(
            !heard
                .lock()
                .unwrap()
                .iter()
                .any(|line| line.contains("AUTH"))
        );
    }
}
