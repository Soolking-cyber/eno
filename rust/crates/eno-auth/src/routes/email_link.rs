//! `src/app/api/auth/email-link/route.ts`; unit `area:auth#1`, note `area-auth-1.md`.
//!
//! `POST {email, captchaToken, captchaError, next, lang, deliver}`: sends the mail with the sign-in link or, for `deliver: "code"`, with the
//! code. The auth server makes the token, the mail is ours, so a mail that does not go out shows in our log.
//!
//! ⛔ Nobody may learn here whether an address has an account: a mail that was sent, an error of the auth server and an answer without a
//! token look the same from outside, `codeLength` included.
//!
//! ⛔ It needs `SUPABASE_SECRET_KEY`. Without it every request that gets as far as the token is a 500.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    borrow::Cow,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
};

use axum::{
    Router,
    extract::{Request, State},
    http::{
        HeaderMap, HeaderValue, StatusCode,
        header::{AUTHORIZATION, CONTENT_TYPE, HOST, RETRY_AFTER},
    },
    response::{IntoResponse, Response},
};
use eno_base::{edition::Edition, email_alias::canonical_email, url::safe_next_path};
use eno_core::{
    cx::{Config, Cx},
    supabase_server_fetch::SupabaseHttp,
};
use eno_fetch::Method;
use eno_guard::{
    ApiError, BodyFault, JSON_BODY_CAP, Json, Limit, RateLimiter, code, error_text, exports,
    read_json_within,
};
use eno_send::mail::{MailMessage, send_mail};
use eno_session::auth_origin::{
    is_loopback_host, loopback_origin, server_auth_uses_request_origin,
};
use js_compat::{
    json,
    text::{is_space, to_lower_case, trim, utf16_len},
    url::stringify_query,
    value::{to_text, truthy},
};
use serde_json::{Value, json};

use super::handoff_claim::visitor;
use crate::{
    emails_sign_in_code::sign_in_code_mail,
    emails_sign_in_link::{Mail, MailLang, SignInMode, sign_in_link_mail},
    link_signature::LinkKey,
    native_auth::to_its_end,
    turnstile_verify::{TurnstileCfg, verify_turnstile},
};

/// Refuses when the database fails: each mail costs money and goes to an address that a stranger chose.
const PER_ADDRESS: Limit = Limit {
    bucket: "auth-email-ip",
    max: 12,
    window_sec: 3600,
    strict: true,
};
const COOLDOWN: &str = "auth-email-send";
/// Seconds until the next mail to one address; the last one again and again. Short at first: a slow mailbox is the usual reason to ask twice.
const STEPS: [i32; 4] = [30, 60, 300, 900];
/// In UTF-16 units.
const LONGEST_EMAIL: usize = 254;

/// One for the service.
struct Kit {
    turnstile: TurnstileCfg,
    key: LinkKey,
    admin: Option<Admin>,
    /// How long the auth server's codes are, by the last one it made: the form sizes its field by it.
    code_length: AtomicUsize,
}

pub fn routes() -> Router<Cx> {
    let kept = Arc::<OnceLock<Arc<Kit>>>::default();
    let post = async move |State(cx): State<Cx>, request: Request| {
        let kit = Arc::clone(kept.get_or_init(|| Arc::new(Kit::new(&cx.config))));
        let db = cx.db.clone();
        // A token that was made is also sent, whether or not the visitor waits.
        let work = async move { email_link(&cx, &kit, request).await };
        to_its_end(&db, async move { work.await.into_response() }).await
    };
    Router::new().route("/api/auth/email-link", exports().post(post).done())
}

impl Kit {
    fn new(config: &Config) -> Self {
        Self {
            turnstile: TurnstileCfg::new(config),
            key: LinkKey::new(config),
            admin: Admin::new(config),
            code_length: AtomicUsize::new(6),
        }
    }

    fn ok(&self) -> Response {
        let length = self.code_length.load(Ordering::Relaxed);
        Json(json!({ "ok": true, "codeLength": length })).into_response()
    }
}

