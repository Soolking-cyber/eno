//! `src/lib/emails/identity-verification.ts`; unit `area:admin-identity#1`, note `area-admin-identity-1.md`.
//!
//! What a seller reads after a person looked at their identity document. A reviewer's note is free text: it is always escaped, and no
//! advice of ours follows it that could contradict it.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use eno_send::emails_layout::email::{BLUE, BORDER, INK, MUTED};
use eno_send::emails_layout::{BrandEmail, EmailLang, esc, render_brand_email};
use js_compat::text::trim;

use crate::emails_business_verification::RenderedEmail;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdentityOutcome {
    Approved,
    Rejected,
}

/// The document: `A` a CCCD, `B` a passport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    A,
    B,
}

/// What an approval tells a teacher about "Identity verified" on their profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TeacherMarkLine {
    /// It shows, and can be hidden.
    Now,
    /// The name on the document holds it back.
    NotYet,
    /// The teacher hid it, and can show it again.
    Can,
}

/// The words of one language, for one site and one kind of document.
struct Copy {
    approved_subject: String,
    rejected_subject: &'static str,
    approved_pre: &'static str,
    rejected_pre: &'static str,
    approved_heading: &'static str,
    rejected_heading: &'static str,
    approved_body: &'static str,
    /// Without its last mark: a colon if a reason follows, else a full stop.
    rejected_body: &'static str,
    expired: &'static str,
    expires_soon: &'static str,
    expiry_unreadable: &'static str,
    retake: &'static str,
    /// ⛔ After an expired document: a clearer photo would not help.
    renew: &'static str,
    after_note: &'static str,
    cta: &'static str,
    signoff: String,
    teacher_cta: &'static str,
}

fn copy(lang: EmailLang, tier: Tier, site: &str) -> Copy {
    match lang {
        EmailLang::En => Copy {
            approved_subject: format!("Your identity is verified on {site}"),
            rejected_subject: "Your identity verification was not accepted",
            approved_pre: "Your identity is confirmed.",
            rejected_pre: "A reviewer looked at your documents and could not accept them.",
            approved_heading: "You are verified",
            rejected_heading: "We could not accept your documents",
            approved_body: "A person on our team reviewed your document and selfie and confirmed them. You will not be asked to do this again unless your document expires or is replaced.",
            rejected_body: "A person on our team reviewed your document and selfie and could not accept them",
            expired: "The document had expired by the time it was reviewed.",
            expires_soon: "A passport must be valid for at least six more months, and yours was inside that window when it was reviewed.",
            expiry_unreadable: "We could not read the expiry date on the document.",
            retake: match tier {
                Tier::A => {
                    "You can try again with a clearer photograph of your CCCD — the side with your photo, sharp, all four corners inside the frame."
                }
                Tier::B => {
                    "You can try again with a different document, or the same one photographed more clearly — sharp, flat, no glare on the two code lines at the bottom of the page."
                }
            },
            renew: match tier {
                Tier::A => "Your CCCD had expired — renew your CCCD and then verify again.",
                Tier::B => {
                    "You will need a passport that is valid for at least six more months — renew it, or use a different document — and then verify again."
                }
            },
            after_note: "Once you have addressed this, you can verify again from your dashboard.",
            cta: "Open verification",
            signoff: format!("Thanks for selling on {site}."),
            teacher_cta: "Update my teacher profile",
        },
        EmailLang::Vi => Copy {
            approved_subject: format!("Danh tính của bạn đã được xác minh trên {site}"),
            rejected_subject: "Hồ sơ xác minh danh tính chưa được chấp nhận",
            approved_pre: "Danh tính của bạn đã được xác nhận.",
            rejected_pre: "Nhân viên đã xem giấy tờ của bạn nhưng chưa thể chấp nhận.",
            approved_heading: "Bạn đã được xác minh",
            rejected_heading: "Chúng tôi chưa thể chấp nhận giấy tờ của bạn",
            approved_body: "Nhân viên của chúng tôi đã xem giấy tờ và ảnh chân dung của bạn và xác nhận hợp lệ. Bạn sẽ không phải làm lại trừ khi giấy tờ hết hạn hoặc được thay mới.",
            rejected_body: "Nhân viên của chúng tôi đã xem giấy tờ và ảnh chân dung của bạn nhưng chưa thể chấp nhận",
            expired: "Giấy tờ đã hết hạn tại thời điểm xét duyệt.",
            expires_soon: "Hộ chiếu phải còn hiệu lực ít nhất sáu tháng nữa, và hộ chiếu của bạn đã nằm trong khoảng đó khi được xét duyệt.",
            expiry_unreadable: "Chúng tôi không đọc được ngày hết hạn trên giấy tờ.",
            retake: match tier {
                Tier::A => {
                    "Bạn có thể thử lại với ảnh CCCD rõ hơn — mặt có ảnh của bạn, nét, cả bốn góc thẻ nằm trong khung."
                }
                Tier::B => {
                    "Bạn có thể thử lại với giấy tờ khác, hoặc chụp lại giấy tờ này rõ hơn — nét, phẳng, không loá sáng ở hai dòng mã cuối trang."
                }
            },
            renew: match tier {
                Tier::A => "Thẻ CCCD của bạn đã hết hạn — hãy gia hạn CCCD rồi xác minh lại.",
                Tier::B => {
                    "Bạn cần hộ chiếu còn hiệu lực ít nhất sáu tháng nữa — hãy gia hạn, hoặc dùng giấy tờ khác — rồi xác minh lại."
                }
            },
            after_note: "Sau khi xử lý xong, bạn có thể xác minh lại từ bảng điều khiển.",
            cta: "Mở phần xác minh",
            signoff: format!("Cảm ơn bạn đã bán hàng trên {site}."),
            teacher_cta: "Cập nhật hồ sơ giáo viên",
        },
    }
}

