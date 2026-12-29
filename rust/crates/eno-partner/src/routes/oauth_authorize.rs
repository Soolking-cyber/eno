//! `src/app/api/oauth/authorize/route.ts`; unit `area:oauth#1`, note `area-oauth-1.md`.
//!
//! The answer of the consent form (`src/app/[lang]/oauth/authorize/page.tsx`, which stays in Next and seals the ticket this opens).
//! ⛔ Every check again, on this request: the form comes from our own page, the ticket is the request that was shown, the auth server
//! confirms the person it was shown to, and the shop is still theirs. Only then an app gets a code.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    net::IpAddr,
    sync::{Arc, OnceLock},
    time::Duration,
};

use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use eno_bridge::{SessionReply, Who};
use eno_core::{
    cx::{Cx, Error},
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::{DbError, Window};
use eno_guard::{ClientIp, bare_500, exports, read_bytes};
use eno_oauth::oauth_grant::{
    CONSENT_TTL_SECONDS, ClientInfo, Grants, OAuth, read_only_scopes, redirect_matches,
};
use eno_session::supabase_server::{GetUser, SupabaseServer};
use js_compat::{text::utf16_truncate, url::Query, value::truthy};
use memchr::{memchr, memmem};
use serde_json::{Value, json};
use time::OffsetDateTime;
use url::Url;
use uuid::Uuid;

/// The largest form read: a ticket and an answer. The guard lets no more through.
pub(crate) const MAX_BODY: usize = eno_guard::JSON_BODY_CAP;
/// How often, and with which pauses, a second press looks for the answer of the first.
const LOOKS: usize = 15;
const PAUSE: Duration = Duration::from_millis(200);
/// An answer is kept a minute longer than its ticket opens.
const KEPT: Duration = Duration::from_secs(CONSENT_TTL_SECONDS.unsigned_abs() + 60);

/// A refusal, in both languages: status, English, Vietnamese.
struct Stop(u16, &'static str, &'static str);

const CROSS_SITE: Stop = Stop(
    403,
    "Cross-site request refused.",
    "Yêu cầu từ trang khác bị từ chối.",
);
const BAD_REQUEST: Stop = Stop(400, "Bad request.", "Yêu cầu không hợp lệ.");
const SIGN_IN: Stop = Stop(
    401,
    "Sign in again, then start the connection again from the app.",
    "Hãy đăng nhập lại, rồi bắt đầu kết nối lại từ ứng dụng.",
);
const TOO_MANY: Stop = Stop(
    429,
    "Too many attempts. Wait a minute.",
    "Quá nhiều lần thử. Hãy đợi một phút.",
);
const EXPIRED: Stop = Stop(
    400,
    "This sign-in expired. Start the connection again from the app.",
    "Phiên đăng nhập này đã hết hạn. Hãy bắt đầu kết nối lại từ ứng dụng.",
);
const OTHER_ACCOUNT: Stop = Stop(
    403,
    "This sign-in was started by another account.",
    "Phiên đăng nhập này được bắt đầu bởi một tài khoản khác.",
);
const ANSWERED: Stop = Stop(
    409,
    "This sign-in was already answered. Start again from the app if you need to.",
    "Phiên đăng nhập này đã được trả lời. Hãy bắt đầu lại từ ứng dụng nếu cần.",
);
const NOT_POSSIBLE: Stop = Stop(
    403,
    "This connection is no longer possible. Start again from the app.",
    "Không thể kết nối nữa. Hãy bắt đầu lại từ ứng dụng.",
);
const WIDER_ACCESS: Stop = Stop(
    409,
    "This app already has more than read-only access. Disconnect it in Settings › Privacy, then connect again.",
    "Ứng dụng này đã có quyền rộng hơn quyền xem. Hãy ngắt kết nối trong Cài đặt › Quyền riêng tư, rồi kết nối lại.",
);
const APP_UNKNOWN: Stop = Stop(
    400,
    "The app could not be confirmed. Start again from the app.",
    "Không xác nhận được ứng dụng. Hãy bắt đầu lại từ ứng dụng.",
);
const UNAVAILABLE: Stop = Stop(
    503,
    "Sign-in is temporarily unavailable. Press Allow again in a moment.",
    "Đăng nhập tạm thời không khả dụng. Hãy bấm Cho phép lại sau giây lát.",
);

impl IntoResponse for Stop {
    fn into_response(self) -> Response {
        let Self(status, en, vi) = self;
        let status = StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let headers = [
            (header::CONTENT_TYPE, "text/plain; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
        ];
        (status, headers, format!("{en}\n\n{vi}")).into_response()
    }
}

pub fn routes() -> Router<Cx> {
    let service = Arc::new(OnceLock::new());
    let post = async move |State(cx): State<Cx>, request: Request| match service
        .get_or_init(|| Service::new(&cx))
    {
        Ok(service) => authorize(cx, service.clone(), request).await,
        Err(error) => {
            tracing::error!(error, "no sign-in for apps with these settings");
            bare_500()
        }
    };
    Router::new().route("/api/oauth/authorize", exports().post(post).done())
}

/// What the settings say, read at the first request. The forms of `/oauth/agent` use it too.
#[derive(Clone)]
pub(crate) struct Service {
    /// Of the issuer: the only site whose form counts.
    pub(crate) origin: String,
    pub(crate) auth: SupabaseHttp,
    pub(crate) grants: Grants,
}

impl Service {
    pub(crate) fn new(cx: &Cx) -> Result<Self, String> {
        let oauth = OAuth::from_config(&cx.config)?;
        let site = Url::parse(oauth.issuer()).map_err(|_| "NEXT_PUBLIC_APP_URL is no address")?;
        Ok(Self {
            origin: site.origin().ascii_serialization(),
            auth: SupabaseHttp::new(&cx.config)?.ok_or("no address or key of the auth server")?,
            grants: Grants {
                db: cx.db.clone(),
                fetch: cx.fetch.clone(),
                oauth: Arc::new(oauth),
            },
        })
    }
}

async fn authorize(cx: Cx, service: Service, request: Request) -> Response {
    if !same_origin(request.headers(), &service.origin) {
        return CROSS_SITE.into_response();
    }
    let headers = request.headers().clone();
    let visitor = request.extensions().get::<ClientIp>();
    let visitor = visitor.and_then(|ClientIp(ip)| ip.parse().ok());
    let kind = headers.get(header::CONTENT_TYPE).cloned();
    let body = read_bytes(request, MAX_BODY).await.ok();
    let form = body.and_then(|body| Form::read(kind.as_ref()?.as_bytes(), &body));
    let Some(form) = form else {
        return BAD_REQUEST.into_response();
    };
    // ⛔ To its end, also when the visitor closes the page: otherwise the ticket is spent and its answer is lost.
    let db = cx.db.clone();
    let answer = db.run_to_end(async move {
        let (person, set_cookies) = person(&cx, &service.auth, &headers, visitor).await;
        let mut answer = match person {
            None => SIGN_IN.into_response(),
            Some(person) => match decide(&cx, &service, person, &form).await {
                Ok(answer) => answer,
                Err(error) => failed(&error),
            },
        };
        for cookie in set_cookies {
            answer.headers_mut().append(header::SET_COOKIE, cookie);
        }
        Ok::<_, DbError>(answer)
    });
    answer.await.unwrap_or_else(|error| failed(&error.into()))
}

/// What Next answers when a handler throws.
fn failed(error: &Error) -> Response {
    tracing::error!(%error, op = "oauth.authorize", "a consent got no answer");
    bare_500()
}

/// A form from another site never reaches the grant. Two `Origin` headers name no site.
pub(crate) fn same_origin(headers: &HeaderMap, origin: &str) -> bool {
    let mut named = headers.get_all(header::ORIGIN).iter();
    named.next().is_some_and(|named| named == origin) && named.next().is_none()
}

/// `verifiedProfileId()`, and the cookies that go on whatever is answered.
///
/// ⛔ Never from the token alone: a consent makes a grant that lives for months, so a session that was ended must not pass. For an expired
/// one Next asks the auth server, while it renews it.
async fn person(
    cx: &Cx,
    auth: &SupabaseHttp,
    headers: &HeaderMap,
    visitor: Option<IpAddr>,
) -> (Option<Uuid>, Vec<HeaderValue>) {
    let now = OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000;
    let session = SupabaseServer::new(auth, headers, i64::try_from(now).unwrap_or_default());
    match session.get_user(None).await {
        GetUser::User(user) => return (Some(user.id), Vec::new()),
        GetUser::Nobody(_) => return (None, Vec::new()),
        GetUser::Expired => {}
    }
    let Some(reply) = renewed(cx, headers, visitor).await else {
        return (None, Vec::new());
    };
    let person = match reply.who {
        Who::SignedIn(person) => Some(person),
        Who::SignedOut | Who::Unavailable => None,
    };
    (person, reply.set_cookies)
}

/// What Next says about an expired session. None without an address of the visitor.
pub(crate) async fn renewed(
    cx: &Cx,
    headers: &HeaderMap,
    visitor: Option<IpAddr>,
) -> Option<SessionReply> {
    let cookies = headers.get_all(header::COOKIE).iter();
    let cookies: Vec<_> = cookies.map(HeaderValue::as_bytes).collect();
    let cookies = HeaderValue::from_bytes(&cookies.join(&b"; "[..]));
    let (Ok(cookies), Some(visitor)) = (cookies, visitor) else {
        // Next writes the address into the legal record of sign-ins, and refuses without one.
        tracing::warn!("an expired session, and no address of its visitor");
        return None;
    };
    Some(cx.bridge.session(&cookies, visitor).await)
}

async fn decide(cx: &Cx, service: &Service, person: Uuid, form: &Form) -> Result<Response, Error> {
    let grants = &service.grants;
    let issuer = grants.oauth.issuer();
    let key = person.to_string();
    let limit = cx
        .db
        .rate_limit("oauth-consent", &key, 20, Window::minutes(1));
    if !limit.await.success {
        return Ok(TOO_MANY.into_response());
    }
    // The pressed button names the decision: `allow`, `allow_read` and `deny` carry the ticket, `cancel` the request of a person who has
    // no shop, whose return address is proven afresh.
    if let Some(cancel) = form.text("cancel") {
        let asked = Query::parse(cancel);
        let asked = |name| asked.get(name).unwrap_or_default();
        let back = asked("redirect_uri");
        let client = grants.load_client(asked("client_id")).await;
        if !client.is_some_and(|client| redirect_matches(&client.redirect_uris, back)) {
            return Ok(BAD_REQUEST.into_response());
        }
        let params = [("error", "access_denied"), ("state", asked("state"))];
        return Ok(page(&forward(back, &params, issuer)?));
    }
    let full = form.text("allow");
    let read = form.text("allow_read").filter(|_| full.is_none());
    let allow = full.or(read);
    let sealed = allow.or(form.text("deny")).unwrap_or_default();
    let now = OffsetDateTime::now_utc().unix_timestamp();
    let Some(mut ticket) = grants.oauth.open_consent_ticket(sealed, now) else {
        return Ok(EXPIRED.into_response());
    };
    if ticket.profile_id != person {
        return Ok(OTHER_ACCOUNT.into_response());
    }
    let nonce = ticket.nonce.clone();
    let kept = Kept {
        cx,
        key: format!("oauth:consent-kept:{nonce}"),
        full: full.is_some(),
        read_only: read.is_some(),
    };
    let back = ticket.request.redirect_uri.clone();
    let state = ticket.request.state.clone();
    if allow.is_none() {
        // One answer for each screen: a Cancel cannot turn into an Allow later.
        if !grants.consume_consent(&nonce).await? {
            return Ok(kept.show().await);
        }
        let params = [("error", "access_denied"), ("state", &*state)];
        return Ok(kept.keep(&forward(&back, &params, issuer)?).await);
    }
    // What the screen decided, once more and for the scopes it listed: the shop it named, or the person alone where it named none.
    let scopes = &ticket.request.scopes;
    let target = grants.connect_target(person, scopes).await?.ok();
    let target = target.filter(|target| target.scopes.len() == scopes.len());
    let target = target.filter(|target| match &target.shop {
        Some(shop) => ticket.sellers.contains(&shop.id),
        None => ticket.sellers.is_empty(),
    });
    let Some(target) = target else {
        return Ok(NOT_POSSIBLE.into_response());
    };
    if read.is_some() {
        // Never wider than the screen, which had no such button where there was nothing to narrow.
        let Some(narrow) = read_only_scopes(scopes) else {
            return Ok(BAD_REQUEST.into_response());
        };
        // Before a kept answer is shown: "read-only" beside the full permission the app still has would be untrue.
        let client = &ticket.request.client_id;
        if grants.has_write_grant(person, client).await? {
            return Ok(WIDER_ACCESS.into_response());
        }
        ticket.request.scopes = narrow;
    }
    let client = grants.load_client(&ticket.request.client_id).await;
    let client = client.filter(|client| redirect_matches(&client.redirect_uris, &back));
    let Some(client) = client else {
        return Ok(APP_UNKNOWN.into_response());
    };
    // Only now, right before the grant: whatever failed above leaves the screen usable.
    if !grants.consume_consent(&nonce).await? {
        return Ok(kept.show().await);
    }
    let made = async {
        let shop = target.shop.map(|shop| shop.id);
        let label = label(&grants.oauth, &client, &back)?;
        let code = grants.approve(ticket, shop, &label, now).await?;
        let to = |code: String| forward(&back, &[("code", &code), ("state", &state)], issuer);
        code.map(to).transpose()
    };
    let made = made.await.unwrap_or_else(|error: Error| {
        tracing::error!(%error, op = "oauth.approve", "an app got no code");
        None
    });
    let Some(url) = made else {
        // There is no grant: the screen is freed, so that pressing Allow again works once we recover.
        grants.release_consent(&nonce).await;
        return Ok(UNAVAILABLE.into_response());
    };
    Ok(kept.keep(&url).await)
}

/// The answer of one consent screen. A browser shows only the last of two presses, so the second gets the page of the first and not a
/// dead end. Only for the same person with the same ticket, which was checked before.
struct Kept<'a> {
    cx: &'a Cx,
    key: String,
    full: bool,
    read_only: bool,
}

impl Kept<'_> {
    async fn keep(&self, url: &str) -> Response {
        let value = json!({ "url": url, "full": self.full });
        if let Err(error) = self.cx.db.kv().set(&self.key, &value, Some(KEPT)).await {
            tracing::error!(%error, op = "oauth.consentAnswer", "a second press will find no answer");
        }
        page(url)
    }

    /// The first press may still be at work, so this waits for it, three seconds at most.
    async fn show(&self) -> Response {
        for _ in 0..LOOKS {
            let kept: Option<Value> = self.cx.db.kv().get(&self.key).await.unwrap_or_default();
            // ⛔ "Allow read-only" is never shown the code of a full Allow.
            if self.read_only && kept.as_ref().is_some_and(|kept| truthy(kept.get("full"))) {
                break;
            }
            if let Some(url) = kept.as_ref().and_then(|kept| kept.get("url")?.as_str()) {
                return page(url);
            }
            tokio::time::sleep(PAUSE).await;
        }
        ANSWERED.into_response()
    }
}

