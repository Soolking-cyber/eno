//! `src/lib/emails/reply-reminder.ts`; unit `area:cron-reply-reminders#1`, note `area-cron-reply-reminders-1.md`.

use eno_send::emails_layout::EmailLang;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct Rendered {}

pub fn render_seller_messages(
    first: u32,
    second: u32,
    lang: EmailLang,
    origin: &str,
    unsubscribe_url: &str,
    site: &str,
) -> Rendered {
    todo!()
}

pub fn render_read_unanswered(
    people: usize,
    origin: &str,
    unsubscribe_url: &str,
    site: &str,
) -> Rendered {
    todo!()
}
