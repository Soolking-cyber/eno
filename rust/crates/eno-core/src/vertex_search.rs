//! `src/lib/vertex-search.ts`; unit `shared:lib#66`, note `shared-lib-66.md`.
//!
//! Vertex AI Search over the listings. Without settings every call answers nothing and the caller searches Postgres.
//! Only the service account key logs in: the Application Default Credentials path is not ported (decision 16).

use std::{
    sync::{Arc, LazyLock, Mutex, OnceLock, PoisonError},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use aws_lc_rs::{
    rand::SystemRandom,
    signature::{RSA_PKCS1_SHA256, RsaKeyPair},
};
use eno_base::guides_registry::Lang;
use eno_fetch::{Bounds, Call, Failure, Fetch, Method};
use futures_util::{
    FutureExt,
    future::{BoxFuture, WeakShared},
};
use js_compat::{base64, json as js_json, number, text, url::encode_component, value};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::time::{Instant, sleep};

use crate::cx::{Config, Cx, Error};

const SCOPE: &str = "https://www.googleapis.com/auth/cloud-platform";
const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const GRANT: &str = "urn:ietf:params:oauth:grant-type:jwt-bearer";
/// `AbortSignal.timeout(8000)`, body included.
const CALL_LIMIT: Duration = Duration::from_secs(8);
/// Chosen (decision 7).
const TOKEN_LIMIT: Duration = Duration::from_secs(10);
/// Chosen: the largest answer read.
const MOST_BYTES: usize = 8 << 20;
/// How long TypeScript keeps a token, and the margin it must still have to be used again.
const KEPT: Duration = Duration::from_secs(50 * 60);
const MARGIN: Duration = Duration::from_secs(60);
/// The pauses of `gaxios` before it asks for a token again: three times after 408, 429 and 5xx, twice without an answer.
const PAUSES: [u64; 3] = [100, 500, 1500];
const SILENT_RETRIES: usize = 2;

/// `CONCIERGE_PREAMBLE`, exported into the contract. Empty only if the file were broken, which a test rules out.
static PREAMBLE: LazyLock<String> = LazyLock::new(|| {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct File {
        concierge_preamble: String,
    }
    serde_json::from_str::<File>(include_str!("../../../contract/vertex-search.json"))
        .map(|file| file.concierge_preamble)
        .unwrap_or_default()
});

/// What `listingToDoc` reads of a listing with its category and seller. No contact or seller field belongs here.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListingWithCategorySeller {
    pub id: String,
    pub title: String,
    pub title_vi: Option<String>,
    pub description: Option<String>,
    /// `category.slug`
    pub category_slug: Option<String>,
    /// `category.name`
    pub category_name: Option<String>,
    pub brand_slug: Option<String>,
    pub model: Option<String>,
    pub price: Option<f64>,
    pub currency: Option<String>,
    pub district: Option<String>,
    pub province: Option<String>,
    pub ward: Option<String>,
    pub condition: Option<String>,
    pub listing_type: Option<String>,
    /// `seller.trustScore`
    pub trust_score: Option<f64>,
    pub featured: bool,
    /// `postedAt` as milliseconds since 1970.
    pub posted_at_ms: Option<f64>,
}

/// What the TypeScript call rejects with. Every other failure is "no answer" (`None`).
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum VertexError {
    #[error("[vertex-search] no token: {0}")]
    Token(String),
    /// A 2xx answer that is not JSON, or broke off while it was read.
    #[error("[vertex-search] the answer could not be read: {0}")]
    Answer(Failure),
    #[error("[vertex-search] `results` is not a list")]
    Results,
}

impl From<VertexError> for Error {
    fn from(error: VertexError) -> Self {
        Self::Other(error.to_string())
    }
}

/// The public fields of a listing as they are indexed. Every key is always written, in this order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListingDoc {
    pub id: String,
    pub title: String,
    pub title_vi: Option<String>,
    pub description: Option<String>,
    pub category_slug: Option<String>,
    pub category_name: Option<String>,
    pub brand_slug: Option<String>,
    pub model: Option<String>,
    pub price: Option<f64>,
    pub currency: Option<String>,
    pub district: Option<String>,
    pub province: Option<String>,
    pub ward: Option<String>,
    pub condition: Option<String>,
    pub listing_type: Option<String>,
    pub trust_score: Option<f64>,
    pub featured: Option<bool>,
    pub posted_at: Option<f64>,
}

