//! `src/lib/auth/facebook-connect.ts`; unit `shared:lib/auth#2`, note `shared-lib_auth-2.md`.
//!
//! Connect Facebook: an account made another way adds Facebook as a second way in, and both keep working. The route binds `state` to an
//! httpOnly cookie that holds the user id, and the callback wants that same user signed in.
//!
//! ⛔ Not GoTrue's own linking, which must stay off: there `state` alone picks the account. ⛔ The database is the boundary: only `auth.eno_connect_facebook` may add a Facebook
//! identity to an account in use. ⛔ Facebook's token is never kept, and the body of an answer is never logged: it can repeat the question.

#![warn(unused, clippy::all, clippy::todo)]

use std::{fmt, time::Duration};

use axum::http::{HeaderMap, header::COOKIE};
use eno_base::facebook_signin::FACEBOOK_DIALOG;
use eno_core::cx::{Config, Error};
use eno_db::{Db, DbError, sqlx};
use eno_fetch::{Bounds, Call, Failure, Fetch, Reply};
use eno_guard::Secret;
use futures_util::future::join_all;
use hmac::{Hmac, KeyInit, Mac};
use js_compat::{
    base64::encode_url,
    json::stringify,
    number,
    text::{to_lower_case, trim, utf16_truncate},
    url::stringify_query,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const GRAPH: &str = "https://graph.facebook.com";
/// The time is that of the TypeScript, which has no bound for the size: a profile has a few hundred bytes.
const BOUNDS: Bounds = Bounds::new(Duration::from_secs(8), 1 << 20);
pub(crate) const FORM: &str = "application/x-www-form-urlencoded";

/// Long enough to answer Facebook's dialog, short enough that a leaked transaction is stale.
pub const FB_TX_TTL_SECONDS: i64 = 10 * 60;
/// Disconnect takes a code from the account's mailbox, because it ends every other session. Nothing is stored: the seal of the code rides
/// in this httpOnly cookie, tied to the user and the session, and a right answer swaps it for [`FB_OK_COOKIE`].
pub const FB_CODE_COOKIE: &str = "eno_fbc_code";
pub const FB_OK_COOKIE: &str = "eno_fbc_ok";
pub const FB_CODE_TTL_SECONDS: i64 = 10 * 60;
pub const FB_OK_TTL_SECONDS: i64 = 15 * 60;
/// Where the callback hands an app's Connect back: the app's own scheme.
pub const FB_CONNECT_APP_RETURN: &str = "enovn://fb-connect";

/// Marks a Connect started in the iOS app. Facebook returns to the app's browser sheet, which has other cookies, so the callback hands code
/// and state back to the app. The mark only picks that hand-back; it proves nothing.
const NATIVE_PREFIX: &str = "n.";
/// A profile shows another account only small copies of its picture, and each size is a file of its own: an import compares them all.
const PICTURE_SIZES: [u16; 7] = [40, 50, 80, 100, 160, 200, 320];

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionState {
    pub connected: bool,
    /// Only for a Facebook row that Connect made: that account had a way in before. One made with Facebook was confirmed on Facebook's
    /// word, and its mailbox may be dead.
    pub can_disconnect: bool,
    pub email: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisconnectOutcome {
    Ok,
    NotConnected,
    OnlyWayIn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectOutcome {
    Ok,
    Already,
    OtherFacebook,
    HeldElsewhere,
    Operator,
    NoAccount,
    NoEmail,
    BadInput,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileFailure {
    NotConfigured,
    /// No token for the code.
    Exchange,
    /// A token, but nobody it belongs to.
    Profile,
}

#[derive(Clone, PartialEq, Eq)]
pub struct FacebookProfile {
    pub id: String,
    pub email: Option<String>,
    /// First and last name.
    pub name: String,
    pub picture: Option<String>,
    pub picture_is_default: bool,
    /// As Facebook shows it: first and last name read backwards for many Vietnamese names.
    pub display_name: String,
    /// Only when asked for, and only of somebody with a picture: that one, then every size Facebook gave.
    pub pictures: Option<Vec<String>>,
}

/// A person.
impl fmt::Debug for FacebookProfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FacebookProfile").finish_non_exhaustive()
    }
}

#[derive(Clone)]
pub struct FacebookConnect {
    app_id: Option<String>,
    app_secret: Option<String>,
    fetch: Fetch,
    /// [`GRAPH`], but for a test.
    graph: String,
}

/// It holds a secret, which must not reach a log.
impl fmt::Debug for FacebookConnect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FacebookConnect").finish_non_exhaustive()
    }
}

