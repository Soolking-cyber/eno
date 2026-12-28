//! `src/lib/digest.ts`; unit `area:cron-digest-daily#1`, note `area-cron-digest-daily-1.md`.

use eno_core::edition_scope::RequestMemo;
use eno_core::edition_scope::ScopeError;
use eno_db::Db;

/// Its fields belong to the unit.
#[derive(Clone, Debug)]
pub struct ScopeSvc {}

#[derive(Clone, Debug)]
pub struct DigestApartment {
    pub id: String,
    pub heading: String,
    pub price: f64,
    pub currency: String,
    pub image: String,
    pub area: Option<String>,
}

#[derive(Clone, Debug)]
pub struct DigestTeacher {
    pub id: String,
    pub name: String,
    pub headline: Option<String>,
    pub image: String,
}

#[derive(Clone, Debug)]
pub struct DigestContent {
    pub apartments: Vec<DigestApartment>,
    pub teachers: Vec<DigestTeacher>,
}

pub async fn get_digest_content(
    db: &Db,
    scope: &ScopeSvc,
    memo: Option<&RequestMemo>,
) -> Result<DigestContent, ScopeError> {
    todo!()
}

pub fn home_heading(title: &str) -> String {
    todo!()
}

pub fn plausible_home(area_m2: Option<f64>, attributes: Option<&str>) -> bool {
    todo!()
}

pub fn track(url: &str, content: &str) -> Result<String, url::ParseError> {
    todo!()
}

pub fn email_thumb(url: &str) -> String {
    todo!()
}

#[derive(Clone, Debug)]
pub struct Rendered {
    pub subject: String,
    pub html: String,
    pub text: String,
}

pub fn render_weekly_digest(
    c: &DigestContent,
    origin: &str,
    unsubscribe_url: &str,
    recipient_name: Option<&str>,
    site_name: &str,
) -> Result<Rendered, url::ParseError> {
    todo!()
}
