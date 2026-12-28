//! `src/lib/emails/reply-reminder.ts`; unit `area:cron-reply-reminders#1`, note `area-cron-reply-reminders-1.md`.
//!
//! The two reply reminders. Both are service notices about the reader's own chats: ⛔ no name of a sender, no text of a message, nothing
//! that advertises, the sender in full and a link that ends these emails.

#![warn(unused, clippy::all, clippy::todo)]

use eno_send::emails_layout::email::{INK, MUTED};
use eno_send::emails_layout::{
    BrandEmail, EmailLang, esc, render_brand_email, sender_identity_text,
};

pub use crate::message_email_run::Rendered;

struct Words<'a> {
    lang: EmailLang,
    subject: String,
    lines: Vec<String>,
    muted: Vec<String>,
    cta: &'a str,
    audience: String,
}

fn render(copy: Words<'_>, origin: &str, unsubscribe_url: &str) -> Rendered {
    let (hi, stop, by) = match copy.lang {
        EmailLang::Vi => ("Xin chào,", "Ngừng nhận các email này", "Gửi bởi"),
        EmailLang::En => ("Hi,", "Stop these emails", "Sent by"),
    };
    let url = format!("{origin}/messages");
    let paragraph = |line: &String, color: &str| {
        format!(
            r#"<p style="margin:6px 0 0;font-size:14px;color:{color};line-height:1.5;">{}</p>"#,
            esc(line)
        )
    };
    let lines = copy.lines.iter().map(|line| paragraph(line, INK));
    let muted = copy.muted.iter().map(|line| paragraph(line, MUTED));
    let paragraphs = lines.chain(muted).collect::<Vec<_>>().join("\n        ");
    let body_html = format!(
        r#"
      <tr><td style="padding:4px 24px 8px;">
        <p style="margin:12px 0 0;font-size:15px;color:{INK};">{hi}</p>
        {paragraphs}
      </td></tr>"#
    );
    let html = render_brand_email(&BrandEmail {
        preheader: copy.lines.first().map_or("", String::as_str),
        body_html: &body_html,
        origin,
        cta: Some((copy.cta, &url)),
        audience_note: Some(&copy.audience),
        unsubscribe_url: Some(unsubscribe_url),
        provider: None,
        sender_full: true,
        lang: Some(copy.lang),
    });
    let text = format!(
        "{hi}\n\n{}\n{}\n\n{}: {url}\n{stop}: {unsubscribe_url}\n\n{}\n{by} {}",
        copy.lines.join("\n"),
        copy.muted.join("\n"),
        copy.cta,
        copy.audience,
        sender_identity_text()
    );
    Rendered {
        subject: copy.subject,
        html,
        text,
    }
}

/// An unread message about a listing, an hour and a day after it, in the language of the account. `first` and `second` are chats at that
/// stage, never people: somebody who asks about two listings is in two chats. The subject is the newest news.
#[must_use]
pub fn render_seller_messages(
    first: u32,
    second: u32,
    lang: EmailLang,
    origin: &str,
    unsubscribe_url: &str,
    site: &str,
) -> Rendered {
    let copy = match lang {
        EmailLang::Vi => seller_vi(first, second, site),
        EmailLang::En => seller_en(first, second, site),
    };
    render(copy, origin, unsubscribe_url)
}