/// `process.env[name]?.trim() || null`
pub(crate) fn setting(config: &Config, name: &str) -> Option<String> {
    let value = config.get(name).map(trim).filter(|value| !value.is_empty());
    value.map(str::to_owned)
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// base64url of so many random bytes.
pub(crate) fn random_text<const N: usize>() -> Result<String, getrandom::Error> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes)?;
    Ok(encode_url(&bytes))
}

/// None never happens: HMAC takes a key of any length.
fn sign(key: &str, message: &str) -> Option<Vec<u8>> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key.as_bytes()).ok()?;
    mac.update(message.as_bytes());
    Some(mac.finalize().into_bytes().to_vec())
}

/// Every character one of `[\w-]`.
pub(crate) fn is_word(text: &str) -> bool {
    text.bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

impl FacebookConnect {
    /// Reads `FACEBOOK_APP_ID` and `FACEBOOK_APP_SECRET`. `fetch`: the client for the internet.
    #[must_use]
    pub fn new(config: &Config, fetch: Fetch) -> Self {
        Self {
            app_id: setting(config, "FACEBOOK_APP_ID"),
            app_secret: setting(config, "FACEBOOK_APP_SECRET"),
            fetch,
            graph: GRAPH.to_owned(),
        }
    }

    /// If not, Connect is off and its row does not show.
    #[must_use]
    pub fn configured(&self) -> bool {
        self.app_id.is_some() && self.app_secret.is_some()
    }

    /// `expires`: as JavaScript writes the number.
    fn seal(&self, purpose: &str, parts: &[&str], expires: &str) -> String {
        let message = [&["eno-fb-connect", purpose], parts, &[expires]].concat();
        let key = self.app_secret.as_deref().unwrap_or_default();
        // An empty seal opens nothing: see `opens`.
        sign(key, &message.join("\0")).map_or_else(String::new, |mac| encode_url(&mac))
    }

    fn opens(&self, cookie: Option<&str>, purpose: &str, parts: &[&str], now: i64) -> bool {
        let Some((expires, mac)) = cookie.and_then(|cookie| cookie.split_once('.')) else {
            return false;
        };
        if self.app_secret.is_none() || mac.is_empty() || mac.contains('.') {
            return false;
        }
        let expires = number::from_text(expires);
        #[allow(clippy::cast_precision_loss)] // a time in seconds is far below 2^53
        let now = now as f64;
        if !expires.is_finite() || expires.fract() != 0.0 || expires < now {
            return false;
        }
        let seal = self.seal(purpose, parts, &number::to_string(expires));
        Secret::new(&seal).is_some_and(|seal| seal.is(mac.as_bytes()))
    }

    /// The value of [`FB_CODE_COOKIE`]. `now` in seconds, here and below.
    #[must_use]
    pub fn seal_code(&self, code: &str, user: &str, session: &str, now: i64) -> String {
        let expires = (now + FB_CODE_TTL_SECONDS).to_string();
        let seal = self.seal("code", &[code, user, session], &expires);
        format!("{expires}.{seal}")
    }

    #[must_use]
    pub fn code_matches(
        &self,
        cookie: Option<&str>,
        code: &str,
        user: &str,
        session: &str,
        now: i64,
    ) -> bool {
        let digits = !code.is_empty() && code.bytes().all(|b| b.is_ascii_digit());
        digits && self.opens(cookie, "code", &[code, user, session], now)
    }

    /// The value of [`FB_OK_COOKIE`].
    #[must_use]
    pub fn seal_confirmation(&self, user: &str, session: &str, now: i64) -> String {
        let expires = (now + FB_OK_TTL_SECONDS).to_string();
        let seal = self.seal("ok", &[user, session], &expires);
        format!("{expires}.{seal}")
    }

    #[must_use]
    pub fn confirmation_valid(
        &self,
        cookie: Option<&str>,
        user: &str,
        session: &str,
        now: i64,
    ) -> bool {
        self.opens(cookie, "ok", &[user, session], now)
    }

    /// Facebook's dialog. None without an app id.
    #[must_use]
    pub fn connect_url(&self, state: &str, origin: &str, challenge: &str) -> Option<String> {
        let query = stringify_query(&[
            ("client_id", self.app_id.as_deref()?),
            ("redirect_uri", &redirect_uri(origin)),
            ("response_type", "code"),
            ("scope", "email,public_profile"),
            ("state", state),
            // Somebody who declined email once is asked again: without one, Facebook can never sign in here.
            ("auth_type", "rerequest"),
            ("code_challenge", challenge),
            ("code_challenge_method", "S256"),
        ]);
        Some(format!("{FACEBOOK_DIALOG}?{query}"))
    }

    /// Who the code of the callback belongs to. The token dies with this function.
    pub async fn read_profile(
        &self,
        code: &str,
        origin: &str,
        verifier: &str,
        picture_sizes: bool,
    ) -> Result<FacebookProfile, ProfileFailure> {
        let (Some(id), Some(secret)) = (&self.app_id, &self.app_secret) else {
            return Err(ProfileFailure::NotConfigured);
        };
        if !is_pkce_verifier(verifier) {
            return Err(ProfileFailure::Exchange);
        }
        let token = self.token(id, code, origin, verifier).await;
        let token = token.ok_or(ProfileFailure::Exchange)?;
        let proof = sign(secret, &token).ok_or(ProfileFailure::Profile)?;
        let ask = Ask {
            connect: self,
            token: &token,
            proof: hex(&proof),
        };
        let me = ask.me().await.ok_or(ProfileFailure::Profile)?;
        let mut profile = profile(&me).ok_or(ProfileFailure::Profile)?;
        if picture_sizes && let Some(picture) = profile.picture.clone() {
            let mut pictures = vec![picture];
            pictures.extend(ask.pictures().await);
            profile.pictures = Some(pictures);
        }
        Ok(profile)
    }

    /// ⛔ With the verifier and never the secret: whether Facebook still checks the verifier beside a secret is not known, and the
    /// verifier is what makes a code caught by another app on the phone useless.
    async fn token(&self, id: &str, code: &str, origin: &str, verifier: &str) -> Option<String> {
        let body = stringify_query(&[
            ("client_id", id),
            ("redirect_uri", &redirect_uri(origin)),
            ("code", code),
            ("code_verifier", verifier),
        ]);
        let call = Call::post(format!("{}/oauth/access_token", self.graph)).body(FORM, body);
        let reply = self.fetch.send(call, BOUNDS).await.ok()?;
        if !reply.ok() {
            return None;
        }
        text(reply.json().await.ok()?.get("access_token"))
    }
}

/// `value` if it is a text and not empty.
fn text(value: Option<&Value>) -> Option<String> {
    let text = value.and_then(Value::as_str);
    text.filter(|text| !text.is_empty()).map(str::to_owned)
}

/// `picture.data.url`
fn picture_url(picture: Option<&Value>) -> Option<String> {
    text(picture?.get("data")?.get("url"))
}

/// Questions to Graph with a token.
struct Ask<'a> {
    connect: &'a FacebookConnect,
    token: &'a str,
    proof: String,
}

