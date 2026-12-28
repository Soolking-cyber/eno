//! `src/app/api/v1/sandbox/[[...path]]/route.ts`; unit `area:v1#2`, note `area-v1-2.md`.
//!
//! The sandbox of the partner API: everything under `/api/v1/sandbox`. A developer or an agent tries the API with a key anybody can take, on
//! sample listings, and nothing is stored. The keys, the jobs, the samples and the checks are [`eno_oauth::sandbox`].
//!
//! ⛔ Every answer, a refusal too, says `"sandbox": true` and `X-Sandbox: true`, so that nobody takes a sample for a real listing; and
//! `no-store`, so that no cache gives one caller's key to another.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use axum::{
    Extension, Router,
    extract::{Request, State},
    http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, Uri, header},
    response::Response,
};
use eno_base::edition::Edition;
use eno_core::cx::Cx;
use eno_db::{DbTime, RateLimit, Window};
use eno_guard::{BodyFault, ClientIp, exports, read_json_within};
use eno_oauth::{
    discovery_links::{doc_paths, doc_url},
    respond::{PartnerApi, PartnerReply},
    sandbox::{
        JobStatus, KEY_TTL_SEC, KEYS_PER_IP_PER_HOUR, KeyRefusal, RATE_PER_MIN, Signer, categories,
        check_listing, listings, verify_key,
    },
};
use js_compat::{
    number::parse_int,
    text::{is_space, to_lower_case, trim, trim_start, utf16_truncate},
    url::Query,
};
use serde_json::{Value, json};

const BASE: &str = "/api/v1/sandbox";
const MAX_BODY: usize = 16 * 1024;
const LONGEST_JOB_ID: usize = 100;

pub fn routes() -> Router<Cx> {
    let all = || {
        let some = exports().get(sandbox).post(sandbox).patch(sandbox);
        some.put(sandbox).delete(sandbox).done()
    };
    let below = format!("{BASE}/{{*path}}");
    Router::new().route(BASE, all()).route(&below, all())
}

/// What an address stands for.
#[derive(Clone, Copy)]
enum Place<'a> {
    Index,
    Keys,
    Categories,
    Listings,
    Listing(&'a str),
    Exports,
    Export(&'a str),
}

impl<'a> Place<'a> {
    /// `path` is still encoded and stays so.
    fn of(path: &'a str) -> Option<Self> {
        let below = path.strip_prefix(BASE)?;
        let parts: Vec<&str> = below.split('/').filter(|part| !part.is_empty()).collect();
        Some(match parts[..] {
            [] => Self::Index,
            ["keys"] => Self::Keys,
            ["categories"] => Self::Categories,
            ["listings"] => Self::Listings,
            ["listings", id] => Self::Listing(id),
            ["exports"] => Self::Exports,
            ["exports", id] if id.len() <= LONGEST_JOB_ID => Self::Export(id),
            _ => return None,
        })
    }

    fn methods(self) -> &'static [&'static str] {
        match self {
            Self::Index | Self::Categories | Self::Export(_) => &["GET"],
            Self::Keys | Self::Exports => &["POST"],
            Self::Listings => &["GET", "POST"],
            Self::Listing(_) => &["GET", "PATCH"],
        }
    }
}

/// An answer in the making.
struct Out {
    status: StatusCode,
    body: Value,
    rate: Option<RateLimit>,
    headers: Vec<(HeaderName, String)>,
}

impl Out {
    fn new(status: StatusCode, body: Value) -> Self {
        Self {
            status,
            body,
            rate: None,
            headers: Vec::new(),
        }
    }

    fn ok(body: Value) -> Self {
        Self::new(StatusCode::OK, body)
    }

    fn fail(status: StatusCode, code: &str, message: impl Into<String>) -> Self {
        let message = message.into();
        let body = json!({ "error": { "code": code, "message": message } });
        Self::new(status, body)
    }

    fn unavailable() -> Self {
        let status = StatusCode::SERVICE_UNAVAILABLE;
        Self::fail(
            status,
            "unavailable",
            "The sandbox is temporarily unavailable.",
        )
    }

    fn limited(message: &str, rate: RateLimit) -> Self {
        let out = Self::fail(StatusCode::TOO_MANY_REQUESTS, "rate_limited", message);
        let seconds = rate.reset_sec.to_string();
        out.with(header::RETRY_AFTER, seconds).counted(rate)
    }

    fn counted(self, rate: RateLimit) -> Self {
        Self {
            rate: Some(rate),
            ..self
        }
    }

