//! `src/lib/emails/teacher-photo-ask.ts`; unit `area:cron-teacher-photo-recheck#1`, note `area-cron-teacher-photo-recheck-1.md`.
//!
//! "Please change your profile photo": sent once per teacher and photo, in the app and by email. A service notice about their own
//! profile, so it has no unsubscribe link. The route that sends it stays in TypeScript (DECISIONS-2, 58); its answer is typed here.

use crate::photo_check::PhotoReason;
use eno_send::emails_layout::{BrandEmail, EmailLang, esc, render_brand_email};
use serde::{Serialize, Serializer};

/// Where the photo is changed: the edit form's last step.
pub const TEACHER_PHOTO_ASK_PATH: &str = "/teachers/edit?step=finish";

/// `EMAIL.INK` of `layout.ts`.
const INK: &str = "#171717";

/// One photo that failed. Never a name or an address.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Flagged {
    pub listing_id: Option<String>,
    #[serde(serialize_with = "reason_word")]
    pub reason: PhotoReason,
    pub asked: bool,
}

/// The answer of the route, keys in this order.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecheckReport {
    pub ok: bool,
    pub dry_run: bool,
    pub teachers: u64,
    pub passed: u64,
    pub flagged: Vec<Flagged>,
    pub asked: u64,
    pub emailed: u64,
    pub uncertain: u64,
    pub mail_pending: u64,
    pub already: u64,
    pub overridden: u64,
    pub unchecked: u64,
    pub no_photo: u64,
    pub busy: u64,
    pub failed: u64,
    pub mail: bool,
}

fn reason_word<S: Serializer>(r: &PhotoReason, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(match r {
        PhotoReason::NotPhoto => "not_photo",
        PhotoReason::NoFace => "no_face",
    })
}

#[derive(Clone, Debug)]
pub struct TeacherPhotoAsk {
    pub subject: String,
    pub html: String,
    pub text: String,
}

/// `TEACHER_PHOTO_ASK.title`: the title of the notice in the app.
pub fn teacher_photo_ask_title(l: EmailLang) -> &'static str {
    match l {
        EmailLang::En => "Please change your profile photo",
        EmailLang::Vi => "Vui lòng đổi ảnh hồ sơ",
    }
}

/// What was found, what is asked, and the way to a person when the check got it wrong.
fn lines(r: PhotoReason, l: EmailLang) -> [&'static str; 3] {
    let why = match (r, l) {
        (PhotoReason::NoFace, EmailLang::En) => {
            "We can’t see your face in your teacher profile photo."
        }
        (PhotoReason::NoFace, EmailLang::Vi) => {
            "Chúng tôi không thấy khuôn mặt của bạn trong ảnh hồ sơ giáo viên."
        }
        (PhotoReason::NotPhoto, EmailLang::En) => {
            "Your teacher profile photo looks like a drawing, a character or a graphic rather than a photo of you."
        }
        (PhotoReason::NotPhoto, EmailLang::Vi) => {
            "Ảnh hồ sơ giáo viên của bạn trông giống hình vẽ, nhân vật hoặc hình đồ họa hơn là ảnh của bạn."
        }
    };
    match l {
        EmailLang::En => [
            why,
            "Schools want to see who they are writing to — please upload a photo that shows your face. A photo of you teaching your class is fine. Your profile stays visible meanwhile.",
            "Think we got it wrong? Tell us from the Help page and a person will look at it.",
        ],
        EmailLang::Vi => [
            why,
            "Các trường muốn thấy người họ đang nhắn tin — hãy tải lên một ảnh có khuôn mặt của bạn. Ảnh bạn đang dạy lớp cũng được. Trong lúc đó, hồ sơ của bạn vẫn hiển thị.",
            "Bạn cho rằng chúng tôi nhầm? Hãy báo cho chúng tôi từ trang Trợ giúp và nhân viên sẽ xem lại.",
        ],
    }
}

/// The text of the notice in the app.
pub fn teacher_photo_ask_body(r: PhotoReason, l: EmailLang) -> String {
    lines(r, l).join(" ")
}

