#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::cell::Cell;

use super::super::{contract, lexicon, lists, others, simplify, wrap};
use super::*;

thread_local! {
    /// How often `regress` was asked on this thread.
    pub(crate) static ASKED: Cell<usize> = const { Cell::new(0) };
}

/// `regress` alone, as it ran before there was a second engine.
pub(crate) fn alone(source: &str, flags: &str) -> Js {
    Js::class(source, flags).unwrap()
}

/// Every expression that is read through the second engine.
fn sources() -> Vec<(String, String)> {
    let (guards, i18n) = (&contract().unwrap().guards, &contract().unwrap().i18n);
    let one = [
        &guards.edition_banned,
        &guards.eno_address,
        &guards.web_address,
        &guards.domain,
        &guards.spoken_domain,
        &guards.handle,
        &guards.chat_id,
        &guards.digit_run,
        &guards.card,
        &i18n.teacher_words,
        &i18n.unspoken_visa,
        &i18n.spoken_address,
    ];
    let lists_of = [
        &guards.not_a_phone,
        &guards.visa_asks,
        &guards.trip_asks,
        &guards.pay_asks,
        &i18n.trust_claims,
    ];
    let mut all: Vec<_> = one
        .into_iter()
        .chain(lists_of.into_iter().flatten())
        .map(|s| (s.source.clone(), s.flags.clone()))
        .collect();
    let words = others().flat_map(|l| {
        let asks = [&l.asks.visa, &l.asks.trip, &l.asks.pay, &l.asks.card];
        asks.into_iter().chain([&l.speech_ban, &l.counsel_words])
    });
    let t2s = &lists().unwrap().t2s;
    for entry in words.flatten().chain(&lexicon().en_speech_ban) {
        let source = wrap(entry.boundary, &simplify(t2s, &entry.pattern));
        all.push((source, "u".to_owned()));
    }
    all
}

/// The committed sentences as the lists read them, or the whole recording when `CONCIERGE_ORACLE` names it.
fn texts() -> Vec<String> {
    let (text, step) = match std::env::var("CONCIERGE_ORACLE") {
        Ok(path) => (std::fs::read_to_string(path).unwrap(), 1),
        Err(_) => (
            [
                include_str!("../tests/fixtures/area-concierge-3-cases.jsonl"),
                include_str!("../tests/fixtures/area-concierge-3-tests.jsonl"),
                include_str!("../tests/fixtures/area-concierge-3-fuzz.jsonl"),
            ]
            .concat(),
            6,
        ),
    };
    let rows = text.split('\n').filter(|l| !l.is_empty()).step_by(step);
    rows.flat_map(|l| {
        let row: Vec<serde_json::Value> = serde_json::from_str(l).unwrap();
        [0, 1].map(|i| row[i].as_str().unwrap().to_owned())
    })
    .collect()
}

#[test]
fn both_engines_find_what_regress_finds_alone() {
    let texts: Vec<Text> = texts().iter().map(|t| Text::new(t)).collect();
    let sources = sources();
    assert!(sources.len() > 450, "{}", sources.len());
    let mut found = 0;
    for (source, flags) in &sources {
        let (js, alone) = (Js::new(source, flags).unwrap(), alone(source, flags));
        for text in &texts {
            let all = js.all(text);
            assert_eq!(all, alone.all(text), "/{source}/{flags} on {:?}", text.utf8);
            assert_eq!(js.test(text), !all.is_empty());
            found += all.len();
        }
        // Without a searcher nothing would ever be found, so it must be there for every expression.
        assert!(
            matches!(js.places.get(), Some(Some(_))),
            "/{source}/{flags}"
        );
    }
    assert!(found > 150, "{found}");
}

/// A list finds its places by the texts its expressions begin with: the same answer as each of them for itself.
#[test]
fn a_list_answers_as_its_expressions() {
    let texts: Vec<Text> = texts().iter().map(|t| Text::new(t)).collect();
    let l = lists().unwrap();
    let guards = &contract().unwrap().guards;
    let not_a_phone = List::from(&guards.not_a_phone).unwrap();
    let claims = super::super::trust_claims().unwrap();
    let mut found = 0;
    for list in [
        &l.ban,
        &l.counsel,
        &l.visa,
        &l.trip,
        &l.pay,
        &l.card,
        &not_a_phone,
        claims,
    ] {
        let holds = list.owners.iter().filter(|(_, begins)| !begins).count();
        println!(
            "{} expressions, {} signs, {holds} of them inside",
            list.len(),
            list.owners.len()
        );
        for text in &texts {
            let any = list.each.iter().any(|js| js.test(text));
            assert_eq!(list.test(text), any, "{:?}", text.utf8);
            found += usize::from(any);
        }
    }
    assert!(found > 50, "{found}");
}

