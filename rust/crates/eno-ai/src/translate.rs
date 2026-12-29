//! `src/lib/translate.ts`; unit `shared:lib#60`, note `shared-lib-60.md`.
//! Machine translation with the `Translation` table as its cache. The texts are never logged.
//!
//! Every route takes [`Translator::shared`]: a provider that one of them has benched is asked by none. Reading what is cached
//! needs no provider: see [`cached_translations`] and [`localize_listing_titles`]. Work after an answer (`after()`, a race
//! against a wall) is the caller's: run [`Translator::translate_batch`] in a task of its own where a late result must still
//! reach the cache.

#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use eno_base::city_short::admin_place_en;
use eno_base::detect_lang;
use eno_base::i18n_langs::{self, Language};
use eno_base::i18n_place_names::place_only_translation;
use eno_base::i18n_placeholders::{number_placeholders, restore_placeholders, template_intact};
use eno_base::types::SerializedListingCard;
use eno_core::cx::{Config, Cx};
use eno_db::{Db, DbError, DbTime, Window, cuid};
use eno_fetch::{Bounds, Call, Fetch, HangUp};
use js_compat::{json as js_json, number, text};
use regress::Regex;
use serde_json::{Map, Value, json};
use sha1::{Digest, Sha1};

use crate::claude_first::{Ai, AiEnv};
use crate::gemini::GeminiClients;
use crate::i18n_gemini_translate::{GeminiBench, gemini_translate, gemini_translate_configured};
use crate::mt_local::{INTERACTIVE_TIMEOUT_MS, LONG_TIMEOUT_MS, MtLocal};

/// A card whose title can be shown in the reader's language.
pub trait HasTitles: Send + Sync {
    fn title(&self) -> &str;
    fn title_vi(&self) -> Option<&str>;
    /// `titleI18n: { [lang]: value }`, in place of any the card had.
    fn set_title_i18n(&mut self, lang: &str, value: String);
}

impl HasTitles for SerializedListingCard {
    fn title(&self) -> &str {
        &self.title
    }
    fn title_vi(&self) -> Option<&str> {
        self.title_vi.as_deref()
    }
    fn set_title_i18n(&mut self, lang: &str, value: String) {
        self.title_i18n = Some([(lang.to_owned(), value)].into());
    }
}

/// A card as JSON: `title`, `titleVi`, and `titleI18n` after its other keys.
impl HasTitles for Value {
    fn title(&self) -> &str {
        self.get("title")
            .and_then(Value::as_str)
            .unwrap_or_default()
    }
    fn title_vi(&self) -> Option<&str> {
        self.get("titleVi").and_then(Value::as_str)
    }
    fn set_title_i18n(&mut self, lang: &str, value: String) {
        if let Some(card) = self.as_object_mut() {
            let mut one = Map::new();
            one.insert(lang.to_owned(), Value::String(value));
            card.insert("titleI18n".to_owned(), Value::Object(one));
        }
    }
}

pub const PAGE_EMBED_LANGS: [&str; 2] = ["en", "vi"];
/// The top visitor languages, warmed when a listing is written.
const EAGER_WARM_LANGS: [&str; 5] = ["vi", "zh-Hans", "ko", "ja", "ru"];
/// Global hourly ceiling on automatic warm batches, all accounts together.
const WARM_GLOBAL_HOURLY: i32 = 500;
/// Callers a person is waiting on.
const LATENCY_CRITICAL: [&str; 3] = ["chat", "api", "concierge"];

const AZURE_BENCH_MS: i64 = 60 * 60 * 1000;
const AZURE_ENDPOINT: &str = "https://api.cognitive.microsofttranslator.com";
/// TypeScript sets no limit (decision 7, answered for this unit: 30 s an attempt).
const AZURE_ATTEMPT_LIMIT: Duration = Duration::from_secs(30);
/// The body limit of decision 25; TypeScript has none.
const AZURE_ANSWER_BYTES: usize = 10 * 1024 * 1024;
const GEMINI_CHAT_TIMEOUT_MS: u64 = 4_000;
const GEMINI_PAGE_TIMEOUT_MS: u64 = 15_000;
const GEMINI_BATCH_TIMEOUT_MS: u64 = 45_000;
const MAX_ITEMS: usize = 100;
const MAX_CHARS: usize = 28_000;
/// Cache writes at once (decision 5).
const WRITES_AT_ONCE: usize = 4;

/// What a batch could not translate. The flags and sets are only added to.
#[derive(Clone, Debug, Default)]
pub struct Stats {
    pub provider_failed: bool,
    /// Source strings that came back as source.
    pub failed: HashSet<String>,
    /// Those of `failed` that no retry will change.
    pub refused: HashSet<String>,
}

#[derive(Clone, Debug, Default)]
pub struct BatchOpts<'a> {
    pub cached_only: bool,
    pub refresh_broken_templates: bool,
    /// Private text: read the cache, write nothing.
    pub skip_write: bool,
    pub source_hint: Option<HashMap<String, String>>,
    pub source: Option<&'a str>,
}

struct LocalResult {
    values: Vec<Option<String>>,
    rejects: Vec<(String, u64)>,
}

