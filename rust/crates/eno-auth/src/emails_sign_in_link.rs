//! `src/lib/emails/sign-in-link.ts`; unit `area:auth#2`, note `area-auth-2.md`.

use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignInMode {
    SignIn,
    SignUp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MailLang {
    En,
    Vi,
}

#[derive(Clone)]
pub struct Mail {
    pub subject: String,
    pub html: String,
    pub text: String,
}

/// It holds the link or the code of a sign-in, which must not reach a log.
impl std::fmt::Debug for Mail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Mail").finish_non_exhaustive()
    }
}

pub fn sign_in_link_mail(
    url: &str,
    origin: &str,
    email: &str,
    lang: MailLang,
    mode: SignInMode,
    site: &str,
) -> Mail {
    todo!()
}

pub fn sign_in_code_mail(
    code: &str,
    origin: &str,
    email: &str,
    lang: MailLang,
    mode: SignInMode,
    site: &str,
) -> Mail {
    todo!()
}

pub fn facebook_disconnect_code_mail(code: &str, origin: &str, lang: MailLang) -> Mail {
    todo!()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OtpChannel {
    Telegram,
    WhatsApp,
    Zalo,
}

pub fn preferred_otp_channel(normalized: &str) -> OtpChannel {
    todo!()
}

#[derive(Clone, Debug)]
pub struct ConfiguredChannels {
    pub telegram: bool,
    pub whatsapp: bool,
    pub zalo: bool,
}

#[derive(Clone)]
pub struct OtpSenders {}

/// It holds a secret, which must not reach a log.
impl std::fmt::Debug for OtpSenders {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OtpSenders").finish_non_exhaustive()
    }
}

impl OtpSenders {
    pub fn configured(&self) -> ConfiguredChannels {
        todo!()
    }
    pub async fn telegram(&self, phone: &str, otp: &str) -> bool {
        todo!()
    }
    pub async fn whatsapp(&self, phone: &str, otp: &str) -> bool {
        todo!()
    }
}

/// Signed from the TypeScript: the note does not name it.
pub fn render_sign_in_email(opts: &Value) -> Value {
    todo!()
}
