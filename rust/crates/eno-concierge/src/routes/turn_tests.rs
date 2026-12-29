#![allow(clippy::unwrap_used)]

use axum::body::to_bytes;
use eno_classroom::turn_stream::TurnLine;
use futures_util::{FutureExt, stream::BoxStream};
use serde_json::json;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::*;
use crate::turn::{ConciergeLine, StopHandle};

/// A turn that says these lines; `stopped` is cancelled when somebody stops it.
pub(crate) fn stream_of(
    lines: BoxStream<'static, ConciergeLine>,
    stopped: &CancellationToken,
) -> ConciergeStream {
    ConciergeStream {
        lines,
        stop: StopHandle(stopped.clone()),
        done: tokio::spawn(async {}),
    }
}

fn chips(text: &str) -> ConciergeLine {
    ConciergeLine::Chips {
        chips: vec![text.to_owned()],
    }
}

#[tokio::test]
async fn each_line_leaves_when_it_is_there_and_a_whole_answer_stops_nothing() {
    let (send, mut read) = mpsc::unbounded_channel();
    let stopped = CancellationToken::new();
    let lines = stream::poll_fn(move |cx| read.poll_recv(cx)).boxed();
    let mut body = lines_of(stream_of(lines, &stopped)).into_data_stream();
    send.send(chips("a")).unwrap();
    let first = body.next().await.unwrap().unwrap();
    assert_eq!(first, "{\"kind\":\"chips\",\"chips\":[\"a\"]}\n");
    assert!(body.next().now_or_never().is_none());
    send.send(TurnLine::End.into()).unwrap();
    assert_eq!(body.next().await.unwrap().unwrap(), "{\"kind\":\"end\"}\n");
    drop(send);
    assert!(body.next().await.is_none());
    drop(body);
    assert!(!stopped.is_cancelled());
}

#[tokio::test]
async fn a_client_that_goes_away_stops_the_turn() {
    let stopped = CancellationToken::new();
    let lines = stream::iter([chips("a")]).chain(stream::pending()).boxed();
    let mut body = lines_of(stream_of(lines, &stopped)).into_data_stream();
    body.next().await.unwrap().unwrap();
    assert!(body.next().now_or_never().is_none());
    assert!(!stopped.is_cancelled());
    drop(body);
    assert!(stopped.is_cancelled());

    // Before the first line, too.
    let stopped = CancellationToken::new();
    drop(lines_of(stream_of(stream::pending().boxed(), &stopped)));
    assert!(stopped.is_cancelled());
}

#[tokio::test]
async fn every_kind_of_line_is_one_json_object() {
    let all = [
        TurnLine::Heard {
            learner_text: "a \"b\"".to_owned(),
        }
        .into(),
        TurnLine::PartEnd {
            part: 1,
            last: true,
        }
        .into(),
        ConciergeLine::Go {
            href: "/vi".to_owned(),
            label: "Home".to_owned(),
            closes: true,
        },
        ConciergeLine::Bye,
    ];
    let stopped = CancellationToken::new();
    let body = lines_of(stream_of(stream::iter(all).boxed(), &stopped));
    let body = to_bytes(body, 999).await.unwrap();
    let want = concat!(
        r#"{"kind":"heard","learnerText":"a \"b\""}"#,
        "\n",
        r#"{"kind":"part-end","part":1,"last":true}"#,
        "\n",
        r#"{"kind":"go","href":"/vi","label":"Home","closes":true}"#,
        "\n",
        r#"{"kind":"bye"}"#,
        "\n",
    );
    assert_eq!(body, want);
}

/// The TypeScript refuses an answer with one of these in it; none of ours has one, so the check is left out.
#[test]
fn no_yes_has_a_no_in_it() {
    let no = r"\b(?:no|not|don'?t|do not|never|nope|nah)\b|không|đừng|thôi";
    let no = Regex::with_flags(no, "i").unwrap();
    for yes in YES {
        assert!(no.find(yes).is_none(), "{yes}");
        assert!(is_plain_yes(yes), "{yes}");
        assert_eq!(nfc(yes), yes);
    }
    assert!(!is_plain_yes("yes, no") && !is_plain_yes("") && !is_plain_yes("..."));
    assert!(WORD.is_some());
}

/// The body in the recording is every one the routes were asked with; here only what it cannot show.
#[test]
fn a_body_is_read_as_zod_reads_it() {
    let body = json!({ "session": "s", "transcript": "\u{feff} hi\n", "href": "", "lang": "fr", "history": [], "more": 1 });
    let read = said(&body).unwrap();
    assert_eq!((&*read.transcript, read.lang), ("hi", Language::Fr));
    for name in ["session", "transcript", "href", "lang", "history"] {
        let mut less = body.clone();
        less.as_object_mut().unwrap().shift_remove(name);
        assert!(said(&less).is_none(), "{name}");
    }
}

#[test]
fn the_newest_items_are_kept_whole() {
    let item = |n: usize| HistoryItem {
        role: Role::User,
        text: "x".repeat(n),
    };
    let sizes = |given: &[usize]| -> Vec<usize> {
        let kept = newest(given.iter().map(|n| item(*n)).collect());
        kept.iter().map(|item| item.text.len()).collect()
    };
    assert_eq!(sizes(&[]), [0; 0]);
    assert_eq!(sizes(&[1, 2000, 2000]), [2000, 2000]);
    assert_eq!(sizes(&[2001, 0, 2000]), [0, 2000]);
    // The first that does not fit ends it, though an older one would.
    assert_eq!(sizes(&[1, 600, 3500]), [3500]);
}
