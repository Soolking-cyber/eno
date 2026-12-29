//! `src/app/api/agent-search/route.ts`; unit `area:agent-search#1`, note `area-agent-search-1.md`.
//!
//! The site's own free search for agents, as Markdown: GET, POST (text or JSON) and OPTIONS `/api/agent-search`.
#![warn(unused, clippy::all, clippy::todo)]

use std::future::Future;
use std::sync::{Arc, LazyLock};

use axum::Router;
use axum::body::Body;
use axum::extract::{Extension, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use eno_base::guides_registry::guides;
use eno_base::log::{ErrorInfo, log_error};
use eno_core::cx::Cx;
use eno_db::{BoxFuture, Db, DbTime, Window};
use eno_guard::{ClientIp, as_next_sends, exports};
use eno_listings::semantic_rank::Engine;
use js_compat::number;
use js_compat::text::nfc;
use js_compat::url::parse_query;
use regress::Regex;
use serde_json::{Map, Value};

use crate::agent_search::{
    AGENT_GUIDES_MAX, AgentListing, AgentPage, AgentPaging, RenderOpts, agent_search_url,
    match_guides, read_capped, read_paging, read_query, render_answer, search_with_fallback,
};
use crate::agent_search_intent::{Field, IntentFilters, filters_from_params, read_intent};
use crate::mcp_search_tools::{
    SearchDeps, SearchError, SearchOut, Surface, parse_args, search_listings,
};

const PER_IP_PER_MIN: i32 = 20;
const GLOBAL_PER_MIN: i32 = 300;
const BODY_MAX: usize = 4096;
const PATH: &str = "/api/agent-search";
const TOOL: &str = "search_listings";

const BUSY: &str = "Too many searches right now. Wait a minute and try again.\n";
const NO_QUERY: &str =
    "Add your search as ?q=… (for example /api/agent-search?q=studio%20district%201).\n";
const TOO_LARGE: &str = "The body is too large.\n";
const FAILED: &str = "The search failed. Try again shortly.\n";
const UNAVAILABLE: &str = "The search is unavailable right now. Try again shortly, or use the MCP server at https://eno.vn/api/mcp/search.\n";

/// The fields of the address as they are searched and written back into an address, in their order.
type Filters = Vec<(&'static str, Field)>;

/// What the route asks of the outside: the limiter's rows and the search tool.
trait Backend: Send + Sync + 'static {
    /// `SITE_ORIGIN`.
    fn origin(&self) -> &str;
    /// `new Date()`, which says which guides are out.
    fn now(&self) -> DbTime;
    /// One attempt of `key` under the limit `name`, per minute.
    fn allow(&self, name: &str, key: &str, limit: i32) -> impl Future<Output = bool> + Send;
    /// The handler of `search_listings`, the site's one.
    fn search(
        &self,
        args: &Map<String, Value>,
    ) -> impl Future<Output = Result<SearchOut, SearchError>> + Send;
}

struct Site<E: Engine> {
    db: Db,
    origin: String,
    search: SearchDeps<E>,
}

impl<E: Engine> Backend for Site<E> {
    fn origin(&self) -> &str {
        &self.origin
    }

    fn now(&self) -> DbTime {
        DbTime::now()
    }

    async fn allow(&self, name: &str, key: &str, limit: i32) -> bool {
        let window = Window::minutes(1);
        self.db.rate_limit(name, key, limit, window).await.success
    }

    async fn search(&self, args: &Map<String, Value>) -> Result<SearchOut, SearchError> {
        search_listings(&self.search, args, Surface::Site).await
    }
}

/// The route, over the search tool the service made at its start.
pub fn routes<E: Engine>(search: SearchDeps<E>) -> Router<Cx> {
    routes_with(move |cx: &Cx| {
        let origin = cx.config.get("NEXT_PUBLIC_APP_URL");
        Site {
            db: cx.db.clone(),
            origin: origin
                .filter(|origin| !origin.is_empty())
                .unwrap_or("https://eno.vn")
                .to_owned(),
            search: search.clone(),
        }
    })
}

fn routes_with<S, B>(backend: impl Fn(&S) -> B + Clone + Send + Sync + 'static) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
    B: Backend,
{
    let other = backend.clone();
    let methods = exports()
        .get(
            move |State(state): State<S>,
                  Extension(ClientIp(ip)): Extension<ClientIp>,
                  uri: Uri| {
                let backend = Arc::new(backend(&state));
                async move { get(&backend, &ip, &uri).await }
            },
        )
        .post(
            move |State(state): State<S>,
                  Extension(ClientIp(ip)): Extension<ClientIp>,
                  uri: Uri,
                  headers: HeaderMap,
                  body: Body| {
                let backend = Arc::new(other(&state));
                async move { post(&backend, &ip, &uri, &headers, body).await }
            },
        )
        .options(async || options())
        .done();
    as_next_sends(Router::new().route(PATH, methods))
}

/// `md`: every answer with words.
fn md(body: String, status: StatusCode) -> Response {
    let headers = [
        (header::CONTENT_TYPE, "text/markdown; charset=utf-8"),
        (header::CACHE_CONTROL, "no-store"),
        (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
        (HeaderName::from_static("x-robots-tag"), "noindex"),
    ];
    (status, headers, body).into_response()
}

/// An answer that asks to come back in a minute.
fn later(body: &str, status: StatusCode) -> Response {
    let mut response = md(body.to_owned(), status);
    response
        .headers_mut()
        .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
    response
}

fn busy() -> Response {
    later(BUSY, StatusCode::TOO_MANY_REQUESTS)
}

fn options() -> Response {
    let headers = [
        (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
        (header::ACCESS_CONTROL_ALLOW_METHODS, "GET, POST, OPTIONS"),
        (header::ACCESS_CONTROL_ALLOW_HEADERS, "content-type"),
        (header::ACCESS_CONTROL_MAX_AGE, "86400"),
    ];
    (StatusCode::NO_CONTENT, headers).into_response()
}

/// Per address, before any body is read.
async fn per_ip(backend: &impl Backend, ip: &str) -> bool {
    backend.allow("agent-search-ip", ip, PER_IP_PER_MIN).await
}

fn params(uri: &Uri) -> Vec<(String, String)> {
    parse_query(uri.query().unwrap_or_default())
}

fn first<'a>(sp: &'a [(String, String)], name: &str) -> Option<&'a str> {
    let found = sp.iter().find(|(key, _)| key == name);
    found.map(|(_, value)| value.as_str())
}

/// `q`, or `query`.
fn query_param(sp: &[(String, String)]) -> Option<&str> {
    first(sp, "q").or_else(|| first(sp, "query"))
}

/// The fields the caller gave, or none at all with `raw=1`: either way, nothing is read out of the words.
fn given_filters(sp: &[(String, String)]) -> Option<Filters> {
    filters_from_params(sp).or_else(|| (first(sp, "raw") == Some("1")).then(Vec::new))
}

async fn get<B: Backend>(backend: &Arc<B>, ip: &str, uri: &Uri) -> Response {
    if !per_ip(&**backend, ip).await {
        return busy();
    }
    let sp = params(uri);
    let q = read_query(query_param(&sp), None);
    answer(backend, q, read_paging(&sp), given_filters(&sp)).await
}

async fn post<B: Backend>(
    backend: &Arc<B>,
    ip: &str,
    uri: &Uri,
    headers: &HeaderMap,
    body: Body,
) -> Response {
    if !per_ip(&**backend, ip).await {
        return busy();
    }
    let length = header_text(headers, header::CONTENT_LENGTH);
    #[allow(clippy::cast_precision_loss)] // 4096.
    let declared = length.is_some_and(|length| number::from_text(&length) > BODY_MAX as f64);
    let text = if declared {
        None
    } else {
        match read_capped(body, BODY_MAX).await {
            Ok(text) => text,
            Err(error) => {
                report("[agent-search] failed", &error);
                return md(FAILED.to_owned(), StatusCode::INTERNAL_SERVER_ERROR);
            }
        }
    };
    let Some(text) = text else {
        return md(TOO_LARGE.to_owned(), StatusCode::PAYLOAD_TOO_LARGE);
    };
    let kind = header_text(headers, header::CONTENT_TYPE).unwrap_or_default();
    let sp = params(uri);
    let q = read_query(query_param(&sp), Some((&kind, &text)));
    answer(backend, q, read_paging(&sp), given_filters(&sp)).await
}

/// `req.headers.get(name)`: all values of the name, as one.
fn header_text(headers: &HeaderMap, name: HeaderName) -> Option<String> {
    let values: Vec<String> = headers
        .get_all(name)
        .iter()
        .map(|value| String::from_utf8_lossy(value.as_bytes()).into_owned())
        .collect();
    (!values.is_empty()).then(|| values.join(", "))
}

/// Any Vietnamese mark but é and è, which English borrows. `None` only if it does not compile; a test says it does.
static VIETNAMESE: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::with_flags("[ăâđêôơưáàãíìĩóòõúùũýạ-ỹ]", "i").ok());

fn language(q: &str) -> &'static str {
    let composed = nfc(q);
    let found = VIETNAMESE
        .as_ref()
        .is_some_and(|marks| marks.find(&composed).is_some());
    if found { "vi" } else { "en" }
}

