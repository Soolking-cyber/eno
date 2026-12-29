//! `src/app/ask/route.ts`; unit `area:page-ask#1`, note `area-page-ask-1.md`.
//!
//! `POST /ask` and `GET /ask?q=…`: NLWeb v0.55 over the public listing search ([`crate::nlweb`]). No cookie is read,
//! nothing is changed but the two counters of the limits, and the answer is what the anonymous search of
//! `/api/mcp/search` gives. Any origin may call it. The limit by address runs before the body is read, and a body over
//! 4 KB is refused unread.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError, Weak},
    time::Duration,
};

use axum::{
    Extension, Router,
    body::Body,
    extract::State,
    http::{HeaderMap, Method, StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use eno_base::edition::Edition;
use eno_base::log::{ErrorInfo, log_error};
use eno_base::mcp_read_capped::header_text;
use eno_core::cx::Cx;
use eno_db::{Db, Window};
use eno_guard::{ClientIp, exports, rate_key_for_ip};
use eno_listings::semantic_rank::Engine;
use js_compat::number;
use js_compat::text::trim;
use js_compat::url::Query;
use serde_json::{Map, Value, json};
use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore},
    time::timeout,
};

use crate::agent_search::read_capped;
use crate::agent_search_intent::read_intent;
use crate::mcp_search_tools::{
    ListingRow as SearchRow, SearchDeps, SearchError, SearchOut, Surface, parse_args,
    search_listings,
};
use crate::nlweb::{
    AskRequest, Failure, ListingRow, failure_body, meta, parse_ask, sse_body, sse_failure,
    to_results, wants_stream, written,
};
use crate::ucp_ad_item::Lang;

const ASKS_PER_IP_PER_MIN: i32 = 30;
const ASKS_GLOBAL_PER_MIN: i32 = 1200;
const BODY_MAX: usize = 4096;

/// Searches in work in the whole process. Each takes places of the database's pool, which every other route needs too.
const SEARCHES: usize = 2;
/// How long a question waits for its turn before the answer is "too many".
const WAIT: Duration = Duration::from_secs(5);

/// One search at a time for each address (an IPv6 visitor holds a whole /64), [`SEARCHES`] for all of them.
struct Turns {
    all: Arc<Semaphore>,
    of_address: Mutex<HashMap<String, Weak<Semaphore>>>,
}

impl Turns {
    fn new() -> Self {
        Self {
            all: Arc::new(Semaphore::new(SEARCHES)),
            of_address: Mutex::default(),
        }
    }

    fn of(&self, address: &str) -> Arc<Semaphore> {
        let key = rate_key_for_ip(address);
        let mut turns = self
            .of_address
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(own) = turns.get(&key).and_then(Weak::upgrade) {
            return own;
        }
        turns.retain(|_, own| own.strong_count() > 0);
        let own = Arc::new(Semaphore::new(1));
        turns.insert(key, Arc::downgrade(&own));
        own
    }

    /// The address first: whoever waits for the own turn takes no place from the others. `None`: it took longer than [`WAIT`].
    async fn enter(&self, address: &str) -> Option<(OwnedSemaphorePermit, OwnedSemaphorePermit)> {
        let own = self.of(address);
        let both = async {
            let own = own.acquire_owned().await.ok()?;
            Some((own, Arc::clone(&self.all).acquire_owned().await.ok()?))
        };
        timeout(WAIT, both).await.ok().flatten()
    }
}

/// What the route asks of the rest of the server: a limit's count and the search.
trait Backend: Send + Sync + 'static {
    /// `rateLimit(name, key, limit, '1 m')`. It lets through when the database fails.
    fn allow(&self, name: &str, key: &str, limit: i32) -> impl Future<Output = bool> + Send;
    fn search(
        &self,
        args: &Map<String, Value>,
    ) -> impl Future<Output = Result<SearchOut, SearchError>> + Send;
}

struct Live<E: Engine> {
    db: Db,
    deps: SearchDeps<E>,
}

impl<E: Engine> Backend for Live<E> {
    async fn allow(&self, name: &str, key: &str, limit: i32) -> bool {
        let window = Window::minutes(1);
        self.db.rate_limit(name, key, limit, window).await.success
    }

    async fn search(&self, args: &Map<String, Value>) -> Result<SearchOut, SearchError> {
        search_listings(&self.deps, args, Surface::Site).await
    }
}

/// `deps` is the one of the process, shared with the search servers.
pub fn routes<E: Engine>(deps: SearchDeps<E>) -> Router<Cx> {
    group(move |cx: Cx| Live {
        db: cx.db,
        deps: deps.clone(),
    })
}

