//! `oracle/pure.ts` for the headers; `turn-route.test.ts` for the answer as the page reads it.
#![allow(clippy::unwrap_used)]

use axum::http::{HeaderName, HeaderValue, StatusCode};
use futures_util::FutureExt;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::*;
use crate::turn_stream::{SavedReply, StreamTurnArgs, TurnLine, replay_turn, stream_turn};

const CASES: [&str; 2] = [
    include_str!("../../tests/fixtures/area-classroom-2-heard-1.jsonl"),
    include_str!("../../tests/fixtures/area-classroom-2-heard-2.jsonl"),
];

/// What the turn is given, for every set of headers and every body TypeScript was sent.
#[tokio::test]
async fn the_words_and_the_clip_as_in_typescript() {
    let (mut seen, mut clips, mut others) = ([0; 2], 0, 0);
    for line in CASES.iter().flat_map(|file| file.lines()) {
        let case: Value = js_compat::json::parse(line).unwrap();
        if case[0] != "turn" {
            continue;
        }
        let length = case[2].as_u64().map(|n| usize::try_from(n).unwrap());
        let mut request = Request::new(Body::from(vec![0; length.unwrap_or_default()]));
        for pair in case[1].as_array().unwrap() {
            let name = HeaderName::try_from(pair[0].as_str().unwrap()).unwrap();
            let value: Vec<u8> = pair[1]
                .as_str()
                .unwrap()
                .chars()
                .map(|c| u8::try_from(c).unwrap())
                .collect();
            // Without the blanks around it, as a request arrives.
            let value = HeaderValue::from_bytes(value.trim_ascii()).unwrap();
            request.headers_mut().append(name, value);
        }
        let turn_id = header_text(request.headers(), "x-turn-id").unwrap_or_default();
        let ours = match live_heard(request.headers()) {
            Err(error) => json!([error.status.as_u16(), null]),
            Ok(heard) => match clip_of(request).await {
                Err(error) => json!([error.status.as_u16(), null]),
                Ok(clip) => {
                    let heard = heard.map(|LiveHeard { text, ms, pace }| {
                        json!({ "text": text, "ms": ms, "pace": pace.map(VoicePace::as_str) })
                    });
                    clips += usize::from(clip.is_some());
                    others += usize::from(clip.is_none() && length.is_some_and(|n| n > 0));
                    json!([200, [turn_id, clip.map(|clip| clip.len()), heard]])
                }
            },
        };
        let theirs = json!([case[4], case[3]]);
        let same = js_json::stringify(&ours).unwrap() == js_json::stringify(&theirs).unwrap();
        assert!(same, "{line}\n{ours}");
        seen[usize::from(ours[0] == 200)] += 1;
    }
    assert!(seen[0] > 15 && seen[1] > 40, "{seen:?}");
    assert!(clips > 2 && others > 2, "{clips} {others}");
}

#[test]
fn two_lines_of_one_header_are_refused() {
    let mut headers = HeaderMap::new();
    for _ in 0..2 {
        headers.append("x-transcript", HeaderValue::from_static("YQ"));
    }
    assert_eq!(live_heard(&headers).unwrap_err(), bad_request());
}

fn saved() -> SavedReply {
    SavedReply {
        seq: 3,
        learner_text: "I go to school yesterday".to_owned(),
        reply: "Nice!".to_owned(),
        support: None,
        hint: String::new(),
        hint_vi: String::new(),
        expect: None,
        heard_as: Vec::new(),
        seconds_left: 412,
        pace: None,
    }
}

/// A turn whose lines the test sends.
fn turn() -> (mpsc::UnboundedSender<TurnLine>, TurnStream) {
    let (send, mut lines) = mpsc::unbounded_channel();
    let mut turn = replay_turn(saved(), None);
    turn.lines = stream::poll_fn(move |cx| lines.poll_recv(cx)).boxed();
    (send, turn)
}

fn heard() -> TurnLine {
    TurnLine::Heard {
        learner_text: "hi".to_owned(),
    }
}

async fn text_of(answer: Response) -> String {
    let body = axum::body::to_bytes(answer.into_body(), 1 << 20).await;
    String::from_utf8(body.unwrap().to_vec()).unwrap()
}

