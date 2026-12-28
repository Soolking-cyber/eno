//! `src/lib/emails/sign-in-link.ts`; unit `area:auth#2`, note `area-auth-2.md`.
//!
//! The mail with the sign-in link, and what the other mails of a sign-in share with it.
//!
//! ⛔ A link and a code from one request are the same token: a mail scanner that opens the link would use up the code. So a mail holds one
//! of them, never both.

#![warn(unused, clippy::all, clippy::todo)]

pub use eno_send::emails_layout::EmailLang as MailLang;
use eno_send::emails_layout::{
    BrandEmail,
    email::{BLUE, INK, MUTED},
    email_cta, esc, render_brand_email,
};

/// Asking for a link with an unknown address makes an account. The site never says which of the two happened, the mail does: only the owner
/// of the mailbox reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignInMode {
    SignIn,
    SignUp,
}

#[derive(Clone, PartialEq, Eq)]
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

struct Copy {
    subject: String,
    preheader: String,
    heading: String,
    body: String,
    cta: &'static str,
    ignore: &'static str,
}

fn copy(lang: MailLang, mode: SignInMode, site: &str) -> Copy {
    match (mode, lang) {
        (SignInMode::SignIn, MailLang::En) => Copy {
            subject: format!("Your sign-in link for {site}"),
            preheader: "Tap the button to sign in. The link expires in one hour.".to_owned(),
            heading: format!("Sign in to {site}"),
            body: "Tap the button below and you’ll be signed in — no password needed.".to_owned(),
            cta: "Sign in",
            ignore: "If you didn’t request it, you can safely ignore this email — nobody can sign in without the link.",
        },
        (SignInMode::SignIn, MailLang::Vi) => Copy {
            subject: format!("Liên kết đăng nhập {site} của bạn"),
            preheader: "Nhấn vào nút để đăng nhập. Liên kết hết hạn sau một giờ.".to_owned(),
            heading: format!("Đăng nhập vào {site}"),
            body: "Nhấn vào nút bên dưới để đăng nhập — không cần mật khẩu.".to_owned(),
            cta: "Đăng nhập",
            ignore: "Nếu bạn không yêu cầu, hãy bỏ qua email này — không ai đăng nhập được nếu không có liên kết.",
        },
        (SignInMode::SignUp, MailLang::En) => Copy {
            subject: format!("Confirm your email to create your {site} account"),
            preheader: format!("This address has no {site} account yet — confirm to create one."),
            heading: format!("Create your {site} account"),
            body: format!(
                "This address doesn’t have an {site} account yet. Tap below to confirm it and finish creating one."
            ),
            cta: "Create my account",
            ignore: IGNORE_SIGN_UP_EN,
        },
        (SignInMode::SignUp, MailLang::Vi) => Copy {
            subject: format!("Xác nhận email để tạo tài khoản {site}"),
            preheader: format!("Địa chỉ này chưa có tài khoản {site} — xác nhận để tạo mới."),
            heading: format!("Tạo tài khoản {site}"),
            body: format!(
                "Địa chỉ này chưa có tài khoản {site}. Nhấn vào nút bên dưới để xác nhận và hoàn tất việc tạo tài khoản."
            ),
            cta: "Tạo tài khoản",
            ignore: IGNORE_SIGN_UP_VI,
        },
    }
}

pub(crate) const IGNORE_SIGN_UP_EN: &str = "If you didn’t request this, ignore this email — the account stays unconfirmed and cannot be used by anyone.";
pub(crate) const IGNORE_SIGN_UP_VI: &str = "Nếu bạn không yêu cầu, hãy bỏ qua email này — tài khoản sẽ không được xác nhận và không ai dùng được.";

/// Before the address the mail went to, so that a mistyped one is seen.
pub(crate) fn sent_to(lang: MailLang) -> &'static str {
    match lang {
        MailLang::En => "This was sent to",
        MailLang::Vi => "Email này được gửi tới",
    }
}

/// The first row of the card: heading, text, and the address.
pub(crate) fn opening(heading: &str, body: &str, lang: MailLang, email: &str) -> String {
    let (heading, body, sent_to, email) = (esc(heading), esc(body), sent_to(lang), esc(email));
    format!(
        r#"
      <tr><td style="padding:8px 24px 0;">
        <h1 style="margin:0 0 10px;font-size:22px;font-weight:800;color:{INK};letter-spacing:-0.01em;">{heading}</h1>
        <p style="margin:0;font-size:15px;color:{INK};line-height:1.6;">{body}</p>
        <p style="margin:10px 0 0;font-size:13px;color:{MUTED};line-height:1.6;">{sent_to} <strong style="color:{INK};">{email}</strong></p>
      </td></tr>"#
    )
}

/// `email`: who gets it. `site`: the name of the site.
#[must_use]
pub fn sign_in_link_mail(
    url: &str,
    origin: &str,
    email: &str,
    lang: MailLang,
    mode: SignInMode,
    site: &str,
) -> Mail {
    let c = copy(lang, mode, site);
    let (fallback, expiry) = match lang {
        MailLang::En => (
            "If the button doesn’t work, copy this link into your browser:",
            "This link works once and expires in one hour.",
        ),
        MailLang::Vi => (
            "Nếu nút không hoạt động, hãy sao chép liên kết này vào trình duyệt:",
            "Liên kết chỉ dùng được một lần và hết hạn sau một giờ.",
        ),
    };
    let opening = opening(&c.heading, &c.body, lang, email);
    // Not the button of the frame, which stands last: the address as text comes after it, for a reader that shows no button.
    let button = email_cta(c.cta, url);
    let (link, ignore) = (esc(url), c.ignore);
    let body_html = format!(
        r#"{opening}
      <tr><td align="center" style="padding:24px 24px 8px;">{button}</td></tr>
      <tr><td style="padding:6px 24px 4px;">
        <p style="margin:0 0 6px;font-size:12px;color:{MUTED};line-height:1.6;">{fallback}</p>
        <p style="margin:0;font-size:12px;line-height:1.5;word-break:break-all;">
          <a href="{link}" style="color:{BLUE};text-decoration:underline;">{link}</a>
        </p>
        <p style="margin:14px 0 0;font-size:12px;color:{MUTED};line-height:1.6;">{expiry} {ignore}</p>
      </td></tr>"#
    );
    let html = render_brand_email(&BrandEmail {
        preheader: &c.preheader,
        body_html: &body_html,
        origin,
        lang: Some(lang),
        ..BrandEmail::default()
    });
    let (heading, body, sent_to) = (c.heading, c.body, sent_to(lang));
    Mail {
        subject: c.subject,
        html,
        text: format!("{heading}\n\n{body}\n\n{sent_to} {email}\n\n{url}\n\n{expiry}\n{ignore}"),
    }
}

#[cfg(test)]
#[path = "emails_sign_in_tests.rs"]
pub(crate) mod tests;