#[test]
fn what_a_match_begins_with() {
    let found = |superset: &str, ignore_case: bool| {
        let signs = signs_of(superset, ignore_case)?;
        let mut all = signs.begins;
        all.extend(
            signs
                .holds
                .into_iter()
                .map(|text| [b"..", text.as_slice()].concat()),
        );
        let all = all.into_iter().map(|p| String::from_utf8(p).unwrap());
        Some(all.collect::<Vec<_>>())
    };
    let texts = |texts: &[&str]| Some(texts.iter().map(|t| (*t).to_owned()).collect::<Vec<_>>());
    assert_eq!(found("(?:my )?visas?", false), texts(&["my visa", "visa"]));
    assert_eq!(found("đ[^ ]*x", true), texts(&["Đ", "đ"]));
    assert_eq!(
        found("(?:a|an) ?[0-2]", false),
        texts(&[
            "a 0", "a 1", "a 2", "a0", "a1", "a2", "an 0", "an 1", "an 2", "an0", "an1", "an2"
        ])
    );
    assert_eq!(
        found("(?:ab)+c|abd|(?:x*|y)z", false),
        texts(&["ab", "x", "yz", "z"])
    );
    assert_eq!(
        found("international|internal", false),
        texts(&["internal", "international"])
    );
    assert_eq!(
        found("(?:in|out)ternational (?:a|b)", false),
        texts(&["international ", "outternational "])
    );
    assert_eq!(found("[^ ]*visa", false), texts(&["..visa"]));
    assert_eq!(
        found("(?:[^ ]+ a|b)(?:c|d)", false),
        texts(&["bc", "bd", ".. ac", ".. ad"])
    );
    assert_eq!(found("[^ ]*(?:a|)", false), None);
    assert_eq!(found("x?", false), None);
}

/// 1,000 characters of ordinary speech, no two words alike: no search may have to build thousands of states for it. Measured against
/// the one search for all of them that a list had before.
#[test]
fn a_list_reads_new_text_faster_than_one_search() {
    let ban = &lists().unwrap().ban;
    let supersets: Vec<&str> = ban
        .each
        .iter()
        .map(|js| js.superset.as_deref().unwrap())
        .collect();
    let one = meta::Builder::new()
        .configure(meta::Config::new().nfa_size_limit(None))
        .build_many(&supersets)
        .unwrap();
    let mut said = texts();
    said.retain(|t| !ban.test(&Text::new(t)));
    let free: Vec<Text> = said
        .chunks(5)
        .map(|t| Text::new(&t.join(" ")))
        .filter(|t| !ban.test(t))
        .take(6)
        .collect();
    assert!(free.len() > 3, "{}", free.len());
    let timed = |run: &dyn Fn(&Text)| {
        let at = std::time::Instant::now();
        free.iter().for_each(run);
        at.elapsed()
    };
    let list = timed(&|t| assert!(!ban.test(t)));
    let search = timed(&|t| {
        let _ = one.is_match(&t.utf8);
    });
    println!("the list {list:?}, one search {search:?}");
    assert!(list < search, "{list:?}, {search:?}");
}

#[test]
fn places_are_utf16_units() {
    let text = Text::new("đ🙂 visa 🙂visa");
    assert_eq!(Js::new("visa", "").unwrap().all(&text), [4..8, 11..15]);
    assert_eq!(
        Js::new("(?<!🙂)visa", "u").unwrap().all(&text).first(),
        Some(&(4..8))
    );
    let gone = Js::new("(?<=🙂)visa", "u").unwrap().replace_all(text, "-");
    assert_eq!(gone.into_string(), "đ🙂 visa 🙂-");
}

/// A price that never comes: the slow engine would read the digits left from every one of them.
#[test]
fn digits_without_a_currency_ask_nothing() {
    let js = Js::new(r"\d+(?=\s?đ)", "u").unwrap();
    let before = ASKED.get();
    assert!(!js.test(&Text::new(&"0".repeat(1_000))));
    assert_eq!(ASKED.get(), before);
    assert_eq!(js.all(&Text::new("0 12 đ 3đ")), [2..4, 7..8]);
}

/// With `u` U+017F is an s and U+0131 still no i, as in TypeScript.
#[test]
fn odd_letters_with_and_without_the_flag_u() {
    let found = |flags: &str| {
        let js = Js::new("is", flags).unwrap();
        ["IS", "i\u{17f}", "\u{131}s"].map(|t| js.test(&Text::new(t)))
    };
    assert_eq!(found("i"), [true, false, false]);
    assert_eq!(found("iu"), [true, true, false]);
}

#[test]
fn the_wider_expression() {
    for (source, flags, wider) in [
        (
            r"(?<![^ ])(?:visa(?! (?:a|[)])))\b",
            "u",
            r"(?:visa)(?-u:\b)",
        ),
        (
            r"([.,])\d{3}(?:\1\w)*",
            "g",
            r"([.,])[0-9]{3}(?:(?s:.)*[0-9A-Za-z_])*",
        ),
        (r"\bđ(?!\p{L})[\p{L}\p{M}]\p{L}+", "iu", "đ[^ ][^ ]+"),
        (
            r"\d+(?=\s?(?:₫|đ(?!\p{L})))",
            "u",
            &format!("[0-9]+(?:[{SPACE}]?(?:₫|đ))"),
        ),
        (r"(?:x(?=y))", "u", "(?:x)"),
        (r"[^][^ ]{0,3}[\d&[]\/", "u", r"(?s:.)[^ ]{0,3}[0-9\&\[]\/"),
    ] {
        assert_eq!(superset(source, flags).as_deref(), Some(wider));
    }
    assert_eq!(superset(r"\Bvisa", ""), None);
    assert_eq!(superset(r"(?=visa", ""), None);
    assert!(Js::new(r"\Bvisa", "").is_none());
}