/// Why it was refused: the reviewer's note, else our sentence for a reason that has one.
pub fn identity_rejection_sentence(
    lang: EmailLang,
    reason: Option<&str>,
    note: Option<&str>,
) -> Option<String> {
    let note = trim(note.unwrap_or_default());
    if !note.is_empty() {
        return Some(note.to_owned());
    }
    let c = copy(lang, Tier::B, "");
    let sentence = match reason? {
        "expired" | "document_expired" => c.expired,
        "document_expires_soon" => c.expires_soon,
        "document_expiry_unreadable" => c.expiry_unreadable,
        _ => return None,
    };
    Some(sentence.to_owned())
}

/// One sentence for the email, the bell and the push, so that they never say two things.
pub fn teacher_mark_sentence(lang: EmailLang, line: TeacherMarkLine) -> &'static str {
    match (lang, line) {
        (EmailLang::En, TeacherMarkLine::Now) => {
            "“Identity verified” now shows on your teacher profile. You can hide it there at any time."
        }
        (EmailLang::En, TeacherMarkLine::NotYet) => {
            "“Identity verified” is not showing on your teacher profile yet — see why in Photo & publish."
        }
        (EmailLang::En, TeacherMarkLine::Can) => {
            "You have hidden “Identity verified” on your teacher profile — you can show it again there."
        }
        (EmailLang::Vi, TeacherMarkLine::Now) => {
            "Nhãn “Đã xác minh danh tính” đã hiển thị trên hồ sơ giáo viên của bạn. Bạn có thể ẩn nhãn này trong hồ sơ bất cứ lúc nào."
        }
        (EmailLang::Vi, TeacherMarkLine::NotYet) => {
            "Nhãn “Đã xác minh danh tính” chưa hiển thị trên hồ sơ giáo viên của bạn — xem lý do trong bước Ảnh & đăng."
        }
        (EmailLang::Vi, TeacherMarkLine::Can) => {
            "Bạn đã ẩn nhãn “Đã xác minh danh tính” trên hồ sơ giáo viên — bạn có thể hiển thị lại trong hồ sơ."
        }
    }
}

/// ⛔ No `Debug`: the note is private.
#[derive(Clone)]
pub struct IdentityEmail<'a> {
    pub outcome: IdentityOutcome,
    pub reason: Option<&'a str>,
    pub note: Option<&'a str>,
    pub tier: Tier,
    pub lang: EmailLang,
    pub origin: &'a str,
    pub site_name: &'a str,
    /// Only an approval says it. The button then opens the teacher's own form, and the thanks for selling goes.
    pub teacher: Option<TeacherMarkLine>,
}

