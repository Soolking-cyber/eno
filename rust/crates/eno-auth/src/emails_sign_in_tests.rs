//! The three mails against what TypeScript rendered (`oracle/pure.ts`).
#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::fmt::Write as _;

use serde_json::Value;
use sha2::{Digest, Sha256};

use super::*;
use crate::{
    emails_facebook_disconnect_code::facebook_disconnect_code_mail,
    emails_sign_in_code::sign_in_code_mail,
};

/// The lines of a fixture. `AUTH_2_FULL` names the folder of the full recordings, unpacked, which then stand in its place.
pub(crate) fn recorded(name: &str, fixture: &str) -> Vec<Value> {
    let text = std::env::var("AUTH_2_FULL").map_or_else(
        |_| fixture.to_owned(),
        |folder| std::fs::read_to_string(format!("{folder}/{name}.jsonl")).unwrap(),
    );
    let lines = text.lines().map(|line| serde_json::from_str(line).unwrap());
    lines.collect()
}

pub(crate) fn sha256(text: &str) -> String {
    let mut hex = String::new();
    for byte in Sha256::digest(text) {
        write!(hex, "{byte:02x}").unwrap();
    }
    hex
}

#[test]
fn the_bytes_are_those_of_the_typescript() {
    let fixture = include_str!("../tests/fixtures/area-auth-2-mails.jsonl");
    // The full recording with every byte of the mails instead of their hashes.
    let rows = recorded("mails-whole", fixture);
    assert!(rows.len() >= 170);
    let mut seen = [0; 3];
    for row in rows {
        let text = |at: usize| row[at].as_str().unwrap();
        let (token, origin, email, site) = (text(1), text(2), text(3), text(6));
        let lang = match text(4) {
            "en" => MailLang::En,
            "vi" => MailLang::Vi,
            other => panic!("{other}"),
        };
        let mode = match text(5) {
            "signin" => SignInMode::SignIn,
            "signup" => SignInMode::SignUp,
            other => panic!("{other}"),
        };
        let (kind, mail) = match text(0) {
            "link" => (0, sign_in_link_mail(token, origin, email, lang, mode, site)),
            "code" => (1, sign_in_code_mail(token, origin, email, lang, mode, site)),
            "facebook" => (2, facebook_disconnect_code_mail(token, origin, lang)),
            other => panic!("{other}"),
        };
        seen[kind] += 1;
        assert_eq!(mail.subject, text(7), "{row}");
        for (got, want) in [(&mail.html, text(8)), (&mail.text, text(9))] {
            assert!(want == got || want == sha256(got), "{row}\n{got}");
        }
    }
    assert!(seen.iter().all(|count| *count > 20), "{seen:?}");
}

#[test]
fn a_mail_holds_its_own_token_only_and_no_log_shows_it() {
    let (url, code) = ("https://eno.vn/auth/confirm?token_hash=abc", "00730251");
    for lang in [MailLang::En, MailLang::Vi] {
        for mode in [SignInMode::SignIn, SignInMode::SignUp] {
            let link = sign_in_link_mail(url, "https://eno.vn", "a@b.test", lang, mode, "eno.vn");
            let typed = sign_in_code_mail(code, "https://eno.vn", "a@b.test", lang, mode, "eno.vn");
            assert_eq!(link.html.matches("token_hash").count(), 3);
            assert!(!typed.html.contains("/auth/confirm") && !typed.text.contains("://"));
            // Once, so not in the hidden line an inbox shows either.
            assert_eq!(typed.html.matches(code).count(), 1);
            assert!(!typed.subject.contains(code));
            assert_eq!(format!("{link:?}{typed:?}"), "Mail { .. }Mail { .. }");
        }
    }
}
