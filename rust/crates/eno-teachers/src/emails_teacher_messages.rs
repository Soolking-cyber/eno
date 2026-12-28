//! `src/lib/emails/teacher-messages.ts`; unit `area:cron-teacher-message-emails#1`, note `area-cron-teacher-message-emails-1.md`.

use eno_base::edition::Edition;
use eno_db::Db;
use eno_trust::emails_business_verification::RenderedEmail;
use serde::Serialize;
use std::collections::HashMap;
use uuid::Uuid;

#[derive(Clone, Debug)]
pub struct TeacherMessagesInput<'a> {
    pub counts: [u32; 3],
    pub unread_threads: usize,
    pub origin: &'a str,
    pub unsubscribe_url: &'a str,
    pub recipient_name: Option<&'a str>,
    pub site_name: &'a str,
}

pub fn render_teacher_messages(ed: Edition, i: &TeacherMessagesInput<'_>) -> RenderedEmail {
    todo!()
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DryRun {
    pub ok: bool,
    pub dry_run: bool,
    pub unread_threads: usize,
    pub teachers: usize,
    pub first: usize,
    pub second: usize,
    pub third: usize,
    pub quiet: bool,
    pub tokens: bool,
}

#[derive(Clone, Debug)]
pub struct Recipient {
    pub full_name: String,
    pub private_email: Option<String>,
    pub profile_email: Option<String>,
}

#[derive(Clone, Debug)]
pub struct TeacherMessageJob<'a> {
    pub db: &'a Db,
    pub people: HashMap<Uuid, Recipient>,
    pub origin: &'a str,
    pub ed: Edition,
}
