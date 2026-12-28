//! `rust/contract/job-reply-cases.json` is recorded by `oracle/replies.ts` and holds the TypeScript to the same answers.
#![allow(clippy::unwrap_used, reason = "test code")]

use serde_json::Value;

use super::*;

#[test]
fn as_the_typescript_reads() {
    let small = include_str!("../../../contract/job-reply-cases.json");
    // `JOB_DMS_FULL` names a folder with the whole recording, unpacked.
    let cases: Vec<(String, String)> = if let Ok(dir) = std::env::var("JOB_DMS_FULL") {
        let text = std::fs::read_to_string(format!("{dir}/job-reply-cases.jsonl")).unwrap();
        text.lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    } else {
        let file: Value = serde_json::from_str(small).unwrap();
        serde_json::from_value(file["cases"].clone()).unwrap()
    };
    for (text, expected) in &cases {
        let read = [
            is_stop_reply(text),
            is_keep_reply(text),
            may_be_opt_out(text),
        ];
        let got: String = read.map(|yes| if yes { '1' } else { '0' }).iter().collect();
        assert_eq!(got, *expected, "{text:?}");
    }
    assert!(cases.len() > 500, "{}", cases.len());
}

#[test]
fn the_chips_read_as_what_they_say() {
    for text in [JOB_DM_STOP_TEXTS.en, JOB_DM_STOP_TEXTS.vi] {
        assert!(is_stop_reply(text) && !is_keep_reply(text));
    }
    for text in [JOB_DM_KEEP_TEXTS.en, JOB_DM_KEEP_TEXTS.vi] {
        assert!(is_keep_reply(text) && !may_be_opt_out(text));
    }
}

/// The longest message the chat takes.
#[test]
fn a_long_reply_is_read_in_time() {
    for piece in [
        "stop ",
        "a",
        "do not ",
        "dừng ",
        "job 3 stop the ",
        "tin nhan ",
    ] {
        let text: String = piece.chars().cycle().take(2000).collect();
        let start = std::time::Instant::now();
        let _ = may_be_opt_out(&text);
        assert!(start.elapsed().as_secs() < 5, "{piece}");
    }
}
