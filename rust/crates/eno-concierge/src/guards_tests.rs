#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use serde_json::Value;

use super::*;
use crate::i18n_index::{
    ASKED, digitize, digitize_runs, i18n_ask, i18n_unspeakable, is_i18n_yes, is_teacher_talk_i18n,
    norm,
};

/// The committed sentences, or the whole recording when `CONCIERGE_ORACLE` names it (unzipped `oracle/full/sentences.jsonl.gz`).
fn rows() -> Vec<Value> {
    let text = match std::env::var("CONCIERGE_ORACLE") {
        Ok(path) => std::fs::read_to_string(path).unwrap(),
        Err(_) => [
            include_str!("../tests/fixtures/area-concierge-3-cases.jsonl"),
            include_str!("../tests/fixtures/area-concierge-3-tests.jsonl"),
            include_str!("../tests/fixtures/area-concierge-3-fuzz.jsonl"),
        ]
        .concat(),
    };
    // Not `lines()`: a sentence may hold U+2028, which JSON writes as it is.
    text.split('\n')
        .filter(|l| !l.is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

fn kind(a: Option<Ask>) -> Value {
    a.map_or(Value::Null, |a| format!("{a:?}").to_lowercase().into())
}

fn bit(row: &Value, column: usize, i: usize) -> bool {
    row[column].as_str().unwrap().as_bytes()[i] == b'1'
}

fn fixed(line: Option<(&str, Option<Offer>)>) -> Value {
    line.map_or(Value::Null, |(line, offer)| {
        serde_json::json!([line, offer.map(|Offer::Evisa| "evisa")])
    })
}

/// What differs from the TypeScript in one row, this unit's own code and nothing of the units it calls.
fn differences(p: &Patterns, row: &Value) -> Vec<&'static str> {
    let input = row[0].as_str().unwrap();
    let mut wrong = Vec::new();
    let mut check = |name: &'static str, ok: bool| {
        if !ok {
            wrong.push(name);
        }
    };
    check("norm", row[1] == norm(input).as_str());
    check("digitize", row[2] == digitize(input).as_str());
    check("digitizeRuns", row[3] == digitize_runs(input).as_str());
    check("bareDigits", row[4] == p.bare_digits(input));
    check("spokenDigits", row[5] == spoken_digits(input));
    check("i18nAsk", row[6] == kind(i18n_ask(input)));
    check(
        "fixedLineFor",
        row[7] == fixed(fixed_line_for(input, SpokenLanguage::En)),
    );
    let lang = crate::i18n_index::spoken_language(row[8].as_str());
    let line = fixed_line_for(input, lang).map(|(line, _)| line);
    check("the line's language", row[9].as_str() == line);
    check("teacher", bit(row, 10, 0) == is_teacher_talk_i18n(input));
    check("yes", bit(row, 10, 1) == is_i18n_yes(input));
    check("edition", bit(row, 10, 2) == edition_banned(input));
    check(
        "unspeakable",
        bit(row, 10, 3) == i18n_unspeakable(input, false),
    );
    check(
        "unspeakable, teacher",
        bit(row, 10, 4) == i18n_unspeakable(input, true),
    );

    // `speakable`, the rules of other units answering as the TypeScript's answered. Each must be asked about the very text
    // the TypeScript asked about.
    let text = |i: usize, or: &str| row[i].as_str().unwrap_or(or).to_owned();
    let s = text(12, input);
    let d = text(13, &s);
    let c = text(14, &s);
    let answer = |asked: &str, expected: &str, i: usize| {
        assert_eq!(asked, expected, "another text was asked about: {input:?}");
        bit(row, 11, i)
    };
    let phone = |x: &str| {
        if x == s {
            answer(x, &s, 0)
        } else {
            answer(x, &d, 1)
        }
    };
    let contact = |x: &str| answer(x, &c, 2);
    let trust_claim = |x: &str| answer(x, &s, 3);
    let counsel_word = |x: &str| answer(x, &s, 4);
    let outside = Outside {
        phone: &phone,
        contact: &contact,
        trust_claim: &trust_claim,
        counsel_word: &counsel_word,
    };
    check(
        "speakable",
        bit(row, 10, 5) == p.speakable(&outside, input, false),
    );
    check(
        "speakable, teacher",
        bit(row, 10, 6) == p.speakable(&outside, input, true),
    );
    wrong
}

#[test]
fn every_sentence_is_read_as_typescript_reads_it() {
    let p = PATTERNS.as_ref().unwrap();
    let rows = rows();
    assert!(rows.len() > 500);
    let mut wrong = Vec::new();
    for row in &rows {
        let what = differences(p, row);
        if !what.is_empty() {
            wrong.push(format!("{:?}: {what:?}", row[0].as_str().unwrap()));
        }
    }
    let shown = wrong
        .iter()
        .take(25)
        .cloned()
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        wrong.is_empty(),
        "{} of {} differ:\n{shown}",
        wrong.len(),
        rows.len()
    );
    println!("{} sentences", rows.len());
}