/// The settings. Its `Debug` prints no key.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct VertexCfg {
    project: Option<String>,
    location: String,
    datastore: Option<String>,
    engine: Option<String>,
    /// `GOOGLE_VERTEX_CREDENTIALS`, trimmed.
    credentials: Option<String>,
}

impl std::fmt::Debug for VertexCfg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("VertexCfg")
    }
}

impl VertexCfg {
    #[must_use]
    pub fn new(config: &Config) -> Self {
        let get = |name: &str| config.get(name).map(str::to_owned);
        Self {
            project: get("GOOGLE_VERTEX_PROJECT"),
            location: get("VERTEX_SEARCH_LOCATION").unwrap_or_else(|| "global".to_owned()),
            datastore: get("VERTEX_SEARCH_DATASTORE_ID"),
            engine: get("VERTEX_SEARCH_ENGINE_ID"),
            credentials: config
                .get("GOOGLE_VERTEX_CREDENTIALS")
                .map(text::trim)
                .filter(|raw| !raw.is_empty())
                .map(str::to_owned),
        }
    }

    fn host(&self) -> String {
        match self.location.as_str() {
            "global" => "https://discoveryengine.googleapis.com".to_owned(),
            location => format!("https://{location}-discoveryengine.googleapis.com"),
        }
    }

    fn collection(&self) -> String {
        format!(
            "projects/{}/locations/{}/collections/default_collection",
            self.project.as_deref().unwrap_or("undefined"),
            self.location
        )
    }

    fn serving_config(&self) -> String {
        let (kind, id) = match (&self.engine, &self.datastore) {
            (Some(engine), _) => ("engines", engine.as_str()),
            (None, datastore) => ("dataStores", datastore.as_deref().unwrap_or("undefined")),
        };
        format!(
            "{}/{kind}/{id}/servingConfigs/default_search",
            self.collection()
        )
    }

    /// With an engine and no data store the path says `undefined`, as the template string of the TypeScript does.
    fn doc_parent(&self) -> String {
        format!(
            "{}/dataStores/{}/branches/default_branch",
            self.collection(),
            self.datastore.as_deref().unwrap_or("undefined")
        )
    }
}

/// `vertexConfigured()`. True also with credentials that cannot be read.
#[must_use]
pub fn vertex_configured(cfg: &VertexCfg) -> bool {
    cfg.project.is_some()
        && cfg.credentials.is_some()
        && (cfg.datastore.is_some() || cfg.engine.is_some())
}

/// The two fields of the service account key. A missing one fails each call.
struct Account {
    email: Option<String>,
    key: Option<String>,
}

fn account(raw: &str) -> Option<Account> {
    let raw = text::trim(raw);
    let decoded;
    let text = if raw.starts_with('{') {
        raw
    } else {
        decoded = String::from_utf8_lossy(&base64::decode_lenient(raw)).into_owned();
        &decoded
    };
    let Ok(credentials) = js_json::parse(text) else {
        tracing::error!("[vertex-search] bad credentials");
        return None;
    };
    let read = |name: &str| {
        credentials
            .get(name)
            .and_then(Value::as_str)
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
    };
    Some(Account {
        email: read("client_email"),
        key: read("private_key"),
    })
}