async fn email_link(cx: &Cx, kit: &Kit, request: Request) -> Result<Response, ApiError> {
    let config = &cx.config;
    let host = request.headers().get(HOST);
    let host = host.and_then(|host| host.to_str().ok()).map(str::to_owned);
    let host = host.as_deref();
    let ip = visitor(&request);
    let body = match read_json_within(request, JSON_BODY_CAP).await {
        Ok(Value::Null) => return Err(ApiError::internal()),
        Ok(body) => body,
        Err(BodyFault::TooLarge) => return Err(ApiError::too_large()),
        // Not one of the shared codes.
        Err(_) => return Ok(error_text(StatusCode::BAD_REQUEST, "Bad request")),
    };
    let field = |name: &str| body.get(name).filter(|value| truthy(Some(value)));
    let typed = field("email").map_or_else(String::new, |email| to_text(Some(email)));
    let typed = to_lower_case(trim(&typed));
    if !is_email(&typed) {
        let status = StatusCode::BAD_REQUEST;
        return Err(ApiError::new(code!("invalid_email"), status));
    }
    // The mailbox decides whose account it is, before anything counts or sends.
    let email = canonical_email(&typed);

    // Before every limit: a bad token costs nobody a try.
    let token = body.get("captchaToken");
    if !verify_turnstile(&kit.turnstile, &cx.fetch, token, Some(&ip), host).await {
        tracing::warn!(
            "[auth/email-link] captcha rejected — {}",
            why_refused(&body)
        );
        let status = StatusCode::FORBIDDEN;
        return Err(ApiError::new(code!("captcha_failed"), status));
    }
    // First the limit that other addresses do not get around.
    if !cx.db.check(&PER_ADDRESS, &ip).await.allowed {
        let status = StatusCode::TOO_MANY_REQUESTS;
        return Err(ApiError::new(code!("rate_limited"), status));
    }
    // For whoever owns the mailbox: somebody else may have typed it in.
    let key = cooldown_key(email);
    let cooldown = cx.db.escalating_cooldown(COOLDOWN, &key, &STEPS).await;
    if !cooldown.allowed {
        let wait = cooldown.retry_after_sec;
        let body = Json(json!({ "error": "cooldown", "retryAfterSec": wait }));
        let headers = [(RETRY_AFTER, HeaderValue::from(wait))];
        return Ok((StatusCode::TOO_MANY_REQUESTS, headers, body).into_response());
    }

    let site = Edition::Marketplace.site_name();
    // ⚠️ It stands in the mail: a link of a developer's machine must not sign them in on the live site.
    let own =
        host.filter(|host| server_auth_uses_request_origin(config) && is_loopback_host(Some(host)));
    let origin = own.map_or_else(
        || {
            let app = config.get("NEXT_PUBLIC_APP_URL").map(str::to_owned);
            app.unwrap_or_else(|| format!("https://{site}"))
        },
        loopback_origin,
    );
    let next = field("next").map(|next| to_text(Some(next)));
    let next = safe_next_path(next.as_deref(), &origin);
    let by_code = body.get("deliver").is_some_and(|deliver| deliver == "code");

    let Some(admin) = &kit.admin else {
        tracing::error!(
            op = "route.unhandled",
            path = "/api/auth/email-link",
            "Supabase admin not configured: set NEXT_PUBLIC_SUPABASE_URL and SUPABASE_SECRET_KEY"
        );
        return Err(ApiError::internal());
    };
    let link = match admin.generate_link(email).await {
        Ok(Value::Null) => {
            tracing::error!(op = "route.unhandled", "generateLink answered null");
            return Err(ApiError::internal());
        }
        Ok(link) => link,
        Err(why) => {
            tracing::error!("[auth/email-link] generateLink failed {why}");
            return Ok(kit.ok());
        }
    };
    // ⚠️ Texts: a code may begin with a zero.
    let part = |name: &str| link.get(name)?.as_str().filter(|part| !part.is_empty());
    let code = part("email_otp");
    let is_code = |code: &&str| {
        (6..=10).contains(&code.len()) && code.bytes().all(|digit| digit.is_ascii_digit())
    };
    if let Some(code) = code.filter(is_code) {
        kit.code_length.store(code.len(), Ordering::Relaxed);
    }
    let usable = if by_code { code } else { part("hashed_token") };
    // ⚠️ The kind as the auth server names it: for a new address it is `signup`, and the token is good under that name only.
    let Some((token, kind)) = usable.zip(part("verification_type")) else {
        let mode = if by_code { "code" } else { "link" };
        tracing::error!("[auth/email-link] generateLink returned no usable token for mode {mode}");
        return Ok(kit.ok());
    };
    let lang = if body.get("lang").is_some_and(|lang| lang == "vi") {
        MailLang::Vi
    } else {
        MailLang::En
    };
    let mode = if kind == "signup" {
        SignInMode::SignUp
    } else {
        SignInMode::SignIn
    };
    // ⚠️ The link or the code, never both: they are one token, and a scanner that opens the link would use up the code.
    let mail = if by_code {
        sign_in_code_mail(token, &origin, email, lang, mode, site)
    } else {
        let Some(signature) = kit.key.sign(token, kind) else {
            tracing::error!("[auth/email-link] the link cannot be signed");
            return Err(ApiError::internal());
        };
        let query = stringify_query(&[
            ("token_hash", token),
            ("type", kind),
            ("sig", &signature),
            ("next", &next),
        ]);
        let url = format!("{origin}/auth/confirm?{query}");
        sign_in_link_mail(&url, &origin, email, lang, mode, site)
    };
    let Mail {
        subject,
        html,
        text,
    } = mail;
    let message = MailMessage {
        to: email.to_owned(),
        subject,
        html,
        text: Some(text),
        ..MailMessage::default()
    };
    if !send_mail(cx, &message).await {
        return Err(ApiError::new(code!("send_failed"), StatusCode::BAD_GATEWAY));
    }
    Ok(kit.ok())
}

