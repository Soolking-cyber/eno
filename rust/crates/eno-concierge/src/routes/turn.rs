//! `src/app/api/concierge/turn/route.ts`; unit `area:concierge#1`, note `area-concierge-1.md`.
//!
//! `POST`: one thing the person said, answered as JSON lines, each sent when the turn has it. A refusal before the answer is the usual
//! `{ error }`. ⛔ Nothing is stored: not the words, not the page, not the history.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    convert::Infallible,
    sync::{Arc, LazyLock},
    time::Duration,
};

use axum::{
    Router,
    body::Body,
    extract::{Request, State},
    http::{HeaderName, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_ai::gemini::GeminiClients;
use eno_base::{
    app_review_gates::{Gate, Gates, is_ios_app_user_agent},
    i18n_langs::Language,
    log::{ErrorInfo, log_error},
};
use eno_classroom::{
    llm_openai::open_ai_config, quiet_error::quiet_error, session_voice::SessionVoice,
};
use eno_core::cx::Cx;
use eno_db::{BoxFuture, DbError};
use eno_guard::{ApiError, Limit, code, exports};
use eno_session::admin::Own;
use eno_trust::user_blocks::hidden_seller_ids_for;
use futures_util::{StreamExt, stream};
use js_compat::{
    json::stringify,
    text::{nfc, to_lower_case, trim, utf16_len},
};
use regress::Regex;
use serde_json::{Map, Value};

use super::{
    config::{Auth, NOT_KEPT, Visit, body_of, text, user_agent},
    end::SESSION_MAX,
    stt_token::{LANG_MAX, heard},
};
use crate::{
    config::{Offer, remember_offer, take_offer},
    i18n_index::{is_i18n_yes, spoken_language},
    page_state::{PageOpts, PageReader},
    start::concierge_speaker,
    turn::{ConciergeArgs, ConciergeStream, HistoryItem, Role, concierge_turn},
    types::PageState,
};

pub(super) const LIMIT: Limit = Limit {
    bucket: "concierge-turn",
    max: 240,
    window_sec: 3600,
    strict: true,
};
/// More than the fields below can hold in any language.
const BODY_MAX: usize = 128 * 1024;
const TRANSCRIPT_MAX: usize = 1_000;
const HREF_MAX: usize = 2_000;
const HISTORY_ITEMS: usize = 12;
const HISTORY_ITEM_MAX: usize = 600;
/// Of the whole conversation, in UTF-16 units.
const HISTORY_MAX: usize = 4_000;
const REMEMBER_LIMIT: Duration = Duration::from_secs(15);

/// Reads the page under the window and answers. A test puts its own in the place of the model and the feed.
pub(super) trait Guide: Send + Sync {
    /// Never fails: a page that cannot be read is what its address says.
    fn page<'a>(
        &'a self,
        href: &'a str,
        lang: Language,
        hidden: &'a [String],
    ) -> BoxFuture<'a, PageState>;
    fn answer(&self, cx: &Cx, turn: Asked) -> ConciergeStream;
}

/// What a turn is given.
pub(super) struct Asked {
    pub transcript: String,
    pub history: Vec<HistoryItem>,
    pub page: PageState,
    pub lang: Language,
    pub accepted_offer: bool,
    /// ⛔ The shops the person blocked.
    pub hidden: Vec<String>,
    pub kyc_hidden: bool,
    pub on_offer: Box<dyn FnOnce() + Send>,
}

struct Live {
    voice: SessionVoice,
    pages: Arc<PageReader>,
    gemini: Arc<GeminiClients>,
}

impl Guide for Live {
    fn page<'a>(
        &'a self,
        href: &'a str,
        lang: Language,
        hidden: &'a [String],
    ) -> BoxFuture<'a, PageState> {
        let opts = PageOpts {
            lang: lang.as_str(),
            timeout_ms: None,
            cards: None,
            rate_max: None,
            hidden,
        };
        Box::pin(self.pages.page_state_for(href, opts))
    }

    fn answer(&self, cx: &Cx, turn: Asked) -> ConciergeStream {
        let spoken = spoken_language(Some(turn.lang.as_str()));
        concierge_turn(ConciergeArgs {
            transcript: turn.transcript,
            history: turn.history,
            page: turn.page,
            lang: turn.lang,
            ai: self.gemini.get_gemini_vertex().cloned(),
            open_ai: open_ai_config(&cx.config, &cx.fetch),
            speak: concierge_speaker(&self.voice, spoken),
            accepted_offer: turn.accepted_offer,
            hidden: turn.hidden,
            kyc_hidden: turn.kyc_hidden,
            on_offer: Some(turn.on_offer),
            answer_ms: None,
            pages: Arc::clone(&self.pages),
        })
    }
}

