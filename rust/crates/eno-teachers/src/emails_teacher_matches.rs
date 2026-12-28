//! `src/lib/emails/teacher-matches.ts`; unit `area:cron-teacher-match-emails#1`, note `area-cron-teacher-match-emails-1.md`.

use eno_base::edition::Edition;
use eno_trust::emails_business_verification::RenderedEmail;

#[derive(Clone, Debug)]
pub struct TeacherMatchJob {
    pub title: String,
    pub city: Option<String>,
    pub pay: Option<String>,
    pub url: String,
    pub reasons: Vec<String>,
    pub apply_at_source: bool,
}

#[derive(Clone, Debug)]
pub struct TeacherMatchesInput<'a> {
    pub jobs: &'a [TeacherMatchJob],
    pub origin: &'a str,
    pub unsubscribe_url: &'a str,
    pub recipient_name: Option<&'a str>,
    pub site_name: &'a str,
}

pub fn render_teacher_matches(ed: Edition, i: &TeacherMatchesInput<'_>) -> RenderedEmail {
    todo!()
}
