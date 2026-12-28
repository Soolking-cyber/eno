//! `src/app/[lang]/auth/callback/route.ts`; unit `area:page-_lang_#1`, note `area-page-_lang_-1.md`.
//!
//! `GET /auth/callback`: where the auth server brings a visitor back from Google, Apple or Facebook. The first GET spends the code, so HEAD
//! is a 405 (decision 30).
//!
//! ⛔ The order of the checks is the protection. A code that belongs to another browser or to an app is handed on before anything here could
//! exchange it.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    sync::{Arc, OnceLock},
    time::Duration,
};

use axum::{
    Router,
    extract::{Request, State},
    response::Response,
};
use eno_base::{
    apple_signin::AppleFlag, facebook_signin::FACEBOOK_PROVIDER, log::Severity, url::safe_next_path,
};
use eno_core::cx::{Cx, Error};
use eno_guard::{bare_500, only_get, without_head};
use eno_session::admin::AdminEmails;
use js_compat::{
    text::{to_lower_case, trim, utf16_truncate},
    url::{encode_component, stringify_query},
};
use serde_json::{Value, json};
use tokio::time::timeout;
use uuid::Uuid;

use crate::{
    apple_siwa::{Apple, AppleConfig, CodeProvider, StoreToken, pkce_code_provider},
    auth_landing::auth_failure_path,
    facebook::FacebookProbe,
    handoff::{HANDOFF_TTL_MS, Handoff, browser_cookie_name, is_nonce, new_browser_secret},
    handoff_client::parse_handoff_via,
    native_auth::{
        AuthConfig, NATIVE_OAUTH_REDIRECT, Visit, into_app, keep_cookie, redirect, to_its_end,
    },
    session_jar::{AuthServer, JarError, SessionJar, SignedIn, say, say_failed},
};

/// The scheme of the SwiftUI app, which exchanges the code with a verifier of its own.
const SECOND_APP: &str = "enonative://auth-callback";
const APPLE: &str = "apple";
/// ⛔ A read that hangs never holds up a sign-in: after this nobody knows whose code it was.
const FLOW_LIMIT: Duration = Duration::from_millis(1500);

#[derive(Clone)]
struct Kit {
    config: AuthConfig,
    server: Option<AuthServer>,
    probe: FacebookProbe,
    admins: AdminEmails,
    apple: Apple,
    handoff: Handoff,
}

pub fn routes() -> Router<Cx> {
    let kept = Arc::<OnceLock<Kit>>::default();
    let get = async move |State(cx): State<Cx>, request: Request| {
        let kit = kept.get_or_init(|| Kit::new(&cx)).clone();
        let visit = Visit::new(&request);
        let db = cx.db.clone();
        let work = async move {
            let live = Live { cx: &cx, kit: &kit };
            callback(&cx, &kit, &visit, &live).await
        };
        to_its_end(&db, work).await
    };
    without_head(Router::new().route("/auth/callback", only_get(get)))
}

impl Kit {
    fn new(cx: &Cx) -> Self {
        let flag = AppleFlag::parse(cx.config.get("NEXT_PUBLIC_APPLE_SIGNIN"));
        Self {
            config: AuthConfig::new(&cx.config),
            server: AuthServer::new(&cx.config).ok().flatten(),
            probe: FacebookProbe::new(&cx.config, cx.fetch.clone()),
            admins: AdminEmails::from_config(&cx.config),
            apple: Apple::new(AppleConfig::new(&cx.config, &flag), cx.fetch.clone()),
            handoff: Handoff::new(cx.db.clone(), &cx.config),
        }
    }
}

/// Apple's settings and the database. A test answers for them.
trait Outside: Sync {
    fn apple_on_offer(&self) -> bool;
    fn apple_client(&self) -> Option<&str>;
    fn provider_of(&self, code: &str) -> impl Future<Output = Option<CodeProvider>> + Send;
    fn keep_apple(&self, token: StoreToken) -> impl Future<Output = ()> + Send;
    fn park(
        &self,
        nonce: &str,
        code: &str,
        secret: &str,
    ) -> impl Future<Output = Result<bool, Error>> + Send;
}

struct Live<'a> {
    cx: &'a Cx,
    kit: &'a Kit,
}