/// All three are the process's.
pub fn routes(
    voice: SessionVoice,
    pages: Arc<PageReader>,
    gemini: Arc<GeminiClients>,
) -> Router<Cx> {
    routes_with(Live {
        voice,
        pages,
        gemini,
    })
}

pub(super) fn routes_with(guide: impl Guide + 'static) -> Router<Cx> {
    let (auth, guide) = (Auth::default(), Arc::new(guide));
    let post = async move |State(cx): State<Cx>, request: Request| {
        let visit = Visit::new(&cx, &auth, &request);
        let answer = post(&cx, &visit, &*guide, request).await;
        visit.answer(answer)
    };
    Router::new().route("/api/concierge/turn", exports().post(post).done())
}

struct Said {
    session: String,
    transcript: String,
    href: String,
    lang: Language,
    history: Vec<HistoryItem>,
}

fn said(body: &Value) -> Option<Said> {
    let transcript = trim(body.get("transcript")?.as_str()?);
    if !(1..=TRANSCRIPT_MAX).contains(&transcript.chars().count()) {
        return None;
    }
    let history = body.get("history")?.as_array()?;
    if history.len() > HISTORY_ITEMS {
        return None;
    }
    let item = |item: &Value| {
        let role = match item.get("role")?.as_str()? {
            "user" => Role::User,
            "assistant" => Role::Assistant,
            _ => return None,
        };
        let text = text(item, "text", HISTORY_ITEM_MAX)?.to_owned();
        Some(HistoryItem { role, text })
    };
    Some(Said {
        session: text(body, "session", SESSION_MAX)?.to_owned(),
        transcript: transcript.to_owned(),
        href: text(body, "href", HREF_MAX)?.to_owned(),
        lang: Language::from_code(text(body, "lang", LANG_MAX)?).unwrap_or(Language::En),
        history: history.iter().map(item).collect::<Option<_>>()?,
    })
}

/// The newest items that fit, whole: the model must see its own last question above all.
fn newest(mut history: Vec<HistoryItem>) -> Vec<HistoryItem> {
    let mut total = 0;
    let fits = |item: &HistoryItem| {
        total += utf16_len(&item.text);
        total <= HISTORY_MAX
    };
    let kept = history.iter().rev().map(fits).take_while(|fits| *fits);
    let cut = history.len() - kept.count();
    history.split_off(cut)
}

/// A yes in English or Vietnamese: the whole short answer, never a word inside a longer one.
const YES: [&str; 26] = [
    "yes",
    "yeah",
    "yep",
    "yup",
    "sure",
    "ok",
    "okay",
    "please",
    "yes please",
    "please do",
    "go ahead",
    "open it",
    "yes open it",
    "yes open",
    "do it",
    "có",
    "vâng",
    "dạ",
    "ừ",
    "ừ có",
    "được",
    "có ạ",
    "vâng ạ",
    "dạ có",
    "ok luôn",
    "đồng ý",
];

static WORD: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::with_flags(r"[\p{L}\p{N}']+", "u").ok());

