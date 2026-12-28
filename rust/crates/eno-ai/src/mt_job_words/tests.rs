//! Expected values are what src/lib/mt-job-words.ts answered (`oracle/record.ts`).
//!
//! `wrong_language` asks `eno_base::detect_lang` (shared:lib#9) for some answers: those are ignored until it is written, and were run
//! with that unit's file. The whole recording: gunzip `oracle/full/*.jsonl.gz`, then `MT_WORDS_FULL=<that folder>` with `--release`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use serde_json::{Value, json};

use super::*;

const WORDS: [&str; 2] = [
    include_str!("../../tests/fixtures/mt-words-words-0.jsonl"),
    include_str!("../../tests/fixtures/mt-words-words-1.jsonl"),
];
const LANG: [&str; 2] = [
    include_str!("../../tests/fixtures/mt-words-lang-0.jsonl"),
    include_str!("../../tests/fixtures/mt-words-lang-1.jsonl"),
];
/// The six of `NEW_LATIN`, in the order of `NEW_LISTING_LANGS`.
const LATIN: [NewLang; 6] = [
    NewLang::Fil,
    NewLang::Id,
    NewLang::De,
    NewLang::Pl,
    NewLang::Es,
    NewLang::Tr,
];

fn s(v: &Value) -> &str {
    v.as_str().unwrap()
}

fn bits(all: impl IntoIterator<Item = bool>) -> String {
    all.into_iter().map(|b| if b { '1' } else { '0' }).collect()
}

fn number(n: f64) -> Value {
    if n.is_nan() { json!("NaN") } else { json!(n) }
}

/// The byte of `text` at a UTF-16 index.
fn byte_at(text: &str, units: u64) -> usize {
    let mut seen = 0;
    for (i, c) in text.char_indices() {
        if seen >= units {
            return i;
        }
        seen += c.len_utf16() as u64;
    }
    text.len()
}

fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
        }
        _ => a == b,
    }
}

fn check_words(case: &Value) {
    let l = NewLang::parse(s(&case["l"])).unwrap();
    let t = s(&case["t"]);
    let at = || format!("{} {t:?}", l.code());
    let c = bits(currencies(l).iter().map(|f| f.matches(t)));
    assert_eq!(c, s(&case["c"]), "currencies {}", at());
    let f = bits(forbidden(l).iter().map(|(_, p)| p.test(t)));
    assert_eq!(f, s(&case["f"]), "forbidden {}", at());
    let both = bits([permit_source(t), register_source(t)]);
    assert_eq!(both, s(&case["s"]), "sources {}", at());
    for tail in case["u"].as_array().unwrap() {
        let rest = &t[byte_at(t, tail[0].as_u64().unwrap())..];
        let got = read_unit(l, rest).map_or(Value::Null, |u| json!([number(u.mult), u.len]));
        assert!(
            same(&got, &tail[1]),
            "read {l:?} {rest:?}: {got} {}",
            tail[1]
        );
    }
    for head in case["h"].as_array().unwrap() {
        let before = &t[..byte_at(t, head[0].as_u64().unwrap())];
        let got = unit_first(l, before).map_or(Value::Null, number);
        assert!(same(&got, &head[1]), "first {l:?} {before:?}: {got}");
    }
    let or_same = |key: &str| case.get(key).map_or(t, s);
    assert_eq!(bare_letters(t, l), or_same("b"), "bare {}", at());
    assert_eq!(blank_card(t), or_same("k"), "card {}", at());
    assert_eq!(latin_messengers(t), or_same("m"), "messengers {}", at());
}

/// Returns how many answers of `wrong_language` were compared.
fn check_lang(case: &Value, with_detection: bool) -> usize {
    let (a, o) = (s(&case["a"]), s(&case["o"]));
    let i = bits(LATIN.map(|l| in_latin(o, l)));
    assert_eq!(i, s(&case["i"]), "in_latin {o:?}");
    let z = bits([HanTarget::Hans, HanTarget::Hant].map(|t| other_chinese(a, o, t)));
    assert_eq!(z, s(&case["z"]), "other_chinese {a:?} {o:?}");
    let mut compared = 0;
    for (l, want) in NEW_LISTING_LANGS
        .into_iter()
        .zip(case["w"].as_array().unwrap())
    {
        // Before the first question to the detection: not Latin, or other letters.
        if with_detection || !l.is_latin() || want == "not in the target script" {
            let got = wrong_language(a, o, l);
            assert_eq!(json!(got), *want, "wrong_language {l:?} {a:?} {o:?}");
            compared += 1;
        }
    }
    compared
}

