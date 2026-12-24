//! Every function against what Bun answered (`fixtures/*.jsonl`, written by `scripts/fixtures/js-compat/record.sh`).
//! `JS_COMPAT_FIXTURES=<folder>` reads the 100,000-input recording instead.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::LazyLock;

use js_compat::intl::{Locale, Zone};
use js_compat::order::{Collation, LocaleOrder};
use js_compat::{base64, date, intl, json, number, order, text, url};
use serde_json::{Value, json};

/// `date::parse` says so when it does not read a form, instead of answering.
const DECLINED: &str = "declined";

type Answer = fn(&[Value]) -> Value;

fn n(v: &Value) -> f64 {
    v.as_f64()
        .unwrap_or_else(|| match v["num"].as_str().expect("a number") {
            "NaN" => f64::NAN,
            "Infinity" => f64::INFINITY,
            "-Infinity" => f64::NEG_INFINITY,
            "-0" => -0.0,
            other => panic!("{other}"),
        })
}
fn s(v: &Value) -> &str {
    v.as_str().expect("text")
}
fn int<T: TryFrom<i64>>(v: &Value) -> T {
    T::try_from(v.as_i64().expect("a whole number"))
        .ok()
        .expect("in range")
}
fn num(x: f64) -> Value {
    if x.is_nan() {
        json!({ "num": "NaN" })
    } else if x.is_infinite() {
        json!({ "num": if x > 0.0 { "Infinity" } else { "-Infinity" } })
    } else if x == 0.0 && x.is_sign_negative() {
        json!({ "num": "-0" })
    } else {
        json!(x)
    }
}
fn or_throws(v: Option<impl Into<Value>>) -> Value {
    v.map_or_else(|| json!({ "throws": true }), Into::into)
}
fn collate(which: &LazyLock<LocaleOrder>, a: &[Value]) -> Value {
    num(f64::from(which.compare(s(&a[0]), s(&a[1])) as i8))
}
static DEFAULT: LazyLock<LocaleOrder> =
    LazyLock::new(|| LocaleOrder::new(Collation::Default).unwrap());
static VIETNAMESE: LazyLock<LocaleOrder> =
    LazyLock::new(|| LocaleOrder::new(Collation::Vietnamese).unwrap());
static NUMERIC: LazyLock<LocaleOrder> =
    LazyLock::new(|| LocaleOrder::new(Collation::Numeric).unwrap());