/// Apart from [`routes`] so that a test needs no [`Cx`].
fn group<S, B, F>(backend: F) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
    B: Backend,
    F: Fn(S) -> B + Send + Sync + 'static,
{
    let (backend, turns) = (Arc::new(backend), Arc::new(Turns::new()));
    // GET answers exactly as POST does.
    let ask = move |State(state): State<S>,
                    Extension(ClientIp(ip)): Extension<ClientIp>,
                    method: Method,
                    uri: Uri,
                    headers: HeaderMap,
                    body: Body| {
        let (backend, turns) = (backend(state), Arc::clone(&turns));
        async move { answer(&backend, &turns, &ip, &method, &uri, &headers, body).await }
    };
    Router::new().route(
        "/ask",
        exports()
            .get(ask.clone())
            .post(ask)
            .options(preflight)
            .done(),
    )
}

/// Any origin may call it: it reads no cookie and sends no credential.
const CORS: [(&str, &str); 2] = [
    ("access-control-allow-origin", "*"),
    ("access-control-expose-headers", "retry-after"),
];

/// A browser's preflight for the cross-origin POST.
async fn preflight() -> Response {
    (
        StatusCode::NO_CONTENT,
        CORS,
        [
            ("access-control-allow-methods", "GET, POST, OPTIONS"),
            (
                "access-control-allow-headers",
                "content-type, accept, accept-language",
            ),
            ("access-control-max-age", "86400"),
        ],
    )
        .into_response()
}

const JSON: [(&str, &str); 2] = [
    ("content-type", "application/json; charset=utf-8"),
    ("cache-control", "no-store"),
];
const SSE: [(&str, &str); 2] = [
    ("content-type", "text/event-stream; charset=utf-8"),
    ("cache-control", "no-cache"),
];

fn send(status: StatusCode, kind: [(&'static str, &'static str); 2], body: String) -> Response {
    let mut response = Response::new(Body::from(body));
    *response.status_mut() = status;
    for (name, value) in kind.into_iter().chain(CORS) {
        response.headers_mut().insert(
            header::HeaderName::from_static(name),
            header::HeaderValue::from_static(value),
        );
    }
    response
}

/// A failure in the form the caller asked for: an SSE `error` event for a streaming caller, else JSON.
fn failure(streaming: bool, f: &Failure, status: StatusCode) -> Response {
    let mut response = if streaming {
        send(status, SSE, sse_failure(f))
    } else {
        send(status, JSON, written(&failure_body(f)))
    };
    if status == StatusCode::TOO_MANY_REQUESTS {
        let retry = header::HeaderValue::from_static("60");
        response.headers_mut().insert(header::RETRY_AFTER, retry);
    }
    response
}

fn limited(streaming: bool) -> Response {
    let f = Failure::new(
        "RATE_LIMITED",
        "Too many questions right now. Wait a minute and try again.",
    );
    failure(streaming, &f, StatusCode::TOO_MANY_REQUESTS)
}

fn search_failed(streaming: bool, what: &str, error: String) -> Response {
    let info = ErrorInfo {
        name: None,
        message: error,
        stack: None,
    };
    let mut ctx = Map::new();
    ctx.insert("msg".to_owned(), what.into());
    log_error(info, ctx);
    let f = Failure::new("INTERNAL_ERROR", "The search failed. Try again shortly.");
    failure(streaming, &f, StatusCode::INTERNAL_SERVER_ERROR)
}

/// The request as the POST body it stands for. GET: `q` or `query` is `query.text`; `mode`, `streaming` and
/// `response_format` are the `prefer` fields of the same names. POST: the JSON body, read capped. `Err` = refused.
async fn read_ask(
    method: &Method,
    uri: &Uri,
    headers: &HeaderMap,
    body: Body,
    early: bool,
) -> Result<Value, Response> {
    let refuse = |message: &str, status| {
        Err(failure(
            early,
            &Failure::new("INVALID_QUERY", message),
            status,
        ))
    };
    if method == Method::GET || method == Method::HEAD {
        // [`Query::parse`] drops a question mark at the start, and the query may have one of its own.
        let sp = Query::parse(&format!("?{}", uri.query().unwrap_or_default()));
        let text = sp.get("q").or_else(|| sp.get("query")).unwrap_or_default();
        if trim(text).is_empty() {
            return refuse(
                "Add the question as ?q=… (or POST {\"query\": {\"text\": \"…\"}}).",
                StatusCode::BAD_REQUEST,
            );
        }
        let mut prefer = Map::new();
        for name in ["mode", "response_format"] {
            if let Some(value) = sp.get(name) {
                prefer.insert(name.to_owned(), value.into());
            }
        }
        if let Some(streaming) = sp.get("streaming") {
            let yes = ["1", "true", "yes"]
                .iter()
                .any(|word| trim(streaming).eq_ignore_ascii_case(word));
            prefer.insert("streaming".to_owned(), yes.into());
        }
        return Ok(json!({ "query": { "text": text }, "prefer": prefer }));
    }
    let declared = header_text(headers, "content-length");
    let raw = if declared.is_some_and(|n| number::from_text(&n) > BODY_MAX as f64) {
        None
    } else {
        match read_capped(body, BODY_MAX).await {
            Ok(raw) => raw,
            // A body that breaks off: the throw that TypeScript's `POST` catches.
            Err(e) => return Err(search_failed(early, "[nlweb] /ask failed", e.to_string())),
        }
    };
    let Some(raw) = raw else {
        return refuse("The body is too large.", StatusCode::PAYLOAD_TOO_LARGE);
    };
    match js_compat::json::parse(&raw) {
        Ok(value) => Ok(value),
        Err(_) => refuse(
            "The body must be JSON: {\"query\": {\"text\": \"…\"}}.",
            StatusCode::BAD_REQUEST,
        ),
    }
}