pub fn render_identity_outcome_email(o: &IdentityEmail<'_>) -> RenderedEmail {
    let c = copy(o.lang, o.tier, o.site_name);
    let approved = o.outcome == IdentityOutcome::Approved;
    let teacher = o.teacher.filter(|_| approved);
    let page = match teacher {
        Some(_) => "/teachers/edit?step=finish",
        None => "/dashboard/verification",
    };
    let url = format!("{}{page}", o.origin);
    let mark = teacher.map(|line| teacher_mark_sentence(o.lang, line));
    let (why, next) = if approved {
        (None, None)
    } else {
        let next = if !trim(o.note.unwrap_or_default()).is_empty() {
            c.after_note
        } else if matches!(
            o.reason,
            Some("expired" | "document_expired" | "document_expires_soon")
        ) {
            c.renew
        } else {
            c.retake
        };
        let why = identity_rejection_sentence(o.lang, o.reason, o.note);
        (why, Some(next))
    };
    let body = if approved {
        c.approved_body.to_owned()
    } else {
        let end = if why.is_some() { ':' } else { '.' };
        format!("{}{end}", c.rejected_body)
    };
    let (subject, preheader, heading) = if approved {
        (c.approved_subject, c.approved_pre, c.approved_heading)
    } else {
        let subject = c.rejected_subject.to_owned();
        (subject, c.rejected_pre, c.rejected_heading)
    };
    let signoff = teacher.is_none().then_some(c.signoff);
    let cta = if teacher.is_some() {
        c.teacher_cta
    } else {
        c.cta
    };

    let paragraph = |text: &str| {
        format!(
            r#"<p style="margin:0 0 20px;color:{INK};font-size:15px;line-height:1.6">{}</p>"#,
            esc(text)
        )
    };
    let mark_html = mark.map(paragraph).unwrap_or_default();
    let why_html = why
        .as_deref()
        .map(|why| {
            format!(
                r#"<p style="margin:0 0 16px;padding:12px 14px;border:1px solid {BORDER};border-radius:10px;color:{INK};font-size:15px;line-height:1.55">{}</p>"#,
                esc(why)
            )
        })
        .unwrap_or_default();
    let next_html = next.map(paragraph).unwrap_or_default();
    let signoff_html = signoff
        .as_deref()
        .map(|thanks| {
            format!(
                r#"<p style="margin:0;color:{MUTED};font-size:13px;line-height:1.6">{}</p>"#,
                esc(thanks)
            )
        })
        .unwrap_or_default();
    // One row of the card: a bare <h1> or <p> would be moved out of the table by every HTML parser.
    let body_html = format!(
        r#"<tr><td style="padding:4px 24px 8px;">
    <h1 style="margin:0 0 12px;color:{INK};font-size:22px;line-height:1.3">{heading}</h1>
    <p style="margin:0 0 16px;color:{INK};font-size:15px;line-height:1.6">{body}</p>
    {mark_html}
    {why_html}
    {next_html}
    <p style="margin:0 0 24px"><a href="{href}" style="display:inline-block;background:{BLUE};color:#fff;text-decoration:none;font-weight:700;font-size:15px;padding:11px 18px;border-radius:10px">{cta}</a></p>
    {signoff_html}
  </td></tr>
  "#,
        heading = esc(heading),
        body = esc(&body),
        href = esc(&url),
        cta = esc(cta),
    );

    let mut lines = vec![heading, "", &body];
    for extra in [mark, why.as_deref(), next, Some(&url), signoff.as_deref()]
        .into_iter()
        .flatten()
    {
        lines.extend(["", extra]);
    }
    let text = lines.join("\n");

    RenderedEmail {
        html: render_brand_email(&BrandEmail {
            preheader,
            body_html: &body_html,
            origin: o.origin,
            lang: Some(o.lang),
            ..BrandEmail::default()
        }),
        subject,
        text,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use serde_json::Value;
    use sha2::{Digest, Sha256};

    fn hex(text: &str) -> String {
        let hash = Sha256::digest(text.as_bytes());
        hash.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    /// Written by the TypeScript (`oracle/pure.ts`). `ADMIN_IDENTITY_1_EMAILS` names the full recording instead.
    #[test]
    fn the_bytes_are_those_of_the_typescript() {
        let text = std::env::var("ADMIN_IDENTITY_1_EMAILS").map_or_else(
            |_| include_str!("../tests/fixtures/area-admin-identity-1-emails.jsonl").to_owned(),
            |path| std::fs::read_to_string(path).unwrap(),
        );
        let mut n = 0;
        for line in text.lines() {
            let r: Value = serde_json::from_str(line).unwrap();
            let i = &r["i"];
            let teacher = i[7].as_str().map(|line| match line {
                "now" => TeacherMarkLine::Now,
                "notYet" => TeacherMarkLine::NotYet,
                "can" => TeacherMarkLine::Can,
                other => panic!("{other}"),
            });
            let o = IdentityEmail {
                outcome: match i[0].as_str().unwrap() {
                    "approved" => IdentityOutcome::Approved,
                    "rejected" => IdentityOutcome::Rejected,
                    other => panic!("{other}"),
                },
                reason: i[1].as_str(),
                note: i[2].as_str(),
                tier: if i[3] == "A" { Tier::A } else { Tier::B },
                lang: match i[4].as_str().unwrap() {
                    "en" => EmailLang::En,
                    "vi" => EmailLang::Vi,
                    other => panic!("{other}"),
                },
                origin: i[5].as_str().unwrap(),
                site_name: i[6].as_str().unwrap(),
                teacher,
            };
            let why = identity_rejection_sentence(o.lang, o.reason, o.note);
            assert_eq!(why.as_deref(), r["why"].as_str(), "{i}");
            let mark = teacher.map(|line| teacher_mark_sentence(o.lang, line));
            assert_eq!(mark, r["mark"].as_str(), "{i}");
            let ours = render_identity_outcome_email(&o);
            assert_eq!(ours.subject, r["subject"].as_str().unwrap(), "{i}");
            assert_eq!(ours.text, r["text"].as_str().unwrap(), "{i}");
            match r["html"].as_str() {
                Some(html) => assert_eq!(ours.html, html, "{i}"),
                None => assert_eq!(hex(&ours.html), r["sha"].as_str().unwrap(), "{i}"),
            }
            n += 1;
        }
        println!("{n} cases");
        assert!(n >= 52);
    }
}
