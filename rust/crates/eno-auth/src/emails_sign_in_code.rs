//! `src/lib/emails/sign-in-code.ts`; unit `area:auth#2`, note `area-auth-2.md`.
//!
//! The mail with a sign-in code, for the apps and for the browsers inside other apps: a link would open in another browser and sign in
//! there.
//!
//! ⛔ No link to the token in it (see [`crate::emails_sign_in_link`]). ⛔ The code never stands in the subject or the preheader: a notice on
//! a locked phone would show it, and it is all a sign-in needs.

#![warn(unused, clippy::all, clippy::todo)]

use eno_send::emails_layout::{
    BrandEmail,
    email::{BORDER, INK, MUTED},
    esc, render_brand_email,
};

use crate::emails_sign_in_link::{
    IGNORE_SIGN_UP_EN, IGNORE_SIGN_UP_VI, Mail, MailLang, SignInMode, opening, sent_to,
};

struct Copy {
    subject: String,
    preheader: String,
    heading: String,
    body: String,
    ignore: &'static str,
}

fn copy(lang: MailLang, mode: SignInMode, site: &str) -> Copy {
    match (mode, lang) {
        (SignInMode::SignIn, MailLang::En) => Copy {
            subject: format!("Your {site} sign-in code"),
            preheader: "Enter this code where you are signing in. It expires in one hour."
                .to_owned(),
            heading: "Your sign-in code".to_owned(),
            body: format!("Enter this code where you are signing in to {site}."),
            ignore: "If you didn’t request it, you can safely ignore this email — nobody can sign in without the code.",
        },
        (SignInMode::SignIn, MailLang::Vi) => Copy {
            subject: format!("Mã đăng nhập {site} của bạn"),
            preheader: "Nhập mã này ở nơi bạn đang đăng nhập. Mã hết hạn sau một giờ.".to_owned(),
            heading: "Mã đăng nhập của bạn".to_owned(),
            body: format!("Nhập mã này ở nơi bạn đang đăng nhập {site}."),
            ignore: "Nếu bạn không yêu cầu, hãy bỏ qua email này — không ai đăng nhập được nếu không có mã.",
        },
        (SignInMode::SignUp, MailLang::En) => Copy {
            subject: format!("Confirm your email to create your {site} account"),
            preheader: format!(
                "This address has no {site} account yet — enter the code to create one."
            ),
            heading: format!("Create your {site} account"),
            body: format!(
                "This address doesn’t have an {site} account yet. Enter this code where you are signing in to confirm it and finish creating one."
            ),
            ignore: IGNORE_SIGN_UP_EN,
        },
        (SignInMode::SignUp, MailLang::Vi) => Copy {
            subject: format!("Xác nhận email để tạo tài khoản {site}"),
            preheader: format!("Địa chỉ này chưa có tài khoản {site} — nhập mã để tạo mới."),
            heading: format!("Tạo tài khoản {site}"),
            body: format!(
                "Địa chỉ này chưa có tài khoản {site}. Nhập mã này ở nơi bạn đang đăng nhập để xác nhận và hoàn tất việc tạo tài khoản."
            ),
            ignore: IGNORE_SIGN_UP_VI,
        },
    }
}

/// `code` goes in as it is: a leading zero counts, and its length is a setting of the auth server.
#[must_use]
pub fn sign_in_code_mail(
    code: &str,
    origin: &str,
    email: &str,
    lang: MailLang,
    mode: SignInMode,
    site: &str,
) -> Mail {
    let c = copy(lang, mode, site);
    let (expiry, phishing) = match lang {
        MailLang::En => (
            "This code works once and expires in one hour.",
            format!("{site} will never ask you for this code. Never share it with anyone."),
        ),
        MailLang::Vi => (
            "Mã chỉ dùng được một lần và hết hạn sau một giờ.",
            format!("{site} sẽ không bao giờ hỏi bạn mã này. Đừng chia sẻ mã với bất kỳ ai."),
        ),
    };
    let opening = opening(&c.heading, &c.body, lang, email);
    let (shown, ignore, warning) = (esc(code), c.ignore, esc(&phishing));
    let body_html = format!(
        r#"{opening}
      <tr><td align="center" style="padding:22px 24px 8px;">
        <div style="display:inline-block;background:#f5f6f8;border:1px solid {BORDER};border-radius:14px;padding:16px 26px;font-family:ui-monospace,SFMono-Regular,Menlo,Consolas,monospace;font-size:30px;font-weight:700;line-height:1.2;letter-spacing:0.22em;color:{INK};-webkit-user-select:all;user-select:all;">{shown}</div>
      </td></tr>
      <tr><td style="padding:6px 24px 20px;">
        <p style="margin:0;font-size:12px;color:{MUTED};line-height:1.6;">{expiry} {ignore}</p>
        <p style="margin:12px 0 0;font-size:12px;font-weight:600;color:{INK};line-height:1.6;">{warning}</p>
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
        text: format!(
            "{heading}\n\n{body}\n\n{code}\n\n{sent_to} {email}\n\n{expiry}\n{ignore}\n{phishing}"
        ),
    }
}
