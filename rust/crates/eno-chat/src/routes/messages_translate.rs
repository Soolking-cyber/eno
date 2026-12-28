//! `src/app/api/messages/translate/route.ts`; unit `area:messages#1`, note `area-messages-1.md`.
//!
//! Translates what the other person of a thread has written, for the reader.
//!
//! ⛔ The request names messages, never a text: otherwise anybody signed in could have any text translated at eno's cost. The server reads
//! the rows itself, of a thread the caller may read, and only what others wrote there.
//!
//! ⛔ Private text never enters the shared table `Translation`. What was translated is kept a day in the key-value store, by thread: one
//! memory for all threads would tell that the same words were written in somebody else's.
//!
//! ⚠️ The client never asks again for what a 200 answered. So a failure that may pass is a 429 or a 503, or `retry` at the one message.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    collections::{HashMap, HashSet},
    fmt::Write as _,
    sync::{Arc, LazyLock, OnceLock},
    time::Duration,
};

use axum::{
    Router,
    extract::{Request, State},
    http::StatusCode,
    response::IntoResponse,
};
use eno_ai::translate::{BatchOpts, Stats, Translator};
use eno_base::{
    chat_lang::{ChatLang, Marks, detect_chat_lang, foreign_to},
    chat_phrases::localize_chat_text,
    i18n_langs::Language,
    support_thread::SUPPORT_SELLER_ID,
    vi_restore::restore_vi_marks,
};
use eno_core::cx::{Cx, Error};
use eno_db::{Db, Window};
use eno_guard::{ApiError, ErrorCode, code, exports, read_json_within};
use eno_messages::chat_phrasebook::phrasebook;
use eno_session::admin::Caller;
use js_compat::text::{is_space, to_lower_case, trim, trim_start, utf16_len, utf16_truncate};
use regress::Regex;
use serde::Serialize;
use serde_json::{Value, json};
use sha1::{Digest, Sha1};
use time::OffsetDateTime;
use tokio::time::timeout;
use uuid::Uuid;

use super::{
    conversations_id_offer::Refusal,
    messages_id_reactions::{SignIn, finish, session},
};

/// The largest body that is read (decision 25); TypeScript has no limit.
const BODY_CAP: usize = 10 << 20;
/// One screen of a thread; the client asks in such parts.
const MAX_IDS: usize = 50;
/// UTF-16 units of one request.
const MAX_CHARS: usize = 5_000;
/// UTF-16 units a day that may be paid for, of everybody and of one account. Not shared with the translation of the interface.
const DAILY_CHARS: i64 = 300_000;
const USER_DAILY_CHARS: i64 = 60_000;
const COUNTERS_KEPT: Duration = Duration::from_secs(2 * 24 * 60 * 60);
/// A reload within the day is free, and no copy of a private message lies around for longer.
const KEPT: Duration = Duration::from_secs(24 * 60 * 60);
/// How long a reader waits. The provider's own attempts can take longer.
const PROVIDER_TIMEOUT: Duration = Duration::from_secs(8);
/// How long the work may go on after that: longer than all attempts of the provider.
const LATE_LIMIT: Duration = Duration::from_secs(180);

const fn unavailable(code: ErrorCode) -> ApiError {
    ApiError::new(code, StatusCode::SERVICE_UNAVAILABLE)
}

/// What the route asks of [`Translator`].
trait Engine: Clone + Send + Sync + 'static {
    /// The texts in `target`, in their order, and what failed. `None`: the whole batch did. `hints`: the language of each text.
    fn translate(
        self,
        texts: Vec<String>,
        target: Language,
        hints: HashMap<String, String>,
    ) -> impl Future<Output = (Option<Vec<String>>, Stats)> + Send + 'static;
}

impl Engine for Translator {
    async fn translate(
        self,
        texts: Vec<String>,
        target: Language,
        hints: HashMap<String, String>,
    ) -> (Option<Vec<String>>, Stats) {
        let mut stats = Stats::default();
        let opts = BatchOpts {
            skip_write: true,
            source: Some("chat"),
            source_hint: Some(hints),
            ..BatchOpts::default()
        };
        let done = self.translate_batch(&texts, target.as_str(), opts, Some(&mut stats));
        (done.await.ok(), stats)
    }
}

