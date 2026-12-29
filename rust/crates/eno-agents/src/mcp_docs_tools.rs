//! `src/lib/mcp/docs-tools.ts`; unit `shared:lib/mcp#2`, note `shared-lib_mcp-2.md`.
//!
//! Two read-only tools over four documents the site builds itself. The descriptors are the answer of `docsToolDescriptors()`,
//! exported to `rust/contract/mcp-docs-tools.json`.
//!
//! A half of a surrogate pair that JavaScript would keep at a cut is U+FFFD here (DECISIONS 12). The counts in `llms.txt` are
//! those of the process's site facts, handed in once with [`share_site_facts`]; until then the document is built without counts.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    future::Future,
    pin::Pin,
    sync::{Arc, LazyLock, Mutex, MutexGuard, OnceLock, PoisonError},
};

use axum::{
    Router,
    body::{Body, to_bytes},
    http::Request,
};
use eno_base::site_identity::SiteCfg;
use eno_core::cx::Cx;
use eno_listings::site_facts::SiteFactsCache;
use js_compat::text::{is_space, to_lower_case, trim, utf16_len, utf16_slice, utf16_truncate};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::sync::watch;
use tower::ServiceExt;

use crate::llms_txt::{llms_index_body, marketplace_body};
use crate::routes::{md_agents, md_auth, md_pricing};

#[derive(Clone, Debug)]
pub struct Doc {
    pub id: &'static str,
    pub title: String,
    pub url: String,
    pub text: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct DocHit {
    pub doc_id: String,
    pub doc_title: String,
    pub section: String,
    pub url: String,
    pub snippet: String,
}

#[derive(Clone, Debug)]
pub struct DocsToolError {
    pub code: &'static str,
    pub message: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocsTool {
    SearchDocs,
    GetDoc,
}

/// Longest document text `get_doc` returns, in UTF-16 units.
const DOC_MAX: usize = 60_000;
const QUERY_MAX: usize = 200;

const NO_QUERY: DocsToolError = DocsToolError {
    code: "invalid_input",
    message: "Pass a few words to look up in `query`, e.g. \"rate limits\".",
};
const NO_DOC: DocsToolError = DocsToolError {
    code: "not_found",
    message: "No such document here right now. The ids are \"llms\", \"agents\", \"auth\" and, where this site publishes one, \"pricing\".",
};

impl DocsTool {
    #[must_use]
    pub fn by_name(name: &str) -> Option<Self> {
        match name {
            "search_docs" => Some(Self::SearchDocs),
            "get_doc" => Some(Self::GetDoc),
            _ => None,
        }
    }

    fn argument_name(self) -> &'static str {
        match self {
            Self::SearchDocs => "query",
            Self::GetDoc => "id",
        }
    }

    /// zod step: `arguments` None/Null = {}; Err = the joined issue string (route wraps it as invalid_input).
    ///
    /// # Errors
    /// What zod says of the one argument, worded as the route words it.
    pub fn parse_args(self, arguments: Option<&Value>) -> Result<String, String> {
        let name = self.argument_name();
        let field = match arguments {
            None | Some(Value::Null) => None,
            Some(Value::Object(fields)) => fields.get(name),
            Some(other) => {
                let kind = kind(other);
                return Err(format!(
                    "(root): Invalid input: expected object, received {kind}"
                ));
            }
        };
        match field {
            Some(Value::String(text)) => Ok(text.clone()),
            other => {
                let kind = other.map_or("undefined", kind);
                Err(format!(
                    "{name}: Invalid input: expected string, received {kind}"
                ))
            }
        }
    }

    /// The handler. `arg` is what [`parse_args`](Self::parse_args) gave.
    ///
    /// # Errors
    /// An empty query, or an id that no document has.
    pub async fn call(self, st: &Cx, arg: &str, origin: &str) -> Result<Value, DocsToolError> {
        self.handle(arg, load_docs(st, origin, now_ms())).await
    }