impl Outside for Live<'_> {
    fn apple_on_offer(&self) -> bool {
        self.kit.apple.on_offer()
    }

    fn apple_client(&self) -> Option<&str> {
        self.kit.apple.services_id()
    }

    async fn provider_of(&self, code: &str) -> Option<CodeProvider> {
        pkce_code_provider(&self.cx.db, code).await
    }

    async fn keep_apple(&self, token: StoreToken) {
        // It says in the log why it kept nothing.
        self.kit.apple.store_token(&self.cx.db, token).await;
    }

    async fn park(&self, nonce: &str, code: &str, secret: &str) -> Result<bool, Error> {
        self.kit.handoff.park(nonce, code, secret).await
    }
}

/// What a provider's `error` means for the visitor. ⛔ A word of ours, never the provider's: anybody can write that into an address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CallbackError {
    /// They went back. A decision, not a failure.
    Cancel,
    SignupDisabled,
    /// Facebook gave no address: an account with a phone number, or the permission was declined.
    NoEmail,
    /// The database refused a Facebook identity for an account with another way in.
    FacebookLinked,
    OAuth,
}

impl CallbackError {
    /// `callbackError`. `error` can be one of our own words, brought back by the app.
    fn new(error: &str, code: &str, description: &str) -> Self {
        let says = |text: &str| trim(description).eq_ignore_ascii_case(text);
        match error {
            "user_cancelled_authorize" | "cancel" => Self::Cancel,
            "no_email" => Self::NoEmail,
            "facebook_linked" => Self::FacebookLinked,
            _ if code == "signup_disabled" || error == "signup_disabled" => Self::SignupDisabled,
            _ if says("error getting user email from external provider") => Self::NoEmail,
            _ if says("error creating identity") => Self::FacebookLinked,
            // The auth server's own refusals come with a code.
            "access_denied" if code.is_empty() => Self::Cancel,
            _ => Self::OAuth,
        }
    }

    const fn as_str(self) -> &'static str {
        match self {
            Self::Cancel => "cancel",
            Self::SignupDisabled => "signup_disabled",
            Self::NoEmail => "no_email",
            Self::FacebookLinked => "facebook_linked",
            Self::OAuth => "oauth",
        }
    }
}

/// Which provider a code came from, by the auth server's own record.
enum CodeFlow {
    /// Neither Apple nor Facebook can have been used.
    NotAsked,
    /// Asked, and nobody could say.
    Unknown,
    Known(CodeProvider),
}

impl CodeFlow {
    /// ⛔ Before the exchange, which deletes the record. The probe is asked only where the read depends on it.
    async fn of(code: &str, facebook_marked: bool, kit: &Kit, outside: &impl Outside) -> Self {
        if !outside.apple_on_offer() && !facebook_marked && !kit.probe.enabled().await {
            return Self::NotAsked;
        }
        let provider = timeout(FLOW_LIMIT, outside.provider_of(code)).await;
        provider.ok().flatten().map_or(Self::Unknown, Self::Known)
    }

    fn known(&self) -> Option<&CodeProvider> {
        match self {
            Self::Known(provider) => Some(provider),
            _ => None,
        }
    }
}

