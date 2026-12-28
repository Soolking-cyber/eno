//! `src/lib/emails/facebook-connected.ts`; unit `area:page-_lang_#1`, note `area-page-_lang_-1.md`.
//!
//! Told once to the account's own address when Connect adds a way in: somebody who got in with a stolen code would otherwise keep one after
//! the owner has the account back.
#![warn(unused, clippy::all, clippy::todo)]

use eno_send::emails_layout::{
    BrandEmail, EmailLang,
    email::{INK, MUTED},
    esc, render_brand_email,
};

use crate::emails_sign_in_link::{Mail, MailLang};

/// Subject and heading, body, and what to do if it was somebody else.
const EN: [&str; 3] = [
    "Facebook was connected to your account",
    "You can now sign in with that Facebook account as well as the way you do now.",
    "If this wasn’t you, go to Settings › Privacy and disconnect Facebook.",
];
const VI: [&str; 3] = [
    "Facebook đã được kết nối với tài khoản của bạn",
    "Giờ bạn có thể đăng nhập bằng tài khoản Facebook đó, ngoài cách đăng nhập hiện tại.",
    "Nếu không phải bạn, hãy vào Cài đặt › Quyền riêng tư và ngắt kết nối Facebook.",
];

#[must_use]
pub fn render_facebook_connected(origin: &str, lang: MailLang) -> Mail {
    let ([heading, body, not_you], lang) = match lang {
        MailLang::En => (EN, EmailLang::En),
        MailLang::Vi => (VI, EmailLang::Vi),
    };
    let rows = format!(
        r#"
      <tr><td style="padding:8px 24px 20px;">
        <h1 style="margin:0 0 10px;font-size:22px;font-weight:800;color:{INK};letter-spacing:-0.01em;">{}</h1>
        <p style="margin:0;font-size:15px;color:{INK};line-height:1.6;">{}</p>
        <p style="margin:14px 0 0;font-size:13px;color:{MUTED};line-height:1.6;">{}</p>
      </td></tr>"#,
        esc(heading),
        esc(body),
        esc(not_you)
    );
    Mail {
        subject: heading.to_owned(),
        html: render_brand_email(&BrandEmail {
            preheader: body,
            body_html: &rows,
            origin,
            lang: Some(lang),
            ..BrandEmail::default()
        }),
        text: format!("{heading}\n\n{body}\n\n{not_you}"),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn every_byte_is_typescripts() {
        let recorded = include_str!("../tests/fixtures/area-page-lang-1-mail.jsonl");
        assert_eq!(recorded.lines().count(), 6);
        for line in recorded.lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let lang = if case["lang"] == "vi" {
                MailLang::Vi
            } else {
                MailLang::En
            };
            let mail = render_facebook_connected(case["origin"].as_str().unwrap(), lang);
            let ours = json!({ "subject": mail.subject, "html": mail.html, "text": mail.text });
            assert_eq!(ours, case["mail"], "{line}");
        }
    }
}