impl Ask<'_> {
    async fn get(&self, path: &str) -> Result<Reply, Failure> {
        let url = format!(
            "{}{path}&appsecret_proof={}",
            self.connect.graph, self.proof
        );
        let call = Call::get(url).bearer(self.token);
        self.connect.fetch.send(call, BOUNDS).await
    }

    async fn me(&self) -> Option<Value> {
        let fields = "id,email,name,first_name,last_name,picture.width(400).height(400)";
        let reply = self.get(&format!("/me?fields={fields}")).await.ok()?;
        if reply.ok() {
            return reply.json().await.ok();
        }
        let status = reply.status();
        // Facebook's own code: its message can quote what was sent.
        let body = reply.json().await.unwrap_or_default();
        let code = body.get("error").and_then(|error| error.get("code"));
        let code = code.and_then(Value::as_f64).map(number::to_string);
        tracing::warn!(
            status,
            code,
            "[facebook-connect] Graph refused the profile call"
        );
        None
    }

    /// Whichever sizes Facebook gives, in the order of [`PICTURE_SIZES`]. One call for each: Graph has no way to ask for several.
    async fn pictures(&self) -> Vec<String> {
        let ask = async |size: u16| {
            let path = format!("/me/picture?width={size}&height={size}&redirect=false");
            let reply = self.get(&path).await.ok()?;
            if !reply.ok() {
                return None;
            }
            picture_url(Some(&reply.json().await.ok()?))
        };
        let found = join_all(PICTURE_SIZES.map(ask)).await;
        let found: Vec<String> = found.into_iter().flatten().collect();
        if found.is_empty() {
            // The large picture alone is on nobody's page, so this import will find nobody.
            let tried = PICTURE_SIZES.len();
            tracing::warn!(tried, "[facebook-connect] no picture size came back");
        }
        found
    }
}