    fn with(mut self, name: HeaderName, value: impl Into<String>) -> Self {
        self.headers.push((name, value.into()));
        self
    }

    fn written(mut self, reply: &PartnerReply) -> Response {
        self.body["sandbox"] = true.into();
        let mut answer = reply.ok(&self.body, self.rate.as_ref(), self.status);
        let headers = answer.headers_mut();
        headers.insert("x-sandbox", HeaderValue::from_static("true"));
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
        for (name, value) in self.headers {
            if let Ok(value) = HeaderValue::try_from(value) {
                headers.insert(name, value);
            }
        }
        answer
    }
}

async fn sandbox(
    State(cx): State<Cx>,
    PartnerApi { grants, reply }: PartnerApi,
    Extension(ClientIp(ip)): Extension<ClientIp>,
    request: Request,
) -> Response {
    let ask = Ask {
        cx: &cx,
        ip: &ip,
        base: doc_url(grants.oauth.issuer(), BASE),
        iss: grants.oauth.issuer(),
    };
    ask.answer(request).await.written(&reply)
}

struct Ask<'a> {
    cx: &'a Cx,
    ip: &'a str,
    iss: &'a str,
    /// The address of the sandbox.
    base: String,
}

impl Ask<'_> {
    async fn answer(&self, request: Request) -> Out {
        let Self { base, .. } = self;
        let uri = request.uri().clone();
        let method = match request.method() {
            &Method::HEAD => Method::GET,
            method => method.clone(),
        };
        let Some(place) = Place::of(uri.path()) else {
            let message = format!(
                "No sandbox route matches {method} {}. See {base}.",
                uri.path()
            );
            return Out::fail(StatusCode::NOT_FOUND, "not_found", message);
        };
        let methods = place.methods();
        if !methods.contains(&method.as_str()) {
            let message = format!("Use {} here.", methods.join(" or "));
            let status = StatusCode::METHOD_NOT_ALLOWED;
            return Out::fail(status, "method_not_allowed", message)
                .with(header::ALLOW, methods.join(", "));
        }
        let signer = Signer::from_config(&self.cx.config);
        match place {
            Place::Index => return self.index(),
            Place::Keys => return self.mint_key(signer.as_ref()).await,
            _ => {}
        }
        let key = match self.key(signer.as_ref(), request.headers()) {
            Ok(key) => key,
            Err(refusal) => return refusal,
        };
        let limit = i32::try_from(RATE_PER_MIN).unwrap_or(i32::MAX);
        let window = Window::minutes(1);
        let rate = self
            .cx
            .db
            .rate_limit("apiv1-sandbox", self.ip, limit, window);
        let rate = rate.await;
        if !rate.success {
            let message = "Sandbox rate limit exceeded. `Retry-After` says when to try again.";
            return Out::limited(message, rate);
        }
        let out = match place {
            Place::Index | Place::Keys | Place::Categories => {
                Out::ok(json!({ "categories": categories() }))
            }
            Place::Exports => match signer {
                Some(signer) => self.start_export(&signer, &key),
                None => return Out::unavailable(),
            },
            Place::Export(id) => self.export(signer.as_ref(), &key, id),
            Place::Listing(id) => {
                let known = listings().iter().find(|listing| listing["id"] == id);
                match known {
                    None => self.no_listing(),
                    Some(listing) if method == Method::GET => {
                        Out::ok(json!({ "listing": listing }))
                    }
                    Some(_) => write(request, true).await,
                }
            }
            Place::Listings if method == Method::GET => page(&uri),
            Place::Listings => write(request, false).await,
        };
        out.counted(rate)
    }

    /// The document of the sandbox itself, for anybody and as often as they like.
    fn index(&self) -> Out {
        let Self { base, iss, .. } = self;
        Out::ok(json!({
            "service": format!("{} Partner API sandbox", Edition::Marketplace.site_name()),
            "description": "Try the Partner API without an account or real data: the live response shapes over sample listings, create and update calls that check input and store nothing, and an export that runs as an async job (202 Accepted, then poll). Nothing here reads or changes a real shop.",
            "get_a_key": format!("POST {base}/keys"),
            "key": {
                "prefix": "eno_test_",
                "lifetime_seconds": KEY_TTL_SEC,
                "per_ip_per_hour": KEYS_PER_IP_PER_HOUR,
                "works_on": format!("{base}/* only"),
            },
            "rate_limit": { "limit": RATE_PER_MIN, "window_seconds": 60, "keyed_by": "ip" },
            "endpoints": [
                "GET /listings",
                "POST /listings",
                "GET /listings/{id}",
                "PATCH /listings/{id}",
                "GET /categories",
                "POST /exports",
                "GET /exports/{jobId}",
            ],
            "base_url": base,
            // The short document of the sandbox first: the whole one is too long for many a tool.
            "openapi": doc_url(iss, doc_paths::SANDBOX_OPENAPI),
            "openapi_full": doc_url(iss, doc_paths::OPENAPI),
            "docs": format!("{iss}/developers#sandbox"),
        }))
    }

    async fn mint_key(&self, signer: Option<&Signer>) -> Out {
        let limit = i32::try_from(KEYS_PER_IP_PER_HOUR).unwrap_or(i32::MAX);
        let window = Window::hours(1);
        let rate = self
            .cx
            .db
            .rate_limit("apiv1-sandbox-key", self.ip, limit, window);
        let rate = rate.await;
        if !rate.success {
            let message =
                "Too many test keys from this address. `Retry-After` says when to try again.";
            return Out::limited(message, rate);
        }
        let Some(signer) = signer else {
            return Out::unavailable();
        };
        let minted = signer.mint_key(now());
        let body = json!({
            "key": minted.key,
            "type": "test",
            "expires_at": DbTime::from_millis(minted.expires_at_ms),
            "base_url": self.base,
            "note": "Send it as `Authorization: Bearer <key>`. It works only under the sandbox base URL, on sample data; nothing you send is stored, and every live endpoint refuses it.",
        });
        Out::new(StatusCode::CREATED, body).counted(rate)
    }

    /// The id of the caller's test key. ⛔ A live key or token does not have its shape, so it is refused without a look at the database, and
    /// never repeated in the answer.
    fn key(&self, signer: Option<&Signer>, headers: &HeaderMap) -> Result<String, Out> {
        let raw = bearer(headers);
        let error = match verify_key(signer, &raw, now()) {
            Ok(id) => return Ok(id),
            Err(error) => error,
        };
        let base = &self.base;
        let message = match error {
            KeyRefusal::Unavailable => return Err(Out::unavailable()),
            KeyRefusal::Expired => {
                format!("This test key has expired. Mint a new one: POST {base}/keys.")
            }
            KeyRefusal::Invalid => format!(
                "Send `Authorization: Bearer eno_test_…`, a test key from POST {base}/keys. Live keys and tokens are never accepted here."
            ),
        };
        let challenge = if raw.is_empty() {
            "Bearer realm=\"sandbox\""
        } else {
            "Bearer realm=\"sandbox\", error=\"invalid_token\""
        };
        let refusal = Out::fail(StatusCode::UNAUTHORIZED, "unauthorized", message);
        Err(refusal.with(header::WWW_AUTHENTICATE, challenge))
    }

    fn start_export(&self, signer: &Signer, key: &str) -> Out {
        let now = now();
        let id = signer.start_job(key, now);
        let url = format!("{}/exports/{id}", self.base);
        let body = json!({
            "jobId": id,
            "status": JobStatus::Pending,
            "statusUrl": url,
            "createdAt": DbTime::from_millis(now),
        });
        Out::new(StatusCode::ACCEPTED, body)
            .with(header::LOCATION, url)
            .with(header::RETRY_AFTER, "2")
    }

    fn export(&self, signer: Option<&Signer>, key: &str, id: &str) -> Out {
        let now = now();
        let Some(job) = signer.and_then(|signer| signer.read_job(id, key, now)) else {
            let message = "Unknown or expired job. A job lasts an hour, and only the key that started it can read it.";
            return Out::fail(StatusCode::NOT_FOUND, "not_found", message);
        };
        let done = job.status == JobStatus::Done;
        let result = done.then(
            || json!({ "format": "json", "count": listings().len(), "listings": listings() }),
        );
        let completed = done.then(|| DbTime::from_millis(job.done_at_ms));
        let out = Out::ok(json!({
            "jobId": id,
            "status": job.status,
            "statusUrl": format!("{}/exports/{id}", self.base),
            "createdAt": DbTime::from_millis(job.created_at_ms),
            "completedAt": completed,
            "result": result,
        }));
        if done {
            return out;
        }
        // Rounded up, and at least one second.
        let left = (job.done_at_ms - now + 999).div_euclid(1000).max(1);
        out.with(header::RETRY_AFTER, left.to_string())
    }

    /// Also for the id of a listing the caller has just made: it says why that one cannot be read back. The id is not repeated.
    fn no_listing(&self) -> Out {
        let ids: Vec<&str> = listings()
            .iter()
            .filter_map(|it| it["id"].as_str())
            .collect();
        let message = format!(
            "No sandbox listing has that id. The sandbox stores nothing: an id from POST /listings is never saved, and the create response already echoed that listing under `received`. GET and PATCH work on the sample listings, whose ids GET {}/listings returns ({}).",
            self.base,
            ids.join(", ")
        );
        Out::fail(StatusCode::NOT_FOUND, "not_found", message)
    }
}