pub fn routes() -> Router<Cx> {
    with_engine(|cx| Translator::shared(cx.db.clone(), &cx.config))
}

/// The engine is made at the first request and kept.
fn with_engine<E: Engine>(make: fn(&Cx) -> E) -> Router<Cx> {
    let kept: Arc<(SignIn, OnceLock<E>)> = Arc::default();
    let post = async move |State(cx): State<Cx>, request: Request| {
        let (sign_in, engine) = &*kept;
        // `getCurrentProfileId()` never throws: without a sign-in service nobody is signed in.
        let Some(session) = session(&cx, sign_in, &request) else {
            return ApiError::auth_required().into_response();
        };
        let engine = engine.get_or_init(|| make(&cx)).clone();
        let path = request.uri().path().to_owned();
        let done = answer(&cx, &session, engine, request).await;
        finish(&session, &path, done)
    };
    let route = exports().post(post).done();
    Router::new().route("/api/messages/translate", route)
}

#[cfg(test)]
thread_local! {
    static TRACED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// One line for every call that was refused or failed: the reason and counts, never the text of a message.
#[expect(clippy::needless_pass_by_value)]
fn trace(line: Value) {
    let line = line.to_string();
    tracing::warn!("[chat-tr] {line}");
    #[cfg(test)]
    TRACED.with(|traced| traced.borrow_mut().push(line));
}

struct Ask {
    thread: String,
    /// Each once, in the order of the request.
    messages: Vec<String>,
    target: Language,
    /// The client understands `retry`. An older one takes every message of a 200 as final.
    partial_ok: bool,
}

/// What is no text among the messages is left out, not refused.
fn parse(body: &Value) -> Option<Ask> {
    let text = |name| body.get(name).and_then(Value::as_str);
    let thread = text("conversationId").filter(|id| !id.is_empty())?;
    let target = Language::from_code(text("target")?)?;
    let mut seen = HashSet::new();
    let messages: Vec<String> = body
        .get("messageIds")?
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .filter(|id| !id.is_empty() && seen.insert(*id))
        .map(str::to_owned)
        .collect();
    (1..=MAX_IDS).contains(&messages.len()).then(|| Ask {
        thread: thread.to_owned(),
        messages,
        target,
        partial_ok: body.get("v").and_then(Value::as_f64) == Some(2.0),
    })
}

#[derive(Debug, Serialize)]
struct Items {
    items: Vec<Item>,
}

#[derive(Debug, Serialize)]
struct Item {
    id: String,
    text: String,
    /// Only where the text is another one: a link or `OK` stays what somebody wrote.
    translated: bool,
    /// It failed this time and may not the next time.
    #[serde(skip_serializing_if = "Option::is_none")]
    retry: Option<bool>,
}

async fn answer<E: Engine>(
    cx: &Cx,
    session: &Caller,
    engine: E,
    request: Request,
) -> Result<Items, Refusal> {
    let me = session.profile_id().await.filter(|id| !id.is_empty());
    let me = me.ok_or(ApiError::auth_required())?;
    let who = utf16_truncate(me, 8);
    let me = Uuid::try_parse(me)
        .map_err(|_| Refusal::Failed(Error::Other("the account is no uuid".to_owned())))?;
    let body = read_json_within(request, BODY_CAP).await;
    let body = body.map_err(|_| ApiError::bad_request())?;
    let mut ask = parse(&body).ok_or(ApiError::bad_request())?;

    // PostgreSQL takes no NUL in a text, so no row has one.
    let not_found = ApiError::new(code!("not_found"), StatusCode::NOT_FOUND);
    if ask.thread.contains('\0') {
        return Err(not_found.into());
    }
    ask.messages.retain(|id| !id.contains('\0'));
    let convo: Option<(Uuid, Option<Uuid>, String)> = sqlx::query_as(
        r#"SELECT "buyerProfileId", "sellerProfileId", "sellerId" FROM "Conversation" WHERE id = $1"#,
    )
    .bind(&ask.thread)
    .fetch_optional(&cx.db)
    .await?;
    let (buyer, seller, shop) = convo.ok_or(not_found)?;
    // The support desk reads its threads through its admins, who are neither side of them.
    let support = shop == SUPPORT_SELLER_ID;
    let party = buyer == me || seller == Some(me);
    if !party && !(support && session.admin().await.is_some()) {
        trace(json!({ "reason": "forbidden", "who": who, "support": support }));
        return Err(ApiError::new(code!("forbidden"), StatusCode::FORBIDDEN).into());
    }
    // To its end also when the reader leaves: what was paid for is kept for the next time.
    let db = cx.db.clone();
    let work = async move { translate(&db, engine, me, &who, &ask).await };
    let items = cx.db.run_to_end(work).await?;
    Ok(Items { items })
}

/// What a message needs.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Plan {
    /// The reader's own language, a greeting everybody knows, or too close to call.
    Original,
    /// Words that eno wrote itself.
    Fixed(String),
    Send {
        text: String,
        source: &'static str,
    },
}

