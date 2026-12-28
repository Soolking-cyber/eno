//! `src/lib/classroom/speech-local.ts`; unit `shared:lib/classroom#6`, note `shared-lib_classroom-6.md`.
//!
//! eno's own speech server: one line in an allowlisted voice, as MP3 or as it is made. There is no other service behind it, and the words
//! are never logged.

#![warn(unused, clippy::all, clippy::todo)]

use std::{
    pin::pin,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use axum::body::Bytes;
use eno_base::log::mask_string;
use eno_core::cx::{Config, Cx};
use eno_fetch::{Bounds, Call, Failure, Fetch, HangUp, Redirects, Reply};
use futures_util::{StreamExt, stream};
use js_compat::{
    number,
    text::{self, utf16_len, utf16_truncate},
};
use serde::Serialize;
use tokio::time::{Instant, sleep, sleep_until, timeout};
use tokio_util::sync::{CancellationToken, DropGuard};
use url::{Host, Url};

use crate::{
    azure_speech::{SpeechError, Stage},
    pace::{VoicePace, VoiceStyle},
    soniox_tts::{VoiceStream, stopped, whole_samples},
};

#[derive(Clone)]
pub struct LocalSpeechConfig {
    pub url: String,
    pub key: String,
}

/// Its secret must not reach a log.
impl std::fmt::Debug for LocalSpeechConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocalSpeechConfig").finish_non_exhaustive()
    }
}

/// The address last warned about, so that a wrong one is one line in the log and not one a request.
static REFUSED_URL: Mutex<String> = Mutex::new(String::new());

/// From `CLASSROOM_SPEECH_URL` (`http://eno-classroom-speech:8090` on the server) and `CLASSROOM_SPEECH_KEY`. None if either is missing or
/// the address is not a bare one of our own network: the classroom then has no voice.
#[must_use]
pub fn local_speech_config(config: &Config) -> Option<LocalSpeechConfig> {
    let set = |name| {
        config
            .get(name)
            .map(text::trim)
            .filter(|value| !value.is_empty())
    };
    let raw = set("CLASSROOM_SPEECH_URL")?;
    let key = set("CLASSROOM_SPEECH_KEY").filter(|key| utf16_len(key) >= 24)?;
    match internal_origin(raw) {
        Ok(url) => Some(LocalSpeechConfig {
            url,
            key: key.to_owned(),
        }),
        Err((why, host)) => {
            let mut refused = REFUSED_URL.lock().unwrap_or_else(PoisonError::into_inner);
            if *refused != raw {
                raw.clone_into(&mut refused);
                tracing::warn!(
                    why,
                    host = utf16_truncate(&mask_string(&host), 80),
                    "[classroom] CLASSROOM_SPEECH_URL ignored — speech is off"
                );
            }
            None
        }
    }
}

/// `scheme://host[:port]`, or why the address is refused and its host. Learner audio and the key travel in plain HTTP, so never a public
/// host. The host is judged as the URL parser writes it: `134744072` is 8.8.8.8.
fn internal_origin(raw: &str) -> Result<String, (&'static str, String)> {
    let url = Url::parse(raw).map_err(|_| ("unparsable", String::new()))?;
    let host = url.host_str().unwrap_or_default().to_owned();
    let bare = matches!(url.scheme(), "http" | "https")
        && url.username().is_empty()
        && url.password().is_none_or(str::is_empty)
        && url.path() == "/"
        && url.query().is_none_or(str::is_empty)
        && url.fragment().is_none_or(str::is_empty);
    if !bare {
        return Err(("not an origin", host));
    }
    let internal = match url.host() {
        // Exactly these: any other name could be looked up in the search domain of the machine.
        Some(Host::Domain(name)) => matches!(name, "eno-classroom-speech" | "localhost"),
        // 100.64/10 is for a tunnel to a second machine.
        Some(Host::Ipv4(ip)) => {
            let [a, b, ..] = ip.octets();
            ip.is_loopback() || ip.is_private() || (a == 100 && (64..128).contains(&b))
        }
        Some(Host::Ipv6(_)) | None => false,
    };
    if !internal {
        return Err(("not internal", host));
    }
    let port = url.port().map(|port| format!(":{port}"));
    Ok(format!(
        "{}://{host}{}",
        url.scheme(),
        port.unwrap_or_default()
    ))
}