/// The half of the auth server that needs the secret key.
struct Admin {
    http: SupabaseHttp,
    url: String,
    headers: HeaderMap,
}

impl Admin {
    /// None where one of the settings is missing or cannot be used.
    fn new(config: &Config) -> Option<Self> {
        let http = SupabaseHttp::new(config).ok().flatten()?;
        let secret = config.get("SUPABASE_SECRET_KEY")?;
        let base = trim(config.get("NEXT_PUBLIC_SUPABASE_URL")?).trim_end_matches('/');
        let mut headers = HeaderMap::new();
        let bearer = HeaderValue::try_from(format!("Bearer {secret}")).ok()?;
        headers.insert(AUTHORIZATION, bearer);
        headers.insert("apikey", HeaderValue::try_from(secret).ok()?);
        for (name, value) in [
            ("x-client-info", CLIENT),
            ("x-supabase-api-version", "2024-01-01"),
        ] {
            headers.insert(name, HeaderValue::from_static(value));
        }
        let kind = HeaderValue::from_static("application/json;charset=UTF-8");
        headers.insert(CONTENT_TYPE, kind);
        Some(Self {
            http,
            url: format!("{base}/auth/v1/admin/generate_link"),
            headers,
        })
    }

    /// `auth.admin.generateLink`: also makes the account when the address has none. Asked once, for 15 seconds at most. The error is for the
    /// log; the server's own words are left out, because they can name a person.
    async fn generate_link(&self, email: &str) -> Result<Value, String> {
        let body = json!({ "type": "magiclink", "email": email });
        let body = json::stringify(&body).map_err(|error| error.to_string())?;
        let asked = self
            .http
            .send(Method::POST, &self.url, self.headers.clone(), Some(body));
        let reply = asked.await.map_err(|failure| failure.to_string())?;
        if !reply.ok() {
            return Err(format!("HTTP {}", reply.status()));
        }
        let body = reply.bytes().await.map_err(|failure| failure.to_string())?;
        // Bun, where the TypeScript runs, reads an empty answer as null.
        if body.is_empty() {
            return Ok(Value::Null);
        }
        json::parse_bytes(&body).map_err(|_| "the answer is not JSON".to_owned())
    }
}

