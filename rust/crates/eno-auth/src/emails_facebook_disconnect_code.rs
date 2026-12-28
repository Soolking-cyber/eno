//! `src/lib/emails/facebook-disconnect-code.ts`; unit `area:auth#2`, note `area-auth-2.md`.
//!
//! The code that disconnects Facebook. It says what the code does, unlike a sign-in code: somebody might be talked into passing it on.

#![warn(unused, clippy::all, clippy::todo)]

use eno_send::emails_layout::{
    BrandEmail,
    email::{BORDER, INK, MUTED},
    esc, render_brand_email,
};

use crate::emails_sign_in_link::{Mail, MailLang};

struct Copy {
    /// The heading too.
    subject: &'static str,
    preheader: &'static str,
    body: &'static str,
    warn: &'static str,
}

const EN: Copy = Copy {
    subject: "Your code to disconnect Facebook",
    preheader: "Enter this code only if you asked for it. It expires in 10 minutes.",
    body: "Enter this code in Settings › Privacy to disconnect Facebook from your account. Your other signed-in devices will be signed out. It expires in 10 minutes.",
    warn: "If you didn’t ask for this, ignore this email and don’t share the code.",
};
const VI: Copy = Copy {
    subject: "Mã ngắt kết nối Facebook của bạn",
    preheader: "Chỉ nhập mã này nếu bạn đã yêu cầu. Mã hết hạn sau 10 phút.",
    body: "Nhập mã này trong Cài đặt › Quyền riêng tư để ngắt kết nối Facebook khỏi tài khoản của bạn. Các thiết bị khác đang đăng nhập sẽ bị đăng xuất. Mã hết hạn sau 10 phút.",
    warn: "Nếu bạn không yêu cầu, hãy bỏ qua email này và đừng chia sẻ mã.",
};

#[must_use]
pub fn facebook_disconnect_code_mail(code: &str, origin: &str, lang: MailLang) -> Mail {
    // None of these words needs escaping.
    let Copy {
        subject,
        preheader,
        body,
        warn,
    } = match lang {
        MailLang::En => EN,
        MailLang::Vi => VI,
    };
    let shown = esc(code);
    let body_html = format!(
        r#"
      <tr><td style="padding:8px 24px 0;">
        <h1 style="margin:0 0 10px;font-size:22px;font-weight:800;color:{INK};letter-spacing:-0.01em;">{subject}</h1>
        <p style="margin:0;font-size:15px;color:{INK};line-height:1.6;">{body}</p>
      </td></tr>
      <tr><td align="center" style="padding:22px 24px 8px;">
        <div style="display:inline-block;background:#f5f6f8;border:1px solid {BORDER};border-radius:14px;padding:16px 26px;font-family:ui-monospace,SFMono-Regular,Menlo,Consolas,monospace;font-size:32px;font-weight:800;letter-spacing:6px;color:{INK};-webkit-user-select:all;user-select:all;">{shown}</div>
      </td></tr>
      <tr><td style="padding:14px 24px 20px;">
        <p style="margin:0;font-size:12px;color:{MUTED};line-height:1.6;">{warn}</p>
      </td></tr>"#
    );
    let html = render_brand_email(&BrandEmail {
        preheader,
        body_html: &body_html,
        origin,
        lang: Some(lang),
        ..BrandEmail::default()
    });
    Mail {
        subject: subject.to_owned(),
        html,
        text: format!("{subject}\n\n{body}\n\n{code}\n\n{warn}"),
    }
}