/// The app's own name and the address the screen showed, so that two apps called "Claude" can be told apart in the settings.
fn label(oauth: &OAuth, client: &ClientInfo, back: &str) -> Result<String, Error> {
    let host = return_host(back)?;
    let shown = oauth.consent_identity_host(&client.client_id, &client.host, host.as_deref());
    Ok(utf16_truncate(&format!("{} · {shown}", client.name), 90))
}

/// None for an app on the person's own machine.
fn return_host(back: &str) -> Result<Option<String>, Error> {
    let url = Url::parse(back).map_err(|_| no_address())?;
    let host = url.host_str().unwrap_or_default();
    Ok(match url.port() {
        _ if matches!(host, "localhost" | "127.0.0.1" | "[::1]") => None,
        Some(port) => Some(format!("{host}:{port}")),
        None => Some(host.to_owned()),
    })
}

/// The app's address with these parameters and `iss`. An empty one is left out, and then an old one of that name stays.
fn forward(back: &str, params: &[(&str, &str)], issuer: &str) -> Result<String, Error> {
    let mut url = Url::parse(back).map_err(|_| no_address())?;
    let pairs: Vec<_> = url.query_pairs().into_owned().collect();
    let mut query = Query::from(pairs);
    for (name, value) in params.iter().filter(|(_, value)| !value.is_empty()) {
        query.set(name, value);
    }
    query.set("iss", issuer);
    url.set_query(Some(&query.to_string()));
    Ok(url.into())
}