/// In milliseconds.
fn now() -> i64 {
    DbTime::now().millis()
}

/// `/^Bearer\s+(\S+)$/i`: one word, empty for anything else. Read as Latin-1, as Node reads a header.
fn bearer(headers: &HeaderMap) -> String {
    let given = headers.get(header::AUTHORIZATION);
    let given = given.map_or(&[][..], HeaderValue::as_bytes);
    let given: String = given.iter().copied().map(char::from).collect();
    let word = trim(&given).split_at_checked(6).and_then(|(kind, rest)| {
        (kind.eq_ignore_ascii_case("bearer") && rest.starts_with(is_space)).then_some(rest)
    });
    let word = trim_start(word.unwrap_or_default());
    if word.contains(is_space) {
        return String::new();
    }
    word.to_owned()
}

/// Each sample with its category and the text a search looks in.
static SEARCHED: LazyLock<Vec<(&'static Value, &'static str, String)>> = LazyLock::new(|| {
    let samples = listings().iter();
    let samples = samples.map(|listing| {
        let text = |value: &'static Value| value.as_str().unwrap_or_default();
        let (title, description) = (text(&listing["title"]), text(&listing["description"]));
        let searched = to_lower_case(&format!("{title} {description}"));
        (listing, text(&listing["category"]["slug"]), searched)
    });
    samples.collect()
});