    /// `docs` is awaited only when the argument asks for the documents.
    async fn handle(
        self,
        arg: &str,
        docs: impl Future<Output = Arc<Vec<Doc>>>,
    ) -> Result<Value, DocsToolError> {
        match self {
            Self::SearchDocs => {
                let query = utf16_truncate(trim(arg), QUERY_MAX);
                if query.is_empty() {
                    return Err(NO_QUERY);
                }
                Ok(json!({ "results": search_docs(&docs.await, &query, 5) }))
            }
            Self::GetDoc => {
                let id = trim(arg);
                if id.is_empty() {
                    return Err(NO_DOC);
                }
                let docs = docs.await;
                let doc = docs.iter().find(|doc| doc.id == id).ok_or(NO_DOC)?;
                Ok(json!({
                    "id": doc.id,
                    "title": doc.title,
                    "url": doc.url,
                    "text": utf16_slice(&doc.text, 0, Some(DOC_MAX as isize)),
                    "truncated": utf16_len(&doc.text) > DOC_MAX,
                }))
            }
        }
    }
}

/// zod's word for the type of a JSON value.
fn kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn now_ms() -> i64 {
    let nanos = time::OffsetDateTime::now_utc().unix_timestamp_nanos();
    i64::try_from(nanos.div_euclid(1_000_000)).unwrap_or(0)
}

// ---- loading ----

const TTL_MS: i64 = 10 * 60_000;
/// After a document FAILED to load (an error, not a 404) the set is kept only this long.
const TTL_AFTER_FAILURE_MS: i64 = 30_000;

/// What one document's builder answered: the status and, if it could be read, the body. `Err`: it could not be built.
type Loaded = Result<(u16, Result<String, String>), String>;
type Load = Pin<Box<dyn Future<Output = Loaded> + Send>>;

struct Source {
    id: &'static str,
    path: &'static str,
    load: Load,
}

struct Kept {
    at: i64,
    ttl: i64,
    docs: Arc<Vec<Doc>>,
}

type Running = watch::Receiver<Option<Arc<Vec<Doc>>>>;

#[derive(Default)]
struct State {
    kept: Option<Kept>,
    running: Option<Running>,
}

/// One load at a time; callers that arrive while it runs share it. Cheap to clone; all clones are one cache.
#[derive(Clone, Default)]
struct DocsCache(Arc<Mutex<State>>);

static DOCS: LazyLock<DocsCache> = LazyLock::new(DocsCache::default);

impl DocsCache {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The load runs in a task of its own: it ends and fills the cache also when the request that began it is dropped.
    async fn load(
        &self,
        origin: &str,
        now: i64,
        sources: impl FnOnce() -> Vec<Source>,
    ) -> Arc<Vec<Doc>> {
        let mut outcome = {
            let mut state = self.lock();
            if let Some(kept) = &state.kept
                && now.saturating_sub(kept.at) < kept.ttl
            {
                return Arc::clone(&kept.docs);
            }
            // A load that was dropped with its runtime has closed its channel.
            let running = state.running.take().filter(|r| r.has_changed().is_ok());
            let running = running.unwrap_or_else(|| self.start(origin.to_owned(), now, sources()));
            state.running.insert(running).clone()
        };
        match outcome.wait_for(Option::is_some).await {
            Ok(docs) => docs.clone().unwrap_or_default(),
            Err(_) => Arc::default(),
        }
    }