fn no_address() -> Error {
    Error::Other("the return address is not an address".to_owned())
}

/// ⛔ Not a redirect: the site's `form-action 'self'` also holds for the redirects after a form, and Chrome would do nothing. So a page
/// sends the browser on: no script, nothing stored, no address of ours for the app.
fn page(url: &str) -> Response {
    let to = escape_html(url);
    let html = format!(
        r#"<!doctype html><html><head><meta charset="utf-8"><meta name="robots" content="noindex"><meta http-equiv="refresh" content="0;url={to}"><title>eno</title></head><body><p><a href="{to}">Continue · Tiếp tục</a></p></body></html>"#
    );
    let headers = [
        (header::CONTENT_TYPE, "text/html; charset=utf-8"),
        (header::CACHE_CONTROL, "no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
    ];
    (headers, html).into_response()
}

fn escape_html(text: &str) -> String {
    let text = text.replace('&', "&amp;").replace('<', "&lt;");
    let text = text.replace('>', "&gt;").replace('"', "&quot;");
    text.replace('\'', "&#39;")
}

/// `await request.formData()` as Bun reads it from the stream Next hands over, its liberties included: names and values in their
/// order, None for a file.
#[derive(Debug, PartialEq)]
pub(crate) struct Form(Vec<(String, Option<String>)>);

impl Form {
    /// The first field of that name, unless it is a file.
    pub(crate) fn text(&self, name: &str) -> Option<&str> {
        self.0.iter().find(|field| field.0 == name)?.1.as_deref()
    }

    /// All fields in their order; None for a file.
    pub(crate) fn fields(self) -> Vec<(String, Option<String>)> {
        self.0
    }

    /// `kind`: the content type. None where JavaScript throws.
    pub(crate) fn read(kind: &[u8], body: &[u8]) -> Option<Self> {
        let says = |what: &[u8]| memmem::find(&kind.to_ascii_lowercase(), what).is_some();
        let boundary = if says(b"application/x-www-form-urlencoded") {
            &[]
        } else if says(b"multipart/form-data") {
            boundary(kind)?
        } else {
            return None;
        };
        // Bun reads a multipart form with an empty boundary as urlencoded too.
        if boundary.is_empty() {
            let text = String::from_utf8_lossy(body);
            let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
            let fields = url::form_urlencoded::parse(text.as_bytes()).into_owned();
            let fields = fields.map(|(name, value)| (name, Some(value)));
            return Some(Self(fields.collect()));
        }
        multipart(boundary, body).map(Self)
    }
}

/// The value of the parameter, which may be empty; None if the header ends at its `=`. Quotes count until it is found, and in it a `;`
/// ends it all the same.
pub(super) fn boundary(kind: &[u8]) -> Option<&[u8]> {
    let (mut quoted, mut escaped) = (false, false);
    let mut parameters = kind.split(|byte| {
        if escaped {
            escaped = false;
        } else if quoted && *byte == b'\\' {
            escaped = true;
        } else if *byte == b'"' {
            quoted = !quoted;
        }
        *byte == b';' && !quoted
    });
    parameters.next();
    let value = parameters.find_map(|parameter| {
        let (name, value) = parameter
            .trim_ascii_start()
            .split_at_checked(b"boundary=".len())?;
        name.eq_ignore_ascii_case(b"boundary=").then_some(value)
    })?;
    if value.is_empty() {
        parameters.next()?;
    }
    let value = value.split(|byte| *byte == b';').next()?;
    let bare = match value.strip_prefix(b"\"") {
        Some(rest) => rest.strip_suffix(b"\"")?,
        None => value,
    };
    (bare.len() <= 72).then_some(bare)
}

fn multipart(boundary: &[u8], body: &[u8]) -> Option<Vec<(String, Option<String>)>> {
    let end = memmem::rfind(body, &[b"--", boundary, b"--"].concat())?;
    let line = [b"--", boundary, b"\r\n"].concat();
    let mut fields = Vec::new();
    for part in pieces(&body[..end], &line).skip(1) {
        let (head, value) = part.split_at(memmem::find(part, b"\r\n\r\n")?);
        let mut field = Disposition::default();
        for line in pieces(head, b"\r\n") {
            let (name, value) = line.split_at(memchr(b':', line)?);
            if name.eq_ignore_ascii_case(b"content-disposition") {
                field.read(&value[1..]);
            }
        }
        if !field.name.is_empty() {
            let text = |bytes| String::from_utf8_lossy(bytes).into_owned();
            let value = &value[4..];
            let value = value.strip_suffix(b"\r\n").unwrap_or(value);
            fields.push((text(field.name), (!field.file).then(|| text(value))));
        }
    }
    Some(fields)
}

/// `text.split(mark)`
pub(super) fn pieces<'a, 'm>(
    text: &'a [u8],
    mark: &'m [u8],
) -> impl Iterator<Item = &'a [u8]> + use<'a, 'm> {
    let mut rest = Some(text);
    std::iter::from_fn(move || {
        let text = rest?;
        let at = memmem::find(text, mark);
        rest = at.map(|at| &text[at + mark.len()..]);
        Some(at.map_or(text, |at| &text[..at]))
    })
}