/// A line's whole budget, its second try included.
pub const TTS_BUDGET: Duration = Duration::from_secs(10);
/// Within a streamed line, the longest wait for its next piece.
pub const TTS_STALL: Duration = Duration::from_secs(4);
/// A full server answers 503 at once: one short wait and one more try, for a whole line only with this much of the budget left.
const BUSY_RETRY: Duration = Duration::from_millis(400);
const RETRY_MIN_LEFT: Duration = Duration::from_secs(3);

/// Bounds TypeScript does not have. A line of 600 characters is about a minute: 0.5 MB as MP3, 3 MB as PCM.
const LARGEST: usize = 64 * 1024 * 1024;
const LONGEST: Duration = Duration::from_secs(600);

/// The server refuses a longer line.
pub const MAX_SPOKEN_CHARS: usize = 600;

/// The line cut at its last full sentence that fits, else at a word: spoken short beats not spoken at all.
#[must_use]
pub fn spoken_part(text: &str) -> String {
    // One unit past the cap, so that a sentence ending exactly at it is seen to end.
    let head: Vec<u16> = text.encode_utf16().take(MAX_SPOKEN_CHARS + 1).collect();
    if head.len() <= MAX_SPOKEN_CHARS {
        return text.to_owned();
    }
    let is = |unit: u16, set: &str| set.encode_utf16().any(|one| one == unit);
    let space =
        |unit: &u16| char::from_u32(u32::from(*unit)).is_some_and(js_compat::text::is_space);
    let sentence = (0..head.len())
        .filter(|&at| is(head[at], ".!?…"))
        .filter_map(|at| {
            let closing = head[at + 1..].iter().take_while(|&&u| is(u, "\"'”’)]"));
            let end = at + 1 + closing.count();
            (end <= MAX_SPOKEN_CHARS && head.get(end).is_none_or(space)).then_some(end)
        })
        .next_back();
    let body = &head[..MAX_SPOKEN_CHARS];
    let mut cut = sentence
        .or_else(|| body.iter().rposition(space).filter(|&at| at > 0))
        .unwrap_or(MAX_SPOKEN_CHARS);
    // Never half an emoji.
    if (0xd800..0xdc00).contains(&body[cut - 1]) {
        cut -= 1;
    }
    text::trim_end(&String::from_utf16_lossy(&body[..cut])).to_owned()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SynthOpts {
    /// None is true. False: no second try on a full server.
    pub busy_retry: Option<bool>,
    /// The voice guide's line: the server answers busy at once rather than queue it ahead of a lesson's.
    pub guide: bool,
}

#[derive(Serialize)]
struct Wish<'a> {
    text: String,
    voice: &'a str,
    /// By name: the server knows what each means.
    pace: &'static str,
    /// For a speech server from before the paces, which reads only this.
    rate: &'static str,
    loud: bool,
    gap_ms: u32,
}

/// The question for one line. Vietnamese has a route of its own: a server without it answers 404, never Vietnamese in an English voice.
fn wish(
    cfg: &LocalSpeechConfig,
    route: &str,
    text: &str,
    voice: &str,
    style: &VoiceStyle,
    opts: SynthOpts,
) -> Call {
    let language = match style.language.as_deref() {
        Some("vi") => "/vi",
        _ => "",
    };
    let (pace, rate) = match style.pace {
        VoicePace::Slowest => ("slowest", "slow"),
        VoicePace::Gentle => ("gentle", "slow"),
        VoicePace::Natural => ("natural", "natural"),
        VoicePace::Quick => ("quick", "natural"),
    };
    let call = Call::post(format!("{}{language}{route}", cfg.url))
        .json(&Wish {
            text: spoken_part(text),
            voice,
            pace,
            rate,
            loud: style.loud,
            gap_ms: style.gap_ms,
        })
        .secret("x-speech-key", &cfg.key)
        // The address was checked to be internal; a redirect could carry the words and the key elsewhere.
        .redirects(Redirects::Fail);
    if opts.guide {
        call.header("x-speech-class", "guide")
    } else {
        call
    }
}

const fn failed(status: u16) -> SpeechError {
    SpeechError {
        status,
        stage: Stage::Tts,
    }
}