fn seller_vi(first: u32, second: u32, site: &str) -> Words<'static> {
    let new = match first {
        0 => None,
        1 => Some("Có người nhắn cho bạn về tin đăng và đang chờ trả lời.".to_owned()),
        n => Some(format!(
            "Có tin nhắn mới trong {n} cuộc trò chuyện về tin đăng của bạn, đang chờ trả lời."
        )),
    };
    let who = match (second, first) {
        (0, _) => None,
        (1, 0) => Some("Một người".to_owned()),
        (1, _) => Some("Một cuộc trò chuyện khác".to_owned()),
        (n, 0) => Some(format!("{n} cuộc trò chuyện")),
        (n, _) => Some(format!("{n} cuộc trò chuyện khác")),
    };
    let still = who.map(|who| {
        format!(
            "{who} vẫn đang chờ bạn trả lời về tin đăng. Đây là email cuối cùng chúng tôi gửi về tin nhắn này."
        )
    });
    Words {
        lang: EmailLang::Vi,
        subject: match (first, second) {
            (1, _) => format!("Bạn có tin nhắn mới về tin đăng trên {site}"),
            (0, 1) => format!("Vẫn có người đang chờ bạn trả lời trên {site}"),
            (0, n) => format!("{n} cuộc trò chuyện vẫn đang chờ bạn trả lời trên {site}"),
            (n, _) => format!("Bạn có tin nhắn mới trong {n} cuộc trò chuyện trên {site}"),
        },
        lines: new.into_iter().chain(still).collect(),
        muted: vec!["Chỉ cần trả lời ngắn gọn, kể cả khi tin không còn hiệu lực.".to_owned()],
        cta: "Đọc tin nhắn",
        audience: format!(
            "Bạn nhận được email này vì mọi người có thể nhắn tin cho bạn qua tin đăng trên {site}."
        ),
    }
}

fn seller_en(first: u32, second: u32, site: &str) -> Words<'static> {
    let new = match first {
        0 => None,
        1 => {
            Some("Someone wrote to you about your listing and is waiting for an answer.".to_owned())
        }
        n => Some(format!(
            "You have new messages in {n} chats about your listings, waiting for an answer."
        )),
    };
    let still = match second {
        0 => None,
        1 => {
            let who = if first > 0 { "Another chat" } else { "Someone" };
            Some(format!(
                "{who} is still waiting for your reply about your listing. This is the last email we will send about that message."
            ))
        }
        n => {
            let other = if first > 0 { "other " } else { "" };
            Some(format!(
                "{n} {other}chats are still waiting for your reply about your listings. This is the last email we will send about those messages."
            ))
        }
    };
    Words {
        lang: EmailLang::En,
        subject: match (first, second) {
            (1, _) => format!("You have a new message about your listing on {site}"),
            (0, 1) => format!("Someone is still waiting for your reply on {site}"),
            (0, n) => format!("{n} chats are still waiting for your reply on {site}"),
            (n, _) => format!("You have new messages in {n} chats on {site}"),
        },
        lines: new.into_iter().chain(still).collect(),
        muted: vec!["A short reply is enough, even if it’s no longer available.".to_owned()],
        cta: if matches!((first, second), (1, 0) | (0, 1)) {
            "Read your message"
        } else {
            "Read your messages"
        },
        audience: format!(
            "You’re receiving this because people can message you through your listings on {site}."
        ),
    }
}

/// A teacher opened a message and wrote nothing back. English only, like every email to teachers. `people`: the chats, one for each
/// person, because a teacher has one listing.
#[must_use]
pub fn render_read_unanswered(
    people: usize,
    origin: &str,
    unsubscribe_url: &str,
    site: &str,
) -> Rendered {
    let (line, them, it) = if people == 1 {
        let line = "You read a message about your teacher profile but haven’t answered yet.";
        (line.to_owned(), "them", "it")
    } else {
        let line = format!(
            "You read messages from {people} people about your teacher profile but haven’t answered yet."
        );
        (line, "everyone", "them")
    };
    let copy = Words {
        lang: EmailLang::En,
        subject: "Did you mean to reply?".to_owned(),
        lines: vec![line],
        muted: vec![
            format!("If you’re not available, a quick “no, thank you” helps {them} move on."),
            format!("This is the last email we will send about {it}."),
        ],
        cta: "Reply",
        audience: format!(
            "You’re receiving this because people can message you through your teacher profile on {site}."
        ),
    };
    render(copy, origin, unsubscribe_url)
}

#[cfg(test)]
#[path = "emails_reply_reminder_tests.rs"]
mod tests;
