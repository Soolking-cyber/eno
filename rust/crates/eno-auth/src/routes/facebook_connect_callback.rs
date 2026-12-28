//! `src/app/[lang]/auth/facebook/connect/callback/route.ts`; unit `area:page-_lang_#1`, note `area-page-_lang_-1.md`.
//!
//! `GET /auth/facebook/connect/callback`: where Facebook brings the visitor back.
//!
//! ⛔ Before anything is read from Facebook three must agree: the whole state, the httpOnly cookie that holds it, and the person signed in
//! now with the one who started. So neither an address of Facebook's nor one of ours, sent to somebody else, does anything there.
#![warn(unused, clippy::all, clippy::todo)]

use std::{
    collections::HashSet,
    sync::{Arc, OnceLock},
    time::Duration,
};

use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderMap, header::COOKIE},
    response::Response,
};
use eno_base::log::Severity;
use eno_core::{
    cx::{Cx, Error},
    fb_import_jobs::create_import_job,
};
use eno_fetch::{Bounds, Call, Redirects};
use eno_guard::only_get;
use eno_send::mail::{MailMessage, send_mail};
use futures_util::future::join_all;
use js_compat::url::stringify_query;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{
    emails_facebook_connected::render_facebook_connected,
    emails_sign_in_link::MailLang,
    facebook_connect::{
        ConnectOutcome, FB_CONNECT_APP_RETURN, FacebookConnect, FacebookProfile, ProfileFailure,
        connect_identity, connected_facebook_id, fb_tx_cookie_name, hex, is_connect_state,
        is_native_connect_state, is_pkce_verifier, read_cookie,
    },
    google_oauth::{AuthOrigin, state_matches},
    native_auth::{Visit, clear_cookie, into_app, read_tx, redirect, to_its_end},
    session_jar::{AuthServer, JarError, SessionJar, say},
};

/// One copy of a profile picture. Its size is bounded here.
const PICTURE: Bounds = Bounds::new(Duration::from_secs(8), 10 << 20);

pub fn routes() -> Router<Cx> {
    let kept = Arc::<OnceLock<_>>::default();
    let get = async move |State(cx): State<Cx>, request: Request| {
        let new = || {
            let facebook = FacebookConnect::new(&cx.config, cx.fetch.clone());
            (
                AuthOrigin::new(&cx.config),
                facebook,
                AuthServer::new(&cx.config),
            )
        };
        let (origin, facebook, server) = kept.get_or_init(new).clone();
        let visit = Visit::new(&request);
        let origin = origin.canonical(&visit.headers, &visit.url);
        let db = cx.db.clone();
        let work = async move {
            let live = Live { cx: &cx, facebook };
            callback(&cx, &origin, server.ok().flatten(), &visit, &live).await
        };
        to_its_end(&db, work).await
    };
    Router::new().route("/auth/facebook/connect/callback", only_get(get))
}

/// Facebook, the database and the mail. A test answers for them.
trait Outside: Sync {
    fn profile(
        &self,
        code: &str,
        origin: &str,
        verifier: &str,
        pictures: bool,
    ) -> impl Future<Output = Result<FacebookProfile, ProfileFailure>> + Send;
    fn connected(&self, user: &str) -> impl Future<Output = Result<Option<String>, Error>> + Send;
    fn connect(
        &self,
        user: &str,
        profile: &FacebookProfile,
    ) -> impl Future<Output = Result<ConnectOutcome, Error>> + Send;
    /// The SHA-256 of the picture, as hexadecimal digits.
    fn picture(&self, url: &str) -> impl Future<Output = Option<String>> + Send;
    /// False: the last import still runs.
    fn queue(
        &self,
        user: &str,
        name: &str,
        pictures: &[String],
    ) -> impl Future<Output = Result<bool, Error>> + Send;
    fn mail(&self, message: MailMessage) -> impl Future<Output = bool> + Send;
}

struct Live<'a> {
    cx: &'a Cx,
    facebook: FacebookConnect,
}

impl Outside for Live<'_> {
    async fn profile(
        &self,
        code: &str,
        origin: &str,
        verifier: &str,
        pictures: bool,
    ) -> Result<FacebookProfile, ProfileFailure> {
        self.facebook
            .read_profile(code, origin, verifier, pictures)
            .await
    }

    async fn connected(&self, user: &str) -> Result<Option<String>, Error> {
        Ok(connected_facebook_id(&self.cx.db, user).await?)
    }

    async fn connect(
        &self,
        user: &str,
        profile: &FacebookProfile,
    ) -> Result<ConnectOutcome, Error> {
        connect_identity(&self.cx.db, user, profile).await
    }

    async fn picture(&self, url: &str) -> Option<String> {
        let call = Call::get(url).redirects(Redirects::Follow(3));
        let reply = self.cx.fetch.send(call, PICTURE).await.ok()?;
        if !reply.ok() {
            return None;
        }
        Some(hex(&Sha256::digest(&reply.bytes().await.ok()?)))
    }

    async fn queue(&self, user: &str, name: &str, pictures: &[String]) -> Result<bool, Error> {
        // The live person's id, so always one.
        let user = Uuid::try_parse(user).map_err(|error| Error::Other(error.to_string()))?;
        Ok(create_import_job(&self.cx.db, user, name, pictures)
            .await?
            .is_ok())
    }

    async fn mail(&self, message: MailMessage) -> bool {
        send_mail(self.cx, &message).await
    }
}