/// The client for the speech server's address, made once: a new address means a new configuration.
fn client(cfg: &LocalSpeechConfig) -> Result<Fetch, SpeechError> {
    static LAST: Mutex<Option<(String, Fetch)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((url, fetch)) = last.as_ref()
        && *url == cfg.url
    {
        return Ok(fetch.clone());
    }
    let fetch = Fetch::inside(HangUp::Fails, &[&cfg.url]).map_err(|_| failed(502))?;
    *last = Some((cfg.url.clone(), fetch.clone()));
    Ok(fetch)
}

/// One line in `voice` (the server refuses one it does not know), whole, as MP3.
pub async fn synthesize(
    _cx: &Cx,
    cfg: &LocalSpeechConfig,
    text: &str,
    voice: &str,
    style: &VoiceStyle,
    opts: SynthOpts,
) -> Result<Vec<u8>, SpeechError> {
    whole(cfg, text, voice, style, opts).await
}

async fn whole(
    cfg: &LocalSpeechConfig,
    text: &str,
    voice: &str,
    style: &VoiceStyle,
    opts: SynthOpts,
) -> Result<Vec<u8>, SpeechError> {
    let deadline = Instant::now() + TTS_BUDGET;
    let left = || deadline.saturating_duration_since(Instant::now());
    let http = client(cfg)?;
    let call = wish(cfg, "/tts", text, voice, style, opts);
    let mut may_retry = opts.busy_retry != Some(false);
    let reply = loop {
        let bounds = Bounds::new(left().max(Duration::from_millis(1)), LARGEST);
        let answer = http.send(call.clone(), bounds).await;
        let reply = answer.map_err(|_| failed(502))?;
        if reply.ok() {
            break reply;
        }
        let status = reply.status();
        drop(reply);
        if status != 503 || !may_retry || left() < BUSY_RETRY + RETRY_MIN_LEFT {
            return Err(failed(status));
        }
        may_retry = false;
        sleep(BUSY_RETRY).await;
    };
    let kind = reply.header("content-type").unwrap_or_default();
    if !kind.starts_with("audio/mpeg") {
        return Err(failed(502));
    }
    let bytes = reply.bytes().await.map_err(|_| failed(502))?;
    if bytes.len() < 200 {
        return Err(failed(502));
    }
    Ok(bytes)
}

/// One line in `voice` as the server makes it: raw PCM16, mono, little-endian. [`TTS_BUDGET`] bounds the wait for the first piece,
/// [`TTS_STALL`] each later one. `cancel` stops it: the learner talked over the avatar.
pub async fn synthesize_stream(
    _cx: &Cx,
    cfg: &LocalSpeechConfig,
    text: &str,
    voice: &str,
    style: &VoiceStyle,
    cancel: Option<CancellationToken>,
    opts: &SynthOpts,
) -> Result<VoiceStream, SpeechError> {
    streamed(cfg, text, voice, style, cancel, *opts).await
}

async fn streamed(
    cfg: &LocalSpeechConfig,
    text: &str,
    voice: &str,
    style: &VoiceStyle,
    cancel: Option<CancellationToken>,
    opts: SynthOpts,
) -> Result<VoiceStream, SpeechError> {
    // Stopped before its turn: the server is never asked.
    if cancel.as_ref().is_some_and(CancellationToken::is_cancelled) {
        return Err(failed(502));
    }
    let first_by = Instant::now() + TTS_BUDGET;
    let http = client(cfg)?;
    let call = wish(cfg, "/tts/stream", text, voice, style, opts);
    let mut may_retry = opts.busy_retry != Some(false);
    let reply = loop {
        let answer = tokio::select! {
            biased;
            () = stopped(cancel.as_ref()) => Err(Failure::Timeout),
            () = sleep_until(first_by) => Err(Failure::Timeout),
            answer = http.send(call.clone(), Bounds::new(LONGEST, LARGEST)) => answer,
        };
        let reply = answer.map_err(|_| failed(502))?;
        if is_pcm(&reply) {
            break reply;
        }
        let status = reply.status();
        let ok = reply.ok();
        drop(reply);
        if status != 503 || !may_retry {
            return Err(failed(if ok { 502 } else { status }));
        }
        may_retry = false;
        sleep(BUSY_RETRY).await;
    };
    let rate = number::from_text(reply.header("x-sample-rate").unwrap_or_default());
    let rate = if rate.is_nan() || rate == 0.0 {
        24_000.0
    } else {
        rate
    };
    let pieces = Pieces::new(reply, cancel, first_by);
    let chunks = stream::unfold(Some((pieces, None)), |line| async move {
        let (mut pieces, mut carry) = line?;
        loop {
            match pieces.next().await {
                Ok(Some(piece)) => {
                    let sound = whole_samples(&mut carry, &piece);
                    if !sound.is_empty() {
                        return Some((Ok(Bytes::from(sound)), Some((pieces, carry))));
                    }
                }
                Ok(None) => return None,
                Err(error) => return Some((Err(error), None)),
            }
        }
    });
    Ok(VoiceStream {
        rate,
        chunks: chunks.boxed(),
        pause_ms: style.pause_ms,
        preroll_ms: None,
    })
}