type Boxed<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// What other units do for this one: the language detector, the box model and Gemini.
trait Neighbours: Send + Sync {
    fn detect(&self, text: &str) -> Option<&'static str>;
    fn undiacriticked_run(&self, text: &str) -> usize;
    fn gemini_configured(&self) -> bool;
    fn gemini<'a>(
        &'a self,
        texts: &'a [String],
        target: &'a str,
        wait: Duration,
    ) -> Boxed<'a, Option<Vec<String>>>;
    fn box_configured(&self) -> bool;
    /// `None`: the server did not answer.
    fn box_translate<'a>(
        &'a self,
        texts: &'a [String],
        source: &'a str,
        target: &'a str,
        timeout_ms: Option<i64>,
        interactive: bool,
        short_ok: bool,
    ) -> Boxed<'a, Option<LocalResult>>;
}

struct Real {
    ai: Option<Ai>,
    bench: Arc<GeminiBench>,
    mt: MtLocal,
}

impl Neighbours for Real {
    fn detect(&self, text: &str) -> Option<&'static str> {
        detect_lang::detect_content_lang(text)
    }
    fn undiacriticked_run(&self, text: &str) -> usize {
        detect_lang::longest_undiacriticked_run(text)
    }
    fn gemini_configured(&self) -> bool {
        gemini_translate_configured(self.ai.as_ref(), &self.bench, now_ms())
    }
    fn gemini<'a>(
        &'a self,
        texts: &'a [String],
        target: &'a str,
        wait: Duration,
    ) -> Boxed<'a, Option<Vec<String>>> {
        Box::pin(async move {
            let target = Language::from_code(target)?;
            gemini_translate(self.ai.as_ref(), &self.bench, texts, target, wait).await
        })
    }
    fn box_configured(&self) -> bool {
        self.mt.configured()
    }
    fn box_translate<'a>(
        &'a self,
        texts: &'a [String],
        source: &'a str,
        target: &'a str,
        timeout_ms: Option<i64>,
        interactive: bool,
        short_ok: bool,
    ) -> Boxed<'a, Option<LocalResult>> {
        Box::pin(async move {
            let timeout = timeout_ms.unwrap_or(LONG_TIMEOUT_MS);
            let asked = self
                .mt
                .translate(texts, source, target, timeout, interactive, short_ok);
            let answer = asked.await?;
            let rejects = answer.rejects.into_iter();
            Some(LocalResult {
                values: answer.values,
                rejects: rejects
                    .map(|(reason, n)| (reason.as_str().to_owned(), n))
                    .collect(),
            })
        })
    }
}

#[derive(Clone)]
struct Azure {
    key: String,
    region: Option<String>,
    endpoint: String,
    /// `None` when the configured address is none: every call then fails as a `fetch` of it would.
    fetch: Option<Fetch>,
}

impl Azure {
    fn new(key: Option<&str>, region: Option<&str>, endpoint: Option<&str>) -> Option<Self> {
        let key = key.filter(|k| !k.is_empty())?;
        let endpoint = endpoint.filter(|e| !e.is_empty()).unwrap_or(AZURE_ENDPOINT);
        let fetch = Fetch::inside(HangUp::Fails, &[endpoint])
            .inspect_err(|error| tracing::error!(%error, "[translate] azure endpoint"))
            .ok();
        Some(Self {
            key: key.to_owned(),
            region: region.filter(|r| !r.is_empty()).map(str::to_owned),
            endpoint: endpoint.to_owned(),
            fetch,
        })
    }
}

struct ChunkResult {
    values: Vec<Option<String>>,
    /// Already in the target language: serve the source, cache nothing, report no failure.
    passthrough: Vec<bool>,
    /// The box model refused these and no paid provider is left to ask.
    refused: Option<Vec<bool>>,
}

#[derive(Default)]
struct Billed {
    chars: usize,
    strings: usize,
}

/// How one chunk is asked for.
struct Ask<'a> {
    target: &'a str,
    paid_first: bool,
    /// By the text as sent; the last of two equal texts wins, also with no hint.
    hints: Option<HashMap<&'a str, Option<&'a str>>>,
    short_ok: bool,
    lane: bool,
    waiting: bool,
}

#[derive(Clone)]
pub struct Translator {
    db: Db,
    azure: Option<Azure>,
    others: Arc<dyn Neighbours>,
    azure_benched_until: Arc<AtomicI64>,
    warned_no_key: Arc<AtomicBool>,
}

impl fmt::Debug for Translator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Translator")
            .field("azure", &self.azure.is_some())
            .finish_non_exhaustive()
    }
}

/// The module state of TypeScript: Gemini's bench, Azure's, and whether the log has said that there is no provider.
type Kept = (Arc<GeminiBench>, Arc<AtomicI64>, Arc<AtomicBool>);
static KEPT: LazyLock<Kept> = LazyLock::new(Kept::default);

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// `Translation.hash`: the key a text is saved under.
pub fn hash(t: &str) -> String {
    use fmt::Write as _;
    Sha1::digest(t.as_bytes())
        .iter()
        .fold(String::with_capacity(40), |mut out, byte| {
            let _ = write!(out, "{byte:02x}");
            out
        })
}

/// `\p{L}` and `\p{Nd}`.
static CLASSES: LazyLock<Option<(Regex, Regex)>> = LazyLock::new(|| {
    let u = |source| Regex::with_flags(source, "u").ok();
    Some((u(r"\p{L}")?, u(r"\p{Nd}")?))
});