/// `/^[^\s@]+@[^\s@]+\.[^\s@]{2,}$/`, and not too long.
fn is_email(text: &str) -> bool {
    let Some((name, domain)) = text.split_once('@') else {
        return false;
    };
    let plain = |part: &str| !part.contains(|c| c == '@' || is_space(c));
    let ends_well = domain
        .char_indices()
        .skip(1)
        .find(|(_, c)| *c == '.')
        .is_some_and(|(at, _)| utf16_len(&domain[at + 1..]) >= 2);
    utf16_len(text) <= LONGEST_EMAIL
        && !name.is_empty()
        && plain(name)
        && plain(domain)
        && ends_well
}

/// What the cooldown counts: the mailbox. `a+1@` and `a+2@` end up in one, and so does an address of Gmail with other dots. The mail goes to
/// the address as it was typed.
fn cooldown_key(email: &str) -> String {
    let Some((name, domain)) = email.rsplit_once('@').filter(|(name, _)| !name.is_empty()) else {
        return email.to_owned();
    };
    let name = match name.split_once('+') {
        Some((name, _)) if !name.is_empty() => name,
        _ => name,
    };
    if matches!(domain, "gmail.com" | "googlemail.com") {
        format!("{}@{domain}", name.replace('.', ""))
    } else {
        format!("{name}@{domain}")
    }
}

/// For the log. A token that is refused and one that never came look the same from outside and need opposite repairs.
fn why_refused(body: &Value) -> Cow<'static, str> {
    if truthy(body.get("captchaToken")) {
        return "token present but INVALID (secret/sitekey mismatch?)".into();
    }
    let said = body.get("captchaError").and_then(Value::as_str);
    // The visitor writes it: digits or one word.
    let is_code = |said: &&str| {
        (1..=8).contains(&said.len()) && said.bytes().all(|digit| digit.is_ascii_digit())
    };
    let said = said.filter(|said| *said == "none" || is_code(said));
    let said = said.unwrap_or("unknown");
    format!("NO token from the widget, its code: {said}").into()
}

/// What the client of the TypeScript calls itself.
const CLIENT: &str = "supabase-js/2.121.0";

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "test code")]
mod tests {
    use super::{super::handoff_claim::tests::recorded, *};

    #[test]
    fn the_log_tells_a_refused_token_from_a_missing_one() {
        let mut seen = 0;
        for step in recorded("mail") {
            let ours = "[auth/email-link] captcha rejected — ";
            let lines = step["out"]["warned"].as_array().into_iter().flatten();
            let lines = lines.filter_map(|line| line.as_str()?.strip_prefix(ours));
            for line in lines {
                let body = json::parse(step["ask"][3].as_str().unwrap()).unwrap();
                assert_eq!(why_refused(&body), line, "{body}");
                seen += 1;
            }
        }
        assert!(seen > 30, "{seen}");
    }

    #[test]
    fn the_auth_server_gets_the_headers_of_the_typescript_client() {
        let steps = recorded("mail");
        let asked = steps.iter().map(|step| &step["out"]["asked"][0]);
        let whole = asked.into_iter().find(|asked| asked.is_array()).unwrap();
        let config = [
            ("NEXT_PUBLIC_SUPABASE_URL", "https://sb.example.test/ "),
            ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", "k"),
            ("SUPABASE_SECRET_KEY", "test-secret"),
        ];
        let config = config.map(|(name, value)| (name.to_owned(), value.to_owned()));
        let admin = Admin::new(&Config::new(config.clone())).unwrap();
        let path = whole[1].as_str().unwrap();
        assert_eq!(admin.url, format!("https://sb.example.test{path}"));
        for (name, at) in [
            ("authorization", 2),
            ("content-type", 3),
            ("apikey", 5),
            ("x-client-info", 6),
            ("x-supabase-api-version", 7),
        ] {
            assert_eq!(admin.headers[name], *whole[at].as_str().unwrap(), "{name}");
        }
        for missing in 0..config.len() {
            let mut config = config.to_vec();
            config.remove(missing);
            assert!(Admin::new(&Config::new(config)).is_none());
        }
    }
}