const FUNCTIONS: &[(&str, Answer)] = &[
    ("number_to_string", |a| number::to_string(n(&a[0])).into()),
    ("math_round", |a| num(number::round(n(&a[0])))),
    ("to_fixed", |a| {
        number::to_fixed(n(&a[0]), int(&a[1])).into()
    }),
    ("to_precision", |a| {
        number::to_precision(n(&a[0]), int(&a[1])).into()
    }),
    ("integer_to_radix", |a| {
        number::integer_to_radix(int(&a[0]), int(&a[1])).into()
    }),
    ("number_from_string", |a| num(number::from_text(s(&a[0])))),
    ("parse_float", |a| num(number::parse_float(s(&a[0])))),
    ("parse_int", |a| num(number::parse_int(s(&a[0]), Some(10)))),
    ("parse_int_auto", |a| num(number::parse_int(s(&a[0]), None))),
    ("parse_int_hex", |a| {
        num(number::parse_int(s(&a[0]), Some(16)))
    }),
    ("json_stringify", |a| {
        or_throws(
            json::parse(s(&a[0]))
                .ok()
                .map(|v| json::stringify(&v).unwrap()),
        )
    }),
    ("json_stringify_pretty", |a| {
        or_throws(
            json::parse(s(&a[0]))
                .ok()
                .map(|v| json::stringify_pretty(&v).unwrap()),
        )
    }),
    ("json_quote", |a| json::stringify(s(&a[0])).unwrap().into()),
    ("utf16_len", |a| text::utf16_len(s(&a[0])).into()),
    ("utf16_slice", |a| {
        text::utf16_slice(
            s(&a[0]),
            int(&a[1]),
            a[2].as_i64().map(|end| isize::try_from(end).unwrap()),
        )
        .into()
    }),
    ("trim", |a| text::trim(s(&a[0])).into()),
    ("trim_start", |a| text::trim_start(s(&a[0])).into()),
    ("trim_end", |a| text::trim_end(s(&a[0])).into()),
    ("is_space", |a| {
        text::is_space(s(&a[0]).chars().next().unwrap()).into()
    }),
    ("to_lower_case", |a| text::to_lower_case(s(&a[0])).into()),
    ("to_upper_case", |a| text::to_upper_case(s(&a[0])).into()),
    ("normalize_nfc", |a| text::nfc(s(&a[0])).into()),
    ("normalize_nfd", |a| text::nfd(s(&a[0])).into()),
    ("normalize_nfkc", |a| text::nfkc(s(&a[0])).into()),
    ("normalize_nfkd", |a| text::nfkd(s(&a[0])).into()),
    ("date_parse", |a| {
        date::parse(s(&a[0])).map_or_else(|_| json!(DECLINED), num)
    }),
    ("to_iso_string", |a| {
        or_throws(date::to_iso_string(n(&a[0])))
    }),
    ("date_utc", |a| {
        num(date::utc(
            n(&a[0]),
            n(&a[1]),
            n(&a[2]),
            n(&a[3]),
            n(&a[4]),
            n(&a[5]),
            n(&a[6]),
        ))
    }),
    ("utc_fields", |a| {
        let f = date::utc_fields(n(&a[0])).unwrap();
        json!([
            f.year, f.month, f.day, f.weekday, f.hour, f.minute, f.second, f.ms
        ])
    }),
    ("encode_uri_component", |a| {
        url::encode_component(s(&a[0])).into()
    }),
    ("encode_uri", |a| url::encode_uri(s(&a[0])).into()),
    ("decode_uri_component", |a| {
        or_throws(url::decode_component(s(&a[0])))
    }),
    ("query_stringify", |a| {
        let pairs: Vec<_> = a[0]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| (s(&p[0]), s(&p[1])))
            .collect();
        url::stringify_query(&pairs).into()
    }),
    ("query_parse", |a| json!(url::parse_query(s(&a[0])))),
    ("base64_encode", |a| {
        base64::encode(s(&a[0]).as_bytes()).into()
    }),
    ("base64url_encode", |a| {
        base64::encode_url(s(&a[0]).as_bytes()).into()
    }),
    ("base64_decode", |a| base64::decode_lenient(s(&a[0])).into()),
    ("base64url_decode", |a| {
        base64::decode_lenient(s(&a[0])).into()
    }),
    ("default_sort", |a| {
        let mut list: Vec<_> = a[0].as_array().unwrap().iter().map(s).collect();
        list.sort_by(|x, y| order::compare_utf16(x, y));
        json!(list)
    }),
    ("locale_compare", |a| collate(&DEFAULT, a)),
    ("locale_compare_vi", |a| collate(&VIETNAMESE, a)),
    ("locale_compare_numeric", |a| collate(&NUMERIC, a)),
    ("format_number_en", |a| {
        intl::format_number(n(&a[0]), Locale::En, int(&a[1]), int(&a[2])).into()
    }),
    ("format_number_vi", |a| {
        intl::format_number(n(&a[0]), Locale::Vi, int(&a[1]), int(&a[2])).into()
    }),
    ("format_usd_en", |a| {
        intl::format_usd(n(&a[0]), Locale::En).into()
    }),
    ("format_usd_vi", |a| {
        intl::format_usd(n(&a[0]), Locale::Vi).into()
    }),
    ("iso_day_vietnam", |a| {
        or_throws(intl::iso_day(n(&a[0]), Zone::Vietnam))
    }),
    ("long_date_en", |a| {
        or_throws(intl::long_date(n(&a[0]), Locale::En, Zone::Vietnam))
    }),
    ("long_date_vi", |a| {
        or_throws(intl::long_date(n(&a[0]), Locale::Vi, Zone::Vietnam))
    }),
    ("short_date_en", |a| {
        or_throws(intl::short_date(n(&a[0]), Locale::En, Zone::Utc))
    }),
    ("short_date_vi", |a| {
        or_throws(intl::short_date(n(&a[0]), Locale::Vi, Zone::Utc))
    }),
    ("padded_date_en", |a| {
        or_throws(intl::padded_date(n(&a[0]), Zone::Vietnam))
    }),
    ("numeric_date_en", |a| {
        or_throws(intl::numeric_date(n(&a[0]), Locale::En, Zone::Utc))
    }),
    ("numeric_date_vi", |a| {
        or_throws(intl::numeric_date(n(&a[0]), Locale::Vi, Zone::Utc))
    }),
    ("minute_stamp_en", |a| {
        or_throws(intl::minute_stamp(n(&a[0]), Zone::Vietnam))
    }),
];