fn plan(body: &str, target: &str) -> Plan {
    let detected = detect_chat_lang(body);
    let Some(lang) = detected.lang.filter(|&l| foreign_to(Some(l), target)) else {
        return Plan::Original;
    };
    let source = match lang {
        ChatLang::Latin => "en",
        ChatLang::Zh => "zh-Hans",
        lang => lang.as_str(),
    };
    let fixed = localize_chat_text(body, target).or_else(|| phrasebook(body, source, target));
    if let Some(fixed) = fixed {
        return Plan::Fixed(fixed);
    }
    // The box model turns Vietnamese without its marks into fluent nonsense.
    let bare = lang == ChatLang::Vi && detected.marks != Marks::Full;
    Plan::Send {
        text: if bare {
            restore_vi_marks(body)
        } else {
            body.to_owned()
        },
        source,
    }
}

/// `None` only if a pattern does not compile (a test says they do).
static PATTERNS: LazyLock<Option<(Regex, Regex)>> = LazyLock::new(|| {
    let u = |source| Regex::with_flags(source, "u").ok();
    Some((u(r"[\p{P}\p{S}\s]+")?, u(r"\b[Nn]gươi\b")?))
});

/// Without case, punctuation and spaces: `Hi` is no translation of `hi`.
fn same_text(a: &str, b: &str) -> bool {
    let bare = |text: &str| {
        let text = to_lower_case(text);
        match PATTERNS.as_ref() {
            Some((signs, _)) => signs.replace_all(&text, ""),
            None => text,
        }
    };
    bare(a) == bare(b)
}

/// Two habits of the box model in Vietnamese: a dash as in a list, and `ngươi`, an old and rude "you".
fn polish_vi(text: &str) -> String {
    let item = trim_start(text).strip_prefix(['-', '–', '—']);
    let item = item.filter(|rest| rest.starts_with(is_space));
    let text = item.map_or(text, trim_start);
    let Some((_, rude)) = PATTERNS.as_ref() else {
        return text.to_owned();
    };
    rude.replace_all_with(text, |found| {
        let capital = text[found.range()].starts_with('N');
        if capital { "Bạn" } else { "bạn" }.to_owned()
    })
}

/// A text that is asked for, by its original.
struct Miss {
    body: String,
    send: String,
    source: &'static str,
}

impl Miss {
    /// The translation to show, or `None` when what was sent came back: it may differ from the original by its marks alone.
    fn finish(&self, value: &str, target: Language) -> Option<String> {
        if same_text(value, &self.send) {
            None
        } else if target == Language::Vi {
            Some(polish_vi(value))
        } else {
            Some(value.to_owned())
        }
    }
}

/// Byte for byte the key of the TypeScript app: both read what the other has kept.
fn cache_key(target: Language, thread: &str, body: &str) -> String {
    let mut key = format!("chat-tr:{}:{thread}:", target.as_str());
    for byte in Sha1::digest(body.as_bytes()) {
        let _ = write!(key, "{byte:02x}");
    }
    key
}

