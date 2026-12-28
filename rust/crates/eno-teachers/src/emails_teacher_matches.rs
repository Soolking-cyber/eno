//! `src/lib/emails/teacher-matches.ts`; unit `area:cron-teacher-match-emails#1`, note `area-cron-teacher-match-emails-1.md`.
//!
//! "Jobs that match your teacher profile": one email with at most five jobs, each with its link.
//!
//! ⛔ No visa wording, ever: [`crate::match_emails`] leaves out such jobs, pay and reasons. ⛔ Both parts name the sender in full and carry
//! the link that stops these emails (Decree 91/2020).

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use eno_send::emails_layout::email::{BLUE, BORDER, INK, MUTED};
use eno_send::emails_layout::{BrandEmail, esc, render_brand_email, sender_identity_text};
use eno_trust::emails_business_verification::RenderedEmail;

#[derive(Clone, Debug)]
pub struct TeacherMatchJob {
    pub title: String,
    pub city: Option<String>,
    pub pay: Option<String>,
    pub url: String,
    pub reasons: Vec<String>,
    /// A linked posting; otherwise the school is written to on the site.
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

fn some(text: Option<&String>) -> Option<&str> {
    text.map(String::as_str).filter(|text| !text.is_empty())
}

/// The row of one job. The line of the reasons keeps its spaces when there are none.
fn row(job: &TeacherMatchJob) -> String {
    let (url, title) = (esc(&job.url), esc(&job.title));
    let place_and_pay: Vec<&str> = [some(job.city.as_ref()), some(job.pay.as_ref())]
        .into_iter()
        .flatten()
        .collect();
    let place_and_pay = esc(&place_and_pay.join(" · "));
    let reasons = if job.reasons.is_empty() {
        String::new()
    } else {
        let reasons = esc(&job.reasons.join("; "));
        format!(
            r#"<p style="margin:6px 0 0;font-size:13px;color:{INK};line-height:1.5;">Why it fits: {reasons}</p>"#
        )
    };
    let link = if job.apply_at_source {
        "See the job and apply →"
    } else {
        "Message the school →"
    };
    format!(
        r#"
      <tr><td style="padding:12px 24px;border-top:1px solid {BORDER};">
        <a href="{url}" style="font-size:15px;font-weight:600;color:{BLUE};text-decoration:none;">{title}</a>
        <p style="margin:4px 0 0;font-size:13px;color:{MUTED};">{place_and_pay}</p>
        {reasons}
        <p style="margin:6px 0 0;font-size:13px;"><a href="{url}" style="color:{BLUE};">{link}</a></p>
      </td></tr>"#
    )
}

/// `jobs` holds at least one.
#[must_use]
pub fn render_teacher_matches(i: &TeacherMatchesInput<'_>) -> RenderedEmail {
    let (origin, site_name, n) = (i.origin, i.site_name, i.jobs.len());
    let (subject, preheader, looks) = match i.jobs {
        [job] => (
            format!("A teaching job that matches your profile — {}", job.title),
            format!("{} — a good fit for your profile.", job.title),
            "This one looks",
        ),
        _ => (
            format!("{n} teaching jobs that match your profile"),
            format!("{n} teaching jobs picked for your profile."),
            "These look",
        ),
    };
    let first_name = i
        .recipient_name
        .filter(|name| !name.is_empty())
        .and_then(|name| name.split(' ').next());
    let hi = first_name.map_or_else(|| "Hi,".to_owned(), |name| format!("Hi {},", esc(name)));
    let rows: String = i.jobs.iter().map(row).collect();
    let site = esc(site_name);
    let body_html = format!(
        r#"
      <tr><td style="padding:4px 24px 8px;">
        <p style="margin:12px 0 0;font-size:15px;color:{INK};">{hi}</p>
        <p style="margin:6px 0 0;font-size:14px;color:{MUTED};line-height:1.5;">We compared your teacher profile on {site} with new teaching jobs. {looks} like a good fit — apply directly; applying is always free.</p>
      </td></tr>{rows}"#
    );
    let edit = format!("{origin}/teachers/edit");
    let why = format!(
        "You're receiving this because job matches are on in your {site_name} teacher profile."
    );
    let html = render_brand_email(&BrandEmail {
        preheader: &preheader,
        body_html: &body_html,
        origin,
        cta: Some(("Update my teacher profile", &edit)),
        audience_note: Some(&why),
        unsubscribe_url: Some(i.unsubscribe_url),
        sender_full: true,
        ..BrandEmail::default()
    });

    // The greeting is the escaped one here too, as TypeScript sends it.
    let mut lines = vec![
        hi,
        String::new(),
        format!(
            "Teaching jobs that match your {site_name} teacher profile — applying is always free:"
        ),
        String::new(),
    ];
    for job in i.jobs {
        let city = some(job.city.as_ref()).map(|city| format!(" ({city})"));
        let pay = some(job.pay.as_ref()).map(|pay| format!(" — {pay}"));
        let (city, pay) = (city.unwrap_or_default(), pay.unwrap_or_default());
        lines.push(format!("• {}{city}{pay}", job.title));
        lines.push(format!("  {}", job.url));
        lines.push(String::new());
    }
    lines.push(format!("Update your profile: {edit}"));
    lines.push(format!("Stop these emails: {}", i.unsubscribe_url));
    lines.push(String::new());
    lines.push(why);
    lines.push(format!("Sent by {}", sender_identity_text()));
    RenderedEmail {
        subject,
        html,
        text: lines.join("\n"),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::Value;
    use sha2::{Digest, Sha256};

    use super::*;

    fn text(v: &Value) -> Option<String> {
        v.as_str().map(str::to_owned)
    }

    /// `oracle/render.ts` ran the TypeScript renderer; `MATCH_EMAILS_FULL=<file>` takes its full recording. `html` is the whole part in the
    /// first cases and its SHA-256 in the others.
    #[test]
    fn every_byte_as_typescript() {
        let recorded = std::env::var("MATCH_EMAILS_FULL").map_or_else(
            |_| {
                include_str!("../tests/fixtures/area-cron-teacher-match-emails-1-render.jsonl")
                    .to_owned()
            },
            |file| std::fs::read_to_string(file).unwrap(),
        );
        let mut cases = 0;
        for line in recorded.lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let jobs: Vec<TeacherMatchJob> = case["jobs"]
                .as_array()
                .unwrap()
                .iter()
                .map(|j| TeacherMatchJob {
                    title: text(&j["title"]).unwrap(),
                    city: text(&j["city"]),
                    pay: text(&j["pay"]),
                    url: text(&j["url"]).unwrap(),
                    reasons: serde_json::from_value(j["reasons"].clone()).unwrap(),
                    apply_at_source: j["applyAtSource"].as_bool().unwrap(),
                })
                .collect();
            let got = render_teacher_matches(&TeacherMatchesInput {
                jobs: &jobs,
                origin: case["origin"].as_str().unwrap(),
                unsubscribe_url: case["unsubscribeUrl"].as_str().unwrap(),
                recipient_name: case["recipientName"].as_str(),
                site_name: case["siteName"].as_str().unwrap(),
            });
            assert_eq!(got.subject, case["subject"].as_str().unwrap(), "{line}");
            assert_eq!(got.text, case["text"].as_str().unwrap(), "{line}");
            if let Some(html) = case["html"].as_str() {
                assert_eq!(got.html, html, "{line}");
            }
            let hash: String = Sha256::digest(&got.html)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            assert_eq!(hash, case["sha"].as_str().unwrap(), "{line}");
            cases += 1;
        }
        assert!(cases >= 40, "{cases}");
    }
}