fn profile(me: &Value) -> Option<FacebookProfile> {
    let trimmed = |name: &str| {
        let text = me.get(name).and_then(Value::as_str).map(trim);
        text.filter(|text| !text.is_empty())
    };
    let part = |name: &str| me.get(name).and_then(Value::as_str).unwrap_or_default();
    let name = format!("{} {}", part("first_name"), part("last_name"));
    let name = trim(&name).to_owned();
    let picture = me.get("picture");
    let silhouette = picture.and_then(|picture| picture.get("data")?.get("is_silhouette"));
    Some(FacebookProfile {
        id: text(me.get("id"))?,
        // Without one it connects all the same: the eno account has its own.
        email: trimmed("email").map(to_lower_case),
        picture: picture_url(picture),
        picture_is_default: silhouette == Some(&Value::Bool(true)),
        display_name: trimmed("name").unwrap_or(&name).to_owned(),
        name,
        pictures: None,
    })
}

/// Six digits; zeros in front count.
pub fn new_connect_code() -> Result<String, getrandom::Error> {
    const CODES: u32 = 1_000_000;
    loop {
        let number = getrandom::u32()?;
        // The tail that would make the low codes likelier is drawn again.
        if number < u32::MAX - u32::MAX % CODES {
            return Ok(format!("{:06}", number % CODES));
        }
    }
}

/// One cookie by name, as it was sent: not decoded.
#[must_use]
pub fn read_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers.get_all(COOKIE).iter().find_map(|line| {
        let line = String::from_utf8_lossy(line.as_bytes());
        let value = |cookie: &str| Some(cookie.strip_prefix(name)?.strip_prefix('=')?.to_owned());
        line.split("; ").find_map(value)
    })
}

fn redirect_uri(origin: &str) -> String {
    format!("{origin}/auth/facebook/connect/callback")
}

/// `native`: started in the iOS app.
pub fn new_connect_state(native: bool) -> Result<String, getrandom::Error> {
    let mark = if native { NATIVE_PREFIX } else { "" };
    Ok(format!("{mark}{}", random_text::<32>()?))
}

/// What [`new_connect_state`] makes. Anything else came from an address made by hand, and must never reach a cookie name.
#[must_use]
pub fn is_connect_state(s: &str) -> bool {
    let random = s.strip_prefix(NATIVE_PREFIX).unwrap_or(s);
    random.len() == 43 && is_word(random)
}

#[must_use]
pub fn is_native_connect_state(s: &str) -> bool {
    s.starts_with(NATIVE_PREFIX)
}

/// One cookie for each transaction: two tabs never overwrite each other.
#[must_use]
pub fn fb_tx_cookie_name(state: &str) -> String {
    let random = state.strip_prefix(NATIVE_PREFIX).unwrap_or(state);
    format!("eno_fbc_{}", utf16_truncate(random, 12))
}

/// Lives only in the transaction's httpOnly cookie.
pub fn new_pkce_verifier() -> Result<String, getrandom::Error> {
    random_text::<48>()
}