    fn start(&self, origin: String, now: i64, sources: Vec<Source>) -> Running {
        let (send, receive) = watch::channel(None);
        let cache = self.clone();
        tokio::spawn(async move {
            let (docs, failed) = fetch_docs(&origin, sources).await;
            let docs = Arc::new(docs);
            {
                let mut state = cache.lock();
                state.kept = Some(Kept {
                    // The START of the load.
                    at: now,
                    ttl: if failed { TTL_AFTER_FAILURE_MS } else { TTL_MS },
                    docs: Arc::clone(&docs),
                });
                state.running = None;
            }
            // Nobody may be waiting any more.
            let _ = send.send(Some(docs));
        });
        receive
    }
}

/// One after the other. The flag says whether a document failed.
async fn fetch_docs(origin: &str, sources: Vec<Source>) -> (Vec<Doc>, bool) {
    let mut docs = Vec::new();
    let mut failed = false;
    for Source { id, path, load } in sources {
        // A task of its own, so that a panic in a builder loses that one document only.
        let loaded = tokio::spawn(load)
            .await
            .unwrap_or_else(|panic| Err(panic.to_string()));
        let (status, body) = match loaded {
            Ok(answered) => answered,
            Err(error) => {
                failed = true;
                tracing::error!(path, error, "[mcp-docs] could not load");
                continue;
            }
        };
        if status != 200 {
            failed |= status >= 500;
            continue;
        }
        let text = match body {
            // `res.text()` drops one byte-order mark.
            Ok(mut text) => {
                if text.starts_with('\u{feff}') {
                    text.remove(0);
                }
                text
            }
            Err(error) => {
                failed = true;
                tracing::error!(path, error, "[mcp-docs] could not read");
                continue;
            }
        };
        docs.push(Doc {
            id,
            title: title_of(&text).unwrap_or(path).to_owned(),
            url: format!("{origin}{path}"),
            text,
        });
    }
    (docs, failed)
}

/// `/^# (.+)$/m`, the group trimmed. JavaScript ends a line at any of these four.
fn title_of(text: &str) -> Option<&str> {
    text.split(['\n', '\r', '\u{2028}', '\u{2029}'])
        .find_map(|line| line.strip_prefix("# ").filter(|rest| !rest.is_empty()))
        .map(trim)
}

// ---- the four sources ----

static SITE_FACTS: OnceLock<SiteFactsCache> = OnceLock::new();

/// Hands in the process's one cache of site facts, the one `/llms.txt` reads. The first call counts.
pub fn share_site_facts(facts: SiteFactsCache) {
    let _ = SITE_FACTS.set(facts);
}

/// Whether [`share_site_facts`] was called: the server's start must.
#[must_use]
pub fn site_facts_shared() -> bool {
    SITE_FACTS.get().is_some()
}

async fn llms(cx: Cx) -> Loaded {
    let site = SiteCfg::new(cx.config.get("NEXT_PUBLIC_APP_URL"));
    let body = match SITE_FACTS.get() {
        Some(facts) => llms_index_body(&site, facts).await,
        None => {
            tracing::warn!("[mcp-docs] no site facts were handed in: llms.txt has no counts");
            marketplace_body(&site, None, false, now_ms())
        }
    };
    Ok((200, Ok(body)))
}

/// The state a route group asks for: the context, or nothing.
trait FromCx {
    fn from_cx(cx: &Cx) -> Self;
}

impl FromCx for Cx {
    fn from_cx(cx: &Cx) -> Self {
        cx.clone()
    }
}

impl FromCx for () {
    fn from_cx(_: &Cx) -> Self {}
}

/// What the `GET` of a route group answers, asked in the process.
async fn served<S>(routes: Router<S>, cx: Cx, path: &'static str) -> Loaded
where
    S: FromCx + Clone + Send + Sync + 'static,
{
    let request = Request::get(path)
        .body(Body::empty())
        .map_err(|error| error.to_string())?;
    let routes: Router = routes.with_state(S::from_cx(&cx));
    let Ok(response) = routes.oneshot(request).await;
    let status = response.status().as_u16();
    let body = to_bytes(response.into_body(), usize::MAX)
        .await
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .map_err(|error| error.to_string());
    Ok((status, body))
}

fn sources(cx: &Cx) -> Vec<Source> {
    let source = |id, path, load: Load| Source { id, path, load };
    let (for_llms, for_agents) = (cx.clone(), cx.clone());
    // The two files take the configured address, as their routes do.
    let site = SiteCfg::new(cx.config.get("NEXT_PUBLIC_APP_URL"));
    let for_pricing = site.clone();
    vec![
        source("llms", "/llms.txt", Box::pin(llms(for_llms))),
        source(
            "agents",
            "/agents.md",
            Box::pin(async move { served(md_agents::routes(), for_agents, "/md/agents").await }),
        ),
        source(
            "auth",
            "/auth.md",
            Box::pin(async move {
                md_auth::auth_markdown(eno_base::site_identity::site_origin(&site))
                    .map(|text| (200, Ok(text)))
                    .ok_or_else(|| "the built-in auth.md is broken".to_owned())
            }),
        ),
        source(
            "pricing",
            "/pricing.md",
            Box::pin(async move {
                let origin = eno_base::site_identity::site_origin(&for_pricing);
                // None where the route answers 404: left out, not a failure.
                Ok(md_pricing::pricing_markdown(origin)
                    .map_or((404, Ok(String::new())), |text| (200, Ok(text))))
            }),
        ),
    ]
}

/// The published documents, as their URLs serve them now. `origin` only builds `url`.
pub async fn load_docs(st: &Cx, origin: &str, now_ms: i64) -> Arc<Vec<Doc>> {
    DOCS.load(origin, now_ms, || sources(st)).await
}

// ---- search ----

struct Section<'a> {
    doc: &'a Doc,
    heading: &'a str,
    body: String,
}

/// `^#{1,4} (.+)$` on one line: `.` takes no line end, and without the `m` flag `$` is the end of the line.
fn heading_of(line: &str) -> Option<&str> {
    let after = line.trim_start_matches('#');
    let hashes = line.len() - after.len();
    let rest = after.strip_prefix(' ')?;
    let one_line = !rest.contains(['\r', '\u{2028}', '\u{2029}']);
    ((1..=4).contains(&hashes) && !rest.is_empty() && one_line).then_some(rest)
}

fn sections<'a>(doc: &'a Doc, out: &mut Vec<Section<'a>>) {
    fn emit<'a>(out: &mut Vec<Section<'a>>, doc: &'a Doc, heading: &'a str, body: &[&str]) {
        if body.iter().any(|line| !trim(line).is_empty()) {
            let body = trim(&body.join("\n")).to_owned();
            out.push(Section { doc, heading, body });
        }
    }
    let mut heading = doc.title.as_str();
    let mut body: Vec<&str> = Vec::new();
    let mut fenced = false;
    for line in doc.text.split('\n') {
        let start = line.trim_start_matches(is_space);
        if start.starts_with("```") || start.starts_with("~~~") {
            fenced = !fenced;
        }
        match heading_of(line).filter(|_| !fenced) {
            Some(next) => {
                emit(out, doc, heading, &body);
                heading = trim(next);
                body.clear();
            }
            None => body.push(line),
        }
    }
    emit(out, doc, heading, &body);
}

