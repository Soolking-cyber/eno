#![allow(clippy::unwrap_used)]

use serde_json::{Value, json};

use super::*;

/// Recorded by `oracle/emails.ts`, one case a line: the arguments and the three texts. `ENO_REPLY_REMINDERS_EMAILS` names the long one.
#[test]
fn the_bytes_are_those_of_the_typescript() {
    let more =
        std::env::var("ENO_REPLY_REMINDERS_EMAILS").map(|p| std::fs::read_to_string(p).unwrap());
    let lines = more.as_deref().unwrap_or(include_str!(
        "../tests/fixtures/area-cron-reply-reminders-1-emails.jsonl"
    ));
    let mut n = 0;
    for line in lines.lines() {
        let (args, want): (Value, Value) = serde_json::from_str(line).unwrap();
        let text = |i: usize| args[i].as_str().unwrap();
        let count = |i: usize| u32::try_from(args[i].as_u64().unwrap()).unwrap();
        let got = if args[0] == "read" {
            let people = usize::try_from(count(1)).unwrap();
            render_read_unanswered(people, text(2), text(3), text(4))
        } else {
            let lang = if args[0] == "vi" {
                EmailLang::Vi
            } else {
                EmailLang::En
            };
            render_seller_messages(count(1), count(2), lang, text(3), text(4), text(5))
        };
        assert_eq!(json!([got.subject, got.html, got.text]), want, "{args}");
        n += 1;
    }
    assert!(n >= 18, "{n}");
}