/// Keeps what is another text than the original. A failure is only logged.
async fn keep(db: &Db, target: Language, thread: &str, good: &[(String, String)]) {
    let fresh: Vec<(String, Value)> = good
        .iter()
        .filter(|(body, value)| body != value)
        .map(|(body, value)| (cache_key(target, thread, body), value.as_str().into()))
        .collect();
    if fresh.is_empty() {
        return;
    }
    if let Err(error) = db.kv().set_many(&fresh, KEPT).await {
        tracing::error!(op = "translate.mset", %error);
    }
}

enum Shown {
    Final(String),
    /// The original for now.
    Retry,
}

async fn translate<E: Engine>(
    db: &Db,
    engine: E,
    me: Uuid,
    who: &str,
    ask: &Ask,
) -> Result<Vec<Item>, Refusal> {
    // ⛔ Not what the reader wrote, no cards, and nothing that was taken back: such a row still has its text.
    let mut rows: Vec<(String, String)> = sqlx::query_as(
        r#"SELECT id, body FROM "Message" WHERE id = ANY($1) AND "conversationId" = $2 AND kind = 'text' AND "senderProfileId" <> $3
            AND "deletedAt" IS NULL ORDER BY id"#,
    )
    .bind(&ask.messages)
    .bind(&ask.thread)
    .bind(me)
    .fetch_all(db)
    .await?;
    rows.retain(|(_, body)| !trim(body).is_empty());
    let chars: usize = rows.iter().map(|(_, body)| utf16_len(body)).sum();
    if chars > MAX_CHARS {
        trace(json!({ "reason": "payload_too_large", "chars": chars, "ids": rows.len() }));
        return Err(ApiError::too_large().into());
    }

    let mut shown: HashMap<String, Shown> = HashMap::new();
    let mut misses: Vec<Miss> = Vec::new();
    let mut seen = HashSet::new();
    for (_, body) in rows.iter().filter(|(_, body)| seen.insert(body)) {
        match plan(body, ask.target.as_str()) {
            Plan::Original => {}
            Plan::Fixed(text) => {
                shown.insert(body.clone(), Shown::Final(text));
            }
            Plan::Send { text, source } => misses.push(Miss {
                body: body.clone(),
                send: text,
                source,
            }),
        }
    }
    let mut unread = false;
    if !misses.is_empty() {
        let key = |miss: &Miss| cache_key(ask.target, &ask.thread, &miss.body);
        let keys: Vec<String> = misses.iter().map(key).collect();
        // It only saves money, so without it everything is asked for. The counters are what limits the cost.
        let kept = db.kv().get_many::<Value>(&keys).await;
        unread = kept.is_err();
        let mut kept = kept.unwrap_or_default();
        misses.retain(|miss| {
            let Some(Value::String(text)) = kept.remove(&key(miss)) else {
                return true;
            };
            shown.insert(miss.body.clone(), Shown::Final(text));
            false
        });
    }
    if !misses.is_empty() {
        shown.extend(pay(db, engine, me, who, ask, misses, unread).await?);
    }

    let item = |(id, body): (String, String)| {
        let (text, retry) = match shown.get(&body) {
            Some(Shown::Final(text)) => (text.clone(), None),
            Some(Shown::Retry) => (body.clone(), Some(true)),
            None => (body.clone(), None),
        };
        Item {
            id,
            translated: !same_text(&text, &body),
            text,
            retry,
        }
    };
    Ok(rows.into_iter().map(item).collect())
}

