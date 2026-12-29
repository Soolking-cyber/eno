//! `src/lib/classroom/voice-stt.ts`; unit `shared:lib/classroom#8`, note `shared-lib_classroom-8.md`.
//!
//! The words of an own-voice recording, heard by Soniox's real-time ears from this server. The recording is sent as fast as the socket takes
//! it (it is already whole). The words are never logged.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use eno_core::cx::Cx;
use eno_fetch::Fetch;
use eno_fetch::socket::{Message, Talker};
use js_compat::{json, text};
use serde::Serialize;
use serde_json::Value;
use tokio::time::timeout;

use crate::focus::collapse;
use crate::soniox::{SonioxConfig, SonioxError};

const OPEN: Duration = Duration::from_secs(6);
/// The whole check: a two-minute recording is heard in a few seconds when sent at once.
const HEAR: Duration = Duration::from_secs(45);
/// Half a second of 24 kHz PCM16 a frame.
const FRAME_BYTES: usize = 24_000;

#[derive(Serialize)]
struct Start<'a> {
    model: &'a str,
    audio_format: &'static str,
    sample_rate: u32,
    num_channels: u8,
    language_hints: [&'static str; 1],
}

/// Closes the socket however the hearing ends.
struct CloseAtTheEnd(Talker);

impl Drop for CloseAtTheEnd {
    fn drop(&mut self) {
        self.0.close();
    }
}

/// The words of a whole recording (PCM16, mono).
///
/// # Errors
/// 504 when Soniox does not open or answer in time, its own code when it refuses, else 502.
pub async fn transcribe_pcm(
    cx: &Cx,
    cfg: &SonioxConfig,
    pcm: &[u8],
    rate: u32,
) -> Result<String, SonioxError> {
    transcribe(&cx.fetch, cfg, pcm, rate, OPEN, HEAR).await
}

async fn transcribe(
    fetch: &Fetch,
    cfg: &SonioxConfig,
    pcm: &[u8],
    rate: u32,
    open: Duration,
    hear: Duration,
) -> Result<String, SonioxError> {
    let whole = async {
        let protocols = ["soniox-api-key", cfg.key.as_str()];
        let (talker, mut listener) = timeout(open, fetch.socket(cfg.ws, &protocols))
            .await
            .map_err(|_| SonioxError::new(504))?
            .map_err(|_| SonioxError::new(502))?;
        let talker = CloseAtTheEnd(talker);
        let start = Start {
            model: &cfg.model,
            audio_format: "pcm_s16le",
            sample_rate: rate,
            num_channels: 1,
            language_hints: ["en"],
        };
        let start = json::stringify(&start).map_err(|_| SonioxError::new(502))?;
        talker.0.text(start);
        for frame in pcm.chunks(FRAME_BYTES) {
            talker.0.binary(frame.to_vec());
        }
        // The end: an empty text frame (an empty binary one is only an empty chunk).
        talker.0.text(String::new());
        let mut words = String::new();
        loop {
            match listener.next().await {
                // A close or a broken socket before `finished` is no answer.
                None => return Err(SonioxError::new(502)),
                Some(Message::Text(message)) => {
                    if read(&message, &mut words)? {
                        return Ok(text::trim(&collapse(&words)).to_owned());
                    }
                }
                // Read as `[object ArrayBuffer]` by TypeScript, which is no JSON.
                Some(Message::Binary(_)) => {}
            }
        }
    };
    timeout(hear, whole)
        .await
        .map_err(|_| SonioxError::new(504))?
}

/// Takes the final words of one message; true when it says that all is heard. What cannot be read is ignored.
fn read(message: &str, words: &mut String) -> Result<bool, SonioxError> {
    let Ok(message) = json::parse(message) else {
        return Ok(false);
    };
    if let Some(code) = message.get("error_code") {
        let status = code.as_f64().filter(|c| (400.0..600.0).contains(c));
        return Err(SonioxError::new(status.map_or(502, |c| c as u16)));
    }
    match message.get("tokens") {
        None | Some(Value::Null | Value::String(_)) => {}
        Some(Value::Array(tokens)) => {
            for token in tokens {
                let is_final = token.get("is_final") == Some(&Value::Bool(true));
                match token.get("text").and_then(Value::as_str) {
                    Some(word) if is_final && !is_marker(word) => words.push_str(word),
                    _ => {}
                }
            }
        }
        // TypeScript throws inside its handler on tokens it cannot walk: the message is lost.
        Some(_) => return Ok(false),
    }
    Ok(message.get("finished") == Some(&Value::Bool(true)))
}