/// `isPlainYes`. The TypeScript also looks for a no; none of the answers above has one in it.
fn is_plain_yes(transcript: &str) -> bool {
    let t = to_lower_case(&nfc(transcript));
    let words = WORD.iter().flat_map(|word| word.find_iter(&t));
    let words: Vec<&str> = words.map(|word| &t[word.range()]).collect();
    YES.contains(&words.join(" ").as_str()) || is_i18n_yes(transcript)
}

/// Only the kind of the error: a statement may carry the person's words.
fn log_quiet(error: &DbError, op: &str) {
    let info = ErrorInfo {
        name: Some("DbError".to_owned()),
        message: quiet_error("DbError", error.sqlstate().as_deref()),
        stack: None,
    };
    log_error(info, Map::from_iter([("op".to_owned(), op.into())]));
}

async fn post(
    cx: &Cx,
    visit: &Visit,
    guide: &impl Guide,
    request: Request,
) -> Result<Response, ApiError> {
    let ua = user_agent(request.headers());
    let me = visit.member(Some(&LIMIT)).await?;
    let said = body_of(request, BODY_MAX, said).await?;
    let session = heard(cx, Some(&said.session), &me.to_string(), ua.as_deref()).await?;
    // ⛔ Read again for every turn: a block made a second ago holds. Without the list no turn runs, and before the offer is taken, so a
    // failed read never spends the person's yes.
    let own = Own {
        id: me,
        session: visit.caller()?.session_id().await,
    };
    let hidden = hidden_seller_ids_for(cx, own).await.map_err(|error| {
        log_quiet(&error, "concierge.blocks");
        ApiError::new(code!("guide_busy"), StatusCode::SERVICE_UNAVAILABLE)
    })?;
    // An offer is answered by the very next turn or not at all.
    let offer = take_offer(cx, &session.id).await;
    let page = guide.page(&said.href, said.lang, &hidden).await;
    let gates = cx.config.get("NEXT_PUBLIC_APP_REVIEW_GATES");
    let gates = Gates::parse(gates.unwrap_or_default());
    let own = cx.clone();
    let turn = guide.answer(
        cx,
        Asked {
            accepted_offer: offer == Some(Offer::Evisa) && is_plain_yes(&said.transcript),
            transcript: said.transcript,
            history: newest(said.history),
            page,
            lang: said.lang,
            hidden,
            kyc_hidden: gates.on(Gate::IosHideKyc) && is_ios_app_user_agent(ua.as_deref()),
            on_offer: Box::new(move || {
                let cx = own.clone();
                own.db
                    .spawn_tracked("concierge.offer", REMEMBER_LIMIT, async move {
                        remember_offer(&cx, &session.id).await;
                    });
            }),
        },
    );
    const LINES: [(HeaderName, &str); 2] = [
        (header::CONTENT_TYPE, "application/x-ndjson; charset=utf-8"),
        // nginx holds an answer back in its buffers: each line must leave when it is written.
        (HeaderName::from_static("x-accel-buffering"), "no"),
    ];
    Ok((LINES, NOT_KEPT, lines_of(turn)).into_response())
}

/// An answer being sent. Dropped before its last line, because the client has gone, it stops the turn.
struct Sending {
    turn: ConciergeStream,
    over: bool,
}

impl Drop for Sending {
    fn drop(&mut self) {
        if !self.over {
            self.turn.stop.stop();
        }
    }
}

/// The lines, each ended by a line break.
fn lines_of(turn: ConciergeStream) -> Body {
    let sending = Sending { turn, over: false };
    let lines = stream::unfold(sending, async |mut sending| {
        let Some(line) = sending.turn.lines.next().await else {
            sending.over = true;
            return None;
        };
        // A line that cannot be written ends the answer, and `Sending` then stops the turn.
        let text = stringify(&line)
            .inspect_err(|error| tracing::error!(%error, op = "concierge.turn.lines"))
            .ok()?;
        Some((Ok::<_, Infallible>(text + "\n"), sending))
    });
    Body::from_stream(lines)
}

#[cfg(test)]
#[path = "turn_tests.rs"]
pub(super) mod tests;