#[must_use]
pub fn is_pkce_verifier(s: &str) -> bool {
    (43..=128).contains(&s.len()) && is_word(s)
}

#[must_use]
pub fn pkce_challenge(verifier: &str) -> String {
    encode_url(&Sha256::digest(verifier.as_bytes()))
}

/// `identity_data` as GoTrue writes it for Facebook, so that a row made here reads like one of its own.
fn identity_data(p: &FacebookProfile) -> Value {
    let mut data = json!({
        "iss": format!("{GRAPH}/me?fields=email,first_name,last_name,name,picture"),
        "sub": p.id,
        "provider_id": p.id,
        "name": p.name,
        "full_name": p.name,
    });
    let filled = |text: &Option<String>| text.clone().filter(|text| !text.is_empty());
    if let Some(picture) = filled(&p.picture) {
        data["picture"] = json!(picture);
        data["avatar_url"] = json!(picture);
    }
    if let Some(email) = filled(&p.email) {
        data["email"] = json!(email);
        data["email_verified"] = json!(true);
    }
    data["phone_verified"] = json!(false);
    data
}

/// The word one of the two functions answered.
fn outcome<T: serde::de::DeserializeOwned>(
    word: Option<Option<String>>,
    function: &str,
) -> Result<T, Error> {
    let word = word.flatten().map(Value::String).unwrap_or_default();
    serde_json::from_value(word).map_err(|_| Error::Other(format!("{function}: unexpected answer")))
}

// Schema `auth` is closed to the service's login. What it may ask are the functions of `tests/sql/facebook_connect_functions.sql`.

/// Goes on to its end when the visitor leaves.
pub async fn connect_identity(
    db: &Db,
    user: &str,
    p: &FacebookProfile,
) -> Result<ConnectOutcome, Error> {
    let identity = stringify(&identity_data(p))?;
    let (pool, user, id) = (db.clone(), user.to_owned(), p.id.clone());
    let word = db.run_to_end(async move {
        let sql = "SELECT public.facebook_connect_add($1::uuid, $2, $3::jsonb)";
        let ask = sqlx::query_scalar(sql).bind(user).bind(id).bind(identity);
        Ok::<_, DbError>(ask.fetch_optional(pool.one_write()).await?)
    });
    outcome(word.await?, "eno_connect_facebook")
}

/// ⛔ The same statement ends the user's other sessions: from the browser, a closed tab would leave a session opened through Facebook alive.
/// `keep_session` is the caller's own, from its claims. Goes on to its end when the visitor leaves.
pub async fn disconnect_identity(
    db: &Db,
    user: &str,
    keep_session: &str,
) -> Result<DisconnectOutcome, Error> {
    let (pool, user, keep) = (db.clone(), user.to_owned(), keep_session.to_owned());
    let word = db.run_to_end(async move {
        let sql = "SELECT public.facebook_connect_remove($1::uuid, $2::uuid)";
        let ask = sqlx::query_scalar(sql).bind(user).bind(keep);
        Ok::<_, DbError>(ask.fetch_optional(pool.one_write()).await?)
    });
    outcome(word.await?, "eno_disconnect_facebook")
}

/// The Facebook id this account has connected: an import must be of that one.
pub async fn connected_facebook_id(db: &Db, user: &str) -> Result<Option<String>, DbError> {
    let id = sqlx::query_scalar("SELECT public.facebook_connect_id($1::uuid)");
    Ok(id.bind(user).fetch_one(db).await?)
}

/// What the row in the settings needs. Rows the database hides are an error, never `not connected`.
pub async fn connection_state(db: &Db, user: &str) -> Result<ConnectionState, DbError> {
    let row = sqlx::query_as(
        "SELECT connected, made_by_connect, email FROM public.facebook_connect_state($1::uuid)",
    );
    let row: Option<(bool, bool, Option<String>)> = row.bind(user).fetch_optional(db).await?;
    let (connected, made_by_connect, email) = row.unwrap_or_default();
    Ok(ConnectionState {
        connected,
        can_disconnect: connected && made_by_connect,
        email,
    })
}

#[cfg(test)]
#[path = "facebook_connect_tests.rs"]
pub(crate) mod tests;
