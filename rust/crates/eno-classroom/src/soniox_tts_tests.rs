#![allow(clippy::unwrap_used)]

use futures_util::future::join_all;
use serde_json::json;
use sha1::{Digest, Sha1};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt, ReadHalf, WriteHalf},
    net::{TcpListener, TcpStream},
};

use super::*;
use crate::soniox::tests::{TEXT, TOGETHER, bytes, lines, soniox_at, style};

const LINES: &str = include_str!("../tests/fixtures/speech-lines.jsonl");

#[test]
fn a_childs_voice_is_louder_as_in_typescript() {
    let every: Vec<u8> = (i16::MIN..=i16::MAX)
        .flat_map(i16::to_le_bytes)
        .chain([9])
        .collect();
    let loud = louder(&every);
    let sum = loud.iter().fold(0xcbf2_9ce4_8422_2325_u64, |sum, &b| {
        (sum ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    });
    let mut read = 0;
    for case in lines(TEXT) {
        if let Some(all) = case.get("louder_fnv") {
            assert_eq!(all, format!("{sum:x}").as_str());
            assert_eq!(case["size"], loud.len());
        } else if let Some(sample) = case["louder"].as_i64() {
            let sample = i16::try_from(sample).unwrap().to_le_bytes();
            assert_eq!(case["is"], louder_samples(&sample)[0]);
        } else {
            continue;
        }
        read += 1;
    }
    assert_eq!(read, 13);
}

#[test]
fn a_refused_line_has_the_status_of_an_error() {
    for (code, status) in [
        (json!(404), 404),
        (json!(599.0), 599),
        (json!(450.5), 502),
        (json!(1e9), 502),
        (json!("404"), 502),
    ] {
        assert_eq!(status_of(&code), status);
    }
}

/// What the server saw of one socket, as `oracle/tts.ts` writes it down.
#[derive(Default)]
struct Seen {
    said: Vec<Value>,
    kept: bool,
    end: Option<&'static str>,
}

type AllSeen = Arc<Mutex<Vec<Seen>>>;

/// The scripted server of `oracle/tts.ts`.
async fn server(case: &Value) -> (String, AllSeen) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/tts", listener.local_addr().unwrap());
    let seen = AllSeen::default();
    let (case, all) = (case.clone(), seen.clone());
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let at = {
                let mut all = all.lock().unwrap();
                all.push(Seen::default());
                all.len() - 1
            };
            tokio::spawn(socket(stream, case.clone(), all.clone(), at));
        }
    });
    (url, seen)
}

async fn socket(stream: TcpStream, case: Value, all: AllSeen, at: usize) {
    let (mut from, mut to) = tokio::io::split(stream);
    let mut asked = Vec::new();
    while !asked.ends_with(b"\r\n\r\n") {
        assert_ne!(from.read_buf(&mut asked).await.unwrap(), 0);
    }
    let asked = String::from_utf8(asked).unwrap();
    let protocols = format!("soniox-api-key, {}", "k".repeat(40));
    assert!(asked.contains(&protocols));
    let end = |who| {
        all.lock().unwrap()[at].end.get_or_insert(who);
    };
    if case["head"] != "hold" {
        sleep(Duration::from_millis(case["open"].as_u64().unwrap_or(0))).await;
    }
    match case["head"].as_str() {
        Some("hold") => {
            let _ = from.read(&mut [0]).await;
            return end("client");
        }
        Some("hang up") => return end("client"),
        Some("refuse") => {
            let answer = b"HTTP/1.1 401 No\r\nContent-Length: 0\r\n\r\n";
            to.write_all(answer).await.unwrap();
            return end("client");
        }
        _ => {}
    }
    let key = asked
        .lines()
        .find_map(|line| line.strip_prefix("sec-websocket-key: "));
    let mut hash = Sha1::new();
    hash.update(key.unwrap());
    hash.update("258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
    let accept = base64::encode(&hash.finalize());
    let answer = format!(
        "HTTP/1.1 101 S\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Protocol: soniox-api-key\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
    );
    if to.write_all(answer.as_bytes()).await.is_err() {
        return end("client");
    }
    let to = Arc::new(tokio::sync::Mutex::new(to));
    let closed = CancellationToken::new();
    loop {
        let message = tokio::select! {
            message = client_says(&mut from) => message,
            () = closed.cancelled() => return end("server"),
        };
        let Some(text) = message else {
            return end("client");
        };
        if text == r#"{"keep_alive":true}"# {
            all.lock().unwrap()[at].kept = true;
            continue;
        }
        all.lock().unwrap()[at].said.push(json!(text));
        let message: Value = serde_json::from_str(&text).unwrap();
        if message.get("text_end").is_some() {
            let id = message["stream_id"].as_str().unwrap().to_owned();
            let nth: usize = id[1..].parse().unwrap();
            let steps = case["play"][nth - 1].as_array();
            let steps = steps.cloned().unwrap_or_default();
            tokio::spawn(play(steps, id, to.clone(), closed.clone()));
        }
    }
}