fn is_letter(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_alphabetic();
    }
    let mut buffer = [0; 4];
    CLASSES
        .as_ref()
        .is_some_and(|(letter, _)| letter.find(c.encode_utf8(&mut buffer)).is_some())
}

fn is_native_digit(c: char) -> bool {
    if c.is_ascii() {
        return false;
    }
    let mut buffer = [0; 4];
    CLASSES
        .as_ref()
        .is_some_and(|(_, digit)| digit.find(c.encode_utf8(&mut buffer)).is_some())
}

/// Letters of any script, or numerals other than 0-9. Anything else reads the same in every language.
fn worth_translating(t: &str) -> bool {
    !text::trim(t).is_empty() && (t.chars().any(is_letter) || t.chars().any(is_native_digit))
}

/// The strings of `texts` that `keep` accepts, once each, in order.
fn unique(texts: &[String], keep: impl Fn(&str) -> bool) -> Vec<&str> {
    let mut seen = HashSet::new();
    texts
        .iter()
        .map(String::as_str)
        .filter(|t| keep(t) && seen.insert(*t))
        .collect()
}

fn not_blank(t: &str) -> bool {
    !text::trim(t).is_empty()
}

/// A text that is only place names is spelled, never translated. `None` for anything else.
pub fn spelled_place(text: &str, target: &str) -> Option<String> {
    if text::utf16_len(text) > 120 || text.contains(['{', '｛']) {
        return None;
    }
    let admin = (target == "en")
        .then(|| admin_place_en(Some(text)))
        .flatten();
    admin.or_else(|| place_only_translation(text, target))
}

/// A row an engine wrote for whoever asked (Prisma's default id) or the removed Gemma job: nobody checked it.
pub fn written_by_machine(id: &str) -> bool {
    let cuid_shape = id.len() == 25
        && id.starts_with('c')
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    cuid_shape || id.starts_with("gemma1_")
}