/// `<end>` and `<fin>` are not words: `/^<\w+>$/`.
fn is_marker(word: &str) -> bool {
    word.strip_prefix('<')
        .and_then(|rest| rest.strip_suffix('>'))
        .is_some_and(|name| {
            !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use eno_fetch::HangUp;
    use js_compat::base64;
    use serde_json::json;
    use sha1::{Digest, Sha1};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};
    use tokio::sync::oneshot;

    use super::*;

    async fn client_frame(from: &mut TcpStream) -> Option<(u8, Vec<u8>)> {
        let first = from.read_u8().await.ok()?;
        let second = from.read_u8().await.ok()?;
        let size = match second & 0x7f {
            126 => usize::from(from.read_u16().await.ok()?),
            127 => usize::try_from(from.read_u64().await.ok()?).unwrap(),
            size => usize::from(size),
        };
        let mut mask = [0; 4];
        from.read_exact(&mut mask).await.ok()?;
        let mut body = vec![0; size];
        from.read_exact(&mut body).await.ok()?;
        for (b, m) in body.iter_mut().zip(mask.iter().cycle()) {
            *b ^= m;
        }
        Some((first & 0x0f, body))
    }

    fn server_frame(first: u8, body: &[u8]) -> Vec<u8> {
        let mut frame = vec![first];
        if body.len() < 126 {
            frame.push(u8::try_from(body.len()).unwrap());
        } else {
            frame.push(126);
            frame.extend(u16::try_from(body.len()).unwrap().to_be_bytes());
        }
        frame.extend(body);
        frame
    }

    struct Heard {
        head: String,
        sent: Vec<serde_json::Value>,
    }

    /// Opens, reads the audio up to the empty text frame, then plays the script. An empty script stays silent.
    async fn server(script: Vec<serde_json::Value>) -> (String, oneshot::Receiver<Heard>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = listener.local_addr().unwrap();
        let (tell, told) = oneshot::channel();
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut asked = Vec::new();
            while !asked.ends_with(b"\r\n\r\n") {
                assert_ne!(stream.read_buf(&mut asked).await.unwrap(), 0);
            }
            let head = String::from_utf8(asked).unwrap();
            let key = head
                .lines()
                .find_map(|l| l.strip_prefix("sec-websocket-key: "))
                .unwrap();
            let mut hash = Sha1::new();
            hash.update(key);
            hash.update("258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
            let accept = base64::encode(&hash.finalize());
            let answer = format!(
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\nSec-WebSocket-Protocol: soniox-api-key\r\n\r\n"
            );
            stream.write_all(answer.as_bytes()).await.unwrap();
            let mut sent = Vec::new();
            while let Some((kind, body)) = client_frame(&mut stream).await {
                let last = kind == 1 && body.is_empty();
                sent.push(if kind == 1 {
                    json!(String::from_utf8(body).unwrap())
                } else {
                    json!(body.len())
                });
                if last {
                    break;
                }
            }
            let _ = tell.send(Heard { head, sent });
            for step in &script {
                let frame = if let Some(text) = step.as_str() {
                    server_frame(0x81, text.as_bytes())
                } else if step["close"] == true {
                    server_frame(0x88, b"")
                } else {
                    // A frame with a reserved bit: the socket errs.
                    server_frame(0xc1, b"x")
                };
                if stream.write_all(&frame).await.is_err() {
                    break;
                }
            }
            while client_frame(&mut stream).await.is_some() {}
        });
        (format!("ws://{at}/x"), told)
    }

    fn config(url: String) -> (Fetch, SonioxConfig) {
        let base = url.trim_end_matches("/x").replace("ws://", "http://");
        let fetch = Fetch::inside(HangUp::Fails, &[&base]).unwrap();
        let cfg = SonioxConfig {
            key: "KEY".to_owned(),
            rest: "http://127.0.0.1:9",
            ws: Box::leak(url.into_boxed_str()),
            model: "stt-rt-v6".to_owned(),
            tts: "ws://127.0.0.1:9",
            tts_model: "x".to_owned(),
        };
        (fetch, cfg)
    }

    #[tokio::test]
    async fn as_the_typescript_hears() {
        let mut seen = 0;
        for line in include_str!("../tests/fixtures/shared-lib_classroom-8-voice.jsonl").lines() {
            let case = json::parse(line).unwrap();
            let (url, told) = server(case["script"].as_array().unwrap().clone()).await;
            let (fetch, cfg) = config(url);
            let pcm = vec![0; usize::try_from(case["length"].as_u64().unwrap()).unwrap()];
            let rate = u32::try_from(case["rate"].as_u64().unwrap()).unwrap();
            let got = transcribe(&fetch, &cfg, &pcm, rate, OPEN, HEAR).await;
            let got = match got {
                Ok(words) => json!({ "ok": words }),
                Err(error) => json!({ "status": error.status }),
            };
            let mut want = case["out"].clone();
            // A status of 599.5 is kept by TypeScript; here it is a whole number.
            if want["status"] == json!(599.5) {
                want["status"] = json!(599);
            }
            assert_eq!(got, want, "{line}");
            let heard = told.await.unwrap();
            assert_eq!(json!(heard.sent), case["sent"], "{line}");
            assert!(
                heard
                    .head
                    .contains("sec-websocket-protocol: soniox-api-key, KEY\r\n")
            );
            seen += 1;
        }
        assert!(seen >= 17, "{seen}");
    }

    #[tokio::test]
    async fn silence_and_a_closed_door_end_the_wait() {
        let (url, _told) = server(Vec::new()).await;
        let (fetch, cfg) = config(url);
        let short = Duration::from_millis(100);
        let got = transcribe(&fetch, &cfg, &[0; 4], 24_000, OPEN, short).await;
        assert_eq!(got.unwrap_err().status, 504);
        let nobody = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}/x", nobody.local_addr().unwrap());
        let (fetch, cfg) = config(url);
        // Accepted by the system, never answered: the time to open runs out.
        let got = transcribe(&fetch, &cfg, &[], 24_000, short, HEAR).await;
        assert_eq!(got.unwrap_err().status, 504);
        drop(nobody);
        let got = transcribe(&fetch, &cfg, &[], 24_000, OPEN, HEAR).await;
        assert_eq!(got.unwrap_err().status, 502);
    }
}