fn lines(text: &str) -> impl Iterator<Item = Value> {
    text.lines()
        .filter(|l| !l.is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
}

#[test]
fn every_pattern_compiles() {
    let d = DATA.as_ref().expect("rust/contract/mt-words.json loads");
    assert_eq!(d.langs.len(), 12);
    assert_eq!(d.common.len(), 6);
    assert!(d.han_simplified.len() > 2000 && d.han_traditional.len() > 7000);
    let mut patterns = vec![
        d.unclear,
        d.register_source,
        d.card,
        d.word,
        d.letter,
        d.han,
        d.latin,
        d.capital,
        d.mark,
    ];
    patterns.extend(&d.permit_source);
    patterns.extend(d.messengers.iter().map(|m| m.0));
    for t in &d.langs {
        patterns.extend([t.one, t.next]);
        patterns.extend(t.unit_first);
        patterns.extend(t.unit_first_table.iter().map(|x| x.0));
        patterns.extend(t.forbidden.iter().map(|x| x.1));
        for matcher in t.currencies.iter().flat_map(|f| &f.any) {
            match matcher {
                Matcher::One(re) => patterns.push(*re),
                Matcher::After { alone, full } => patterns.extend([*alone, *full]),
            }
        }
    }
    for p in patterns {
        assert!(p.0.regex().is_some(), "{p:?}");
    }
}

#[test]
fn amounts_currencies_and_wording_as_typescript() {
    let mut cases = 0;
    for case in WORDS.iter().flat_map(|f| lines(f)) {
        check_words(&case);
        cases += 1;
    }
    assert!(cases >= 500, "{cases}");
}

#[test]
fn letters_as_typescript() {
    let (mut cases, mut compared) = (0, 0);
    for case in LANG.iter().flat_map(|f| lines(f)) {
        compared += check_lang(&case, false);
        cases += 1;
    }
    assert!(cases >= 500 && compared >= 3000, "{cases} {compared}");
}

#[test]
fn the_language_of_an_answer_as_typescript() {
    for case in LANG.iter().flat_map(|f| lines(f)) {
        check_lang(&case, true);
    }
}

#[test]
#[ignore = "needs the full recording"]
fn the_full_recording() {
    let dir = std::env::var("MT_WORDS_FULL").expect("MT_WORDS_FULL");
    let read = |name: &str| std::fs::read_to_string(format!("{dir}/{name}.jsonl")).unwrap();
    let mut n = (0, 0);
    let mut failed = Vec::new();
    let mut note = |r: std::thread::Result<()>, case: &Value| {
        if r.is_err() && failed.len() < 20 {
            failed.push(case.to_string());
        }
    };
    for case in lines(&read("words")) {
        note(std::panic::catch_unwind(|| check_words(&case)), &case);
        n.0 += 1;
    }
    for case in lines(&read("lang")) {
        let run = || {
            check_lang(&case, true);
        };
        note(std::panic::catch_unwind(run), &case);
        n.1 += 1;
    }
    println!("{n:?}");
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn codes() {
    for l in NEW_LISTING_LANGS {
        assert_eq!(NewLang::parse(l.code()), Some(l));
        assert_eq!(NEW_LISTING_LANGS[l as usize], l);
    }
    assert_eq!(NewLang::parse("en"), None);
    assert_eq!(
        LATIN,
        NEW_LISTING_LANGS
            .into_iter()
            .filter(|l| l.is_latin())
            .collect::<Vec<_>>()[..]
    );
}

/// Where the time goes (decision 28): `-- --ignored how_long --nocapture`, best with `--release`.
#[test]
#[ignore = "a measurement"]
fn how_long() {
    use std::time::Instant;
    let start = Instant::now();
    let d = DATA.as_ref().unwrap();
    println!("load {:?}", start.elapsed());
    let text = "Cho thue can ho 2 phong ngu, 8,000,000 VND a month, won rupee dollar 8 juta 0901 234 567. ".repeat(20);
    for l in NEW_LISTING_LANGS {
        let start = Instant::now();
        for family in currencies(l) {
            std::hint::black_box(family.matches("x"));
        }
        for (_, p) in forbidden(l) {
            std::hint::black_box(p.test("x"));
        }
        std::hint::black_box((read_unit(l, "x"), unit_first(l, "x")));
        let compiled = start.elapsed();
        let start = Instant::now();
        for family in currencies(l) {
            std::hint::black_box(family.matches(&text));
        }
        let money = start.elapsed();
        let start = Instant::now();
        for (_, p) in forbidden(l) {
            std::hint::black_box(p.test(&text));
        }
        let wording = start.elapsed();
        let start = Instant::now();
        let long = "8 ".repeat(5000);
        for i in (0..long.len()).step_by(2) {
            std::hint::black_box(read_unit(l, &long[i + 1..]));
        }
        println!(
            "{l:?}: compile {compiled:?}, {} B: currencies {money:?}, wording {wording:?}; 5000 amounts {:?}",
            text.len(),
            start.elapsed()
        );
    }
    let start = Instant::now();
    std::hint::black_box((
        permit_source(&text),
        register_source(&text),
        blank_card(&text),
        latin_messengers(&text),
    ));
    println!(
        "sources, card, messengers {:?}; {}",
        start.elapsed(),
        d.langs.len()
    );
}