/// What the settings make a sentence of.
fn word(outcome: ConnectOutcome) -> &'static str {
    match outcome {
        ConnectOutcome::Ok | ConnectOutcome::Already => "connected",
        ConnectOutcome::OtherFacebook => "other",
        ConnectOutcome::HeldElsewhere => "held",
        ConnectOutcome::Operator => "refused",
        ConnectOutcome::NoAccount | ConnectOutcome::NoEmail | ConnectOutcome::BadInput => "failed",
    }
}

fn warn(message: &str, context: Value) {
    say(Severity::Warning, message, context);
}

/// By the bytes: another cookie may hold some that are no ASCII.
fn mail_lang(headers: &HeaderMap) -> MailLang {
    let vietnamese = headers.get_all(COOKIE).iter().any(|line| {
        let line = String::from_utf8_lossy(line.as_bytes());
        line.split("; ").any(|pair| pair == "lang=vi")
    });
    if vietnamese {
        MailLang::Vi
    } else {
        MailLang::En
    }
}

/// `logError(error, { op })`
fn failed(error: &str, op: &str) {
    say(Severity::Error, error, json!({ "op": op }));
}

async fn callback(
    cx: &Cx,
    origin: &str,
    server: Option<AuthServer>,
    visit: &Visit,
    outside: &impl Outside,
) -> Response {
    // Only the shape we make: it becomes the name of a cookie.
    let state = visit.get("state").filter(|state| is_connect_state(state));
    let cookie = state.map(fb_tx_cookie_name);
    let raw = cookie
        .as_ref()
        .and_then(|name| read_cookie(&visit.headers, name));
    let has_cookie = raw.is_some_and(|raw| !raw.is_empty());
    let code = visit.get("code");

    // Facebook came back to the browser sheet of the iOS app, which has other cookies: code and state go on to the app, and this route ends
    // there. ⛔ Nothing is kept here for a browser without the cookie: whoever holds the state could collect it. ⛔ Never from the app's own
    // try (`app=1`): without its cookie that one would hand off to itself for ever.
    if let Some(state) = state
        && is_native_connect_state(state)
        && !has_cookie
        && visit.get("app") != Some("1")
    {
        // Never Facebook's own words. With neither a code nor an error the app hears of a cancel: settings in the sheet would be a dead end.
        let first = code.map_or(("error", "cancel"), |code| ("code", code));
        let query = stringify_query(&[first, ("state", state)]);
        // The empty fragment keeps the browser from carrying over the one of this address.
        return into_app(&format!("{FB_CONNECT_APP_RETURN}?{query}#"));
    }

    let tx = cookie
        .as_ref()
        .map(|name| read_tx(&visit.headers, name))
        .unwrap_or_default();
    let field = |name: &str| tx.get(name).map(String::as_str);
    let import = field("f") == Some("import");
    let mut jar = server.map(|server| SessionJar::new(&server, &visit.headers));

    // Declining is a decision, not a failure: back, without a word.
    let end = if visit.get("error").is_some() {
        None
    } else if let (Some(code), Some(state), Some(kept), Some(user)) =
        (code, state, field("s"), field("u"))
    {
        let verifier = field("v").filter(|verifier| is_pkce_verifier(verifier));
        if let Some(verifier) = verifier {
            if state_matches(Some(state), Some(kept)) {
                let flow = Flow {
                    cx,
                    origin,
                    visit,
                    outside,
                    user,
                    import,
                };
                let end = match &mut jar {
                    Some(jar) => flow.run(jar, code, verifier).await,
                    None => Err("no sign-in with these settings".to_owned()),
                };
                Some(end.unwrap_or_else(|error| {
                    failed(&error, "facebook-connect.callback");
                    "failed"
                }))
            } else {
                warn("[facebook-connect] callback state mismatch", json!({}));
                Some("failed")
            }
        } else {
            // ⛔ Without a verifier there is no exchange: never with the secret instead.
            warn(
                "[facebook-connect] callback without a PKCE verifier",
                json!({}),
            );
            Some("failed")
        }
    } else {
        warn(
            "[facebook-connect] callback without its state cookie",
            json!({}),
        );
        Some("failed")
    };

    let (page, name) = if import {
        ("/dashboard/listings?tab=facebook", "fbi")
    } else {
        ("/dashboard/settings?tab=privacy", "fb")
    };
    let end = end.map(|end| format!("&{name}={end}")).unwrap_or_default();
    let mut answer = redirect(&format!("{origin}{page}{end}"));
    // Whatever happens, one try for each transaction.
    if let Some(name) = cookie {
        clear_cookie(&mut answer, &name);
    }
    if let Some(jar) = jar {
        jar.put_on(&mut answer);
    }
    answer
}