/// The runs of letters and numbers: what `split(/[^\p{L}\p{N}]+/u)` leaves. `None` only for a broken expression.
static WORD: LazyLock<Option<regress::Regex>> =
    LazyLock::new(|| regress::Regex::with_flags(r"[\p{L}\p{N}]+", "u").ok());

fn terms(query: &str) -> Vec<String> {
    let lower = to_lower_case(query);
    let mut terms: Vec<String> = Vec::new();
    for found in WORD.iter().flat_map(|word| word.find_iter(&lower)) {
        let term = &lower[found.range()];
        if utf16_len(term) >= 2 && !terms.iter().any(|kept| kept == term) {
            terms.push(term.to_owned());
        }
    }
    terms
}

/// The best-matching sections: a term in the heading counts three, each occurrence in the body once.
#[must_use]
pub fn search_docs(docs: &[Doc], query: &str, limit: usize) -> Vec<DocHit> {
    let terms = terms(query);
    if terms.is_empty() {
        return Vec::new();
    }
    let mut all = Vec::new();
    for doc in docs {
        sections(doc, &mut all);
    }
    let mut scored: Vec<(usize, Section<'_>)> = all
        .into_iter()
        .filter_map(|section| {
            let head = to_lower_case(section.heading);
            let body = to_lower_case(&section.body);
            let score: usize = terms
                .iter()
                .map(|term| {
                    let in_head = if head.contains(term.as_str()) { 3 } else { 0 };
                    in_head + body.matches(term.as_str()).count()
                })
                .sum();
            (score > 0).then_some((score, section))
        })
        .collect();
    // Stable: ties keep the order of documents and sections.
    scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    scored
        .into_iter()
        .take(limit)
        .map(|(_, section)| DocHit {
            doc_id: section.doc.id.to_owned(),
            doc_title: section.doc.title.clone(),
            section: section.heading.to_owned(),
            url: section.doc.url.clone(),
            snippet: snippet(&section.body, &terms),
        })
        .collect()
}

/// Around the first match in the body; from the top when only the heading matched. The index is measured in the lower-cased
/// body and applied to the original one, in UTF-16 units, as TypeScript does.
fn snippet(body: &str, terms: &[String]) -> String {
    let lower = to_lower_case(body);
    let first = terms
        .iter()
        .filter_map(|term| lower.find(term.as_str()))
        .min();
    let at = first.map_or(0, |byte| utf16_len(&lower[..byte]).saturating_sub(80));
    let at = isize::try_from(at).unwrap_or(isize::MAX);
    trim(&utf16_slice(body, at, Some(at.saturating_add(400)))).to_owned()
}

/// Empty only if the built-in file is broken, which the tests rule out.
static DESCRIPTORS: LazyLock<Vec<Value>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contract/mcp-docs-tools.json")).unwrap_or_default()
});

#[must_use]
pub fn docs_tool_descriptors() -> &'static [Value] {
    &DESCRIPTORS
}

#[cfg(test)]
#[path = "mcp_docs_tools_tests.rs"]
mod tests;
