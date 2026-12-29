//! `src/app/api/cron/warm-translations/route.ts`; unit `area:cron-warm-translations#1`, note `area-cron-warm-translations-1.md`.
//! The nightly job that fills the missing `Translation` rows of the UI catalogue (every language but English) and of
//! recent listing text (five languages).
//!
//! Where it differs from TypeScript: HEAD is a 405 (decision 4), listings of one moment are ordered by `id` (decision 5),
//! and a run that the service's stop cuts short ends between two languages with a 500.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::{Arc, LazyLock, OnceLock};

use axum::Router;
use axum::extract::{RawQuery, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use eno_base::i18n_langs::{LANGS, Language};
use eno_base::i18n_placeholders::template_intact;
use eno_core::cx::{Cx, Error};
use eno_db::{Db, DbError, DbTime};
use eno_guard::{Json, Secret, bare_500, error_text, only_get, without_head};
use js_compat::{json as js_json, text};
use serde_json::{Map, Value, json};
use sha1::{Digest, Sha1};

use crate::claude_first::AiEnv;
use crate::gemini::GeminiClients;
use crate::translate::{BatchOpts, Translator, spelled_place};

const PATH: &str = "/api/cron/warm-translations";
/// The top visitor languages: only these get listing text ahead of a visit.
const LISTING_WARM_LANGS: [&str; 5] = ["vi", "zh-Hans", "ko", "ja", "ru"];
const LISTING_WINDOW_MS: i64 = 30 * 24 * 60 * 60 * 1000;
const LISTING_ROWS: i64 = 400;
/// Strings of one language in one run, to bound what a provider can bill.
const PER_RUN: usize = 1500;

/// `UI_STRINGS` of `src/generated/ui-strings.ts`, exported. `None` only if the file is broken.
static UI_STRINGS: LazyLock<Option<Vec<String>>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../../contract/ui-strings.json")).ok()
});

/// What the job asks of [`Translator`].
pub trait Engine: Sync {
    /// `translateBatch(texts, lang, { source: 'warm-cron', refreshBrokenTemplates: true })`: in input order.
    fn warm_batch(
        &self,
        texts: &[String],
        lang: &str,
    ) -> impl Future<Output = Result<Vec<String>, DbError>> + Send;
}