/// The given fields as the tool's schema refuses them, each as `name (message)`, in the schema's order.
fn refused(given: &Filters) -> Vec<String> {
    const SCHEMA: [&str; 4] = ["type", "price_min", "price_max", "sort"];
    let message = |name: &str| {
        let (_, field) = given.iter().find(|(key, _)| *key == name)?;
        match field {
            Field::Text(text) => {
                let one = Map::from_iter([(name.to_owned(), Value::from(text.as_str()))]);
                let issue = parse_args(TOOL, &Value::Object(one)).err()?;
                let message = issue.split_once(": ").map(|(_, message)| message);
                Some(message.unwrap_or(&issue).to_owned())
            }
            // A JSON value cannot hold these, so zod's words for them are written here.
            Field::Num(n) => (!n.is_finite()).then(|| {
                let got = number::to_string(*n);
                format!("Invalid input: expected number, received {got}")
            }),
        }
    };
    SCHEMA
        .iter()
        .filter_map(|name| Some(format!("{name} ({})", message(name)?)))
        .collect()
}

/// `intentFilters`, as fields.
fn intent_fields(f: &IntentFilters) -> Filters {
    let text = |name, value: Option<&str>| value.map(|v| (name, Field::Text(v.to_owned())));
    let price = |name, value: Option<f64>| value.map(|v| (name, Field::Num(v)));
    [
        text("type", f.r#type),
        text("category", f.category),
        text("subcategory", f.subcategory),
        price("price_min", f.price_min),
        price("price_max", f.price_max),
        text("sort", f.sort),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// The fields as an address writes them.
fn written(filters: &Filters) -> Vec<(&str, String)> {
    filters
        .iter()
        .map(|(name, field)| {
            let value = match field {
                Field::Text(text) => text.clone(),
                Field::Num(n) => number::to_string(*n),
            };
            (*name, value)
        })
        .collect()
}

/// `search_listings`' answer as one page. An input the tool's schema refuses is an empty one.
async fn search_page(
    backend: &impl Backend,
    q: &str,
    filters: &Filters,
    lang: &str,
    offset: f64,
    limit: u32,
) -> Result<AgentPage, SearchError> {
    let mut args = Map::new();
    if !q.is_empty() {
        args.insert("q".to_owned(), q.into());
    }
    for (name, field) in filters {
        let value = match field {
            Field::Text(text) => Value::from(text.as_str()),
            // Not finite: null, which the schema refuses as it does the number.
            Field::Num(n) => Value::from(*n),
        };
        args.insert((*name).to_owned(), value);
    }
    args.insert("lang".to_owned(), lang.into());
    args.insert("limit".to_owned(), limit.into());
    args.insert("offset".to_owned(), offset.into());
    let Ok(args) = parse_args(TOOL, &Value::Object(args)) else {
        return Ok(AgentPage {
            total: 0.0,
            listings: Vec::new(),
            next_offset: None,
            capped: false,
        });
    };
    Ok(page(backend.search(&args).await?))
}

fn page(found: SearchOut) -> AgentPage {
    let listings: Vec<AgentListing> = found
        .listings
        .into_iter()
        .map(|row| AgentListing {
            title: Some(row.title.into()),
            url: Some(row.url.into()),
            price: Some(row.price.into()),
            price_unit: Some(row.price_unit.into()),
            location: row.location.map(Value::from),
            city: row.city.map(Value::from),
            category: Some(row.category.into()),
            subcategory: row.subcategory.map(Value::from),
            listing_type: Some(row.listing_type.into()),
            sponsored: row.sponsored.map(Value::from),
            posted_at: Some(row.posted_at.into()),
        })
        .collect();
    // Counts of rows: whole numbers far below 2^53.
    #[allow(clippy::cast_precision_loss)]
    let (total, rows, next_offset) = (
        found.total as f64,
        listings.len() as f64,
        found.next_offset.map(|offset| offset as f64),
    );
    AgentPage {
        total: if total == 0.0 { rows } else { total },
        listings,
        next_offset,
        capped: found.capped,
    }
}

async fn answer<B: Backend>(
    backend: &Arc<B>,
    q: Option<String>,
    paging: AgentPaging,
    given: Option<Filters>,
) -> Response {
    let Some(q) = q.filter(|q| !q.is_empty()) else {
        return md(NO_QUERY.to_owned(), StatusCode::BAD_REQUEST);
    };
    if !backend
        .allow("agent-search-all", "all", GLOBAL_PER_MIN)
        .await
    {
        return busy();
    }
    let lang = language(&q);
    let guide_hits = if paging.offset == 0.0 {
        match_guides(&q, guides(), backend.now(), AGENT_GUIDES_MAX)
    } else {
        Vec::new()
    };
    if let Some(given) = &given {
        let issues = refused(given);
        if !issues.is_empty() {
            let issues = issues.join("; ");
            return md(
                format!(
                    "These search fields are not valid: {issues}. Prices are whole đồng digits (price_max=6000000); type is sell, rent, job or wanted; sort is best, recent, price-low or price-high.\n"
                ),
                StatusCode::BAD_REQUEST,
            );
        }
    }
    let intent = given.is_none().then(|| read_intent(&q));
    let filters = match (&given, &intent) {
        (Some(given), _) => given.clone(),
        (None, Some(intent)) => intent_fields(&intent.filters),
        (None, None) => Vec::new(),
    };
    let words = intent.as_ref().map_or(q.as_str(), |i| i.text.as_str());
    let origin = backend.origin();
    let filters = &Arc::new(filters);
    // Boxed as `Send` here, where the lifetimes are still known.
    let found: BoxFuture<'_, _> = Box::pin(search_with_fallback(
        words,
        &paging,
        // Not an async closure, and owning all it reads: the future of one borrows the words, and the compiler cannot then
        // show that it may move between threads.
        {
            let (backend, filters) = (Arc::clone(backend), Arc::clone(filters));
            let limit = paging.limit;
            move |query: &str, offset: f64| -> BoxFuture<'static, Result<AgentPage, SearchError>> {
                let (backend, filters) = (Arc::clone(&backend), Arc::clone(&filters));
                let query = query.to_owned();
                Box::pin(async move {
                    search_page(&*backend, &query, &filters, lang, offset, limit).await
                })
            }
        },
        |query: &str, offset: f64| {
            let state = written(filters);
            agent_search_url(origin, query, offset, &paging, Some(&state))
        },
    ));
    let (page, close) = match found.await {
        Ok(found) => found,
        // The tool's own refusal: its sentence is the answer, with the guides.
        Err(SearchError::Tool(refusal)) => {
            let opts = RenderOpts {
                offset: paging.offset,
                notice: Some(refusal.message),
                ..RenderOpts::default()
            };
            let body = render_answer(&q, &[], 0.0, &guide_hits, &opts);
            return md(body, StatusCode::OK);
        }
        // An outage is not "no match".
        Err(SearchError::Internal(error)) => {
            report("[agent-search] listing search failed", &error);
            return later(UNAVAILABLE, StatusCode::SERVICE_UNAVAILABLE);
        }
    };
    let mut opts = RenderOpts {
        offset: paging.offset,
        more: page.next_offset.map(|offset| {
            let state = given.as_ref().map(written);
            agent_search_url(origin, &q, offset, &paging, state.as_deref())
        }),
        capped: page.capped,
        close,
        ..RenderOpts::default()
    };
    if let Some(intent) = intent.filter(|intent| !intent.read.is_empty()) {
        let start = AgentPaging {
            offset: 0.0,
            ..paging
        };
        opts.raw = agent_search_url(origin, &q, 0.0, &start, Some(&[]));
        opts.read = intent.read;
        opts.words = intent.text;
    }
    let body = render_answer(&q, &page.listings, page.total, &guide_hits, &opts);
    md(body, StatusCode::OK)
}

fn report(op: &str, error: &dyn std::fmt::Display) {
    let error = ErrorInfo {
        name: Some("Error".to_owned()),
        message: error.to_string(),
        stack: None,
    };
    log_error(error, Map::from_iter([("op".to_owned(), op.into())]));
}

#[cfg(test)]
#[path = "agent_search_tests.rs"]
mod tests;
