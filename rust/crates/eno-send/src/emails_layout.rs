//! `src/lib/emails/layout.ts`; unit `shared:lib/emails#1`, note `shared-lib_emails-1.md`.
//!
//! The frame every mail is rendered in: tables, inline styles, absolute addresses. Marketplace only (decision 1), so nothing
//! here takes an edition. Every byte counts, trailing spaces of empty lines too: Resend refuses a repeated key with another payload.

#![warn(unused, clippy::all, clippy::todo)]

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EmailLang {
    #[default]
    En,
    Vi,
}

/// `EMAIL` of the TypeScript: the colours and the font of the app, for inline styles.
pub mod email {
    pub const BLUE: &str = "#0A66C2";
    pub const BLUE_DARK: &str = "#004182";
    pub const INK: &str = "#171717";
    pub const MUTED: &str = "#6b7280";
    pub const BORDER: &str = "#e5e7eb";
    pub const CANVAS: &str = "#f5f6f8";
    pub const RED: &str = "#dc2626";
    pub const FONT: &str =
        "-apple-system,BlinkMacSystemFont,'Segoe UI',Roboto,Helvetica,Arial,sans-serif";
}
use email::{BLUE, BORDER, CANVAS, FONT, INK, MUTED};

/// Who sends, from `site-legal.ts`. A test holds these to `rust/contract/email-sender.json`.
const SITE_NAME: &str = "eno.vn";
const COMPANY_NAME: &str = "Công ty TNHH ENO";
const COMPANY_NAME_EN: &str = "ENO Company Limited";
const COMPANY_ADDRESS: &str =
    "Số 03-05 đường số 7, Phường An Khánh, Thành phố Hồ Chí Minh, Việt Nam";
const COMPANY_EMAIL: &str = "support@eno.vn";

/// Escapes text for HTML and for a quoted attribute. An apostrophe stays as it is.
pub fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

/// The one blue button.
pub fn email_cta(label: &str, url: &str) -> String {
    let (label, url) = (esc(label), esc(url));
    format!(
        r#"<a href="{url}" style="display:inline-block;background:{BLUE};color:#ffffff;font-size:15px;font-weight:700;text-decoration:none;padding:12px 28px;border-radius:12px;">{label}</a>"#
    )
}

/// The sender in full, as the last line of a `text/plain` mail (Decree 91/2020).
pub fn sender_identity_text() -> String {
    format!("{COMPANY_NAME} ({COMPANY_NAME_EN}) · {COMPANY_ADDRESS} · {COMPANY_EMAIL}")
}

/// `full` names the sender with the registered head office. None of these words needs escaping.
fn legal_footer_html(full: bool, lang: EmailLang) -> String {
    let tagline = match lang {
        EmailLang::Vi => "rao vặt miễn phí cho người nước ngoài và người Việt.",
        EmailLang::En => "free classifieds for expats and locals in Vietnam.",
    };
    let sender = if full {
        sender_identity_text()
    } else {
        format!("{COMPANY_NAME} · TP. Hồ Chí Minh, Việt Nam · {COMPANY_EMAIL}")
    };
    format!("{sender}<br/>\n          {SITE_NAME} — {tagline}")
}

#[derive(Clone, Debug, Default)]
pub struct BrandEmail<'a> {
    /// The hidden line an inbox shows beside the subject.
    pub preheader: &'a str,
    /// The card's rows (`<tr>…</tr>`), escaped by the caller.
    pub body_html: &'a str,
    /// The site's address, for links and the wordmark.
    pub origin: &'a str,
    /// Label and address of the button under the body.
    pub cta: Option<(&'a str, &'a str)>,
    /// Why the reader gets this. An empty one counts as none.
    pub audience_note: Option<&'a str>,
    /// Shown only behind an `audience_note`. An empty one counts as none.
    pub unsubscribe_url: Option<&'a str>,
    /// Name and footer of a partner whose mail this site only carries: they replace the wordmark and the legal line, so that
    /// the company is not shown as the provider.
    pub provider: Option<(&'a str, &'a str)>,
    /// The footer names the sender in full.
    pub sender_full: bool,
    /// English when `None`.
    pub lang: Option<EmailLang>,
}

fn audience_html(o: &BrandEmail<'_>, lang: EmailLang) -> String {
    let Some(note) = o.audience_note.filter(|s| !s.is_empty()) else {
        return String::new();
    };
    let link = o
        .unsubscribe_url
        .filter(|s| !s.is_empty())
        .map(|url| {
            let label = match lang {
                EmailLang::Vi => "Hủy nhận các email này",
                EmailLang::En => "Unsubscribe from these emails",
            };
            format!(
                r#" <a href="{}" style="color:{BLUE};text-decoration:underline;">{label}</a>."#,
                esc(url)
            )
        })
        .unwrap_or_default();
    format!(
        r#"<p style="margin:0;font-size:12px;color:{MUTED};line-height:1.6;">{}{link}</p>"#,
        esc(note)
    )
}

