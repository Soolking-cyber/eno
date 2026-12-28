//! `src/lib/emails/schools-ask.ts`; unit `shared:lib/emails#1`, note `shared-lib_emails-1.md`.
//!
//! "Which schools have you taught at?": one chat message and one mail per teacher, ever, in the owner's wording. The mail names
//! its sender and can be stopped (Decree 91/2020).

#![warn(unused, clippy::all, clippy::todo)]

use eno_send::emails_layout::email::{BLUE, INK, MUTED};
use eno_send::emails_layout::{
    BrandEmail, EmailLang, esc, render_brand_email, sender_identity_text,
};
use eno_trust::emails_business_verification::RenderedEmail;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SchoolsAskCopy {
    pub lang: EmailLang,
    pub subject: &'static str,
    pub hi: String,
    pub lead: String,
    /// "No review yet": `None` as soon as that is no longer true.
    pub first: Option<&'static str>,
    pub rate_label: &'static str,
    pub hiring_line: &'static str,
    pub hiring_label: &'static str,
    pub chat_hiring: &'static str,
    /// The address where a school is rated.
    pub rate: String,
    /// The address of the schools that are hiring.
    pub hiring: String,
    pub unsubscribe: &'static str,
    pub because: &'static str,
}

/// `schools` is the live count of the directory. An empty first name counts as none.
pub fn schools_ask_copy(
    lang: EmailLang,
    first_name: Option<&str>,
    schools: i64,
    reviewed: bool,
    origin: &str,
) -> SchoolsAskCopy {
    let name = first_name.filter(|n| !n.is_empty());
    let rate = format!("{origin}/schools");
    let hiring = format!("{origin}/schools#schools-hiring-h");
    match lang {
        EmailLang::Vi => SchoolsAskCopy {
            lang,
            subject: "Bạn từng dạy ở trường nào?",
            hi: format!("Chào {}", name.unwrap_or("bạn")),
            lead: format!(
                "eno.vn xếp hạng {schools} trường và trung tâm ngoại ngữ ở TP.HCM theo những gì giáo viên nói."
            ),
            first: (!reviewed).then_some(
                "Chưa trường nào có đánh giá, nên đánh giá của bạn sẽ nằm trong những đánh giá đầu tiên.",
            ),
            rate_label: "Chấm điểm trường bạn từng dạy",
            hiring_line: "Bạn cũng có thể xem trường nào đang tuyển và ứng tuyển trên eno.",
            hiring_label: "Xem trường đang tuyển",
            chat_hiring: "Xem trường nào đang tuyển",
            rate,
            hiring,
            unsubscribe: "Ngừng nhận email này",
            because: "Bạn nhận email này vì bạn có hồ sơ giáo viên trên eno.vn và đang nhận email từ eno.",
        },
        EmailLang::En => SchoolsAskCopy {
            lang,
            subject: "Which schools have you taught at?",
            hi: name.map_or_else(|| "Hi".to_owned(), |n| format!("Hi {n}")),
            lead: format!(
                "eno.vn ranks {schools} schools and language centres in Ho Chi Minh City by what teachers say."
            ),
            first: (!reviewed)
                .then_some("None has a review yet, so yours would be among the first."),
            rate_label: "Rate a school you've worked at",
            hiring_line: "You can also see which schools are hiring now, and apply on eno.",
            hiring_label: "See who's hiring",
            chat_hiring: "See who's hiring now",
            rate,
            hiring,
            unsubscribe: "Stop these emails",
            because: "You're receiving this because you have a teacher profile on eno.vn and get emails from eno.",
        },
    }
}

/// The greeting and the first sentences, as plain text.
fn opening(c: &SchoolsAskCopy) -> String {
    let first = c.first.map(|f| format!(" {f}")).unwrap_or_default();
    format!("{} — {}{first}", c.hi, c.lead)
}

/// The chat message: the same two links, shorter.
pub fn schools_ask_chat_text(c: &SchoolsAskCopy) -> String {
    format!(
        "{}\n{}: {}\n{}: {}",
        opening(c),
        c.rate_label,
        c.rate,
        c.chat_hiring,
        c.hiring
    )
}