/// The signed request for a token: RS256 over the claims of `google-auth-library`.
fn assertion(account: &Account, now: u64) -> Result<String, VertexError> {
    let why = |text: &str| VertexError::Token(text.to_owned());
    let email = account.email.as_deref();
    let email = email.ok_or_else(|| why("the credentials have no client_email"))?;
    let pem = account.key.as_deref();
    let pem = pem.ok_or_else(|| why("the credentials have no private_key"))?;
    let inner: String = pem
        .lines()
        .filter(|line| !line.starts_with("-----"))
        .collect();
    let der = base64::decode_lenient(&inner);
    let pair = RsaKeyPair::from_pkcs8(&der)
        .or_else(|_| RsaKeyPair::from_der(&der))
        .map_err(|_| why("the private key cannot be read"))?;
    let claims = json!({
        "iss": email, "scope": SCOPE, "aud": TOKEN_URL,
        "exp": now.saturating_add(3600), "iat": now,
    });
    let claims = js_json::stringify(&claims).map_err(|_| why("the claims cannot be written"))?;
    let signed = format!(
        "{}.{}",
        base64::encode_url(br#"{"alg":"RS256"}"#),
        base64::encode_url(claims.as_bytes())
    );
    let mut signature = vec![0; pair.public_modulus_len()];
    pair.sign(
        &RSA_PKCS1_SHA256,
        &SystemRandom::new(),
        signed.as_bytes(),
        &mut signature,
    )
    .map_err(|_| why("the request could not be signed"))?;
    Ok(format!("{signed}.{}", base64::encode_url(&signature)))
}

#[derive(Clone, Debug)]
pub struct SearchFilters {
    pub category_slug: Option<String>,
    pub min_price_vnd: Option<f64>,
    pub max_price_vnd: Option<f64>,
    pub take: Option<u32>,
    pub lang: Lang,
}

/// Price is what the buyer said, so it filters. A bound of 0 or NaN is left out.
fn price_filter(f: &SearchFilters) -> Option<String> {
    let bound = |sign: &str, price: Option<f64>| {
        let price = price.filter(|p| *p != 0.0 && !p.is_nan())?;
        Some(format!(
            "price {sign} {}",
            number::to_string(number::round(price))
        ))
    };
    let parts: Vec<String> = [bound(">=", f.min_price_vnd), bound("<=", f.max_price_vnd)]
        .into_iter()
        .flatten()
        .collect();
    (!parts.is_empty()).then(|| parts.join(" AND "))
}

/// The trust bands, and the guessed category as a boost that hides nothing.
fn boost_spec(f: &SearchFilters) -> Value {
    let mut specs = vec![
        json!({ "condition": "trustScore >= 110", "boost": 0.6 }),
        json!({ "condition": "trustScore >= 85 AND trustScore < 110", "boost": 0.4 }),
        json!({ "condition": "trustScore < 60", "boost": -0.5 }),
    ];
    if let Some(slug) = f.category_slug.as_deref().filter(|s| !s.is_empty()) {
        let condition = format!("categorySlug: ANY(\"{}\")", slug.replace('"', ""));
        specs.push(json!({ "condition": condition, "boost": 0.5 }));
    }
    json!({ "conditionBoostSpecs": specs })
}

/// The first keys of a search body, in the order both searches write them.
fn search_body(query: &str, f: &SearchFilters, page: u32) -> serde_json::Map<String, Value> {
    let mut body = serde_json::Map::new();
    body.insert("query".into(), query.into());
    let take = f.take.filter(|t| *t != 0).unwrap_or(page);
    body.insert("pageSize".into(), take.into());
    if let Some(filter) = price_filter(f) {
        body.insert("filter".into(), filter.into());
    }
    body.insert("boostSpec".into(), boost_spec(f));
    body
}

/// `idsFrom`. An id that is not a string is left out: it could match no listing.
fn ids_from(data: &Value) -> Result<Vec<String>, VertexError> {
    let results = data.get("results");
    if !value::truthy(results) {
        return Ok(Vec::new());
    }
    let Some(results) = results.and_then(Value::as_array) else {
        return Err(VertexError::Results);
    };
    let id = |result: &Value| {
        let own = result.get("document").and_then(|d| d.get("id"));
        let id = if value::truthy(own) {
            own
        } else {
            result.get("id")
        };
        id.and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .map(str::to_owned)
    };
    Ok(results.iter().filter_map(id).collect())
}

/// `listingToDoc`.
#[must_use]
pub fn listing_to_doc(l: &ListingWithCategorySeller) -> ListingDoc {
    ListingDoc {
        id: l.id.clone(),
        title: l.title.clone(),
        title_vi: l.title_vi.clone(),
        description: l.description.clone(),
        category_slug: l.category_slug.clone(),
        category_name: l.category_name.clone(),
        brand_slug: l.brand_slug.clone(),
        model: l.model.clone(),
        price: l.price,
        currency: l.currency.clone(),
        district: l.district.clone(),
        province: l.province.clone(),
        ward: l.ward.clone(),
        condition: l.condition.clone(),
        listing_type: l.listing_type.clone(),
        trust_score: l.trust_score,
        featured: Some(l.featured),
        posted_at: l.posted_at_ms,
    }
}

/// One request for a token. Whoever needs a token while it runs waits for it and shares its answer, a failure as well.
type Asking = BoxFuture<'static, Result<String, VertexError>>;

#[derive(Default)]
struct Tokens {
    /// The token and when it ends.
    kept: Option<(String, Instant)>,
    /// The request under way. Weak: when every caller has left, it ends with them.
    asking: Option<WeakShared<Asking>>,
}

struct Inner {
    cfg: VertexCfg,
    fetch: Fetch,
    /// Scheme and host, without a slash at the end.
    base: String,
    token_url: String,
    /// Read at the first call, once for the life of the client.
    account: OnceLock<Option<Account>>,
    tokens: Mutex<Tokens>,
}

/// The client: the settings and the token. Cheap to clone, and the clones share the token.
#[derive(Clone)]
pub struct Vertex {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for Vertex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Vertex")
    }
}