async fn play(
    steps: Vec<Value>,
    id: String,
    to: Arc<tokio::sync::Mutex<WriteHalf<TcpStream>>>,
    closed: CancellationToken,
) {
    for step in steps {
        sleep(Duration::from_millis(step[0].as_u64().unwrap())).await;
        let text = step[1].as_str().unwrap();
        let mut to = to.lock().await;
        if matches!(text, "DROP" | "CLOSE") {
            closed.cancel();
            if text == "CLOSE" {
                to.write_all(&[0x88, 0]).await.unwrap();
            }
            let _ = to.shutdown().await;
            return;
        }
        let (first, text) = match text.strip_prefix("b:") {
            Some(text) => (0x82, text),
            None => (0x81, text),
        };
        let text = text.replace('$', &id);
        let mut frame = vec![first];
        match u8::try_from(text.len()) {
            Ok(size @ 0..126) => frame.push(size),
            _ => {
                frame.push(126);
                frame.extend(u16::try_from(text.len()).unwrap().to_be_bytes());
            }
        }
        frame.extend(text.as_bytes());
        if to.write_all(&frame).await.is_err() {
            return;
        }
    }
}

/// The next text of the client; None when it closes.
async fn client_says(from: &mut ReadHalf<TcpStream>) -> Option<String> {
    loop {
        let kind = from.read_u8().await.ok()? & 15;
        let size = match from.read_u8().await.ok()? & 127 {
            126 => usize::from(from.read_u16().await.ok()?),
            size => usize::from(size),
        };
        let mut mask = [0; 4];
        from.read_exact(&mut mask).await.ok()?;
        let mut body = vec![0; size];
        from.read_exact(&mut body).await.ok()?;
        let plain = body.iter().zip(mask.iter().cycle()).map(|(b, m)| b ^ m);
        match kind {
            1 => return Some(String::from_utf8(plain.collect()).unwrap()),
            8 => return None,
            _ => {}
        }
    }
}

fn letters(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| char::from(b)).collect()
}

async fn say(pool: &Pool, http: &Fetch, cfg: &SonioxConfig, ask: &Value, hurry: u32) -> Value {
    let ms = |name: &str| ask[name].as_u64().map(Duration::from_millis);
    sleep(ms("at").unwrap_or_default()).await;
    let cancel = CancellationToken::new();
    match ms("cancel") {
        Some(Duration::ZERO) => cancel.cancel(),
        Some(after) => {
            let cancel = cancel.clone();
            tokio::spawn(async move {
                sleep(after).await;
                cancel.cancel();
            });
        }
        None => {}
    }
    let natural = json!({ "pace": "natural", "loud": false, "gapMs": 120, "pauseMs": 80 });
    let style = style(ask.get("style").unwrap_or(&natural));
    let line = (
        ask["text"].as_str().unwrap_or("Hi."),
        ask["voice"].as_str().unwrap_or("Grace"),
        &style,
    );
    let limit = ms("limit").unwrap_or(TTS_BUDGET) / hurry;
    if ask["kind"] == "line" {
        return match pool.speak_line(http, cfg, line, limit).await {
            Ok(sound) if style.loud => {
                let samples = louder_samples(&sound);
                let samples: Vec<u8> = samples.into_iter().flat_map(i16::to_le_bytes).collect();
                json!({ "ok": letters(&samples) })
            }
            Ok(sound) => json!({ "ok": letters(&sound) }),
            Err(error) => json!({ "err": error.status }),
        };
    }
    let spoken = pool
        .speak_stream(http, cfg, line, Some(cancel), limit)
        .await;
    let mut spoken = match spoken {
        Ok(spoken) => spoken,
        Err(error) => return json!({ "err": error.status }),
    };
    assert!(spoken.preroll_ms.is_none());
    let mut out = json!({ "rate": spoken.rate as u32, "pause": spoken.pause_ms });
    sleep(ms("pull").unwrap_or_default()).await;
    let mut got = Vec::new();
    while let Some(piece) = spoken.chunks.next().await {
        match piece {
            Ok(piece) => got.push(letters(&piece)),
            Err(error) => out["then"] = json!(error.status),
        }
        if ask["take"] == got.len() {
            break;
        }
    }
    out["ok"] = json!(got);
    out
}