/// GET /listings. The cursor is the last id of the page before, as on the live list; an unknown one ends the list.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // clamped
fn page(uri: &Uri) -> Out {
    // `Query` drops one `?`, which an address can have twice.
    let query = Query::parse(&format!("?{}", uri.query().unwrap_or_default()));
    let asked = |name| query.get(name).unwrap_or_default();
    let limit = match parse_int(asked("limit"), Some(10)) {
        limit if limit.is_nan() || limit == 0.0 => 50,
        limit => limit.clamp(1.0, 100.0) as usize,
    };
    let q = utf16_truncate(&to_lower_case(trim(asked("q"))), 100);
    let category = trim(asked("categorySlug"));
    let hits = SEARCHED
        .iter()
        .filter(|(_, slug, text)| (category.is_empty() || *slug == category) && text.contains(&q));
    let hits: Vec<&Value> = hits.map(|hit| hit.0).collect();
    let rest = match asked("cursor") {
        "" => &hits[..],
        cursor => {
            let last = hits.iter().position(|hit| hit["id"] == cursor);
            last.map_or(&[][..], |last| &hits[last + 1..])
        }
    };
    let page = &rest[..limit.min(rest.len())];
    let more = rest.len() > page.len();
    let next = page.last().filter(|_| more).map(|last| &last["id"]);
    Out::ok(json!({ "listings": page, "next_cursor": next }))
}

/// POST /listings, or PATCH of one when `partial`: checked as the live API does, echoed, and forgotten.
async fn write(request: Request, partial: bool) -> Out {
    let body = match read_json_within(request, MAX_BODY).await {
        Ok(body) => body,
        Err(BodyFault::TooLarge) => {
            let message = format!("The body is over {MAX_BODY} bytes.");
            let status = StatusCode::PAYLOAD_TOO_LARGE;
            return Out::fail(status, "payload_too_large", message);
        }
        Err(_) => return Out::fail(StatusCode::BAD_REQUEST, "bad_request", "Invalid JSON body."),
    };
    let received = match check_listing(&body, partial) {
        Ok(received) => received,
        Err(refusal) => {
            let status = StatusCode::UNPROCESSABLE_ENTITY;
            return Out::fail(status, refusal.code, refusal.message);
        }
    };
    if partial {
        return Out::ok(json!({ "ok": true, "stored": false, "received": received }));
    }
    let Ok(id) = getrandom::u64() else {
        tracing::error!("no random bytes for a sample id");
        return Out::unavailable();
    };
    // Six bytes of it.
    let id = format!("sbx_new_{:012x}", id >> 16);
    let body = json!({
        "listing": { "id": id, "verified": true },
        "stored": false,
        "received": received,
        "note": "Checked, not stored: this id does not read back (GET answers 404). `received` is the listing as it would have been created.",
    });
    Out::new(StatusCode::CREATED, body)
}