#[test]
fn the_counts_of_the_exported_lists() {
    let p = PATTERNS.as_ref().unwrap();
    assert_eq!(
        (p.visa.len(), p.trip.len(), p.pay.len(), p.not_a_phone.len()),
        (8, 5, 1, 3)
    );
}

/// Without `u`, JavaScript's `i` does not take U+017F for an s, U+212A for a k or U+0131 for an i.
#[test]
fn the_long_s_and_the_kelvin_sign_are_no_ascii_letters() {
    let p = PATTERNS.as_ref().unwrap();
    assert_eq!(
        p.eno_address.replace("teacher.eno.vn/x?a=1\u{17f}", "eno"),
        "eno\u{17f}"
    );
    assert!(!p.handle.test(&Text::new("@\u{17f}\u{212a}")));
    assert!(p.handle.test(&Text::new("@sk")));
    assert!(!p.handle.test(&Text::new("@\u{131}\u{131}")));
    assert!(!edition_banned("ev\u{131}sa"));
}

/// The rules of other units, which are measured there.
const FREE: Outside<'static> = Outside {
    phone: &|_| false,
    contact: &|_| false,
    trust_claim: &|_| false,
    counsel_word: &|_| false,
};

/// A transcript is at most 1,000 characters (the turn route).
fn hostile(unit: &str) -> String {
    unit.chars().cycle().take(1_000).collect()
}

/// `regress` alone reads some texts in quadratic time or worse. The whole guard must take less time than it needs for the one worst
/// expression of the text; both are measured in the same run, so a busy computer slows both.
#[test]
fn hostile_text_takes_less_than_one_expression_took() {
    let p = PATTERNS.as_ref().unwrap();
    let guards = &contract().unwrap().guards;
    let timed = |run: &dyn Fn()| {
        run();
        let at = std::time::Instant::now();
        run();
        at.elapsed()
    };
    for (unit, worst) in [("a.", &guards.domain), ("a-", &guards.spoken_domain)] {
        let text = hostile(unit);
        let read = Text::new(&text);
        let worst = crate::i18n_index::alone(&worst.source, &worst.flags);
        let alone = timed(&|| assert!(!worst.test(&read)));
        let whole = timed(&|| {
            p.speakable(&FREE, &text, true);
        });
        println!("{unit:?}: one expression {alone:?}, the whole guard {whole:?}");
        assert!(whole < alone, "{unit:?}: {whole:?}, {alone:?}");
    }
}

/// Eight times the text may take about eight times as long, not 64 times.
#[test]
fn digit_words_are_read_in_one_pass() {
    let timed = |n: usize| {
        let text = "に".repeat(n);
        let took = (0..5).map(|_| {
            let at = std::time::Instant::now();
            assert_eq!(digitize(&text), text);
            at.elapsed()
        });
        took.min().unwrap()
    };
    let (short, long) = (timed(1_000), timed(8_000));
    println!("{short:?}, {long:?}");
    assert!(long < short * 30, "{short:?}, {long:?}");
}

/// Text that looks like a match again and again and is none: how often the slow engine is asked, not how long it takes.
#[test]
fn hostile_text_asks_the_slow_engine_seldom() {
    let p = PATTERNS.as_ref().unwrap();
    let asked = |run: &dyn Fn()| {
        let before = ASKED.get();
        run();
        ASKED.get() - before
    };
    for unit in HOSTILE {
        let text = hostile(unit);
        let said = asked(&|| {
            p.speakable(&FREE, &text, true);
        });
        let ask = asked(&|| {
            let _ = fixed_line_for(&text, SpokenLanguage::Vi);
            let _ = spoken_digits(&text);
        });
        println!("{unit:?}: speakable {said}, ask and digits {ask}");
        assert!(said < 20_000 && ask < 20_000, "{unit:?}: {said}, {ask}");
    }
}

pub(crate) const HOSTILE: [&str; 26] = [
    "0",
    "さん",
    "a",
    "a ",
    "に",
    "không ",
    "0 ",
    "零 ",
    "-",
    "a-",
    "i can book a ",
    "verified ",
    "đặt tour ",
    "visa ",
    "get my ",
    "ขาย",
    "a.",
    "@a ",
    "eno dot vn a-",
    "ce point com ",
    "a-a-a chấm coma ",
    "0.900.000.0 ",
    "người bán đặt tour cho anh ",
    "not a day one ",
    "need a new visas",
    "一二三签证",
];

/// The whole guard with the real rules of `phone.ts`, `publish-guard.ts` and `copy-rules.ts`.
#[test]
#[ignore = "needs copy_rules.rs of area-concierge-6"]
fn speakable_with_the_real_rules() {
    for row in rows() {
        let input = row[0].as_str().unwrap();
        assert_eq!(speakable(input, false), bit(&row, 10, 5), "{input:?}");
        assert_eq!(speakable(input, true), bit(&row, 10, 6), "{input:?}");
    }
}