/// What the head of a part says, all its lines together.
#[derive(Default)]
struct Disposition<'a> {
    name: &'a [u8],
    file: bool,
}

impl<'a> Disposition<'a> {
    fn read(&mut self, line: &'a [u8]) {
        let mut rest = trim(line, b" \t");
        if let Some((kind, parameters)) = rest.split_at_checked(b"form-data;".len())
            && kind.eq_ignore_ascii_case(b"form-data;")
        {
            rest = trim(parameters, b" \t");
        }
        while let Some(at) = memchr(b'=', rest) {
            let key = trim(&rest[..at], b" ;\t");
            rest = &rest[at + 1..];
            rest = rest.strip_prefix(b"\"").unwrap_or(rest);
            // Without quotes too, only a quote ends the value.
            let mut end = 0;
            while let Some(byte) = rest.get(end).filter(|byte| **byte != b'"') {
                let quote = *byte == b'\\' && rest.get(end + 1) == Some(&b'"');
                end += if quote { 2 } else { 1 };
            }
            if key.eq_ignore_ascii_case(b"name") {
                self.name = &rest[..end];
            } else if key.eq_ignore_ascii_case(b"filename") {
                self.file = true;
            }
            if self.file && !self.name.is_empty() {
                break;
            }
            rest = rest.get(end + 1..).unwrap_or_default();
            let Some(next) = memchr(b';', rest) else {
                break;
            };
            rest = &rest[next + 1..];
        }
    }
}