fn chunk_texts(texts: Vec<String>) -> Vec<Vec<String>> {
    let mut chunks = Vec::new();
    let mut current: Vec<String> = Vec::new();
    let mut chars = 0;
    for t in texts {
        let len = text::utf16_len(&t);
        if !current.is_empty() && (current.len() >= MAX_ITEMS || chars + len > MAX_CHARS) {
            chunks.push(std::mem::take(&mut current));
            chars = 0;
        }
        current.push(t);
        chars += len;
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}

fn gemini_wait(waiting: bool, lane: bool) -> Duration {
    Duration::from_millis(if lane {
        GEMINI_CHAT_TIMEOUT_MS
    } else if waiting {
        GEMINI_PAGE_TIMEOUT_MS
    } else {
        GEMINI_BATCH_TIMEOUT_MS
    })
}

/// `json?.[i]`
fn item(value: &Value, i: usize) -> Option<&Value> {
    match value {
        Value::Array(items) => items.get(i),
        Value::Object(map) => map.get(&i.to_string()),
        _ => None,
    }
}

/// The wait after a 429 or a 5xx: `Retry-After` in seconds, else longer each time, never over 5 s.
fn retry_wait(retry_after: &str, attempt: u32) -> Duration {
    let seconds = number::from_text(retry_after);
    let ms = if seconds > 0.0 {
        seconds * 1000.0
    } else {
        400.0 * f64::from(attempt + 1)
    };
    Duration::from_secs_f64(ms.min(5000.0) / 1000.0)
}

#[cfg(test)]
thread_local! {
    static LOGGED: std::cell::RefCell<Vec<(&'static str, String)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// `console.log(event, JSON.stringify(fields))`
fn log_fields(event: &'static str, fields: Map<String, Value>) {
    let Ok(line) = js_json::stringify(&fields) else {
        return;
    };
    tracing::info!("{event} {line}");
    #[cfg(test)]
    LOGGED.with(|log| log.borrow_mut().push((event, line)));
}

impl Translator {
    /// The one of the service, with the benches of the process. Its Gemini is Vertex or nothing, never the Developer API.
    pub fn shared(db: Db, config: &Arc<Config>) -> Self {
        let clients = GeminiClients::new(AiEnv::new(config.clone()));
        let ai = clients.get_gemini_vertex().cloned();
        let (gemini, azure, warned) = &*KEPT;
        Self {
            azure_benched_until: azure.clone(),
            warned_no_key: warned.clone(),
            ..Self::of(db, config, ai, gemini.clone())
        }
    }

    /// With an Azure bench of its own, for a test. `ai` and `gemini_bench` are as `gemini_translate` takes them.
    pub fn new(cx: Cx, ai: Option<Ai>, gemini_bench: Arc<GeminiBench>) -> Self {
        Self::of(cx.db, &cx.config, ai, gemini_bench)
    }

    /// The same for a caller without a whole [`Cx`].
    pub fn of(db: Db, config: &Config, ai: Option<Ai>, gemini_bench: Arc<GeminiBench>) -> Self {
        let azure = Azure::new(
            config.get("AZURE_TRANSLATOR_KEY"),
            config.get("AZURE_TRANSLATOR_REGION"),
            config.get("AZURE_TRANSLATOR_ENDPOINT"),
        );
        let others = Arc::new(Real {
            ai,
            bench: gemini_bench,
            mt: MtLocal::new(config.get("MT_LOCAL_URL"), config.get("MT_CHAT_URL")),
        });
        Self::with(db, azure, others)
    }

    fn with(db: Db, azure: Option<Azure>, others: Arc<dyn Neighbours>) -> Self {
        Self {
            db,
            azure,
            others,
            azure_benched_until: Arc::new(AtomicI64::new(0)),
            warned_no_key: Arc::new(AtomicBool::new(false)),
        }
    }

    fn azure_at(&self, now_ms: i64) -> Option<&Azure> {
        let until = self.azure_benched_until.load(Ordering::Relaxed);
        self.azure.as_ref().filter(|_| now_ms >= until)
    }

    /// A key, and not benched.
    pub fn azure_usable(&self, now_ms: i64) -> bool {
        self.azure_at(now_ms).is_some()
    }

    /// A paid provider can be asked: Azure, or Gemini behind it.
    pub fn paid_usable(&self, now_ms: i64) -> bool {
        self.azure_usable(now_ms) || self.others.gemini_configured()
    }

    /// The translations, in input order, or `None` on a hard failure.
    async fn azure_translate(
        &self,
        azure: &Azure,
        chunk: &[String],
        target: &str,
    ) -> Option<Vec<String>> {
        let url = format!("{}/translate?api-version=3.0&to={target}", azure.endpoint);
        let body: Vec<Value> = chunk.iter().map(|t| json!({ "Text": t })).collect();
        let mut last_status = 0;
        for attempt in 0..4_u32 {
            let mut call = Call::post(url.clone())
                .secret("ocp-apim-subscription-key", &azure.key)
                .json(&body)
                .header("content-type", "application/json; charset=UTF-8");
            if let Some(region) = &azure.region {
                call = call.header("ocp-apim-subscription-region", region);
            }
            let bounds = Bounds::new(AZURE_ATTEMPT_LIMIT, AZURE_ANSWER_BYTES);
            // What `fetch` or `res.json()` would throw.
            let thrown = match &azure.fetch {
                None => "not a valid address".to_owned(),
                Some(fetch) => match fetch.send(call, bounds).await {
                    Err(error) => error.to_string(),
                    Ok(reply) => {
                        let status = reply.status();
                        last_status = status;
                        if status == 429 || status >= 500 {
                            let after: Vec<&str> = reply
                                .headers()
                                .get_all("retry-after")
                                .iter()
                                .filter_map(|v| v.to_str().ok())
                                .collect();
                            let wait = retry_wait(&after.join(", "), attempt);
                            drop(reply);
                            tokio::time::sleep(wait).await;
                            continue;
                        }
                        if !reply.ok() {
                            let body = reply.text().await.unwrap_or_default();
                            tracing::error!(status, %body, "[translate] azure error");
                            self.refused_by_azure(status);
                            return None;
                        }
                        match reply.text().await {
                            Err(error) => error.to_string(),
                            Ok(answer) => match js_json::parse(&answer) {
                                Err(error) => error.to_string(),
                                Ok(answer) => return translations(&answer, chunk.len()),
                            },
                        }
                    }
                },
            };
            if attempt == 3 {
                tracing::error!(error = %thrown, "[translate] azure request failed");
                return None;
            }
            tokio::time::sleep(Duration::from_millis(400 * u64::from(attempt + 1))).await;
        }
        tracing::warn!(
            "[translate] azure gave up after retries (last status {last_status}) — source fallback for {} strings",
            chunk.len()
        );
        None
    }

    /// A 401 (wrong key) benches Azure for an hour; a 403 (quota) only when Gemini can stand in.
    fn refused_by_azure(&self, status: u16) {
        let gemini = self.others.gemini_configured();
        if status == 401 || (status == 403 && gemini) {
            self.azure_benched_until
                .store(now_ms() + AZURE_BENCH_MS, Ordering::Relaxed);
            tracing::warn!(
                "[translate] azure refused ({status}) — benched for {} min{}",
                AZURE_BENCH_MS / 60_000,
                if gemini { "; Gemini answers" } else { "" }
            );
        }
    }

    /// One paid attempt: Azure, then Gemini.
    async fn pay_for(
        &self,
        texts: &[String],
        target: &str,
        billed: &mut Billed,
        wait: Duration,
    ) -> Option<Vec<String>> {
        if texts.is_empty() {
            return Some(Vec::new());
        }
        let mut paid = None;
        if let Some(azure) = self.azure_at(now_ms()) {
            paid = self
                .azure_translate(azure, texts, target)
                .await
                .filter(|out| out.len() == texts.len());
        }
        if paid.is_none() {
            paid = self
                .others
                .gemini(texts, target, wait)
                .await
                .filter(|out| out.len() == texts.len());
        }
        if paid.is_some() {
            billed.chars += texts.iter().map(|t| text::utf16_len(t)).sum::<usize>();
            billed.strings += texts.len();
        }
        paid
    }

    /// The source language of a string, and whether it was detected. An assumed "en" never counts as proof.
    fn source_lang_for(&self, t: &str) -> (&'static str, bool) {
        match self.others.detect(t) {
            None => ("en", false),
            Some("zh") => ("zh-Hans", true),
            Some(d) if Language::from_code(d).is_some() => (d, true),
            Some(_) => ("en", false),
        }
    }

    /// Whether `t` as a whole is already in `target`.
    fn already_in_target(&self, t: &str, target: &str) -> bool {
        let Some(detected) = self.others.detect(t).filter(|d| *d != "zh") else {
            return false;
        };
        if target.split('-').next() != Some(detected) {
            return false;
        }
        let script: fn(char) -> bool = match detected {
            "vi" => return self.others.undiacriticked_run(t) <= 3,
            "ko" => {
                |c| matches!(c, '\u{1100}'..='\u{11FF}' | '\u{3130}'..='\u{318F}' | '\u{AC00}'..='\u{D7A3}')
            }
            "th" => |c| matches!(c, '\u{0E00}'..='\u{0E7F}'),
            _ => return false,
        };
        let (mut letters, mut in_script) = (0_usize, 0_usize);
        for c in t.chars().filter(|c| is_letter(*c)) {
            letters += 1;
            in_script += usize::from(script(c));
        }
        letters > 0 && in_script * 2 >= letters
    }

    async fn translate_chunk(
        &self,
        chunk: &[String],
        ask: &Ask<'_>,
        billed: &mut Billed,
    ) -> Option<ChunkResult> {
        let target = ask.target;
        let local_timeout = (ask.waiting || ask.lane).then_some(INTERACTIVE_TIMEOUT_MS);
        let wait = gemini_wait(ask.waiting, ask.lane);
        let mut values: Vec<Option<String>> = vec![None; chunk.len()];
        let mut passthrough = vec![false; chunk.len()];
        let mut gate_refused = vec![false; chunk.len()];
        let mut pending: Vec<usize> = (0..chunk.len()).collect();
        let texts_of = |ids: &[usize]| -> Vec<String> {
            ids.iter().filter_map(|&i| chunk.get(i).cloned()).collect()
        };

        // Paid first is an ordering, not a bypass; once tried, paid is not asked again after the box model.
        let mut paid_tried = false;
        if ask.paid_first {
            let paid = self.pay_for(chunk, target, billed, wait).await;
            paid_tried = true;
            if let Some(paid) = paid {
                return Some(ChunkResult {
                    values: paid.into_iter().map(Some).collect(),
                    passthrough,
                    refused: None,
                });
            }
        }

        if self.others.box_configured() {
            // One round trip per source language, in the order first seen.
            let mut by_source: Vec<(&str, Vec<usize>)> = Vec::new();
            for &i in &pending {
                let Some(sent) = chunk.get(i) else { continue };
                let hinted = ask
                    .hints
                    .as_ref()
                    .and_then(|hints| hints.get(sent.as_str()).copied().flatten())
                    .filter(|hint| !hint.is_empty());
                let (source, detected) =
                    hinted.map_or_else(|| self.source_lang_for(sent), |hint| (hint, true));
                if source == target {
                    if (detected || !self.paid_usable(now_ms()))
                        && let Some(flag) = passthrough.get_mut(i)
                    {
                        *flag = true;
                    }
                    continue;
                }
                match by_source.iter_mut().find(|(known, _)| *known == source) {
                    Some((_, group)) => group.push(i),
                    None => by_source.push((source, vec![i])),
                }
            }
            let mut rejects: Vec<(String, u64)> = Vec::new();
            for (source, group) in by_source {
                let texts = texts_of(&group);
                let asked = self.others.box_translate(
                    &texts,
                    source,
                    target,
                    local_timeout,
                    ask.lane,
                    ask.short_ok,
                );
                // Server down: the group falls through to paid.
                let Some(mut local) = asked.await else {
                    continue;
                };
                for (n, &i) in group.iter().enumerate() {
                    let value = local.values.get_mut(n).and_then(Option::take);
                    if value.is_none()
                        && let Some(flag) = gate_refused.get_mut(i)
                    {
                        *flag = true;
                    }
                    if let Some(slot) = values.get_mut(i) {
                        *slot = value;
                    }
                }
                for (reason, count) in local.rejects {
                    match rejects.iter_mut().find(|(known, _)| *known == reason) {
                        Some((_, total)) => *total += count,
                        None => rejects.push((reason, count)),
                    }
                }
            }
            let refused: u64 = rejects.iter().map(|(_, count)| count).sum();
            if refused > 0 {
                let mut line = Map::new();
                line.insert("target".into(), target.into());
                line.insert("refused".into(), refused.into());
                line.insert("of".into(), chunk.len().into());
                line.extend(rejects.into_iter().map(|(reason, n)| (reason, n.into())));
                log_fields("[mt-local:reject]", line);
            }
            pending.retain(|&i| {
                values.get(i).is_some_and(Option::is_none) && passthrough.get(i) == Some(&false)
            });
            if pending.is_empty() {
                return Some(ChunkResult {
                    values,
                    passthrough,
                    refused: None,
                });
            }
        }

        let remaining = texts_of(&pending);
        let paid = if paid_tried {
            None
        } else {
            self.pay_for(&remaining, target, billed, wait).await
        };
        let Some(paid) = paid.filter(|paid| paid.len() == remaining.len()) else {
            let answered = values.iter().any(Option::is_some)
                || passthrough.contains(&true)
                || gate_refused.contains(&true);
            // Asked after the paid attempt on purpose: a 401 in this very request makes the refusal final.
            return answered.then(|| ChunkResult {
                refused: (!self.paid_usable(now_ms())).then_some(gate_refused),
                values,
                passthrough,
            });
        };
        for (i, value) in pending.into_iter().zip(paid) {
            if let Some(slot) = values.get_mut(i) {
                *slot = Some(value);
            }
        }
        Some(ChunkResult {
            values,
            passthrough,
            refused: None,
        })
    }

    /// One cache row. In a language only the interface has, a changed row also takes an engine's id.
    async fn save(&self, source: &str, target: &str, value: &str) -> Result<(), DbError> {
        let source_hash = hash(source);
        let ui_only = Language::from_code(target).is_some_and(i18n_langs::is_ui_only);
        let engine_id: Option<String> = ui_only.then(|| {
            let mut id = hash(&format!("{source_hash}|{target}"));
            id.truncate(24);
            format!("c{id}")
        });
        sqlx::query(
            r#"INSERT INTO "Translation" (id, hash, target, value, "createdAt") VALUES ($1, $2, $3, $4, $5)
               ON CONFLICT (hash, target) DO UPDATE SET value = EXCLUDED.value, id = COALESCE($6, "Translation".id)"#,
        )
        .bind(cuid())
        .bind(&source_hash)
        .bind(target)
        .bind(value)
        .bind(DbTime::now())
        .bind(engine_id)
        .execute(self.db.one_write())
        .await?;
        Ok(())
    }

    /// The texts in `target`, in input order with duplicates; the source where there is no translation.
    pub async fn translate_batch(
        &self,
        texts: &[String],
        target: &str,
        opts: BatchOpts<'_>,
        stats: Option<&mut Stats>,
    ) -> Result<Vec<String>, DbError> {
        let uniq = unique(texts, worth_translating);
        if uniq.is_empty() {
            return Ok(texts.to_vec());
        }
        let hashes: Vec<String> = uniq.iter().map(|t| hash(t)).collect();
        let rows: Vec<(String, String)> = sqlx::query_as(
            r#"SELECT hash, value FROM "Translation" WHERE target = $1 AND hash = ANY($2)"#,
        )
        .bind(target)
        .bind(&hashes)
        .fetch_all(&self.db)
        .await?;
        let cached: HashMap<String, String> = rows.into_iter().collect();

        let mut out: HashMap<String, String> = HashMap::new();
        let mut misses: Vec<String> = Vec::new();
        for (&t, hashed) in uniq.iter().zip(&hashes) {
            // Before the cache: an older row may hold an engine's guess at a place name.
            if let Some(spelled) = spelled_place(t, target) {
                out.insert(t.to_owned(), spelled);
                continue;
            }
            let hit = cached.get(hashed);
            let broken = opts.refresh_broken_templates
                && hit.is_some_and(|hit| !template_intact(Some(hit), t));
            match hit {
                Some(hit) if !broken => {
                    out.insert(t.to_owned(), hit.clone());
                }
                _ if !broken && self.already_in_target(t, target) => {
                    out.insert(t.to_owned(), t.to_owned());
                }
                _ => misses.push(t.to_owned()),
            }
        }

        if !misses.is_empty() {
            if opts.cached_only {
                out.extend(misses.into_iter().map(|t| (t.clone(), t)));
            } else if !self.paid_usable(now_ms()) && !self.others.box_configured() {
                if !self.warned_no_key.swap(true, Ordering::Relaxed) {
                    tracing::warn!(
                        "[translate] no provider configured (set MT_LOCAL_URL or GOOGLE_TRANSLATE_API_KEY) — returning source text untranslated."
                    );
                }
                out.extend(misses.into_iter().map(|t| (t.clone(), t)));
            } else {
                self.translate_misses(misses, target, &opts, stats, &mut out)
                    .await;
            }
        }

        Ok(texts
            .iter()
            .map(|t| {
                let found = not_blank(t).then(|| out.get(t)).flatten();
                found.unwrap_or(t).clone()
            })
            .collect())
    }

    async fn translate_misses(
        &self,
        misses: Vec<String>,
        target: &str,
        opts: &BatchOpts<'_>,
        mut stats: Option<&mut Stats>,
        out: &mut HashMap<String, String>,
    ) {
        let source = opts.source.unwrap_or_default();
        let waiting = LATENCY_CRITICAL.contains(&source);
        let mut billed = Billed::default();
        for chunk in chunk_texts(misses) {
            // `{price}` goes to the engine as `{0}` and is named back below.
            let (sent, names): (Vec<String>, Vec<Vec<String>>) =
                chunk.iter().map(|t| number_placeholders(t)).unzip();
            let hints = opts.source_hint.as_ref().map(|hints| {
                sent.iter()
                    .zip(&chunk)
                    .map(|(sent, src)| (sent.as_str(), hints.get(src).map(String::as_str)))
                    .collect()
            });
            let ask = Ask {
                target,
                paid_first: waiting || target == "en" || target == "vi",
                hints,
                short_ok: source == "chat" && opts.skip_write,
                lane: source == "chat" || source == "concierge",
                waiting,
            };
            let translated = self.translate_chunk(&sent, &ask, &mut billed).await;
            let Some(mut translated) = translated.filter(|t| t.values.len() == chunk.len()) else {
                if let Some(stats) = stats.as_deref_mut() {
                    stats.provider_failed = true;
                    stats.failed.extend(chunk.iter().cloned());
                }
                out.extend(chunk.into_iter().map(|t| (t.clone(), t)));
                continue;
            };
            let mut writes: Vec<(String, String)> = Vec::new();
            for (i, (src, names)) in chunk.into_iter().zip(names).enumerate() {
                if translated.passthrough.get(i) == Some(&true) {
                    out.insert(src.clone(), src);
                    continue;
                }
                let raw = translated.values.get_mut(i).and_then(Option::take);
                // No translation is not "translates to itself": serve the source, cache nothing.
                let Some(raw) = raw else {
                    if let Some(stats) = stats.as_deref_mut() {
                        stats.provider_failed = true;
                        stats.failed.insert(src.clone());
                        let refused = translated.refused.as_ref().and_then(|r| r.get(i));
                        if refused == Some(&true) {
                            stats.refused.insert(src.clone());
                        }
                    }
                    out.insert(src.clone(), src);
                    continue;
                };
                let value = restore_placeholders(&raw, &names);
                out.insert(src.clone(), value.clone());
                if !opts.skip_write {
                    writes.push((src, value));
                }
            }
            for batch in writes.chunks(WRITES_AT_ONCE) {
                // A cache write is best-effort.
                futures_util::future::join_all(batch.iter().map(|(src, value)| async move {
                    if let Err(error) = self.save(src, target, value).await {
                        tracing::debug!(%error, "[translate] cache write failed");
                    }
                }))
                .await;
            }
        }
        if billed.chars > 0 {
            let mut line = Map::new();
            line.insert("source".into(), opts.source.unwrap_or("other").into());
            line.insert("target".into(), target.into());
            line.insert("chars".into(), billed.chars.into());
            line.insert("strings".into(), billed.strings.into());
            log_fields("[translate:spend]", line);
        }
    }

    /// How many unique strings a batch would pay for, and their length in UTF-16 units.
    pub async fn uncached_stats(
        &self,
        texts: &[String],
        target: &str,
    ) -> Result<(usize, usize), DbError> {
        let uniq: Vec<&str> = unique(texts, worth_translating)
            .into_iter()
            .filter(|t| !self.already_in_target(t, target) && spelled_place(t, target).is_none())
            .collect();
        if uniq.is_empty() {
            return Ok((0, 0));
        }
        let hashes: Vec<String> = uniq.iter().map(|t| hash(t)).collect();
        let cached: Vec<String> = sqlx::query_scalar(
            r#"SELECT hash FROM "Translation" WHERE target = $1 AND hash = ANY($2)"#,
        )
        .bind(target)
        .bind(&hashes)
        .fetch_all(&self.db)
        .await?;
        let cached: HashSet<String> = cached.into_iter().collect();
        Ok(uniq
            .iter()
            .zip(&hashes)
            .filter(|(_, hashed)| !cached.contains(*hashed))
            .fold((0, 0), |(count, chars), (t, _)| {
                (count + 1, chars + text::utf16_len(t))
            }))
    }

    /// Fills the cache for newly written content in the top languages, and in English where it is not. Never fails.
    pub async fn warm_translations(&self, texts: &[String]) {
        let clean: Vec<String> = unique(texts, not_blank)
            .into_iter()
            .map(str::to_owned)
            .collect();
        if clean.is_empty() || (!self.paid_usable(now_ms()) && !self.others.box_configured()) {
            return;
        }
        let budget = self.db.rate_limit_strict(
            "warm-translate-global",
            "global",
            WARM_GLOBAL_HOURLY,
            Window::hours(1),
        );
        if !budget.await.success {
            return;
        }
        let opts = || BatchOpts {
            source: Some("warm"),
            ..BatchOpts::default()
        };
        for lang in EAGER_WARM_LANGS {
            if let Err(error) = self.translate_batch(&clean, lang, opts(), None).await {
                tracing::debug!(%error, lang, "[translate] warm failed");
            }
        }
        let not_english: Vec<String> = clean
            .into_iter()
            .filter(|t| self.others.detect(t).is_some())
            .collect();
        if !not_english.is_empty()
            && let Err(error) = self.translate_batch(&not_english, "en", opts(), None).await
        {
            tracing::debug!(%error, "[translate] warm failed");
        }
    }

    /// [`cached_translations`] on this database.
    pub async fn cached_translations(
        &self,
        texts: &[String],
        langs: Option<&[&str]>,
        strict: bool,
        checked: bool,
    ) -> Result<HashMap<String, HashMap<String, String>>, DbError> {
        cached_translations(&self.db, texts, langs, strict, checked).await
    }

    /// [`saved_translations`] on this database.
    pub async fn saved_translations(
        &self,
        texts: &[String],
        target: &str,
    ) -> Result<Vec<Option<String>>, DbError> {
        saved_translations(&self.db, texts, target).await
    }

    /// [`localize_listing_titles`] on this database.
    pub async fn localize_listing_titles<T: HasTitles>(
        &self,
        cards: Vec<T>,
        only_lang: Option<&str>,
    ) -> Vec<T> {
        localize_listing_titles(&self.db, cards, only_lang).await
    }
}

/// `json?.[i]?.translations?.[0]?.text` for every item; one left out fails the chunk, so that no source text is cached as
/// its own translation.
fn translations(answer: &Value, asked: usize) -> Option<Vec<String>> {
    let out: Vec<String> = (0..asked)
        .filter_map(|i| {
            let first = item(item(answer, i)?.get("translations")?, 0)?;
            first.get("text")?.as_str().map(str::to_owned)
        })
        .collect();
    if out.len() == asked {
        return Some(out);
    }
    tracing::error!(
        asked,
        got = out.len(),
        "[translate] azure answer incomplete"
    );
    None
}

/// What is already cached, as `source -> lang -> value`; no provider is asked. `strict`: a database error is returned
/// instead of an empty cache. `checked`: only rows written on purpose ([`written_by_machine`]).
pub async fn cached_translations(
    db: &Db,
    texts: &[String],
    langs: Option<&[&str]>,
    strict: bool,
    checked: bool,
) -> Result<HashMap<String, HashMap<String, String>>, DbError> {
    let clean = unique(texts, not_blank);
    let mut out: HashMap<String, HashMap<String, String>> = HashMap::new();
    if clean.is_empty() {
        return Ok(out);
    }
    let by_hash: HashMap<String, &str> = clean.iter().map(|t| (hash(t), *t)).collect();
    let hashes: Vec<&str> = by_hash.keys().map(String::as_str).collect();
    let query = match langs {
        None => sqlx::query_as(
            r#"SELECT id, hash, target, value FROM "Translation" WHERE hash = ANY($1)"#,
        )
        .bind(&hashes),
        Some(langs) => sqlx::query_as(
            r#"SELECT id, hash, target, value FROM "Translation" WHERE hash = ANY($1) AND target = ANY($2)"#,
        )
        .bind(&hashes)
        .bind(langs),
    };
    let rows: Result<Vec<(String, String, String, String)>, _> = query.fetch_all(db).await;
    let rows = match rows {
        Ok(rows) => rows,
        Err(error) if strict => return Err(error.into()),
        Err(_) => Vec::new(),
    };
    for (id, hashed, target, value) in rows {
        let Some(source) = by_hash.get(&hashed) else {
            continue;
        };
        if checked && written_by_machine(&id) {
            continue;
        }
        out.entry((*source).to_owned())
            .or_default()
            .insert(target, value);
    }
    // Place names are spelled for the two page languages, whatever a row says.
    for source in clean {
        for lang in PAGE_EMBED_LANGS {
            if langs.is_some_and(|langs| !langs.contains(&lang)) {
                continue;
            }
            if let Some(spelled) = spelled_place(source, lang) {
                out.entry(source.to_owned())
                    .or_default()
                    .insert(lang.to_owned(), spelled);
            }
        }
    }
    Ok(out)
}

/// The checked rows saved for `texts` in `target`, in order; `None` where there is none. Never an error.
pub async fn saved_translations(
    db: &Db,
    texts: &[String],
    target: &str,
) -> Result<Vec<Option<String>>, DbError> {
    let map = cached_translations(db, texts, Some(&[target]), false, true).await?;
    Ok(texts
        .iter()
        .map(|t| map.get(t).and_then(|langs| langs.get(target)).cloned())
        .collect())
}

/// Attaches `titleI18n` from the cache: for `only_lang`, or `en` for titles not written in English.
pub async fn localize_listing_titles<T: HasTitles>(
    db: &Db,
    cards: Vec<T>,
    only_lang: Option<&str>,
) -> Vec<T> {
    localize(
        db,
        cards,
        only_lang,
        detect_lang::title_shown_translated_in_english,
    )
    .await
}

async fn localize<T: HasTitles>(
    db: &Db,
    mut cards: Vec<T>,
    only_lang: Option<&str>,
    takes_english: impl Fn(&str, Option<&str>) -> bool + Send,
) -> Vec<T> {
    if cards.is_empty() || only_lang == Some("vi") {
        return cards;
    }
    let lang = only_lang.unwrap_or("en");
    let takes: Vec<bool> = cards
        .iter()
        .map(|c| lang != "en" || takes_english(c.title(), c.title_vi()))
        .collect();
    let asked: Vec<String> = cards
        .iter()
        .zip(&takes)
        .filter(|(_, takes)| **takes)
        .map(|(c, _)| c.title().to_owned())
        .collect();
    if asked.is_empty() {
        return cards;
    }
    let checked = Language::from_code(lang).is_some_and(i18n_langs::is_ui_only);
    // Not strict: a database error leaves the cards as they are.
    let map = cached_translations(db, &asked, Some(&[lang]), false, checked)
        .await
        .unwrap_or_default();
    for (card, takes) in cards.iter_mut().zip(takes) {
        let value = map.get(card.title()).and_then(|langs| langs.get(lang));
        if let Some(value) = value.filter(|v| takes && !v.is_empty()) {
            card.set_title_i18n(lang, value.clone());
        }
    }
    cards
}

#[cfg(test)]
mod tests;