/// The client of the running service, with the settings it was made from.
static SHARED: Mutex<Option<(Arc<Config>, Vertex)>> = Mutex::new(None);

impl Vertex {
    /// `fetch` is the client for the internet.
    #[must_use]
    pub fn new(cfg: VertexCfg, fetch: Fetch) -> Self {
        let base = cfg.host();
        Self::with(cfg, fetch, base, TOKEN_URL.to_owned())
    }

    fn with(cfg: VertexCfg, fetch: Fetch, base: String, token_url: String) -> Self {
        Self {
            inner: Arc::new(Inner {
                cfg,
                fetch,
                base,
                token_url,
                account: OnceLock::new(),
                tokens: Mutex::default(),
            }),
        }
    }

    /// The one client for these settings, so that the token outlives a request.
    #[must_use]
    pub fn of(cx: &Cx) -> Self {
        let mut shared = SHARED.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((config, vertex)) = shared.as_ref()
            && Arc::ptr_eq(config, &cx.config)
        {
            return vertex.clone();
        }
        let vertex = Self::new(VertexCfg::new(&cx.config), cx.fetch.clone());
        *shared = Some((cx.config.clone(), vertex.clone()));
        vertex
    }

    #[must_use]
    pub fn configured(&self) -> bool {
        vertex_configured(&self.inner.cfg)
    }