fn link(label: &str, url: &str) -> String {
    format!(
        r#"<p style="margin:10px 0 0;font-size:14px;"><a href="{}" style="color:{BLUE};font-weight:600;">{} →</a></p>"#,
        esc(url),
        esc(label)
    )
}

pub fn render_schools_ask(
    c: &SchoolsAskCopy,
    origin: &str,
    unsubscribe_url: &str,
) -> RenderedEmail {
    let opening = opening(c);
    let body_html = format!(
        r#"
      <tr><td style="padding:4px 24px 16px;">
        <p style="margin:12px 0 0;font-size:15px;color:{INK};line-height:1.55;">{}</p>
        {}
        <p style="margin:14px 0 0;font-size:14px;color:{MUTED};line-height:1.55;">{}</p>
        {}
      </td></tr>"#,
        esc(&opening),
        link(c.rate_label, &c.rate),
        esc(c.hiring_line),
        link(c.hiring_label, &c.hiring),
    );
    let html = render_brand_email(&BrandEmail {
        preheader: &c.lead,
        body_html: &body_html,
        origin,
        audience_note: Some(c.because),
        unsubscribe_url: Some(unsubscribe_url),
        sender_full: true,
        lang: Some(c.lang),
        ..BrandEmail::default()
    });
    let sent_by = match c.lang {
        EmailLang::Vi => "Gửi bởi",
        EmailLang::En => "Sent by",
    };
    let text = [
        opening,
        String::new(),
        format!("{}: {}", c.rate_label, c.rate),
        String::new(),
        c.hiring_line.to_owned(),
        format!("{}: {}", c.hiring_label, c.hiring),
        String::new(),
        format!("{}: {unsubscribe_url}", c.unsubscribe),
        String::new(),
        c.because.to_owned(),
        format!("{sent_by} {}", sender_identity_text()),
    ]
    .join("\n");
    RenderedEmail {
        subject: c.subject.to_owned(),
        html,
        text,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    /// Written by the TypeScript (`oracle/x.ts`). `EMAILS_1_SCHOOLS` names the full recording instead.
    #[test]
    fn the_bytes_are_those_of_the_typescript() {
        let text = std::env::var("EMAILS_1_SCHOOLS").map_or_else(
            |_| include_str!("../tests/fixtures/shared-lib_emails-1-schools.jsonl").to_owned(),
            |path| std::fs::read_to_string(path).unwrap(),
        );
        let mut n = 0;
        for line in text.lines() {
            let r: Value = serde_json::from_str(line).unwrap();
            let (i, o) = (&r["i"], &r["o"]);
            let lang = match i["lang"].as_str().unwrap() {
                "en" => EmailLang::En,
                "vi" => EmailLang::Vi,
                other => panic!("{other}"),
            };
            let c = schools_ask_copy(
                lang,
                i["firstName"].as_str(),
                i["schools"].as_i64().unwrap(),
                i["reviewed"].as_bool().unwrap(),
                i["origin"].as_str().unwrap(),
            );
            let copy = json!({
                "lang": i["lang"], "subject": c.subject, "hi": c.hi, "lead": c.lead, "first": c.first, "rateLabel": c.rate_label,
                "hiringLine": c.hiring_line, "hiringLabel": c.hiring_label, "chatHiring": c.chat_hiring, "rate": c.rate,
                "hiring": c.hiring, "unsubscribe": c.unsubscribe, "because": c.because,
            });
            assert_eq!(copy, o["copy"], "{i}");
            assert_eq!(
                schools_ask_chat_text(&c),
                o["chat"].as_str().unwrap(),
                "{i}"
            );
            let mail = render_schools_ask(
                &c,
                i["mailOrigin"].as_str().unwrap(),
                i["unsubscribeUrl"].as_str().unwrap(),
            );
            let mail = json!({ "subject": mail.subject, "html": mail.html, "text": mail.text });
            assert_eq!(mail, o["mail"], "{i}");
            n += 1;
        }
        println!("{n} cases");
        assert!(n >= 12);
    }
}
