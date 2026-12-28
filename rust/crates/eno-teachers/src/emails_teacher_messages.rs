//! `src/lib/emails/teacher-messages.ts`; unit `area:cron-teacher-message-emails#1`, note `area-cron-teacher-message-emails-1.md`.
//!
//! "You have a new message about your teacher profile": one email about every thread that is due, at three stages. An hour after the
//! message, a day after it, and three days after it, the last one. The subject is the lowest stage's; each stage has a line of its own.
//!
//! ⛔ Never the name of a sender and never the text of a message: names are self-declared, and quoted here they would be phishing in
//! eno.vn's name. ⛔ A service notice, no advertising; both parts name the sender in full and carry the link that stops these emails.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use eno_send::emails_layout::email::{INK, MUTED};
use eno_send::emails_layout::{BrandEmail, esc, render_brand_email, sender_identity_text};
use eno_trust::emails_business_verification::RenderedEmail;
use js_compat::text::{is_space, trim};

#[derive(Clone, Copy, Debug)]
pub struct TeacherMessagesInput<'a> {
    /// Threads at the first, second and third stage, at least one in all. A thread is one person who wrote, however many messages.
    pub counts: [u32; 3],
    /// Every thread with an unread message, also those this email is not about.
    pub unread_threads: usize,
    pub origin: &'a str,
    pub unsubscribe_url: &'a str,
    pub recipient_name: Option<&'a str>,
    pub site_name: &'a str,
}

fn subject([n1, n2, n3]: [u32; 3], site: &str) -> String {
    match (n1, n2, n3) {
        (1, ..) => format!("You have a new message about your teacher profile on {site}"),
        (0, 1, _) => format!("Remember to check your new message on {site}"),
        (0, 0, 1) => {
            format!("You haven’t replied to a message about your teacher profile on {site} yet")
        }
        (0, 0, _) => {
            format!("You haven’t replied to {n3} people about your teacher profile on {site} yet")
        }
        (0, ..) => format!("Remember to check your messages from {n2} people on {site}"),
        _ => format!("{n1} people messaged you about your teacher profile on {site}"),
    }
}

/// One line for each stage. None names an age: a thread seen late starts at the stage that is due then.
fn lines([n1, n2, n3]: [u32; 3], unread_threads: usize) -> Vec<String> {
    let mut lines = Vec::new();
    match n1 {
        0 => {}
        1 => lines.push("Someone has messaged you about your teacher profile.".to_owned()),
        _ => lines.push(format!(
            "{n1} people have messaged you about your teacher profile."
        )),
    }
    match (n2, n1) {
        (0, _) => {}
        (1, 0) => lines.push(
            "Someone messaged you about your teacher profile, and the message is still unread."
                .to_owned(),
        ),
        (_, 0) => lines.push(format!(
            "{n2} people messaged you about your teacher profile, and their messages are still unread."
        )),
        (1, _) => lines.push("A message from someone else is still unread.".to_owned()),
        _ => lines.push(format!(
            "Messages from {n2} other people are still unread."
        )),
    }
    if n3 > 0 {
        let others = n1 > 0 || n2 > 0;
        let (who, which) = match (n3, others) {
            (1, true) => ("someone else".to_owned(), "that message"),
            (1, false) => ("someone".to_owned(), "that message"),
            (_, true) => (format!("{n3} other people"), "those messages"),
            (_, false) => (format!("{n3} people"), "those messages"),
        };
        lines.push(format!("It’s been a few days since {who} messaged you about your teacher profile, and they haven’t heard back yet. This is the last email we will send about {which}."));
    }
    let total: u64 = [n1, n2, n3].into_iter().map(u64::from).sum();
    if unread_threads as u64 > total {
        lines.push(format!(
            "You have unread messages from {unread_threads} people in all."
        ));
    }
    lines
}

fn paragraphs(lines: &[String], colour: &str) -> String {
    let lines = lines.iter().map(|line| {
        let line = esc(line);
        format!(
            r#"<p style="margin:6px 0 0;font-size:14px;color:{colour};line-height:1.5;">{line}</p>"#
        )
    });
    lines.collect::<Vec<_>>().join("\n        ")
}