    fn tokens(&self) -> std::sync::MutexGuard<'_, Tokens> {
        self.inner
            .tokens
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// `accessToken`. `None`: the credentials are no JSON, which was logged once.
    async fn token(&self) -> Result<Option<String>, VertexError> {
        let asking = {
            let mut tokens = self.tokens();
            if let Some((token, until)) = &tokens.kept
                && *until > Instant::now() + MARGIN
            {
                return Ok(Some(token.clone()));
            }
            if let Some(asking) = tokens.asking.as_ref().and_then(WeakShared::upgrade) {
                asking
            } else {
                let credentials = self.inner.cfg.credentials.as_deref();
                let account = self
                    .inner
                    .account
                    .get_or_init(|| credentials.and_then(account));
                let Some(account) = account else {
                    return Ok(None);
                };
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs());
                let signed = assertion(account, now)?;
                let asking = self.clone().renew(signed).boxed().shared();
                tokens.asking = asking.downgrade();
                asking
            }
        };
        asking.await.map(Some)
    }

    /// Asks for a token and keeps it. A failure is not kept: the next call asks again.
    async fn renew(self, signed: String) -> Result<String, VertexError> {
        let asked = Instant::now();
        let answer = self.ask_token(&signed).await;
        let mut tokens = self.tokens();
        tokens.asking = None;
        let (token, life) = answer?;
        let until = asked + life.map_or(KEPT, |l| l.min(KEPT));
        tokens.kept = Some((token.clone(), until));
        Ok(token)
    }

    /// The token and, if the answer says it, how long it lasts.
    async fn ask_token(&self, signed: &str) -> Result<(String, Option<Duration>), VertexError> {
        let why = |text: String| VertexError::Token(text);
        let call = Call::post(self.inner.token_url.clone())
            .header("accept", "application/json")
            .form(&[("grant_type", GRANT), ("assertion", signed)]);
        let bounds = Bounds::new(TOKEN_LIMIT, MOST_BYTES);
        let mut tried = 0;
        let reply = loop {
            let pause = PAUSES.get(tried).copied();
            match self.inner.fetch.send(call.clone(), bounds).await {
                Ok(reply) => match pause {
                    Some(ms) if matches!(reply.status(), 408 | 429 | 500..=599) => {
                        sleep(Duration::from_millis(ms)).await;
                    }
                    _ => break reply,
                },
                Err(failure) => match pause {
                    Some(ms) if tried < SILENT_RETRIES && failure != Failure::Timeout => {
                        sleep(Duration::from_millis(ms)).await;
                    }
                    _ => return Err(why(failure.to_string())),
                },
            }
            tried += 1;
        };
        let (status, ok) = (reply.status(), reply.ok());
        let answer = reply.json().await;
        if !ok {
            let field = |name: &str| answer.as_ref().ok()?.get(name)?.as_str();
            let said = field("error").unwrap_or_default();
            return Err(why(format!("{status} {said}")));
        }
        let answer = answer.map_err(|failure| why(failure.to_string()))?;
        let token = answer.get("access_token").and_then(Value::as_str);
        let token = token
            .filter(|t| !t.is_empty())
            .ok_or_else(|| why("the answer has no token".to_owned()))?;
        let life = answer.get("expires_in").and_then(Value::as_u64);
        Ok((token.to_owned(), life.map(Duration::from_secs)))
    }

    /// `call`. `None`: no token, a refusal, or no answer in time.
    async fn call(
        &self,
        path: &str,
        method: Method,
        body: Option<&Value>,
    ) -> Result<Option<Value>, VertexError> {
        let Some(token) = self.token().await? else {
            return Ok(None);
        };
        let name = method.as_str().to_owned();
        let shown = path.split('?').next().unwrap_or_default();
        let call = Call::new(method, format!("{}/v1/{path}", self.inner.base)).bearer(&token);
        let call = match body {
            Some(body) => call.json(body),
            None => call.header("content-type", "application/json"),
        };
        let lost = |failure: Failure| {
            let error = match failure {
                Failure::Timeout => "TimeoutError",
                _ => "TypeError",
            };
            tracing::error!("[vertex-search] {name} {shown} {error}");
        };
        let bounds = Bounds::new(CALL_LIMIT, MOST_BYTES);
        let reply = match self.inner.fetch.send(call, bounds).await {
            Ok(reply) => reply,
            Err(failure) => {
                lost(failure);
                return Ok(None);
            }
        };
        if !reply.ok() {
            let status = reply.status();
            match reply.text().await {
                Ok(said) => {
                    let said = text::utf16_slice(&said, 0, Some(300));
                    tracing::error!("[vertex-search] {name} {shown} {status} {said}");
                }
                Err(failure) => lost(failure),
            }
            return Ok(None);
        }
        reply.json().await.map(Some).map_err(VertexError::Answer)
    }

    /// Whether a search is asked at all.
    fn searches(&self, query: &str) -> bool {
        self.configured() && !text::trim(query).is_empty()
    }

    async fn search(
        &self,
        body: serde_json::Map<String, Value>,
    ) -> Result<Option<Value>, VertexError> {
        let path = format!("{}:search", self.inner.cfg.serving_config());
        let data = self
            .call(&path, Method::POST, Some(&Value::Object(body)))
            .await?;
        Ok(data.filter(|data| value::truthy(Some(data))))
    }

    /// `conciergeSearch`: the summary and the listing ids, in order.
    pub async fn concierge_search(
        &self,
        q: &str,
        f: &SearchFilters,
    ) -> Result<Option<(String, Vec<String>)>, VertexError> {
        if !self.searches(q) {
            return Ok(None);
        }
        let mut body = search_body(q, f, 8);
        // LOW on purpose: MEDIUM drops every match across languages.
        body.insert("relevanceThreshold".into(), "LOW".into());
        let language = match f.lang {
            Lang::Vi => "vi",
            Lang::En => "en",
        };
        body.insert(
            "contentSearchSpec".into(),
            json!({ "summarySpec": {
                "summaryResultCount": 3,
                "ignoreAdversarialQuery": true,
                "includeCitations": false,
                "languageCode": language,
                "modelPromptSpec": { "preamble": PREAMBLE.as_str() },
            }}),
        );
        let Some(data) = self.search(body).await? else {
            return Ok(None);
        };
        let said = data.get("summary").and_then(|s| s.get("summaryText"));
        let answer = if value::truthy(said) {
            value::to_text(said)
        } else {
            String::new()
        };
        Ok(Some((answer, ids_from(&data)?)))
    }

    /// `vertexSearchListingIds`.
    pub async fn search_listing_ids(
        &self,
        q: &str,
        f: &SearchFilters,
    ) -> Result<Option<Vec<String>>, VertexError> {
        if !self.searches(q) {
            return Ok(None);
        }
        match self.search(search_body(q, f, 24)).await? {
            Some(data) => ids_from(&data).map(Some),
            None => Ok(None),
        }
    }

    fn document(&self, id: &str) -> String {
        let parent = self.inner.cfg.doc_parent();
        format!("{parent}/documents/{}", encode_component(id))
    }

    /// `upsertListingDocument`: create or replace.
    pub async fn upsert(&self, listing_doc: &ListingDoc) -> Result<(), VertexError> {
        if !self.configured() {
            return Ok(());
        }
        let Ok(data) = js_json::stringify(listing_doc) else {
            return Ok(());
        };
        let path = format!("{}?allowMissing=true", self.document(&listing_doc.id));
        let body = json!({ "jsonData": data });
        self.call(&path, Method::PATCH, Some(&body)).await?;
        Ok(())
    }

    /// `deleteListingDocument`.
    pub async fn delete(&self, id: &str) -> Result<(), VertexError> {
        if !self.configured() {
            return Ok(());
        }
        self.call(&self.document(id), Method::DELETE, None).await?;
        Ok(())
    }

    /// `importListingDocuments`: 100 documents a call, one call after the other. Returns how many were taken.
    pub async fn import(&self, docs: &[ListingDoc]) -> Result<usize, VertexError> {
        if !self.configured() {
            return Ok(0);
        }
        let path = format!("{}/documents:import", self.inner.cfg.doc_parent());
        let mut submitted = 0;
        for chunk in docs.chunks(100) {
            let documents: Vec<Value> = chunk
                .iter()
                .filter_map(|d| {
                    Some(json!({ "id": d.id, "jsonData": js_json::stringify(d).ok()? }))
                })
                .collect();
            let body = json!({
                "inlineSource": { "documents": documents },
                "reconciliationMode": "INCREMENTAL",
            });
            let answer = self.call(&path, Method::POST, Some(&body)).await?;
            if value::truthy(answer.as_ref()) {
                submitted += chunk.len();
            }
        }
        Ok(submitted)
    }
}

/// `deleteListingDocument`, with the client of the service.
pub async fn delete_listing_document(cx: &Cx, id: &str) -> Result<(), Error> {
    Ok(Vertex::of(cx).delete(id).await?)
}

/// `upsertListingDocument`, with the client of the service.
pub async fn upsert_listing_document(cx: &Cx, doc: &ListingDoc) -> Result<(), Error> {
    Ok(Vertex::of(cx).upsert(doc).await?)
}

/// `vertexSearchListingIds`, with the client of the service.
pub async fn vertex_search_listing_ids(
    cx: &Cx,
    query: &str,
    f: &SearchFilters,
) -> Result<Option<Vec<String>>, Error> {
    Ok(Vertex::of(cx).search_listing_ids(query, f).await?)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests;
