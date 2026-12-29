//! `src/app/api/classroom/sessions/[id]/turns/route.ts`; unit `area:classroom#2`, note `area-classroom-2.md`.
//!
//! One turn of a learner. The words were heard live and come in the headers; the clip comes beside them only for a sentence to repeat, which
//! is scored. A refusal is the usual `{ error }`. An answer is JSON lines, each sent the moment it exists, so that the tutor starts to talk
//! about a second after the learner stops; one that stops before its `end` line was cut off.

#![warn(unused, clippy::all, clippy::todo)]

use std::{
    convert::Infallible,
    pin::Pin,
    task::{Context, Poll, ready},
};

use axum::{
    Router,
    body::{Body, Bytes},
    extract::Request,
    http::{HeaderMap, header},
    response::{IntoResponse, Response},
};
use eno_core::cx::Cx;
use eno_db::DbTime;
use eno_guard::{ApiError, Limit, code, exports};
use futures_util::{Stream, StreamExt, stream};
use js_compat::{base64, json as js_json, number};
use serde::Serialize;

use super::me::{
    Asked, Door, HOUR, Refusal, bad_request, bytes_of, log_failure, never_kept, not_found, plain,
};
use crate::{
    constants::LIMITS,
    http::header_text,
    pace::VoicePace,
    quiet_error::quiet_error,
    session_turn::{LIVE_TEXT_MAX, LiveHeard, TurnResult, process_turn},
    session_voice::SessionVoice,
    turn_stream::{StopHandle, TurnStream},
};

/// Above the turns of a whole session: it only holds back a page gone wrong.
const LIMIT: Limit = plain("classroom-turn", 240, HOUR);
/// `LIVE_TEXT_MAX` characters of the widest UTF-8, in base64. The turn itself cuts the text.
const HEADER_MAX: usize = (LIVE_TEXT_MAX * 4 * 4).div_ceil(3);

/// `lines`: the voice lines the process keeps.
pub fn routes(lines: SessionVoice) -> Router<Cx> {
    let door = Door::new("/api/classroom/sessions/{id}/turns");
    let post = door.profile(Some(&LIMIT), move |asked| turn(lines.clone(), asked));
    Router::new().route(door.path, exports().post(post).done())
}

async fn turn(voice: SessionVoice, mut asked: Asked) -> Result<Response, Refusal> {
    let id = asked.param().await;
    let headers = asked.request.headers();
    let live = live_heard(headers)?;
    let turn_id = header_text(headers, "x-turn-id").unwrap_or_default();
    let wav = clip_of(asked.request).await?;
    let id = id.ok_or(not_found(code!("session_not_found")))?;
    let (cx, me) = (asked.cx, asked.me.id);
    let db = cx.db.clone();
    // ⛔ To its end: dropped half way, the turn would block the learner for two minutes.
    let answer = db.run_to_end(async move {
        let now = DbTime::now();
        let result = process_turn(&cx, &voice, id, me, turn_id, wav, now, live).await?;
        Ok::<_, Refusal>(answer_lines(result))
    });
    answer.await
}

/// The clip beside the words. A body of any other kind is not read.
///
/// # Errors
/// 413 for a clip that is too long.
async fn clip_of(request: Request) -> Result<Option<Bytes>, ApiError> {
    let kind = request.headers().get(header::CONTENT_TYPE);
    if !kind.is_some_and(|kind| kind.as_bytes().starts_with(b"audio/")) {
        return Ok(None);
    }
    let most = usize::try_from(LIMITS.turn_bytes).unwrap_or(0);
    bytes_of(request, most).await.map(Some)
}

/// The words of a turn: `x-transcript` in base64url, `x-speech-ms`, and `x-voice-pace` once after a tap on the pace.
///
/// # Errors
/// 400 when one of them is not of its shape. Without the first the others are not looked at.
fn live_heard(headers: &HeaderMap) -> Result<Option<LiveHeard>, ApiError> {
    let Some(raw) = header_text(headers, "x-transcript") else {
        return Ok(None);
    };
    let is_base64 = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'-';
    if raw.len() > HEADER_MAX || !raw.bytes().all(is_base64) {
        return Err(bad_request());
    }
    let ms = header_text(headers, "x-speech-ms");
    let ms = ms.map_or(0.0, |ms| number::from_text(&ms));
    if !ms.is_finite() || ms < 0.0 {
        return Err(bad_request());
    }
    let pace = match header_text(headers, "x-voice-pace") {
        None => None,
        Some(word) => Some(VoicePace::of(&word).ok_or(bad_request())?),
    };
    let text = String::from_utf8_lossy(&base64::decode_lenient(&raw)).into_owned();
    Ok(Some(LiveHeard { text, ms, pace }))
}

type Line = Result<Bytes, Infallible>;

fn line_of(value: &impl Serialize) -> serde_json::Result<Bytes> {
    let mut line = js_json::stringify(value)?;
    line.push('\n');
    Ok(line.into())
}

/// The answer as lines. A slow reader holds back the lines, never the turn. ⛔ Dropped before its last line, it stops the voice; the turn is
/// still saved.
struct Lines {
    turn: TurnStream,
    /// Until the last line.
    stop: Option<StopHandle>,
}

impl Drop for Lines {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            stop.stop();
        }
    }
}

impl Stream for Lines {
    type Item = Line;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Line>> {
        let line = ready!(self.turn.lines.poll_next_unpin(cx)).map(|line| line_of(&line));
        let line = line.transpose().unwrap_or_else(|_| {
            // A bug. Logged without what the line carried, and the page reads an answer without its end as cut off.
            let hushed = quiet_error("Error", None);
            log_failure("classroom.turn.lines", hushed, &[]);
            None
        });
        if line.is_none() {
            self.stop = None;
        }
        Poll::Ready(line.map(Ok))
    }
}

fn answer_lines(result: TurnResult) -> Response {
    // Both as a stream: an answer whose length is known would be compressed as a whole.
    let body = match result {
        TurnResult::Silence => {
            let line = Bytes::from_static(b"{\"kind\":\"silence\"}\n");
            Body::from_stream(stream::iter([Line::Ok(line)]))
        }
        TurnResult::Answer(turn) => {
            let stop = Some(turn.stop.clone());
            Body::from_stream(Lines { turn, stop })
        }
    };
    let head = [
        (header::CONTENT_TYPE, "application/x-ndjson; charset=utf-8"),
        // nginx keeps a proxied answer in its buffers unless it is told not to.
        (header::HeaderName::from_static("x-accel-buffering"), "no"),
    ];
    never_kept((head, body).into_response())
}

#[cfg(test)]
#[path = "classroom_2_turns_tests.rs"]
mod tests;
