//! Signing in by mail and with a password, the door in front of the auth server's `/verify`, the session of an app as cookies, and the note of a
//! sign-out (`/api/auth/…`).
//!
//! Behind a switch of its own, `ENO_RS_SIGN_IN=on`; without it none is here and `eno-route.sh on` refuses their groups. The mail and the password need
//! secrets of the site. Where those are missing the two are not here either, and the rest is.

use std::sync::Arc;

use axum::Router;
use eno_auth::routes::otp_channel::{OTP_CHANNELS, configured};
use eno_bridge::Bridge;
use eno_core::{
    cx::{Config, Cx},
    supabase_server_fetch::SupabaseHttp,
};
use eno_db::Db;
use eno_fetch::Fetch;

const SWITCH: &str = "ENO_RS_SIGN_IN";
const NEXT: &str = "ENO_NEXT_URL";
const NEXT_SECRET: &str = "ENO_INTERNAL_SECRET";
const NEEDED: [&str; 3] = [
    "NEXT_PUBLIC_APP_URL",
    "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY",
    "NEXT_PUBLIC_SUPABASE_URL",
];
/// Both the mail and the password.
const SECRETS: [&str; 2] = ["SUPABASE_SECRET_KEY", "TURNSTILE_SECRET_KEY"];
const MAIL_SECRET: &str = "RESEND_API_KEY";
/// Each as the Next container has it: absent there, absent here.
const AS_NEXT: [&str; 8] = [
    "MAIL_FROM",
    "MAIL_SMTP_FROM",
    "MAIL_SMTP_HOST",
    "MAIL_SMTP_PASS",
    "MAIL_SMTP_PORT",
    "MAIL_SMTP_USER",
    "SIGN_IN_RECORD",
    "SUPABASE_INTERNAL_FETCH",
];

pub struct SignInSessions {
    fetch: Fetch,
    bridge: Bridge,
    config: Arc<Config>,
}

/// `None` while the switch is off.
///
/// # Errors
/// A setting is missing or cannot be used. The error names it, never a value.
pub fn sign_in_sessions(
    var: impl Fn(&str) -> Option<String>,
) -> Result<Option<SignInSessions>, String> {
    match var(SWITCH).as_deref() {
        None | Some("" | "off") => return Ok(None),
        Some("on") => {}
        Some(_) => return Err(format!("{SWITCH} is `on` or `off`")),
    }
    let given = |name: &str| var(name).filter(|value| !value.is_empty());
    let needed = |name: &str| given(name).ok_or_else(|| format!("{name} is not set"));
    let bridge = Bridge::new(&needed(NEXT)?, &needed(NEXT_SECRET)?)?;
    let mut values = Vec::new();
    for name in NEEDED {
        values.push((name.to_owned(), needed(name)?));
    }
    for name in SECRETS.into_iter().chain([MAIL_SECRET, OTP_CHANNELS]) {
        values.extend(given(name).map(|value| (name.to_owned(), value)));
    }
    for name in AS_NEXT {
        match var(name) {
            Some(value) => values.push((name.to_owned(), value)),
            None => tracing::warn!(name, "not set: right only if Next has none either"),
        }
    }
    let config = Config::new(values);
    SupabaseHttp::new(&config)?.ok_or("the auth server is not set")?;
    Ok(Some(SignInSessions {
        fetch: Fetch::public()?,
        bridge,
        config: Arc::new(config),
    }))
}

/// [`sign_in_sessions`], where a mistake in the settings is an error in the log.
pub(crate) fn or_none(var: impl Fn(&str) -> Option<String>) -> Option<SignInSessions> {
    sign_in_sessions(var).unwrap_or_else(|error| {
        tracing::error!(%error, "signing in is not mounted");
        None
    })
}

impl SignInSessions {
    pub(crate) fn routes(self, db: &Db) -> Router {
        use eno_auth::routes::{
            email_link, native_session, otp_channel, password, signed_out, verify,
        };

        let has = |name: &str| self.config.get(name).is_some();
        let mut routes = Router::new()
            .merge(native_session::routes())
            .merge(signed_out::routes());
        // Anywhere but beside the auth server it would refuse every code.
        if self.config.get("SUPABASE_INTERNAL_FETCH") == Some("true") {
            routes = routes.merge(verify::routes());
        } else {
            tracing::error!(
                "SUPABASE_INTERNAL_FETCH is not `true`: /api/auth/verify is not mounted"
            );
        }
        if configured(&self.config).is_some() {
            routes = routes.merge(otp_channel::routes());
        } else {
            tracing::error!("{OTP_CHANNELS} is not a list: /api/auth/otp-channel is not mounted");
        }
        if SECRETS.iter().all(|name| has(name)) {
            routes = routes.merge(password::routes());
            if has(MAIL_SECRET) {
                routes = routes.merge(email_link::routes());
            } else {
                tracing::error!("no {MAIL_SECRET}: /api/auth/email-link is not mounted");
            }
        } else {
            tracing::error!(
                "not all of {SECRETS:?}: /api/auth/email-link and /api/auth/password are not mounted"
            );
        }
        routes.with_state(Cx {
            db: db.clone(),
            fetch: self.fetch,
            bridge: self.bridge,
            storage: None,
            config: self.config,
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    /// One that is left out here is not missed anywhere: the mail then goes another way than in Next, or not at all.
    #[test]
    fn every_setting_the_mail_reads_reaches_it() {
        let mail = include_str!("../../eno-send/src/mail.rs");
        let names: BTreeSet<&str> = mail
            .split('"')
            .filter(|word| {
                word.starts_with("MAIL_")
                    && word.bytes().all(|b| b.is_ascii_uppercase() || b == b'_')
            })
            .collect();
        assert!(names.contains("MAIL_SMTP_HOST"), "{names:?}");
        let set = |name: &str| {
            Some(match name {
                SWITCH => "on".to_owned(),
                NEXT | "NEXT_PUBLIC_SUPABASE_URL" => "http://127.0.0.1:1".to_owned(),
                NEXT_SECRET => "0123456789".repeat(4),
                name => format!("the {name}"),
            })
        };
        let mounted = sign_in_sessions(set).unwrap().unwrap();
        for name in names {
            assert_eq!(mounted.config.get(name), Some(&*format!("the {name}")));
        }
    }
}