/// The mail before the site's frame is put around it.
struct Parts {
    subject: String,
    preheader: &'static str,
    body_html: String,
    cta_label: &'static str,
    url: String,
    audience_note: String,
    text: String,
}

impl Parts {
    /// `esc` is a parameter so that the tests do not wait for `emails_layout`.
    fn new(
        origin: &str,
        site_name: &str,
        name: Option<&str>,
        l: EmailLang,
        r: PhotoReason,
        esc: impl Fn(&str) -> String,
    ) -> Self {
        let name = name.filter(|n| !n.is_empty());
        let (subject, hello, cta_label, audience_note) = match l {
            EmailLang::En => (
                format!("Please change your teacher profile photo on {site_name}"),
                name.map_or_else(|| "Hi,".to_owned(), |n| format!("Hi {n},")),
                "Change my photo",
                format!("You’re receiving this because you have a teacher profile on {site_name}."),
            ),
            EmailLang::Vi => (
                format!("Vui lòng đổi ảnh hồ sơ giáo viên trên {site_name}"),
                name.map_or_else(|| "Chào bạn,".to_owned(), |n| format!("Chào {n},")),
                "Đổi ảnh của tôi",
                format!("Bạn nhận được email này vì bạn có hồ sơ giáo viên trên {site_name}."),
            ),
        };
        let [why, ask, wrong] = lines(r, l);
        let paragraphs: String = [hello.as_str(), why, ask, wrong]
            .iter()
            .map(|s| format!(r#"<p style="margin:0 0 14px;font-size:15px;line-height:1.6;color:{INK};">{}</p>"#, esc(s)))
            .collect();
        let url = format!("{origin}{TEACHER_PHOTO_ASK_PATH}");
        Self {
            subject,
            preheader: why,
            // The card's content rows: one row.
            body_html: format!(r#"<tr><td style="padding:4px 24px 8px;">{paragraphs}</td></tr>"#),
            cta_label,
            audience_note,
            text: [hello.as_str(), "", why, ask, wrong, "", url.as_str()].join("\n"),
            url,
        }
    }

    fn brand<'a>(&'a self, origin: &'a str, l: EmailLang) -> BrandEmail<'a> {
        BrandEmail {
            preheader: self.preheader,
            body_html: &self.body_html,
            origin,
            cta: Some((self.cta_label, &self.url)),
            audience_note: Some(&self.audience_note),
            unsubscribe_url: None,
            provider: None,
            sender_full: true,
            lang: Some(l),
        }
    }
}

/// An empty name is no name. The bytes must be those of the TypeScript: Resend refuses a repeated key with another payload.
pub fn render_teacher_photo_ask(
    origin: &str,
    site_name: &str,
    name: Option<&str>,
    l: EmailLang,
    r: PhotoReason,
) -> TeacherPhotoAsk {
    let parts = Parts::new(origin, site_name, name, l, r, esc);
    let html = render_brand_email(&parts.brand(origin, l));
    TeacherPhotoAsk {
        subject: parts.subject,
        html,
        text: parts.text,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use serde_json::Value;

    // Written by the TypeScript: `oracle/ask.test.ts`, `oracle/report.test.ts`, thinned by `oracle/thin.py`.
    const RECORDED: &str =
        include_str!("../tests/fixtures/area-cron-teacher-photo-recheck-1.jsonl");
    const PAGES: &str =
        include_str!("../tests/fixtures/area-cron-teacher-photo-recheck-1-html.jsonl");
    const REPORTS: &str =
        include_str!("../tests/fixtures/area-cron-teacher-photo-recheck-1-report.jsonl");

    fn cases(text: &str) -> Vec<Value> {
        text.lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    /// `esc()` of layout.ts.
    fn layout_esc(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    }

    fn input(c: &Value) -> (&str, &str, Option<&str>, EmailLang, PhotoReason) {
        let lang = match c["lang"].as_str().unwrap() {
            "en" => EmailLang::En,
            "vi" => EmailLang::Vi,
            other => panic!("{other}"),
        };
        let reason = match c["reason"].as_str().unwrap() {
            "no_face" => PhotoReason::NoFace,
            "not_photo" => PhotoReason::NotPhoto,
            other => panic!("{other}"),
        };
        (
            c["origin"].as_str().unwrap(),
            c["site"].as_str().unwrap(),
            c["name"].as_str(),
            lang,
            reason,
        )
    }

    fn compare(cases: &[Value]) {
        for c in cases {
            let (origin, site, name, l, r) = input(c);
            assert_eq!(teacher_photo_ask_title(l), c["title"], "{c}");
            assert_eq!(
                teacher_photo_ask_body(r, l),
                c["bell"].as_str().unwrap(),
                "{c}"
            );
            assert_eq!(TEACHER_PHOTO_ASK_PATH, c["path"], "{c}");
            let parts = Parts::new(origin, site, name, l, r, layout_esc);
            assert_eq!(parts.subject, c["subject"].as_str().unwrap());
            assert_eq!(parts.text, c["text"].as_str().unwrap());
            // Everything the TypeScript hands to `renderBrandEmail`, and nothing else.
            let b = parts.brand(origin, l);
            let (label, url) = b.cta.unwrap();
            let mut given = serde_json::json!({
                "preheader": b.preheader, "bodyHtml": b.body_html, "origin": b.origin, "cta": { "label": label, "url": url },
                "audienceNote": b.audience_note, "lang": c["lang"],
            });
            if b.sender_full {
                given["sender"] = "full".into();
            }
            assert_eq!(given, c["opts"], "{c}");
            assert_eq!(b.lang, Some(l));
            assert!(b.unsubscribe_url.is_none() && b.provider.is_none());
        }
    }

    #[test]
    fn says_what_the_typescript_says() {
        let all = cases(RECORDED);
        assert_eq!(all.len(), 25);
        compare(&all);
    }

    #[test]
    fn the_whole_page_has_the_same_bytes() {
        for c in cases(PAGES) {
            let (origin, site, name, l, r) = input(&c);
            // The recording also holds two pages of eno.forum, which is not ported.
            if c["edition"] != "marketplace" {
                continue;
            }
            assert_eq!(
                render_teacher_photo_ask(origin, site, name, l, r).html,
                c["html"].as_str().unwrap()
            );
        }
    }

    #[test]
    fn the_report_is_the_answer_of_the_route() {
        let flagged = |id: Option<&str>, reason, asked| Flagged {
            listing_id: id.map(str::to_owned),
            reason,
            asked,
        };
        let empty = RecheckReport {
            ok: true,
            dry_run: false,
            teachers: 0,
            passed: 0,
            flagged: vec![],
            asked: 0,
            emailed: 0,
            uncertain: 0,
            mail_pending: 0,
            already: 0,
            overridden: 0,
            unchecked: 0,
            no_photo: 0,
            busy: 0,
            failed: 0,
            mail: true,
        };
        let ran = RecheckReport {
            ok: false,
            teachers: 10,
            passed: 1,
            already: 1,
            overridden: 1,
            unchecked: 1,
            no_photo: 1,
            failed: 1,
            ..empty.clone()
        };
        let (no_face, not_photo) = (PhotoReason::NoFace, PhotoReason::NotPhoto);
        let dry = RecheckReport {
            dry_run: true,
            flagged: vec![
                flagged(Some("L-a"), no_face, false),
                flagged(None, not_photo, false),
                flagged(Some("L-busy"), no_face, false),
                flagged(Some("L-old"), not_photo, true),
            ],
            ..ran.clone()
        };
        let asked = vec![
            flagged(Some("L-a"), no_face, true),
            flagged(None, not_photo, true),
        ];
        let mut all = asked.clone();
        all.push(flagged(Some("L-old"), not_photo, true));
        let real = RecheckReport {
            flagged: all,
            asked: 2,
            emailed: 3,
            busy: 1,
            ..ran.clone()
        };
        let no_mail = RecheckReport {
            flagged: asked,
            asked: 2,
            mail_pending: 3,
            busy: 1,
            mail: false,
            ..ran
        };
        let ours: Vec<String> = [empty, dry, real, no_mail]
            .iter()
            .map(|r| serde_json::to_string(r).unwrap())
            .collect();
        assert_eq!(ours, REPORTS.lines().collect::<Vec<_>>());
    }
}