async fn callback(cx: &Cx, kit: &Kit, visit: &Visit, outside: &impl Outside) -> Response {
    let Ok(origin) = visit.origin(&kit.config) else {
        return bare_500();
    };
    let next = safe_next_path(visit.get("next"), &origin);
    let code = visit.get("code");
    let p = visit.get("p");
    let marked = p.filter(|p| matches!(*p, APPLE | "google" | FACEBOOK_PROVIDER));
    let failed = |kind: &str| redirect(&format!("{origin}{}", auth_failure_path(&next, kind)));

    if let Some(nonce) = visit.get("handoff") {
        return hand_off(kit, visit, outside, &origin, nonce, code).await;
    }

    // Into the app: this is its browser sheet, whose cookies are not the app's.
    let error = visit.get("error").map(|error| {
        let more = |name| visit.get(name).unwrap_or_default();
        (
            error,
            CallbackError::new(error, more("error_code"), more("error_description")),
        )
    });
    let native = visit.get("native");
    if native == Some("1") {
        // ⛔ Only with something to hand back: an address made by hand would otherwise throw anybody into the app.
        let first = match (code, error) {
            (Some(code), _) => ("code", code),
            (None, Some((_, error))) => ("error", error.as_str()),
            (None, None) => return redirect(&format!("{origin}/signin")),
        };
        let mut query = vec![first, ("next", &*next)];
        query.extend(marked.map(|p| ("p", p)));
        // ⛔ The empty fragment keeps the browser from carrying over that of this address, where tokens can stand.
        return into_app(&format!(
            "{NATIVE_OAUTH_REDIRECT}?{}#",
            stringify_query(&query)
        ));
    }
    if native == Some("2") {
        let mut query: Vec<_> = code.map(|code| ("code", code)).into_iter().collect();
        query.push(("next", &next));
        return into_app(&format!("{SECOND_APP}?{}", stringify_query(&query)));
    }

    if let Some((given, error)) = error {
        let description = visit.query.get("error_description");
        if error == CallbackError::Cancel {
            let context = json!({
                "provider": marked.unwrap_or("unknown"),
                "error": given,
                "description": description.map(|text| utf16_truncate(text, 120)),
            });
            say(Severity::Info, "[auth] oauth cancelled", context);
            return redirect(&format!("{origin}/signin?next={}", encode_component(&next)));
        }
        let code = visit.get("error_code").unwrap_or_default();
        let context = json!({ "error": given, "code": code, "description": description });
        say(Severity::Error, "[auth] oauth callback error", context);
        // The words for these two name Facebook.
        let of_facebook = matches!(
            error,
            CallbackError::NoEmail | CallbackError::FacebookLinked
        );
        let error = if of_facebook && p != Some(FACEBOOK_PROVIDER) {
            CallbackError::OAuth
        } else {
            error
        };
        return failed(error.as_str());
    }

    let Some(code) = code else {
        return failed("1");
    };
    let flow = CodeFlow::of(code, p == Some(FACEBOOK_PROVIDER), kit, outside).await;
    let Some(server) = &kit.server else {
        return bare_500();
    };
    let mut jar = SessionJar::new(server, &visit.headers);
    let signed_in = match jar.exchange_code(code).await {
        Ok(signed_in) => signed_in,
        Err(JarError::Thrown) => return bare_500(),
        Err(error) => {
            let message = "[auth] exchangeCodeForSession failed";
            say_failed(Severity::Error, message, &error, json!({}));
            return failed("exchange");
        }
    };
    keep_apple_token(&mut jar, &signed_in, &flow, outside).await;
    let facebook = match &flow {
        CodeFlow::Known(flow) => flow.provider == FACEBOOK_PROVIDER,
        // Then the mark of our own button counts: a wrong one costs one more try, never a token that stays.
        CodeFlow::Unknown => p == Some(FACEBOOK_PROVIDER),
        CodeFlow::NotAsked => false,
    };
    if facebook {
        // ⛔ No way into an operator's account. The database refuses it first; this is for a list that has changed since.
        let stripped = strip(&mut jar, &signed_in, FACEBOOK_PROVIDER).await;
        let operator = kit.admins.contains(signed_in.user["email"].as_str());
        if operator {
            say(
                Severity::Warning,
                "[auth] facebook_operator_refused",
                json!({}),
            );
        }
        if !stripped || operator {
            jar.sign_out_here().await;
            jar.expire_sessions();
            let mut answer = failed("oauth");
            jar.put_on(&mut answer);
            return answer;
        }
    } else if matches!(flow, CodeFlow::Unknown) && p != Some(APPLE) {
        // A flow made by hand, perhaps. Nothing of it is kept, so a failure loses nothing.
        strip(&mut jar, &signed_in, FACEBOOK_PROVIDER).await;
    }
    jar.finish(cx, &signed_in.user, &origin, &next, visit.address)
        .await
}