pub fn render_brand_email(o: &BrandEmail<'_>) -> String {
    let lang = o.lang.unwrap_or_default();
    let (header, footer) = match o.provider {
        Some((name, footer)) => (
            format!(
                r#"<div style="font-size:20px;font-weight:800;color:{INK};letter-spacing:-0.01em;line-height:28px;">{}</div>"#,
                esc(name)
            ),
            esc(footer),
        ),
        None => {
            let origin = esc(o.origin);
            (
                format!(
                    r#"<a href="{origin}" style="text-decoration:none;">
          <img src="{origin}/brand/wordmark-eno-vn.png" width="127" height="28" alt="{SITE_NAME}" style="display:block;width:127px;height:28px;border:0;" />
        </a>"#
                ),
                legal_footer_html(o.sender_full, lang),
            )
        }
    };
    let cta = o
        .cta
        .map(|(label, url)| {
            format!(
                r#"<tr><td align="center" style="padding:24px 24px 8px;">{}</td></tr>"#,
                email_cta(label, url)
            )
        })
        .unwrap_or_default();
    let audience = audience_html(o, lang);
    let gap = if audience.is_empty() { "0" } else { "10px" };
    let (preheader, body_html) = (esc(o.preheader), o.body_html);
    format!(
        r#"<!-- preheader --><div style="display:none;max-height:0;overflow:hidden;opacity:0;">{preheader}</div>
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" style="background:{CANVAS};margin:0;padding:0;">
  <tr><td align="center" style="padding:24px 12px;font-family:{FONT};">
    <!--[if mso]><table role="presentation" width="600" cellpadding="0" cellspacing="0"><tr><td><![endif]-->
    <table role="presentation" width="600" cellpadding="0" cellspacing="0" style="width:100%;max-width:600px;background:#ffffff;border-radius:16px;border:1px solid {BORDER};overflow:hidden;">
      <!-- header: the real wordmark, linked home — or, for a partner's mail, the partner's name -->
      <tr><td style="padding:22px 24px 6px;">
        {header}
      </td></tr>
      <!-- body -->
      {body_html}
      {cta}
      <!-- footer -->
      <tr><td style="padding:20px 24px 24px;border-top:1px solid {BORDER};">
        {audience}
        <p style="margin:{gap} 0 0;font-size:11px;color:{MUTED};line-height:1.6;">
          {footer}
        </p>
      </td></tr>
    </table>
    <!--[if mso]></td></tr></table><![endif]-->
  </td></tr>
</table>"#
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    /// Written by the TypeScript (`oracle/x.ts`). `EMAILS_1_LAYOUT` names the full recording instead.
    fn recorded() -> Vec<Value> {
        let text = std::env::var("EMAILS_1_LAYOUT").map_or_else(
            |_| include_str!("../tests/fixtures/shared-lib_emails-1-layout.jsonl").to_owned(),
            |path| std::fs::read_to_string(path).unwrap(),
        );
        let rows: Vec<Value> = text
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        println!("{} cases", rows.len());
        rows
    }

    fn pair<'a>(v: &'a Value, a: &str, b: &str) -> Option<(&'a str, &'a str)> {
        v.is_object()
            .then(|| (v[a].as_str().unwrap(), v[b].as_str().unwrap()))
    }

    fn brand(i: &Value) -> BrandEmail<'_> {
        BrandEmail {
            preheader: i["preheader"].as_str().unwrap(),
            body_html: i["bodyHtml"].as_str().unwrap(),
            origin: i["origin"].as_str().unwrap(),
            cta: pair(&i["cta"], "label", "url"),
            audience_note: i["audienceNote"].as_str(),
            unsubscribe_url: i["unsubscribeUrl"].as_str(),
            provider: pair(&i["provider"], "name", "footer"),
            sender_full: i["sender"] == "full",
            lang: i["lang"].as_str().map(|l| match l {
                "en" => EmailLang::En,
                "vi" => EmailLang::Vi,
                other => panic!("{other}"),
            }),
        }
    }

    #[test]
    fn the_bytes_are_those_of_the_typescript() {
        let rows = recorded();
        assert!(rows.len() >= 76);
        for r in &rows {
            let i = &r["i"];
            let ours = match r["f"].as_str().unwrap() {
                "esc" => json!(esc(i.as_str().unwrap())),
                "cta" => json!(email_cta(i[0].as_str().unwrap(), i[1].as_str().unwrap())),
                "sender" => json!(sender_identity_text()),
                "brand" => json!(render_brand_email(&brand(i))),
                "EMAIL" => json!({
                    "BLUE": BLUE, "BLUE_DARK": email::BLUE_DARK, "INK": INK, "MUTED": MUTED, "BORDER": BORDER,
                    "CANVAS": CANVAS, "RED": email::RED, "FONT": FONT,
                }),
                other => panic!("{other}"),
            };
            assert_eq!(ours, r["o"], "{} {i}", r["f"]);
        }
    }

    #[test]
    fn the_sender_is_the_one_of_the_contract() {
        let contract: Value =
            serde_json::from_str(include_str!("../../../contract/email-sender.json")).unwrap();
        assert_eq!(
            contract,
            json!({
                "siteName": SITE_NAME, "name": COMPANY_NAME, "nameEn": COMPANY_NAME_EN, "address": COMPANY_ADDRESS,
                "email": COMPANY_EMAIL,
            })
        );
        // The footer prints them without `esc`.
        for v in contract.as_object().unwrap().values() {
            let v = v.as_str().unwrap();
            assert_eq!(esc(v), v);
        }
    }
}