async fn run(case: Value) {
    let name = &case["name"];
    let scale = u32::try_from(case["scale"].as_u64().unwrap_or(1)).unwrap();
    // Only a case about being late is held to the scaled limits: a busy machine must not make the others so.
    let hurry = if case["outs"].to_string().contains("504") {
        scale
    } else {
        1
    };
    let (url, seen) = server(&case).await;
    let (http, cfg) = soniox_at("", &url);
    let pool = Pool::new(Times {
        open: TIMES.open / hurry,
        keep_alive: TIMES.keep_alive / scale,
        idle_close: TIMES.idle_close / scale,
        reap: TIMES.reap / scale,
        stall: TIMES.stall / hurry,
    });
    let asks = case["asks"].as_array().unwrap();
    let outs = asks.iter().zip(case["outs"].as_array().unwrap());
    join_all(outs.map(async |(ask, expected)| {
        let began = Instant::now();
        let out = say(&pool, &http, &cfg, ask, hurry).await;
        let took = began.elapsed().as_millis();
        let mut expected = expected.clone();
        let fields = expected.as_object_mut().unwrap();
        fields.shift_remove("sounded");
        let ms = fields.shift_remove("ms").unwrap().as_u64().unwrap();
        let ms = ms + ask["at"].as_u64().unwrap_or(0);
        if ask["kind"] == "line" && ask["style"]["loud"] == true {
            // The header is the business of `encode_wav`.
            let wav = bytes(&expected["ok"]);
            assert_eq!(wav[24..28], 16_000_u32.to_le_bytes());
            expected["ok"] = json!(letters(&wav[44..]));
        }
        assert_eq!(out, expected, "{name}");
        assert!(took + 120 > ms.into(), "{name}: {took} for {ms}");
        assert!(took < u128::from(ms) + 3_000, "{name}: {took} for {ms}");
    }))
    .await;
    sleep(Duration::from_millis(case["last"].as_u64().unwrap_or(80))).await;
    let seen = seen.lock().unwrap();
    let expected = case["sockets"].as_array().unwrap();
    assert_eq!(seen.len(), expected.len(), "{name}: sockets");
    // Which line reaches the server first is open when several are asked for together, and so is which socket is accepted first.
    let sorted = |said: &[Value]| {
        let mut said: Vec<String> = said.iter().map(Value::to_string).collect();
        said.sort();
        said
    };
    let mut is: Vec<_> = seen
        .iter()
        .map(|socket| (sorted(&socket.said), socket.kept, socket.end))
        .collect();
    let mut was: Vec<_> = expected
        .iter()
        .map(|socket| {
            (
                sorted(socket["said"].as_array().unwrap()),
                socket["kept"] == true,
                socket["end"].as_str(),
            )
        })
        .collect();
    is.sort();
    was.sort();
    if case["head"] == "hold" || !case["open"].is_null() {
        // Whether a socket given up while it opens is closed at once or a moment later.
        is.iter_mut().for_each(|socket| socket.2 = None);
        was.iter_mut().for_each(|socket| socket.2 = None);
    }
    assert_eq!(is, was, "{name}");
}

/// Every rule of the avatar's voice, against the scripted server the TypeScript was recorded with.
#[tokio::test]
async fn lines_are_spoken_as_in_typescript() {
    let cases = lines(LINES);
    assert_eq!(cases.len(), 83);
    stream::iter(cases.into_iter().map(run))
        .buffer_unordered(TOGETHER)
        .collect::<Vec<()>>()
        .await;
}

/// Not in the TypeScript, where nobody can stop waiting: a caller that goes away before the first sound takes its line with it.
#[tokio::test]
async fn a_line_whose_caller_is_gone_is_cancelled() {
    let (url, seen) = server(&json!({ "play": [[]] })).await;
    let (http, cfg) = soniox_at("", &url);
    let pool = Pool::new(TIMES);
    let style = style(&json!({ "pace": "quick", "loud": false, "gapMs": 1, "pauseMs": 2 }));
    let line = pool.speak_stream(&http, &cfg, ("Hi.", "Grace", &style), None, TTS_BUDGET);
    assert!(timeout(Duration::from_millis(300), line).await.is_err());
    sleep(Duration::from_millis(100)).await;
    let seen = seen.lock().unwrap();
    assert_eq!(seen[0].said[2], r#"{"stream_id":"l1","cancel":true}"#);
}

#[test]
fn a_loud_line_is_a_wav() {
    let cases = lines(LINES);
    let case = cases.iter().find(|case| case["name"] == "line loud");
    let mut sound = [0xe8, 0x03].repeat(100);
    sound.push(b'z');
    assert_eq!(
        encode_wav(&louder_samples(&sound), LOUD_LINE_RATE),
        bytes(&case.unwrap()["outs"][0]["ok"])
    );
}