/// `/^audio\/l16\b/i` on a good answer that may have a body. Anything else, a proxy's error page, is no voice at all.
fn is_pcm(reply: &Reply) -> bool {
    let kind = reply.header("content-type").unwrap_or_default().as_bytes();
    let (name, rest) = kind.split_at(kind.len().min(9));
    reply.ok()
        && !matches!(reply.status(), 204 | 205)
        && name.eq_ignore_ascii_case(b"audio/l16")
        && !rest
            .first()
            .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
}

/// The body of a streamed line. A task beside it lets go of the connection when the line is stopped or nobody has read its first piece in
/// time, also while nobody asks for more. Dropping it ends both.
struct Pieces {
    body: Arc<Mutex<Option<Reply>>>,
    cancel: Option<CancellationToken>,
    cut: CancellationToken,
    /// The first read has returned; from then on each has a limit of its own.
    heard: CancellationToken,
    _over: DropGuard,
}

fn held(body: &Mutex<Option<Reply>>) -> std::sync::MutexGuard<'_, Option<Reply>> {
    body.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Pieces {
    fn new(reply: Reply, cancel: Option<CancellationToken>, first_by: Instant) -> Self {
        let body = Arc::new(Mutex::new(Some(reply)));
        let [cut, heard, over] = std::array::from_fn(|_| CancellationToken::new());
        tokio::spawn({
            let (body, cancel) = (body.clone(), cancel.clone());
            let (cut, heard, over) = (cut.clone(), heard.clone(), over.clone());
            async move {
                tokio::select! {
                    () = over.cancelled() => return,
                    () = stopped(cancel.as_ref()) => {}
                    () = sleep_until(first_by), if !heard.is_cancelled() => {
                        if heard.is_cancelled() {
                            tokio::select! {
                                () = over.cancelled() => return,
                                () = stopped(cancel.as_ref()) => {}
                            }
                        }
                    }
                }
                cut.cancel();
                drop(held(&body).take());
            }
        });
        Self {
            body,
            cancel,
            cut,
            heard,
            _over: over.drop_guard(),
        }
    }

    fn is_stopped(&self) -> bool {
        self.cancel
            .as_ref()
            .is_some_and(CancellationToken::is_cancelled)
    }

    /// The next piece. A line that is stopped, late or cut off just ends; only one that falls silent has failed.
    async fn next(&mut self) -> Result<Option<Bytes>, SpeechError> {
        let Some(mut reply) = held(&self.body).take() else {
            return Ok(None);
        };
        let limit = if self.heard.is_cancelled() {
            TTS_STALL
        } else {
            LONGEST
        };
        let piece = {
            let mut read = pin!(timeout(limit, reply.chunk(LONGEST)));
            tokio::select! {
                biased;
                () = stopped(self.cancel.as_ref()) => return Ok(None),
                () = self.cut.cancelled() => return Ok(None),
                piece = &mut read => piece,
            }
        };
        self.heard.cancel();
        match piece {
            Err(_) if !self.is_stopped() => Err(failed(504)),
            Ok(Ok(Some(piece))) => {
                *held(&self.body) = Some(reply);
                if self.cut.is_cancelled() {
                    drop(held(&self.body).take());
                }
                Ok(Some(piece))
            }
            _ => Ok(None),
        }
    }
}

#[cfg(test)]
#[path = "speech_local_tests.rs"]
mod tests;