/// Counts the misses against the limits, has them translated and keeps the result. A text that is missing in the answer is shown as it
/// was written. `unread`: whether the store could not say what it has kept.
async fn pay<E: Engine>(
    db: &Db,
    engine: E,
    me: Uuid,
    who: &str,
    ask: &Ask,
    misses: Vec<Miss>,
    unread: bool,
) -> Result<Vec<(String, Shown)>, Refusal> {
    let key = me.to_string();
    let limit = db.rate_limit_strict("chat-translate", &key, 20, Window::minutes(1));
    if !limit.await.success {
        trace(json!({ "reason": "rate_limited", "who": who }));
        // Without the seconds, as in TypeScript.
        let limited = ApiError::new(code!("rate_limited"), StatusCode::TOO_MANY_REQUESTS);
        return Err(limited.into());
    }
    // ⛔ Before the call, and never given back: otherwise somebody who can make it fail translates for nothing.
    let chars: usize = misses.iter().map(|miss| utf16_len(&miss.body)).sum();
    let chars = i64::try_from(chars).unwrap_or(i64::MAX);
    let day = OffsetDateTime::now_utc().date();
    let (all, mine) = (
        format!("chat-tr:chars:{day}"),
        format!("chat-tr:u:{me}:{day}"),
    );
    let kv = db.kv();
    let counted = tokio::join!(
        kv.incr_by(&all, chars, Some(COUNTERS_KEPT)),
        kv.incr_by(&mine, chars, Some(COUNTERS_KEPT)),
    );
    let (Ok(all), Ok(mine)) = counted else {
        trace(json!({ "reason": "budget_unavailable" }));
        return Err(unavailable(code!("budget_unavailable")).into());
    };
    if all > DAILY_CHARS || mine > USER_DAILY_CHARS {
        if unread {
            // The originals would then not mean "no translation" but "not looked".
            trace(json!({ "reason": "over_budget_no_cache" }));
            return Err(unavailable(code!("translate_unavailable")).into());
        }
        // The one failure that is a 200: it lasts all day, and every client would ask again at every message.
        return Ok(Vec::new());
    }

    let sends: Vec<String> = misses.iter().map(|miss| miss.send.clone()).collect();
    let hint = |miss: &Miss| (miss.send.clone(), miss.source.to_owned());
    let hints = misses.iter().map(hint).collect();
    let strings = misses.len();
    let mut work = Box::pin(engine.translate(sends, ask.target, hints));
    let Ok((done, stats)) = timeout(PROVIDER_TIMEOUT, &mut work).await else {
        // It is paid for: the client's next question finds it kept.
        let (store, thread, target) = (db.clone(), ask.thread.clone(), ask.target);
        db.spawn_tracked("translate.late", LATE_LIMIT, async move {
            let (Some(done), stats) = work.await else {
                return;
            };
            if done.len() != misses.len() {
                return;
            }
            let good: Vec<(String, String)> = misses
                .into_iter()
                .zip(done)
                .filter(|(miss, _)| !stats.failed.contains(&miss.send))
                .filter_map(|(miss, value)| {
                    let value = miss.finish(&value, target)?;
                    Some((miss.body, value))
                })
                .collect();
            keep(&store, target, &thread, &good).await;
        });
        trace(json!({ "reason": "timeout", "strings": strings }));
        return Err(unavailable(code!("translate_timeout")).into());
    };

    // The same model refuses the same text again, so a refusal is an answer. Only an outage is asked for again.
    let refused = |miss: &Miss| stats.refused.contains(&miss.send);
    let failed = |miss: &Miss| stats.failed.contains(&miss.send);
    let is_down = |miss: &Miss| failed(miss) && !refused(miss);
    let count = |of: &dyn Fn(&Miss) -> bool| misses.iter().filter(|miss| of(miss)).count();
    let (failures, refusals, down) = (count(&failed), count(&refused), count(&is_down));
    let all_failed =
        stats.provider_failed && failures == 0 || down > 0 && (!ask.partial_ok || down == strings);
    let done = done.filter(|done| done.len() == strings && !all_failed);
    let Some(done) = done else {
        trace(
            json!({ "reason": "unavailable", "strings": strings, "failed": failures, "refused": refusals }),
        );
        return Err(unavailable(code!("translate_unavailable")).into());
    };
    if down > 0 {
        trace(json!({ "reason": "partial", "strings": strings, "failed": down }));
    }
    if refusals > 0 {
        trace(json!({ "reason": "refused", "strings": strings, "refused": refusals }));
    }
    let mut shown = Vec::new();
    let mut good = Vec::new();
    for (miss, value) in misses.iter().zip(done) {
        if is_down(miss) {
            shown.push((miss.body.clone(), Shown::Retry));
        } else if !refused(miss)
            && let Some(value) = miss.finish(&value, ask.target)
        {
            good.push((miss.body.clone(), value));
        }
    }
    keep(db, ask.target, &ask.thread, &good).await;
    let good = good.into_iter();
    shown.extend(good.map(|(body, value)| (body, Shown::Final(value))));
    Ok(shown)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
#[path = "messages_translate_tests.rs"]
mod tests;