/// English only: the accounts of teachers are those of foreign teachers.
#[must_use]
pub fn render_teacher_messages(i: &TeacherMessagesInput<'_>) -> RenderedEmail {
    let (origin, site_name) = (i.origin, i.site_name);
    let news = lines(i.counts, i.unread_threads);
    let mut nudges = Vec::new();
    if i.counts[2] > 0 {
        nudges.push("A quick reply keeps the conversation going — even if it is just to say you are not available.".to_owned());
    }
    nudges.push("Reply on the site — your phone number and email stay private until you choose to share them.".to_owned());

    let first_name = i
        .recipient_name
        .and_then(|name| trim(name).split(is_space).next())
        .filter(|name| !name.is_empty());
    let hi = first_name.map_or_else(|| "Hi,".to_owned(), |name| format!("Hi {name},"));
    let inbox = format!("{origin}/messages");
    let body_html = format!(
        r#"
      <tr><td style="padding:4px 24px 8px;">
        <p style="margin:12px 0 0;font-size:15px;color:{INK};">{}</p>
        {}
        {}
      </td></tr>"#,
        esc(&hi),
        paragraphs(&news, INK),
        paragraphs(&nudges, MUTED),
    );
    let why = format!(
        "You’re receiving this because people can message you through your teacher profile on {site_name}."
    );
    let button = match i.counts {
        [1, 0, 0] | [0, 1, 0] | [0, 0, 1] => "Read your message",
        _ => "Read your messages",
    };
    let html = render_brand_email(&BrandEmail {
        preheader: news.first().map_or("", String::as_str),
        body_html: &body_html,
        origin,
        cta: Some((button, &inbox)),
        audience_note: Some(&why),
        unsubscribe_url: Some(i.unsubscribe_url),
        sender_full: true,
        ..BrandEmail::default()
    });

    // The name as it is written: this part is no HTML.
    let mut text = vec![hi, String::new()];
    text.extend(news);
    text.extend(nudges);
    text.extend([
        String::new(),
        format!("Read your messages: {inbox}"),
        format!("Stop these emails: {}", i.unsubscribe_url),
        String::new(),
        why,
        format!("Sent by {}", sender_identity_text()),
    ]);
    RenderedEmail {
        subject: subject(i.counts, site_name),
        html,
        text: text.join("\n"),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::Value;
    use sha2::{Digest, Sha256};

    use super::*;

    /// `oracle/render.ts` ran the TypeScript renderer; `MESSAGE_EMAILS_FULL=<file>` takes its full recording. `html` is the whole part in
    /// the first cases and its SHA-256 in the others.
    #[test]
    fn every_byte_as_typescript() {
        let recorded = std::env::var("MESSAGE_EMAILS_FULL").map_or_else(
            |_| {
                include_str!("../tests/fixtures/area-cron-teacher-message-emails-1-render.jsonl")
                    .to_owned()
            },
            |file| std::fs::read_to_string(file).unwrap(),
        );
        let mut cases = 0;
        for line in recorded.lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let word = |name: &str| case[name].as_str();
            let got = render_teacher_messages(&TeacherMessagesInput {
                counts: serde_json::from_value(case["counts"].clone()).unwrap(),
                unread_threads: serde_json::from_value(case["unreadThreads"].clone()).unwrap(),
                origin: word("origin").unwrap(),
                unsubscribe_url: word("unsubscribeUrl").unwrap(),
                recipient_name: word("recipientName"),
                site_name: word("siteName").unwrap(),
            });
            assert_eq!(got.subject, word("subject").unwrap(), "{line}");
            assert_eq!(got.text, word("text").unwrap(), "{line}");
            if let Some(html) = word("html") {
                assert_eq!(got.html, html, "{line}");
            }
            let hash: String = Sha256::digest(&got.html)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            assert_eq!(hash, word("sha").unwrap(), "{line}");
            cases += 1;
        }
        assert!(cases >= 40, "{cases}");
    }
}