impl Engine for Translator {
    async fn warm_batch(&self, texts: &[String], lang: &str) -> Result<Vec<String>, DbError> {
        let opts = BatchOpts {
            source: Some("warm-cron"),
            refresh_broken_templates: true,
            ..BatchOpts::default()
        };
        self.translate_batch(texts, lang, opts, None).await
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LangCount {
    /// Before the cap of one run.
    pub missing: u64,
    pub healed: u64,
}

#[derive(Debug, Default)]
pub struct WarmReport {
    pub total_missing: u64,
    pub total_healed: u64,
    /// In the order of the languages.
    pub report: Vec<(&'static str, LangCount)>,
}

impl WarmReport {
    /// `{ totalMissing, totalHealed, report }`, after what `into` holds.
    fn add_to(&self, into: &mut Map<String, Value>) {
        let report: Map<String, Value> = self
            .report
            .iter()
            .map(|(lang, n)| {
                let counts = json!({ "missing": n.missing, "healed": n.healed });
                ((*lang).to_owned(), counts)
            })
            .collect();
        into.insert("totalMissing".into(), self.total_missing.into());
        into.insert("totalHealed".into(), self.total_healed.into());
        into.insert("report".into(), report.into());
    }
}

fn sha1_hex(s: &str) -> String {
    use std::fmt::Write as _;
    Sha1::digest(s.as_bytes())
        .iter()
        .fold(String::with_capacity(40), |mut out, byte| {
            let _ = write!(out, "{byte:02x}");
            out
        })
}

/// `/\{[A-Za-z_][A-Za-z0-9_]*\}/`
fn is_template(s: &str) -> bool {
    s.split('{').skip(1).any(|after| {
        after.split_once('}').is_some_and(|(name, _)| {
            name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
    })
}

/// The first of each text, in order.
fn unique<'a>(texts: impl Iterator<Item = &'a String>) -> Vec<String> {
    let mut seen = HashSet::new();
    texts.filter(|t| seen.insert(t.as_str())).cloned().collect()
}

/// Title, description and location of the recent listings, newest first.
async fn listing_texts(db: &Db, now_ms: i64) -> Result<Vec<String>, DbError> {
    let since =
        DbTime::from_millis(now_ms.saturating_sub(LISTING_WINDOW_MS)).unwrap_or_else(DbTime::now);
    let rows: Vec<(String, String, String)> = sqlx::query_as(
        r#"SELECT title, description, location FROM "Listing" WHERE status = 'active' AND verified = true AND "postedAt" >= $1 ORDER BY "postedAt" DESC, id DESC LIMIT $2"#,
    )
    .bind(since)
    .bind(LISTING_ROWS)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .flat_map(|(title, description, location)| [title, description, location])
        .filter(|t| !text::trim(t).is_empty())
        .collect())
}

/// One language: what has no row, or a row that lost a placeholder, is translated.
async fn warm_language(
    db: &Db,
    engine: &impl Engine,
    lang: &str,
    corpus: &[String],
    hashes: &[String],
    templates: &HashMap<&str, &str>,
    template_hashes: &[&str],
) -> Result<LangCount, DbError> {
    let have: Vec<String> = sqlx::query_scalar(
        r#"SELECT hash FROM "Translation" WHERE target = $1 AND hash = ANY($2)"#,
    )
    .bind(lang)
    .bind(hashes)
    .fetch_all(db)
    .await?;
    let have: HashSet<String> = have.into_iter().collect();

    let broken: HashSet<String> = if template_hashes.is_empty() {
        HashSet::new()
    } else {
        let rows: Vec<(String, String)> = sqlx::query_as(
            r#"SELECT hash, value FROM "Translation" WHERE target = $1 AND hash = ANY($2)"#,
        )
        .bind(lang)
        .bind(template_hashes)
        .fetch_all(db)
        .await?;
        rows.into_iter()
            .filter(|(hash, value)| {
                templates
                    .get(hash.as_str())
                    .is_some_and(|source| !template_intact(Some(value), source))
            })
            .map(|(hash, _)| hash)
            .collect()
    };

    // Broken templates first: a big backlog must not push them past the cap.
    let entries = || corpus.iter().zip(hashes);
    let mut missing: Vec<String> = entries()
        .filter(|(_, hash)| broken.contains(*hash))
        .map(|(s, _)| s.clone())
        .collect();
    missing.extend(
        entries()
            .filter(|(s, hash)| {
                !have.contains(*hash) && !broken.contains(*hash) && spelled_place(s, lang).is_none()
            })
            .map(|(s, _)| s.clone()),
    );
    let count = missing.len() as u64;

    let mut healed = 0;
    if !missing.is_empty() {
        missing.truncate(PER_RUN);
        let out = engine.warm_batch(&missing, lang).await?;
        healed = out
            .iter()
            .zip(&missing)
            .filter(|(out, source)| {
                !out.is_empty() && out != source && template_intact(Some(out), source)
            })
            .count() as u64;
    }
    Ok(LangCount {
        missing: count,
        healed,
    })
}

/// The whole job. `ui` is the UI catalogue, `now_ms` the clock.
///
/// Stops before the next language when the service is stopping; the report then lacks the rest.
pub async fn run_warm_translations(
    db: &Db,
    engine: &impl Engine,
    ui: &[String],
    now_ms: i64,
) -> Result<WarmReport, DbError> {
    let ui_corpus = unique(ui.iter());
    let ui_hashes: Vec<String> = ui_corpus.iter().map(|s| sha1_hex(s)).collect();
    // UI only, never listing text.
    let templates: HashMap<&str, &str> = ui_corpus
        .iter()
        .zip(&ui_hashes)
        .filter(|(s, _)| is_template(s))
        .map(|(s, hash)| (hash.as_str(), s.as_str()))
        .collect();
    let template_hashes: Vec<&str> = ui_hashes
        .iter()
        .map(String::as_str)
        .filter(|hash| templates.contains_key(hash))
        .collect();

    let listings = listing_texts(db, now_ms).await?;
    let full_corpus = unique(ui_corpus.iter().chain(&listings));
    let full_hashes: Vec<String> = full_corpus.iter().map(|s| sha1_hex(s)).collect();

    let mut done = WarmReport::default();
    for lang in targets() {
        if db.is_stopping() {
            break;
        }
        let (corpus, hashes) = if LISTING_WARM_LANGS.contains(&lang) {
            (&full_corpus, &full_hashes)
        } else {
            (&ui_corpus, &ui_hashes)
        };
        let count = warm_language(
            db,
            engine,
            lang,
            corpus,
            hashes,
            &templates,
            &template_hashes,
        )
        .await?;
        done.total_missing += count.missing;
        done.total_healed += count.healed;
        done.report.push((lang, count));
    }
    Ok(done)
}

/// Nothing is translated: every text comes back as it is, so each is counted as missing and none as healed.
struct Nobody;

impl Engine for Nobody {
    async fn warm_batch(&self, texts: &[String], _lang: &str) -> Result<Vec<String>, DbError> {
        Ok(texts.to_vec())
    }
}

/// How much a run now would find missing. It asks no translator and writes nothing.
///
/// # Errors
/// The catalogue cannot be read, a query failed, or the service is stopping.
pub async fn rehearse(cx: &Cx) -> Result<Value, Error> {
    let ui = UI_STRINGS
        .as_deref()
        .ok_or_else(|| Error::Other("ui-strings.json cannot be read".to_owned()))?;
    let done = run_warm_translations(&cx.db, &Nobody, ui, DbTime::now().millis()).await?;
    if done.report.len() != targets().count() {
        return Err(Error::Other("cut short by a stop".to_owned()));
    }
    let mut counts = Map::new();
    done.add_to(&mut counts);
    Ok(counts.into())
}

fn targets() -> impl Iterator<Item = &'static str> {
    LANGS
        .into_iter()
        .filter(|lang| *lang != Language::En)
        .map(Language::as_str)
}

/// `readDryRun(url, false)`: this job has no dry run, so a request for one is refused and nothing runs.
fn asks_for_dry_run(query: &str) -> bool {
    // The `?` is the one the parser drops: a second one belongs to the first name, as in `new URL(url).searchParams`.
    js_compat::url::parse_query(&format!("?{query}"))
        .iter()
        .any(|(name, value)| {
            let name = name.to_ascii_lowercase();
            let value = text::trim(value).to_ascii_lowercase();
            let known = matches!(name.as_str(), "dry" | "dryrun" | "dry_run" | "dry-run");
            name.contains("dry") && !(known && matches!(value.as_str(), "0" | "false" | "no"))
        })
}

/// The answer to a request that may not start a run.
fn refusal(secret: Option<&Secret>, headers: &HeaderMap, query: &str) -> Option<Response> {
    let Some(secret) = secret else {
        return Some(error_text(
            StatusCode::SERVICE_UNAVAILABLE,
            "not_configured",
        ));
    };
    // The first of a repeated header, as `node:http` keeps it.
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.as_bytes().strip_prefix(b"Bearer "));
    if !token.is_some_and(|token| secret.is(token)) {
        return Some(error_text(StatusCode::UNAUTHORIZED, "unauthorized"));
    }
    asks_for_dry_run(query).then(|| error_text(StatusCode::BAD_REQUEST, "bad_request"))
}

/// Logs the counts and answers them.
fn answer(done: &WarmReport) -> Response {
    let mut line = Map::new();
    done.add_to(&mut line);
    if let Ok(line) = js_json::stringify(&line) {
        tracing::info!("[cron/warm-translations] {line}");
    }
    let mut body = Map::new();
    body.insert("ok".into(), true.into());
    done.add_to(&mut body);
    Json(body).into_response()
}

/// The Gemini backup is Vertex or nothing, as `geminiTranslate` asks it.
fn translator(cx: &Cx) -> Translator {
    let clients = GeminiClients::new(AiEnv::new(cx.config.clone()));
    let ai = clients.get_gemini_vertex().cloned();
    Translator::new(cx.clone(), ai, Arc::default())
}

async fn get_warm_translations(
    cx: Cx,
    shared: Arc<OnceLock<Translator>>,
    headers: HeaderMap,
    query: Option<String>,
) -> Response {
    let secret = cx.config.secret("CRON_SECRET");
    if let Some(refused) = refusal(secret.as_ref(), &headers, query.as_deref().unwrap_or("")) {
        return refused;
    }
    let Some(ui) = UI_STRINGS.as_deref() else {
        tracing::error!("[cron/warm-translations] ui-strings.json cannot be read");
        return bare_500();
    };
    let engine = shared.get_or_init(|| translator(&cx)).clone();
    let db = cx.db.clone();
    // A caller that gives up (curl after 900 s) stops neither the run nor the line about it.
    let run = cx.db.run_to_end(async move {
        let now_ms = DbTime::now().millis();
        match run_warm_translations(&db, &engine, ui, now_ms).await {
            Ok(done) if done.report.len() == targets().count() => Ok(answer(&done)),
            Ok(done) => {
                let languages = done.report.len();
                tracing::warn!(languages, "[cron/warm-translations] cut short by a stop");
                Ok(bare_500())
            }
            Err(error) => {
                tracing::error!(%error, "[cron/warm-translations] failed");
                Ok(bare_500())
            }
        }
    });
    let done: Result<Response, DbError> = run.await;
    done.unwrap_or_else(|error| {
        tracing::error!(%error, "[cron/warm-translations] failed");
        bare_500()
    })
}

pub fn routes() -> Router<Cx> {
    // One translator for the process: it remembers which provider is benched.
    let shared = Arc::new(OnceLock::new());
    let get = move |State(cx): State<Cx>, RawQuery(query): RawQuery, headers: HeaderMap| {
        get_warm_translations(cx, shared.clone(), headers, query)
    };
    without_head(Router::new().route(PATH, only_get(get)))
}

#[cfg(test)]
mod tests;