#[tokio::test]
async fn silence_is_one_line() {
    let answer = answer_lines(TurnResult::Silence);
    assert_eq!(answer.status(), StatusCode::OK);
    for (name, value) in [
        ("content-type", "application/x-ndjson; charset=utf-8"),
        ("cache-control", "private, no-store"),
        ("x-accel-buffering", "no"),
    ] {
        assert_eq!(answer.headers()[name], value);
    }
    assert_eq!(text_of(answer).await, "{\"kind\":\"silence\"}\n");
}

#[tokio::test]
async fn every_line_in_order() {
    let (send, turn) = turn();
    let lines = [
        heard(),
        TurnLine::Say {
            part: 0,
            text: "Nice!".to_owned(),
            lang: None,
        },
        TurnLine::Pcm {
            part: 0,
            rate: 24_000.0,
            data: "QUJD".to_owned(),
        },
        TurnLine::PartEnd {
            part: 0,
            last: true,
        },
        TurnLine::Reply(saved()),
        TurnLine::End,
    ];
    for line in lines {
        send.send(line).unwrap();
    }
    drop(send);
    let text = text_of(answer_lines(TurnResult::Answer(turn))).await;
    let want = [
        r#"{"kind":"heard","learnerText":"hi"}"#,
        r#"{"kind":"say","part":0,"text":"Nice!"}"#,
        r#"{"kind":"pcm","part":0,"rate":24000,"data":"QUJD"}"#,
        r#"{"kind":"part-end","part":0,"last":true}"#,
        r#"{"kind":"reply","seq":3,"learnerText":"I go to school yesterday","reply":"Nice!","hint":"","hintVi":"","expect":null,"heardAs":[],"secondsLeft":412}"#,
        r#"{"kind":"end"}"#,
        "",
    ];
    assert_eq!(text, want.join("\n"));
}

/// The first sentence never waits for the rest.
#[tokio::test]
async fn a_line_leaves_when_it_exists() {
    let (send, turn) = turn();
    let mut body = answer_lines(TurnResult::Answer(turn))
        .into_body()
        .into_data_stream();
    send.send(heard()).unwrap();
    let first = body.next().await.unwrap().unwrap();
    assert_eq!(first, "{\"kind\":\"heard\",\"learnerText\":\"hi\"}\n");
    assert!(body.next().now_or_never().is_none());
    send.send(TurnLine::End).unwrap();
    assert_eq!(body.next().await.unwrap().unwrap(), "{\"kind\":\"end\"}\n");
}

/// A turn whose brain thinks for ever, and what stops it.
fn thinking() -> (CancellationToken, TurnStream) {
    let brain = CancellationToken::new();
    let turn = stream_turn(StreamTurnArgs {
        learner_text: "hi".to_owned(),
        events: stream::pending().boxed(),
        speak: None,
        save: Box::new(|_, _| Box::pin(async { None })),
        give_up: Box::new(|_| Box::pin(async {})),
        safety_line: String::new(),
        safety_support: None,
        stop_brain: Some(brain.clone()),
        drop_drill: None,
        on_pace: None,
    });
    (brain, turn)
}

/// ⛔ A page that leaves in the middle, or before the first line, stops the turn's voice and brain.
#[tokio::test]
async fn the_turn_is_told_when_the_page_leaves() {
    let (brain, turn) = thinking();
    let body = answer_lines(TurnResult::Answer(turn)).into_body();
    let mut body = body.into_data_stream();
    assert!(body.next().await.is_some());
    assert!(!brain.is_cancelled());
    drop(body);
    assert!(brain.is_cancelled());
    let (brain, turn) = thinking();
    drop(answer_lines(TurnResult::Answer(turn)));
    assert!(brain.is_cancelled());
}

/// One that has read the last line stops nothing.
#[tokio::test]
async fn an_answer_that_was_read_is_not_stopped() {
    let (brain, mut turn) = thinking();
    turn.lines = stream::iter([heard(), TurnLine::End]).boxed();
    let text = text_of(answer_lines(TurnResult::Answer(turn))).await;
    assert_eq!(text.lines().count(), 2);
    assert!(!brain.is_cancelled());
}
