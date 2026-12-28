//! `src/lib/emails/business-verification.ts`; unit `shared:lib/emails#1`, note `shared-lib_emails-1.md`.
//!
//! The answer to a seller's business documents. The subject and the preheader name neither the business nor its papers: a lock
//! screen shows them and mail scanners log them.

#![warn(unused, clippy::all, clippy::todo)]

use eno_send::emails_layout::email::{BLUE, BORDER, INK, MUTED};
use eno_send::emails_layout::{BrandEmail, EmailLang, esc, render_brand_email};

/// A finished mail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenderedEmail {
    pub subject: String,
    pub html: String,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VerificationOutcome {
    Approved,
    Rejected,
}

/// The words of one outcome in one language.
struct Copy {
    subject: String,
    preheader: &'static str,
    heading: &'static str,
    body: &'static str,
    /// What to do next; only a rejection asks for something.
    next: Option<&'static str>,
    cta: &'static str,
    signoff: String,
}

fn copy(outcome: VerificationOutcome, lang: EmailLang, site: &str) -> Copy {
    let (cta, signoff) = match lang {
        EmailLang::En => (
            "Open verification settings",
            format!("Thanks for selling on {site}."),
        ),
        EmailLang::Vi => (
            "Mở cài đặt xác minh",
            format!("Cảm ơn bạn đã bán hàng trên {site}."),
        ),
    };
    match (outcome, lang) {
        (VerificationOutcome::Approved, EmailLang::En) => Copy {
            subject: format!("Your business is verified on {site}"),
            preheader: "The verified badge is live on your storefront.",
            heading: "You are verified",
            body: "A specialist reviewed your documents and confirmed them. The verified badge is now showing on your storefront and on every listing you post.",
            next: None,
            cta,
            signoff,
        },
        (VerificationOutcome::Rejected, EmailLang::En) => Copy {
            subject: "Your business verification needs one change".to_owned(),
            preheader: "A specialist reviewed your documents and asked for one change.",
            heading: "One change is needed",
            body: "A specialist reviewed your documents and asked for a change before they can be confirmed:",
            next: Some(
                "Open your settings, make the change and submit again. Your documents are still there — you only need to fix what is listed above.",
            ),
            cta,
            signoff,
        },
        (VerificationOutcome::Approved, EmailLang::Vi) => Copy {
            subject: format!("Doanh nghiệp của bạn đã được xác minh trên {site}"),
            preheader: "Huy hiệu đã xác minh đang hiển thị trên gian hàng của bạn.",
            heading: "Bạn đã được xác minh",
            body: "Chuyên viên đã xem xét và xác nhận giấy tờ của bạn. Huy hiệu đã xác minh hiện hiển thị trên gian hàng và trên mọi tin bạn đăng.",
            next: None,
            cta,
            signoff,
        },
        (VerificationOutcome::Rejected, EmailLang::Vi) => Copy {
            subject: "Xác minh doanh nghiệp cần chỉnh sửa một điểm".to_owned(),
            preheader: "Chuyên viên đã xem xét giấy tờ và yêu cầu chỉnh sửa một điểm.",
            heading: "Cần chỉnh sửa một điểm",
            body: "Chuyên viên đã xem xét giấy tờ và yêu cầu chỉnh sửa trước khi có thể xác nhận:",
            next: Some(
                "Mở phần cài đặt, chỉnh sửa và gửi lại. Giấy tờ của bạn vẫn được lưu — bạn chỉ cần sửa nội dung nêu trên.",
            ),
            cta,
            signoff,
        },
    }
}

/// `note` is what the reviewer typed: shown for a rejection only, escaped here, an empty one counts as none.
pub fn render_verification_outcome_email(
    outcome: VerificationOutcome,
    note: Option<&str>,
    lang: EmailLang,
    origin: &str,
    site_name: &str,
) -> RenderedEmail {
    let c = copy(outcome, lang, site_name);
    let note = note.filter(|n| outcome == VerificationOutcome::Rejected && !n.is_empty());
    let url = format!("{origin}/dashboard/settings");

    let note_html = note
        .map(|n| {
            format!(
                r#"<p style="margin:0 0 16px;padding:12px 14px;border:1px solid {BORDER};border-radius:10px;color:{INK};font-size:15px;line-height:1.55">{}</p>"#,
                esc(n)
            )
        })
        .unwrap_or_default();
    let next_html = c
        .next
        .map(|n| {
            format!(
                r#"<p style="margin:0 0 20px;color:{INK};font-size:15px;line-height:1.6">{}</p>"#,
                esc(n)
            )
        })
        .unwrap_or_default();
    // One row of the card: a bare <h1> or <p> would be moved out of the table by every HTML parser.
    let body_html = format!(
        r#"<tr><td style="padding:4px 24px 8px;">
    <h1 style="margin:0 0 12px;color:{INK};font-size:22px;line-height:1.3">{heading}</h1>
    <p style="margin:0 0 16px;color:{INK};font-size:15px;line-height:1.6">{body}</p>
    {note_html}
    {next_html}
    <p style="margin:0 0 24px"><a href="{href}" style="display:inline-block;background:{BLUE};color:#fff;text-decoration:none;font-weight:700;font-size:15px;padding:11px 18px;border-radius:10px">{cta}</a></p>
    <p style="margin:0;color:{MUTED};font-size:13px;line-height:1.6">{signoff}</p>
  </td></tr>
  "#,
        heading = esc(c.heading),
        body = esc(c.body),
        href = esc(&url),
        cta = esc(c.cta),
        signoff = esc(&c.signoff),
    );

    let mut lines = vec![c.heading, "", c.body];
    for extra in [note, c.next].into_iter().flatten() {
        lines.extend(["", extra]);
    }
    lines.extend(["", url.as_str(), "", c.signoff.as_str()]);
    let text = lines.join("\n");

    RenderedEmail {
        html: render_brand_email(&BrandEmail {
            preheader: c.preheader,
            body_html: &body_html,
            origin,
            lang: Some(lang),
            ..BrandEmail::default()
        }),
        subject: c.subject,
        text,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use serde_json::Value;

    /// Written by the TypeScript (`oracle/x.ts`). `EMAILS_1_VERIFICATION` names the full recording instead.
    #[test]
    fn the_bytes_are_those_of_the_typescript() {
        let text = std::env::var("EMAILS_1_VERIFICATION").map_or_else(
            |_| include_str!("../tests/fixtures/shared-lib_emails-1-verification.jsonl").to_owned(),
            |path| std::fs::read_to_string(path).unwrap(),
        );
        let mut n = 0;
        for line in text.lines() {
            let r: Value = serde_json::from_str(line).unwrap();
            let (i, o) = (&r["i"], &r["o"]);
            let ours = render_verification_outcome_email(
                match i["outcome"].as_str().unwrap() {
                    "approved" => VerificationOutcome::Approved,
                    "rejected" => VerificationOutcome::Rejected,
                    other => panic!("{other}"),
                },
                i["note"].as_str(),
                match i["lang"].as_str().unwrap() {
                    "en" => EmailLang::En,
                    "vi" => EmailLang::Vi,
                    other => panic!("{other}"),
                },
                i["origin"].as_str().unwrap(),
                i["siteName"].as_str().unwrap(),
            );
            assert_eq!(ours.subject, o["subject"].as_str().unwrap(), "{i}");
            assert_eq!(ours.html, o["html"].as_str().unwrap(), "{i}");
            assert_eq!(ours.text, o["text"].as_str().unwrap(), "{i}");
            n += 1;
        }
        println!("{n} cases");
        assert!(n >= 18);
    }
}