/// What the search tool is asked: "for rent", a price, "cheap" read into its own fields.
fn search_args(ask: &AskRequest) -> Value {
    let intent = read_intent(&ask.text);
    let mut args = Map::new();
    if !intent.text.is_empty() {
        args.insert("q".to_owned(), intent.text.into());
    }
    if let Ok(Value::Object(filters)) = serde_json::to_value(&intent.filters) {
        args.extend(filters);
    }
    let lang = match ask.lang {
        Lang::En => "en",
        Lang::Vi => "vi",
    };
    args.insert("lang".to_owned(), lang.into());
    args.insert("limit".to_owned(), 10.into());
    Value::Object(args)
}

fn item_row(row: SearchRow) -> ListingRow {
    ListingRow {
        title: row.title,
        price: Some(row.price),
        price_unit: Some(row.price_unit),
        listing_type: Some(row.listing_type),
        condition: row.condition,
        location: row.location,
        district: row.district,
        city: row.city,
        category: Some(row.category),
        image: row.image,
        posted_at: Some(row.posted_at),
        sponsored: row.sponsored == Some(true),
        url: row.url,
    }
}

async fn answer<B: Backend>(
    backend: &B,
    turns: &Turns,
    ip: &str,
    method: &Method,
    uri: &Uri,
    headers: &HeaderMap,
    body: Body,
) -> Response {
    let accept = header_text(headers, "accept");
    let accept = accept.as_deref();
    // Before the body is read only the Accept header can say "stream"; after it, `prefer.streaming` can too.
    let early = wants_stream(None, accept);
    if !backend.allow("nlweb-ask-ip", ip, ASKS_PER_IP_PER_MIN).await {
        return limited(early);
    }
    let body = match read_ask(method, uri, headers, body, early).await {
        Ok(body) => body,
        Err(refused) => return refused,
    };
    let prefer = body.get("prefer").and_then(Value::as_object);
    let streaming = wants_stream(prefer, accept);
    let fail = |f: Failure, status| failure(streaming, &f, status);
    let language = header_text(headers, "accept-language");
    let ask = match parse_ask(&body, accept, language.as_deref()) {
        Ok(ask) => ask,
        // A malformed request is a 400; an unsupported format or mode is a failure of the application, 200.
        Err(f) => {
            let status = if f.code == "INVALID_QUERY" {
                StatusCode::BAD_REQUEST
            } else {
                StatusCode::OK
            };
            return fail(f, status);
        }
    };
    if !backend
        .allow("nlweb-ask-all", "all", ASKS_GLOBAL_PER_MIN)
        .await
    {
        return limited(streaming);
    }
    // The tool's own input schema, then its handler: what `tools/call` of `/api/mcp/search` does.
    let Ok(args) = parse_args("search_listings", &search_args(&ask)) else {
        let f = Failure::new("INVALID_QUERY", "That question cannot be searched.");
        return fail(f, StatusCode::BAD_REQUEST);
    };
    let Some(_turn) = turns.enter(ip).await else {
        return limited(streaming);
    };
    let found = match backend.search(&args).await {
        Ok(found) => found,
        Err(SearchError::Tool(e)) => {
            let f = Failure {
                code: "INVALID_QUERY",
                message: e.message,
            };
            return fail(f, StatusCode::OK);
        }
        Err(SearchError::Internal(e)) => {
            return search_failed(streaming, "[nlweb] search failed", e.to_string());
        }
    };
    let site = Edition::Marketplace.site_name();
    if found.listings.is_empty() {
        let message = match ask.lang {
            Lang::Vi => format!("Không có tin đang đăng nào trên {site} khớp với yêu cầu."),
            Lang::En => format!("No live listings on {site} match that."),
        };
        let f = Failure {
            code: "NO_RESULTS",
            message,
        };
        return fail(f, StatusCode::OK);
    }
    let rows: Vec<ListingRow> = found.listings.into_iter().map(item_row).collect();
    let results = to_results(found.total as f64, &rows, &ask, site);
    if ask.streaming {
        send(StatusCode::OK, SSE, sse_body(&results))
    } else {
        let body = json!({ "_meta": meta(true, false), "results": results });
        send(StatusCode::OK, JSON, written(&body))
    }
}

#[cfg(test)]
#[path = "ask_tests.rs"]
mod tests;