/// A return whose state is right.
struct Flow<'a, O> {
    cx: &'a Cx,
    origin: &'a str,
    visit: &'a Visit,
    outside: &'a O,
    /// Who started.
    user: &'a str,
    import: bool,
}

impl<O: Outside> Flow<'_, O> {
    /// The word for the page. An error is what TypeScript throws.
    async fn run(
        &self,
        jar: &mut SessionJar,
        code: &str,
        verifier: &str,
    ) -> Result<&'static str, String> {
        let thrown = |error: JarError| error.to_string();
        let claimed = jar.claimed_user(self.cx).await.map_err(thrown)?;
        // ⛔ Both must name this person: the token, and the auth server now.
        let live = match jar.user().await {
            Err(JarError::Thrown) => return Err(thrown(JarError::Thrown)),
            live => live.unwrap_or_default(),
        };
        if claimed.as_deref() != Some(self.user) || live["id"] != *self.user {
            warn(
                "[facebook-connect] callback from a different or ended session",
                json!({}),
            );
            return Ok("failed");
        }
        let read = self
            .outside
            .profile(code, self.origin, verifier, self.import)
            .await;
        let profile = match read {
            Ok(profile) => profile,
            Err(reason) => {
                let context = json!({ "reason": reason });
                warn("[facebook-connect] could not read the profile", context);
                return Ok("failed");
            }
        };
        // The auth server's answer, not the token's: that can name an address the account has left.
        let email = live["email"].as_str().filter(|email| !email.is_empty());
        let threw = |error: Error| error.to_string();
        if self.import {
            let end = self.queue(&profile, email).await.map_err(threw)?;
            self.refresh(jar).await;
            return Ok(end);
        }
        let outcome = self
            .outside
            .connect(self.user, &profile)
            .await
            .map_err(threw)?;
        if outcome == ConnectOutcome::Ok {
            // The new token names Facebook at once.
            self.refresh(jar).await;
            self.tell(email).await;
        }
        Ok(word(outcome))
    }

    /// Best effort: the next refresh does it too.
    async fn refresh(&self, jar: &mut SessionJar) {
        if let Err(error @ JarError::Thrown) = jar.refresh().await {
            failed(&error.to_string(), "facebook-connect.refresh");
        }
    }

    /// ⚠️ The link has been made: a mail that fails is no failure of it, but never goes unseen, because by it somebody whose account was
    /// taken gets it back.
    async fn tell(&self, email: Option<&str>) {
        let Some(email) = email else {
            return;
        };
        let mail = render_facebook_connected(self.origin, mail_lang(&self.visit.headers));
        let message = MailMessage {
            to: email.to_owned(),
            subject: mail.subject,
            html: mail.html,
            text: Some(mail.text),
            ..MailMessage::default()
        };
        if !self.outside.mail(message).await {
            failed("notice not sent", "facebook-connect.notice");
        }
    }

    /// `queueImport`: connects if nothing is connected yet, wants the connected Facebook, and queues the import with hashes of the picture.
    /// ⛔ Neither the picture nor a token goes further. A silhouette is thousands of strangers', so it finds nobody.
    async fn queue(
        &self,
        profile: &FacebookProfile,
        email: Option<&str>,
    ) -> Result<&'static str, Error> {
        let connected = self.outside.connected(self.user).await?;
        match connected.filter(|id| !id.is_empty()) {
            Some(id) if id != profile.id => return Ok("other"),
            Some(_) => {}
            None => match self.outside.connect(self.user, profile).await? {
                ConnectOutcome::Ok => self.tell(email).await,
                ConnectOutcome::Already => {}
                refused => return Ok(word(refused)),
            },
        }
        let picture = profile.picture.as_ref().filter(|url| !url.is_empty());
        let Some(picture) = picture.filter(|_| !profile.picture_is_default) else {
            return Ok("no_picture");
        };
        let copies = profile
            .pictures
            .as_deref()
            .filter(|copies| !copies.is_empty());
        let copies = copies.unwrap_or(std::slice::from_ref(picture));
        let hashes = join_all(copies.iter().map(|url| self.outside.picture(url))).await;
        let mut seen = HashSet::new();
        let hashes: Vec<String> = hashes
            .into_iter()
            .flatten()
            .filter(|hash| seen.insert(hash.clone()))
            .collect();
        if hashes.is_empty() {
            let context = json!({ "tried": copies.len() });
            warn(
                "[fb-import] no copy of the picture could be fetched",
                context,
            );
            return Ok("failed");
        }
        let name = if profile.display_name.is_empty() {
            &profile.name
        } else {
            &profile.display_name
        };
        let queued = self.outside.queue(self.user, name, &hashes).await?;
        Ok(if queued { "queued" } else { "active" })
    }
}

#[cfg(test)]
#[path = "facebook_connect_callback_tests.rs"]
mod tests;