pub(super) fn trim<'a>(text: &'a [u8], what: &[u8]) -> &'a [u8] {
    let kept = |byte: &u8| !what.contains(byte);
    let start = text.iter().position(kept).unwrap_or(text.len());
    let end = text.iter().rposition(kept).map_or(start, |last| last + 1);
    &text[start..end]
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use std::{
        net::Ipv4Addr,
        time::{Instant, SystemTime},
    };

    use axum::{
        body::{Body, to_bytes},
        http::Method,
    };
    use eno_bridge::Bridge;
    use eno_db::{Db, DbConfig, RoleCheck};
    use eno_fetch::Fetch;
    use serde::Deserialize;
    use sqlx::{Connection, PgConnection};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };
    use tower::ServiceExt;

    use eno_core::cx::Config;

    use super::*;

    const FORMS: &str = include_str!("../../tests/fixtures/area-oauth-1-forms.jsonl");
    const PAGES: &str = include_str!("../../tests/fixtures/area-oauth-1-pages.jsonl");
    const ROUTE: [&str; 3] = [
        include_str!("../../tests/fixtures/area-oauth-1-route-1.jsonl"),
        include_str!("../../tests/fixtures/area-oauth-1-route-2.jsonl"),
        include_str!("../../tests/fixtures/area-oauth-1-route-3.jsonl"),
    ];
    const NOWHERE: &str = "postgresql://postgres@127.0.0.1:1/none";

    async fn text(answer: Response) -> String {
        let body = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
        String::from_utf8(body.to_vec()).unwrap()
    }

    #[test]
    fn only_a_form_of_our_own_page_counts() {
        for (origins, ours) in [
            (&["https://eno.vn"][..], true),
            (&[], false),
            (&[""], false),
            (&["null"], false),
            (&["https://eno.vn/"], false),
            (&["HTTPS://eno.vn"], false),
            (&["https://www.eno.vn"], false),
            (&["https://eno.vn", "https://eno.vn"], false),
            (&["https://eno.vn", "https://evil.example"], false),
        ] {
            let mut headers = HeaderMap::new();
            for origin in origins {
                headers.append(header::ORIGIN, origin.parse().unwrap());
            }
            assert_eq!(same_origin(&headers, "https://eno.vn"), ours, "{origins:?}");
        }
    }

    /// `oracle/forms.ts`: random forms, right and wrong, as Bun reads them from a stream.
    #[test]
    fn a_form_is_read_as_bun_reads_it() {
        type Case = (String, String, Option<Vec<(String, Option<String>)>>);
        for line in FORMS.lines() {
            let (kind, body, fields): Case = serde_json::from_str(line).unwrap();
            let bytes = |text: &str| text.chars().map(|c| c as u8).collect::<Vec<_>>();
            let got = Form::read(&bytes(&kind), &bytes(&body));
            assert_eq!(got, fields.map(Form), "{line}");
        }
    }

    /// `oracle/forward.ts`: the first page whole, of the others the address as it stands in the page, twice.
    #[tokio::test]
    async fn the_page_leads_where_the_page_of_typescript_leads() {
        let mut frame: Option<Vec<String>> = None;
        for line in PAGES.lines() {
            let (back, state, expected): (String, String, String) =
                serde_json::from_str(line).unwrap();
            let params = [("error", "access_denied"), ("state", &*state)];
            let url = forward(&back, &params, "https://eno.vn").unwrap();
            let expected = match &frame {
                Some(frame) => frame.join(&expected),
                None => {
                    let to = escape_html(&url);
                    frame = Some(expected.split(&to).map(str::to_owned).collect());
                    expected
                }
            };
            let answer = page(&url);
            assert_eq!(
                answer.headers()[header::CONTENT_TYPE],
                "text/html; charset=utf-8"
            );
            assert_eq!(answer.headers()[header::CACHE_CONTROL], "no-store");
            assert_eq!(answer.headers()[header::REFERRER_POLICY], "no-referrer");
            assert_eq!(text(answer).await, expected, "{line}");
        }
        assert!(forward("not an address", &[], "https://eno.vn").is_err());
    }

    #[tokio::test]
    async fn the_refusals_are_those_of_typescript() {
        let ours = [
            CROSS_SITE,
            BAD_REQUEST,
            SIGN_IN,
            TOO_MANY,
            EXPIRED,
            OTHER_ACCOUNT,
            ANSWERED,
            NOT_POSSIBLE,
            WIDER_ACCESS,
            APP_UNKNOWN,
            UNAVAILABLE,
        ];
        let mut expected: Vec<(u16, String)> = Vec::new();
        for case in cases().1 {
            for (status, body, _) in case.answers {
                if !matches!(status, 200 | 500) && !expected.contains(&(status, body.clone())) {
                    expected.push((status, body));
                }
            }
        }
        assert_eq!(expected.len(), ours.len());
        for stop in ours {
            let answer = stop.into_response();
            assert_eq!(
                answer.headers()[header::CONTENT_TYPE],
                "text/plain; charset=utf-8"
            );
            assert_eq!(answer.headers()[header::CACHE_CONTROL], "no-store");
            let got = (answer.status().as_u16(), text(answer).await);
            assert!(expected.contains(&got), "{got:?}");
        }
    }

    /// A server with one answer for each head of a request. Returns its address.
    async fn server(answer: impl Fn(&str) -> String + Send + 'static) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut got = Vec::new();
                while !got.ends_with(b"\r\n\r\n") {
                    got.push(stream.read_u8().await.unwrap());
                }
                let answer = answer(&String::from_utf8_lossy(&got));
                stream.write_all(answer.as_bytes()).await.unwrap();
            }
        });
        base
    }

    /// The auth server knows a person by a token that is the person's id. Next renews every session to person 1, with two cookies.
    async fn cx(database: &str) -> Cx {
        let auth = server(|head| {
            let token = head
                .lines()
                .find_map(|line| line.strip_prefix("authorization: Bearer "));
            let body = format!(r#"{{"id":"{}"}}"#, token.unwrap());
            format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
        });
        let next = server(|head| {
            assert!(head.contains("x-eno-visitor-ip: 203.0.113.9"), "{head}");
            assert!(head.contains("cookie: a=1; sb-127-auth-token="), "{head}");
            let body = format!(r#"{{"userId":"{}"}}"#, person_id(1));
            let size = body.len();
            format!(
                "HTTP/1.1 200 OK\r\nSet-Cookie: a=1; Path=/\r\nSet-Cookie: b=2\r\nContent-Length: {size}\r\n\r\n{body}"
            )
        });
        let keys = OAuth::settings_from("test-secret-for-oauth-grant");
        let settings = [
            ("NEXT_PUBLIC_APP_URL", "https://eno.vn"),
            ("NEXT_PUBLIC_SUPABASE_URL", &*auth.await),
            ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
            (keys[0].0, &keys[0].1),
            (keys[1].0, &keys[1].1),
        ];
        let settings = settings.map(|(name, value)| (name.to_owned(), value.to_owned()));
        let config = DbConfig::new(database).unwrap().role_check(RoleCheck::Off);
        Cx {
            db: Db::open(&config).unwrap(),
            fetch: Fetch::public().unwrap(),
            bridge: Bridge::new(&next.await, &"s".repeat(32)).unwrap(),
            storage: None,
            config: Arc::new(Config::new(settings)),
        }
    }

    fn person_id(n: u8) -> String {
        format!("00000000-0000-4000-8000-00000000000{n}")
    }

    /// The cookie of a session with so many seconds left.
    fn cookie(token: &str, left: i64) -> HeaderValue {
        let at = OffsetDateTime::now_utc().unix_timestamp() + left;
        let session = json!({ "access_token": token, "refresh_token": "r", "expires_at": at });
        format!("sb-127-auth-token={session}").parse().unwrap()
    }

    #[tokio::test]
    async fn next_renews_an_expired_session_and_its_cookies_go_on_the_answer() {
        let cx = cx(NOWHERE).await;
        let auth = SupabaseHttp::new(&cx.config).unwrap().unwrap();
        let visitor = Some(IpAddr::V4(Ipv4Addr::new(203, 0, 113, 9)));
        for (cookies, visitor, who, set) in [
            (vec![cookie(&person_id(2), 3600)], visitor, Some(2), 0),
            (vec![], visitor, None, 0),
            (
                vec!["a=1".parse().unwrap(), cookie("old", -5)],
                visitor,
                Some(1),
                2,
            ),
            (
                vec!["a=1".parse().unwrap(), cookie("old", -5)],
                None,
                None,
                0,
            ),
        ] {
            let mut headers = HeaderMap::new();
            for cookie in &cookies {
                headers.append(header::COOKIE, cookie.clone());
            }
            let (person, set_cookies) = person(&cx, &auth, &headers, visitor).await;
            assert_eq!(
                person.map(|id| id.to_string()),
                who.map(person_id),
                "{cookies:?}"
            );
            assert_eq!(set_cookies.len(), set, "{cookies:?}");
        }
    }

    #[derive(Deserialize)]
    struct Start {
        base: Vec<String>,
        state: String,
    }

    #[derive(Deserialize)]
    struct Case {
        name: String,
        sql: Vec<String>,
        undo: Vec<String>,
        steps: Vec<Step>,
        /// Status, body (of a page only the address in it) and whole seconds.
        answers: Vec<(u16, String, u64)>,
        left: String,
    }

    #[derive(Deserialize)]
    struct Step {
        /// Null: signed out. Absent: person 1.
        #[serde(default = "first_person")]
        user: Option<String>,
        origin: Option<Vec<String>>,
        kind: String,
        body: String,
        #[serde(default)]
        before: Vec<String>,
        /// What the first press writes half a second later.
        meanwhile: Option<String>,
    }

    fn first_person() -> Option<String> {
        Some(person_id(1))
    }

    fn cases() -> (Start, Vec<Case>) {
        let mut lines = ROUTE.iter().flat_map(|file| file.lines());
        let start = serde_json::from_str(lines.next().unwrap()).unwrap();
        let cases = lines.map(|line| serde_json::from_str(line).unwrap());
        (start, cases.collect())
    }

    /// Every code as the claims in it: the row's id, the time and the signature differ from run to run.
    fn plain(text: &str) -> String {
        let mut pieces = text.split("code=");
        let mut plain = pieces.next().unwrap().to_owned();
        for piece in pieces {
            plain.push_str("code=");
            let end = piece.find(['&', '"']).unwrap_or(piece.len());
            let (code, rest) = piece.split_at(end);
            let claims = code
                .split_once('.')
                .map(|(claims, _)| js_compat::base64::decode_lenient(claims));
            let claims = claims.and_then(|claims| serde_json::from_slice::<Value>(&claims).ok());
            match claims {
                Some(c) => {
                    let id = c["kid"].as_str().unwrap();
                    let id = id.len() == 25 && id.starts_with('c');
                    let left =
                        c["exp"].as_i64().unwrap() - OffsetDateTime::now_utc().unix_timestamp();
                    let claims = json!([
                        id,
                        c["cid"],
                        c["ruri"],
                        c["chal"],
                        c["scope"],
                        c["res"],
                        (left - 60).abs() <= 5,
                        c["typ"]
                    ]);
                    plain.push_str(&claims.to_string());
                }
                None => plain.push_str(code),
            }
            plain.push_str(rest);
        }
        plain
    }

    fn database() -> String {
        let url = std::env::var("AREA_OAUTH_1_DB").unwrap();
        assert!(
            url.contains("@127.0.0.1:") && url.contains("/eno_gate_u_"),
            "not a throwaway database"
        );
        url
    }

    async fn run(connection: &mut PgConnection, sql: &str) {
        let sql = sqlx::AssertSqlSafe(sql.to_owned());
        sqlx::raw_sql(sql).execute(connection).await.unwrap();
    }

    fn press(step: &Step) -> Request {
        let mut request = Request::builder()
            .method(Method::POST)
            .uri("/api/oauth/authorize");
        let ours = [String::from("https://eno.vn")];
        for origin in step.origin.as_deref().unwrap_or(&ours) {
            request = request.header(header::ORIGIN, origin);
        }
        if !step.kind.is_empty() {
            request = request.header(header::CONTENT_TYPE, &step.kind);
        }
        if let Some(user) = &step.user {
            request = request.header(header::COOKIE, cookie(user, 3600));
        }
        request.body(Body::from(step.body.clone())).unwrap()
    }

    /// `AREA_OAUTH_1_DB="$(fleetdb area-oauth-1)"`. The cases are those of `oracle/route.ts`, which ran the TypeScript route with its own
    /// `oauth-grant.ts` on such a database: same answers, same rows left. Not among them: the shops'
    /// table without its column for the owner, where the TypeScript still connects a person alone and a function of the database cannot.
    #[tokio::test]
    #[ignore = "needs a throwaway database"]
    async fn the_same_answers_and_rows_as_typescript() {
        let url = database();
        let mut admin = PgConnection::connect(&url).await.unwrap();
        let routes = routes().with_state(cx(&url).await);
        let (start, cases) = cases();
        assert!(cases.len() > 70);
        for case in cases {
            for sql in start.base.iter().chain(&case.sql) {
                run(&mut admin, sql).await;
            }
            if case.steps.len() > 15 {
                // The limit counts by the minute.
                let second = || SystemTime::UNIX_EPOCH.elapsed().unwrap().as_secs() % 60;
                while second() > 45 || second() < 1 {
                    tokio::time::sleep(PAUSE).await;
                }
            }
            for (step, (status, body, seconds)) in case.steps.iter().zip(&case.answers) {
                for sql in &step.before {
                    run(&mut admin, sql).await;
                }
                let began = Instant::now();
                let later = async {
                    if let Some(sql) = &step.meanwhile {
                        tokio::time::sleep(Duration::from_millis(500)).await;
                        run(&mut admin, sql).await;
                    }
                };
                let (answer, ()) = tokio::join!(routes.clone().oneshot(press(step)), later);
                let answer = answer.unwrap();
                assert_eq!(answer.status().as_u16(), *status, "{}", case.name);
                let expected = if *status == 200 {
                    text(page("\0")).await.replace("\0", body)
                } else {
                    body.clone()
                };
                assert_eq!(plain(&text(answer).await), expected, "{}", case.name);
                assert_eq!(began.elapsed().as_secs(), *seconds, "{}", case.name);
            }
            for sql in &case.undo {
                run(&mut admin, sql).await;
            }
            let left: String = sqlx::query_scalar(sqlx::AssertSqlSafe(start.state.clone()))
                .fetch_one(&mut admin)
                .await
                .unwrap();
            assert_eq!(plain(&left), case.left, "{}", case.name);
        }
        the_grant_is_made_although_the_visitor_leaves(&routes, &mut admin, &url).await;
        a_renewed_session_answers_with_its_cookies(&routes).await;
    }

    async fn the_grant_is_made_although_the_visitor_leaves(
        routes: &Router,
        admin: &mut PgConnection,
        url: &str,
    ) {
        let (start, cases) = cases();
        let allow = cases.iter().find(|case| case.name == "allow").unwrap();
        for sql in &start.base {
            run(admin, sql).await;
        }
        let mut other = PgConnection::connect(url).await.unwrap();
        run(&mut other, r#"BEGIN; LOCK TABLE "ApiKey""#).await;
        let request = routes.clone().oneshot(press(&allow.steps[0]));
        assert!(
            tokio::time::timeout(Duration::from_secs(1), request)
                .await
                .is_err()
        );
        run(&mut other, "COMMIT").await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        let left: String = sqlx::query_scalar(sqlx::AssertSqlSafe(start.state))
            .fetch_one(admin)
            .await
            .unwrap();
        assert_eq!(plain(&left), allow.left);
    }

    async fn a_renewed_session_answers_with_its_cookies(routes: &Router) {
        let (_, cases) = cases();
        let twice = cases.iter().find(|case| case.name == "empty form").unwrap();
        let mut request = press(&twice.steps[0]);
        request
            .headers_mut()
            .insert(header::COOKIE, HeaderValue::from_static("a=1"));
        request
            .headers_mut()
            .append(header::COOKIE, cookie("old", -5));
        request
            .extensions_mut()
            .insert(ClientIp(Arc::from("203.0.113.9")));
        let answer = routes.clone().oneshot(request).await.unwrap();
        assert_eq!(answer.status(), StatusCode::BAD_REQUEST);
        let set: Vec<_> = answer
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .collect();
        assert_eq!(set, ["a=1; Path=/", "b=2"]);
        assert_eq!(text(answer).await, text(EXPIRED.into_response()).await);
    }
}