fn folder() -> PathBuf {
    std::env::var_os("JS_COMPAT_FIXTURES").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures"),
        PathBuf::from,
    )
}

fn cases(name: &str) -> Vec<(Vec<Value>, Value)> {
    let path = folder().join(format!("{name}.jsonl"));
    let body = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    // `split`, not `lines`: a line may hold a bare U+0085 or U+2028, and only \n ends one.
    body.split('\n')
        .skip(1)
        .filter(|line| !line.is_empty())
        .map(|line| {
            let mut pair: Vec<Value> = serde_json::from_str(line).unwrap();
            let answer = pair.pop().unwrap();
            (pair[0].as_array().unwrap().clone(), answer)
        })
        .collect()
}

/// Whole numbers and doubles are one type in JavaScript.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same(x, y))
        }
        _ => a == b,
    }
}

/// Bun orders Chinese characters by radical and stroke, the collation tables here by code point (README, "Deliberate differences").
fn known(name: &str, input: &[Value]) -> bool {
    let han = |v: &Value| {
        s(v).chars().any(|c| matches!(c, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{3ffff}'))
    };
    name.starts_with("locale_compare") && input.iter().all(han)
}

fn mismatches(answer: Answer, cases: &[(Vec<Value>, Value)]) -> Vec<String> {
    let differ = cases.iter().filter_map(|(input, expected)| {
        let got = answer(input);
        (got != DECLINED && !same(&got, expected))
            .then(|| format!("{} => {got}, Bun {expected}", json!(input)))
    });
    differ.collect()
}

#[test]
fn every_function_answers_as_bun_did() {
    let mut wrong = BTreeMap::new();
    for (name, answer) in FUNCTIONS {
        let (excused, cases): (Vec<_>, Vec<_>) = cases(name)
            .into_iter()
            .partition(|(input, _)| known(name, input));
        assert!(
            cases.len() >= 60,
            "{name} has only {} recorded cases",
            cases.len()
        );
        let differ = mismatches(*answer, &cases);
        let declined = cases
            .iter()
            .filter(|(input, _)| answer(input) == DECLINED)
            .count();
        println!(
            "{name:<24} {:>7} cases {:>5} mismatches {declined:>5} declined {:>5} known differences",
            cases.len(),
            differ.len(),
            mismatches(*answer, &excused).len()
        );
        assert!(
            declined == 0 || (*name == "date_parse" && declined * 5 < cases.len()),
            "{name} declined {declined}"
        );
        if !differ.is_empty() {
            wrong.insert(*name, differ.into_iter().take(12).collect::<Vec<_>>());
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn every_recording_is_tested() {
    let recorded: BTreeSet<_> = std::fs::read_dir(folder())
        .unwrap()
        .map(|f| {
            f.unwrap()
                .path()
                .file_stem()
                .unwrap()
                .to_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    let tested: BTreeSet<_> = FUNCTIONS
        .iter()
        .map(|(name, _)| (*name).to_owned())
        .collect();
    assert_eq!(recorded, tested);
}

/// The plain Rust way to write each of these is wrong, and the recording says so: a proof that the cases above can fail.
#[test]
fn the_plain_rust_versions_are_caught() {
    let plain: &[(&str, Answer)] = &[
        ("number_to_string", |a| n(&a[0]).to_string().into()),
        ("math_round", |a| num(n(&a[0]).round())),
        ("to_fixed", |a| {
            format!("{:.*}", int::<usize>(&a[1]), n(&a[0])).into()
        }),
        ("number_from_string", |a| {
            num(s(&a[0]).trim().parse().unwrap_or(f64::NAN))
        }),
        ("parse_int", |a| {
            num(s(&a[0])
                .trim()
                .parse::<i64>()
                .map_or(f64::NAN, |x| f64::from(i32::try_from(x).unwrap_or(0))))
        }),
        ("json_stringify", |a| {
            or_throws(
                serde_json::from_str::<Value>(s(&a[0]))
                    .ok()
                    .map(|v| v.to_string()),
            )
        }),
        ("utf16_len", |a| s(&a[0]).len().into()),
        ("utf16_slice", |a| {
            s(&a[0])
                .chars()
                .skip(int::<i64>(&a[1]).max(0).unsigned_abs().try_into().unwrap())
                .collect::<String>()
                .into()
        }),
        ("trim", |a| s(&a[0]).trim().into()),
        ("is_space", |a| {
            s(&a[0]).chars().all(char::is_whitespace).into()
        }),
        ("to_lower_case", |a| s(&a[0]).to_ascii_lowercase().into()),
        ("normalize_nfkc", |a| text::nfc(s(&a[0])).into()),
        ("encode_uri_component", |a| url::encode_uri(s(&a[0])).into()),
        ("base64_encode", |a| {
            base64::encode_url(s(&a[0]).as_bytes()).into()
        }),
        ("default_sort", |a| {
            let mut list: Vec<_> = a[0].as_array().unwrap().iter().map(s).collect();
            list.sort();
            json!(list)
        }),
        ("locale_compare", |a| {
            num(f64::from(s(&a[0]).cmp(s(&a[1])) as i8))
        }),
        ("locale_compare_vi", |a| collate(&DEFAULT, a)),
        ("locale_compare_numeric", |a| collate(&DEFAULT, a)),
        ("format_number_en", |a| {
            number::to_fixed(n(&a[0]), int(&a[2])).into()
        }),
        ("format_number_vi", |a| {
            intl::format_number(n(&a[0]), Locale::En, int(&a[1]), int(&a[2])).into()
        }),
        ("iso_day_vietnam", |a| {
            or_throws(intl::iso_day(n(&a[0]), Zone::Utc))
        }),
    ];
    for (name, answer) in plain {
        assert!(
            !mismatches(*answer, &cases(name)).is_empty(),
            "no recorded case tells {name} from plain Rust"
        );
    }
}

#[test]
fn an_unread_date_format_is_an_error_not_a_wrong_date() {
    for loose in [
        "12",
        "Dec 25, 2026",
        "25 Dec 2026",
        "2026/12/25",
        "2026 10:00",
        "2026-12 10:00",
        "2092-07-10T00:09:46.0245600114Z",
        "2085-12-09 20:41:46-73",
        "0050-01-11 10:57:10+00:00",
        "2026-1-5",
        " 2026-12-25",
    ] {
        assert_eq!(date::parse(loose), Err(date::UnknownDateFormat), "{loose}");
    }
}

#[test]
fn a_whole_float_of_either_width_prints_without_a_point() {
    assert_eq!(
        json::stringify(&(12_000_000.0_f64, 12_000_000.0_f32, 0.1_f32, f64::NAN)).unwrap(),
        "[12000000,12000000,0.1,null]"
    );
    assert_eq!(json::stringify_pretty(&[2.0_f32]).unwrap(), "[\n  2\n]");
}

#[test]
fn radix_zero_is_no_radix() {
    assert_eq!(
        (
            number::parse_int("5", Some(0)),
            number::parse_int("0x1f", Some(0))
        ),
        (5.0, 31.0)
    );
}