/// We are in the visitor's real browser, and the sign-in was started inside another app, which has the verifier. The code waits in the
/// database until the visitor says, in this browser, that it was them.
///
/// ⛔ Here the hand-off is tied to this browser: the nonce stands in addresses, so by itself it must open nothing. Neither the code nor the
/// secret ever goes into one.
async fn hand_off(
    kit: &Kit,
    visit: &Visit,
    outside: &impl Outside,
    origin: &str,
    nonce: &str,
    code: Option<&str>,
) -> Response {
    let Ok(secret) = new_browser_secret() else {
        return bare_500();
    };
    let parked = match code.filter(|_| is_nonce(nonce)) {
        Some(code) => outside.park(nonce, code, &secret).await,
        None => Ok(false),
    };
    let parked = match parked {
        Ok(parked) => parked,
        Err(error) => {
            tracing::error!(%error, "a sign-in was not handed off");
            return bare_500();
        }
    };
    let via = visit
        .get("via")
        .filter(|via| parse_handoff_via(Some(via)).is_some());
    let via = via.map(|via| format!("&via={via}")).unwrap_or_default();
    let (nonce_in_url, ok) = (encode_component(nonce), u8::from(parked));
    let mut answer = redirect(&format!(
        "{origin}/auth/escape/confirm?h={nonce_in_url}&ok={ok}{via}"
    ));
    if parked {
        let secure = kit.config.secure_cookies();
        let name = browser_cookie_name(nonce);
        keep_cookie(&mut answer, &name, &secret, HANDOFF_TTL_MS / 1000, secure);
    }
    answer
}

/// Keeps Apple's refresh token, which ends Apple's side when the account is deleted, and takes it out of the cookie.
///
/// ⛔ Only on the auth server's word that the code was Apple's: anybody can write `p=apple`, and Google's token would be kept as Apple's.
/// Best effort: without our signed secret Apple's token is worth nothing, so a failure never costs the sign-in.
async fn keep_apple_token(
    jar: &mut SessionJar,
    signed_in: &SignedIn,
    flow: &CodeFlow,
    outside: &impl Outside,
) {
    let Some(flow) = flow.known().filter(|flow| flow.provider == APPLE) else {
        return;
    };
    let user = &signed_in.user;
    // As the sign-in request spelled it.
    let is_apple = |identity: &&Value| {
        let provider = identity["provider"].as_str();
        provider.is_some_and(|provider| to_lower_case(trim(provider)) == APPLE)
    };
    let identity = user["identities"].as_array();
    let identity = identity.and_then(|all| all.iter().find(is_apple));
    let session = signed_in.session.as_ref();
    let token = session.and_then(|session| session["provider_refresh_token"].as_str());
    if let (Some(identity), Some(token)) = (identity, token.filter(|token| !token.is_empty())) {
        let not_kept = |why: Value| say(Severity::Warning, "[auth] apple_token_not_kept", why);
        let id = user["id"].as_str().and_then(|id| Uuid::try_parse(id).ok());
        let filled = |id: &Value| id.as_str().filter(|id| !id.is_empty()).map(str::to_owned);
        let apple_sub =
            filled(&identity["identity_data"]["sub"]).or_else(|| filled(&identity["id"]));
        let person = id.zip(apple_sub);
        if flow.user_id.is_some_and(|user| id != Some(user)) {
            not_kept(
                json!({ "reason": "user_mismatch", "flow": "web", "provider": flow.provider }),
            );
        } else if let Some(client) = outside.apple_client()
            && let Some((user_id, apple_sub)) = person
        {
            let token = StoreToken {
                user_id,
                client_id: client.to_owned(),
                apple_sub,
                refresh_token: token.to_owned(),
            };
            outside.keep_apple(token).await;
        } else {
            let known = person.is_some();
            not_kept(
                json!({ "reason": if known { "unconfigured" } else { "error" }, "flow": "web" }),
            );
        }
    }
    strip(jar, signed_in, APPLE).await;
}

/// Writes the session anew without the provider's tokens. False when it could not: ⛔ after a sign-in with Facebook that ends the sign-in,
/// because its token opens the person's account there to whoever reads it off the cookie. `whose`: for the log.
async fn strip(jar: &mut SessionJar, signed_in: &SignedIn, whose: &str) -> bool {
    if !signed_in.has_provider_token() {
        return true;
    }
    let session = signed_in.session.as_ref();
    let field = |name| {
        session
            .and_then(|session| session[name].as_str())
            .unwrap_or_default()
    };
    // Once more: it only reads the user again, and a hiccup passes.
    for attempt in 1..=2 {
        match jar
            .set_session(field("access_token"), field("refresh_token"))
            .await
        {
            Ok(()) => return true,
            Err(error) => {
                let message = format!("[auth] {whose}_session_rewrite_failed");
                say_failed(
                    Severity::Warning,
                    &message,
                    &error,
                    json!({ "attempt": attempt }),
                );
            }
        }
    }
    false
}

#[cfg(test)]
#[path = "callback_tests.rs"]
mod tests;
