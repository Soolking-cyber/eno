//! A stand-in for the engine on this machine: it keeps what was posted and answers as told.

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    sync::{Arc, Mutex, PoisonError},
};

#[derive(Clone)]
pub struct Answer {
    /// `None`: the connection is closed without an answer.
    pub status: Option<u16>,
    pub body: Vec<u8>,
}

#[derive(Default)]
struct State {
    /// Each is used once, the last one for ever.
    answers: Vec<Answer>,
    /// The content type and the body of every request.
    posts: Vec<(String, String)>,
}

pub struct Engine {
    pub url: String,
    state: Arc<Mutex<State>>,
}

impl Engine {
    pub fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/indexnow", listener.local_addr().unwrap());
        let state: Arc<Mutex<State>> = Arc::default();
        let shared = Arc::clone(&state);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let (mut length, mut kind) = (0, String::new());
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                        break;
                    }
                    let lower = line.to_ascii_lowercase();
                    if let Some(value) = lower.strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap();
                    }
                    if let Some(value) = lower.strip_prefix("content-type:") {
                        kind = value.trim().to_owned();
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                let answer = {
                    let mut state = shared.lock().unwrap_or_else(PoisonError::into_inner);
                    state.posts.push((kind, String::from_utf8(body).unwrap()));
                    if state.answers.len() > 1 {
                        state.answers.remove(0)
                    } else {
                        state.answers[0].clone()
                    }
                };
                let Some(status) = answer.status else {
                    continue;
                };
                let body = if status == 204 {
                    Vec::new()
                } else {
                    answer.body
                };
                // A redirect names this server: one that is followed shows as a second post.
                let head = format!(
                    "HTTP/1.1 {status} X\r\nLocation: /again\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                // The caller may leave before a long body is written.
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
            }
        });
        Self { url, state }
    }

    pub fn answer(&self, answers: Vec<Answer>) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.answers = answers;
        state.posts.clear();
    }

    pub fn posts(&self) -> Vec<(String, String)> {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.posts.clone()
    }
}

/// A fixture of one case a line, packed.
pub fn cases(packed: &[u8]) -> Vec<serde_json::Value> {
    let mut text = String::new();
    flate2::read::GzDecoder::new(packed)
        .read_to_string(&mut text)
        .unwrap();
    // Where `slice` cut a letter in half, TypeScript has half a pair; a Rust text has U+FFFD there.
    text.lines()
        .map(|line| serde_json::from_str(&line.replace("\\ud83d\"", "\u{fffd}\"")).unwrap())
        .collect()
}

/// FNV-1a of the UTF-8 bytes, as the recordings shorten a long text.
pub fn fnv(text: &str) -> String {
    let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:x}")
}
