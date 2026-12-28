//! `src/lib/new-home-lines.ts`; unit `shared:lib#33`, note `shared-lib-33.md`.
//!
//! NEW TVs AND HEADPHONES FROM CellphoneS: A FIXED LIST. `from` is the feed's price on 2026-12-24, for the typo guard only, never shown.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use js_compat::number::round;
use js_compat::text::is_space;
use regress::Regex;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tv {
    pub brand: &'static str,
    pub name: &'static str,
    pub model: &'static str,
    pub from: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ears {
    Over,
    Buds,
    Open,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Headphones {
    pub brand: &'static str,
    pub name: &'static str,
    pub model: &'static str,
    /// As CellphoneS spells it, when that is not `model`.
    pub shop: Option<&'static str>,
    pub ears: Ears,
    pub from: i64,
}

const fn tv(brand: &'static str, name: &'static str, model: &'static str, from: i64) -> Tv {
    Tv {
        brand,
        name,
        model,
        from,
    }
}

pub const TV_LINES: [Tv; 42] = [
    tv("samsung", "Samsung", "43M1EH", 10_790_000),
    tv("samsung", "Samsung", "55Q6FA", 9_890_000),
    tv("samsung", "Samsung", "55U8500H", 11_390_000),
    tv("samsung", "Samsung", "55QN70F", 13_490_000),
    tv("samsung", "Samsung", "55M1EH", 14_690_000),
    tv("samsung", "Samsung", "55M8EH", 16_690_000),
    tv("samsung", "Samsung", "55QN70H", 17_990_000),
    tv("samsung", "Samsung", "55LS03H", 20_990_000),
    tv("samsung", "Samsung", "55QN80H", 21_490_000),
    tv("samsung", "Samsung", "55S90F", 24_990_000),
    tv("samsung", "Samsung", "65Q6FA", 12_990_000),
    tv("samsung", "Samsung", "65M77H", 16_590_000),
    tv("samsung", "Samsung", "65M8EH", 19_690_000),
    tv("samsung", "Samsung", "65QN80H", 25_490_000),
    tv("lg", "LG", "43UA8450PSA", 8_199_000),
    tv("lg", "LG", "43NU855BPSA", 9_199_000),
    tv("lg", "LG", "43QNED80BSA", 10_590_000),
    tv("lg", "LG", "55QNED70ASA", 10_880_000),
    tv("lg", "LG", "55NU855BPSA", 11_290_000),
    tv("lg", "LG", "55QNED80ASA", 12_999_000),
    tv("lg", "LG", "55QNED86BSA", 17_699_000),
    tv("lg", "LG", "OLED55B6PSA", 25_190_000),
    tv("lg", "LG", "65NU805BPSB", 13_890_000),
    tv("lg", "LG", "65QNED81BSA", 16_090_000),
    tv("sony", "Sony", "K-43S30", 13_690_000),
    tv("sony", "Sony", "K-55S30", 15_990_000),
    tv("sony", "Sony", "K-55S20M2", 16_890_000),
    tv("sony", "Sony", "K-65S20M2", 22_190_000),
    tv("sony", "Sony", "K-55XR50", 34_490_000),
    tv("tcl", "TCL", "55T6D", 10_990_000),
    tv("tcl", "TCL", "55A400 Pro", 21_990_000),
    tv("tcl", "TCL", "65P69K", 10_990_000),
    tv("tcl", "TCL", "65P7K", 12_699_000),
    tv("tcl", "TCL", "65T6D", 13_390_000),
    tv("tcl", "TCL", "65A400 Pro", 24_990_000),
    tv("coocaa", "Coocaa", "55V75", 8_290_000),
    tv("coocaa", "Coocaa", "55Y79SE", 8_890_000),
    tv("coocaa", "Coocaa", "65Y84", 11_890_000),
    tv("coocaa", "Coocaa", "65V75", 14_990_000),
    tv("aqua", "Aqua", "AQT43S800UX", 6_290_000),
    tv("aqua", "Aqua", "AQT55K85FUX", 9_990_000),
    tv("aqua", "Aqua", "AQT55S800UX", 10_990_000),
];

const fn hp(
    brand: &'static str,
    name: &'static str,
    ears: Ears,
    model: &'static str,
    from: i64,
) -> Headphones {
    Headphones {
        brand,
        name,
        model,
        shop: None,
        ears,
        from,
    }
}

pub const HEADPHONE_LINES: [Headphones; 29] = [
    hp("sony", "Sony", Ears::Over, "WH-1000XM5", 6_490_000),
    hp("sony", "Sony", Ears::Over, "WH-ULT900N", 3_350_000),
    hp("sony", "Sony", Ears::Over, "WH-CH730N", 2_790_000),
    hp("sony", "Sony", Ears::Over, "WH-CH530", 1_090_000),
    hp("sony", "Sony", Ears::Over, "WH-CH520", 890_000),
    hp("sony", "Sony", Ears::Over, "INZONE H5", 2_490_000),
    hp("sony", "Sony", Ears::Buds, "WF-1000XM6", 7_490_000),
    hp("sony", "Sony", Ears::Buds, "WF-1000XM5", 4_990_000),
    hp("sony", "Sony", Ears::Buds, "WF-C710N", 1_890_000),
    hp("sony", "Sony", Ears::Buds, "LinkBuds Fit", 2_990_000),
    hp("sony", "Sony", Ears::Open, "LinkBuds Open", 2_890_000),
    hp("jbl", "JBL", Ears::Over, "Tour One M3", 7_520_000),
    hp("jbl", "JBL", Ears::Over, "Live 680NC", 2_690_000),
    hp("jbl", "JBL", Ears::Over, "Live 670NC", 2_260_000),
    hp("jbl", "JBL", Ears::Over, "Tune 680NC", 2_250_000),
    hp("jbl", "JBL", Ears::Over, "Tune 520BT", 820_000),
    hp("jbl", "JBL", Ears::Buds, "Live Beam 4", 4_790_000),
    hp("jbl", "JBL", Ears::Buds, "Live Beam 3", 3_290_000),
    hp("jbl", "JBL", Ears::Buds, "Wave Beam 2", 1_250_000),
    hp("jbl", "JBL", Ears::Open, "Sense Pro", 3_990_000),
    hp("jbl", "JBL", Ears::Open, "Soundgear Clips", 2_990_000),
    hp("marshall", "Marshall", Ears::Over, "Major 5", 3_100_000),
    hp("marshall", "Marshall", Ears::Over, "Major 4", 2_190_000),
    Headphones {
        brand: "marshall",
        name: "Marshall",
        model: "Milton ANC",
        shop: Some("Milton A.N.C"),
        ears: Ears::Over,
        from: 3_990_000,
    },
    hp(
        "marshall",
        "Marshall",
        Ears::Buds,
        "Motif II ANC",
        5_400_000,
    ),
    hp("marshall", "Marshall", Ears::Buds, "Minor IV", 2_390_000),
    hp("bose", "Bose", Ears::Over, "QuietComfort Ultra", 7_770_000),
    hp(
        "bose",
        "Bose",
        Ears::Buds,
        "QuietComfort Ultra Earbuds 2",
        7_490_000,
    ),
    hp("bose", "Bose", Ears::Open, "Ultra Open Earbuds", 5_490_000),
];

/// The characters a pattern would read as its own are escaped; a run of spaces becomes `\s+`.
fn esc(s: &str) -> String {
    let mut out = String::new();
    let mut in_space = false;
    for c in s.chars() {
        if is_space(c) {
            if !in_space {
                out.push_str(r"\s+");
            }
            in_space = true;
            continue;
        }
        in_space = false;
        if r".*+?^${}()|[]\".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// A TV by its first word, 4K and a size named, the exact code in brackets at the end. `None` only if the pattern does not compile.
#[must_use]
pub fn tv_test(l: &Tv) -> Option<Regex> {
    let source = format!(
        r"^(?=.*\s4K\s)(?=.*\d{{2}}\s*inch)(?:google|smart)\s+tivi\s+{}\s.*\({}\)$",
        esc(l.name),
        esc(l.model)
    );
    Regex::with_flags(&source, "iu").ok()
}

/// Headphones by the first words, the brand, and the model ENDING the name but for a code in brackets.
#[must_use]
pub fn headphone_test(l: &Headphones) -> Option<Regex> {
    let source = format!(
        r"^tai\s+nghe\s(?:.*\s)?{}\s(?:.*\s)?{}(?:\s+\((?!gen)[a-z]{{2,}}-?[a-z]*\d+[a-z]*\))?$",
        esc(l.name),
        esc(l.shop.unwrap_or(l.model))
    );
    Regex::with_flags(&source, "iu").ok()
}

/// The picture's width and height in whole cm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenCm {
    pub w: f64,
    pub h: f64,
}

/// Diagonal inches to the picture's size. Every TV here is 16:9.
#[must_use]
pub fn screen_cm(inches: u32) -> ScreenCm {
    let per = (f64::from(inches) * 2.54) / 16f64.hypot(9.0);
    ScreenCm {
        w: round(per * 16.0),
        h: round(per * 9.0),
    }
}

/// What CellphoneS' own TV name states: size, panel, year.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TvFacts {
    pub inches: u32,
    pub panel: &'static str,
    pub year: Option<String>,
    pub os: &'static str,
}

struct FactPatterns {
    inches: Option<Regex>,
    brackets: Option<Regex>,
    year: Option<Regex>,
    google: Option<Regex>,
    panels: [(Option<Regex>, &'static str); 8],
}

static FACTS: LazyLock<FactPatterns> = LazyLock::new(|| {
    let re = |source: &str, flags: &str| Regex::with_flags(source, flags).ok();
    let panel = |source: &str, label: &'static str| (re(source, "iu"), label);
    FactPatterns {
        inches: re(r"(\d{2,3})\s*inch", "iu"),
        brackets: re(r"\([^)]*\)", ""),
        year: re(r"(?<!\d)(20\d\d)(?!\d)", ""),
        google: re("^google", "iu"),
        panels: [
            panel(r"neo\s*qled", "Neo QLED 4K"),
            panel(r"qd-?\s*mini\s*-?led", "QD-Mini LED 4K"),
            panel(r"mini\s*-?led", "Mini LED 4K"),
            panel("oled", "OLED 4K"),
            panel("qned", "QNED 4K"),
            panel("qled", "QLED 4K"),
            panel(r"khung\s*tranh", "picture-frame 4K"),
            panel("uhd", "UHD 4K"),
        ],
    }
});

/// `None` when the size cannot be read.
#[must_use]
pub fn tv_facts(name: &str) -> Option<TvFacts> {
    let p = &*FACTS;
    let size = p.inches.as_ref()?.find(name)?.group(1)?;
    let inches: u32 = name.get(size)?.parse().ok()?;
    if inches == 0 {
        return None;
    }
    let bare = p
        .brackets
        .as_ref()
        .map_or_else(|| name.to_owned(), |re| re.replace_all(name, ""));
    let panel = p
        .panels
        .iter()
        .find(|(re, _)| re.as_ref().is_some_and(|re| re.find(&bare).is_some()))
        .map_or("4K", |(_, label)| *label);
    let year = p
        .year
        .as_ref()
        .and_then(|re| re.find(name))
        .and_then(|m| name.get(m.range()))
        .map(str::to_owned);
    let google = p.google.as_ref().is_some_and(|re| re.find(name).is_some());
    Some(TvFacts {
        inches,
        panel,
        year,
        os: if google { "Google TV" } else { "Smart TV" },
    })
}

/// The TV and the headphones a model names, exact.
#[derive(Clone, Copy, Debug)]
pub struct HomeLine {
    pub tv: Option<&'static Tv>,
    pub headphones: Option<&'static Headphones>,
}

#[must_use]
pub fn home_line_of(model: &str) -> HomeLine {
    HomeLine {
        tv: TV_LINES.iter().find(|l| l.model == model),
        headphones: HEADPHONE_LINES.iter().find(|l| l.model == model),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn fixture() -> Value {
        serde_json::from_str(include_str!("../tests/fixtures/shared-lib-33.json")).unwrap()
    }

    #[test]
    fn tables_are_those_of_the_typescript() {
        let f = fixture();
        let tvs: Vec<Value> = TV_LINES
            .iter()
            .map(|l| json!({"brand": l.brand, "name": l.name, "model": l.model, "from": l.from}))
            .collect();
        assert_eq!(Value::Array(tvs), f["tv"]);
        let phones: Vec<Value> = HEADPHONE_LINES
            .iter()
            .map(|l| {
                let ears = match l.ears {
                    Ears::Over => "over",
                    Ears::Buds => "buds",
                    Ears::Open => "open",
                };
                let mut v = json!({"brand": l.brand, "name": l.name, "type": ears, "model": l.model, "from": l.from});
                if let Some(shop) = l.shop {
                    v["shop"] = json!(shop);
                }
                v
            })
            .collect();
        assert_eq!(Value::Array(phones), f["headphones"]);
    }

    #[test]
    fn every_name_against_every_line() {
        let tvs: Vec<(&str, Regex)> = TV_LINES
            .iter()
            .map(|l| (l.model, tv_test(l).unwrap()))
            .collect();
        let phones: Vec<(&str, Regex)> = HEADPHONE_LINES
            .iter()
            .map(|l| (l.model, headphone_test(l).unwrap()))
            .collect();
        let f = fixture();
        let cases = f["matches"].as_array().unwrap();
        for case in cases {
            let name = case[0].as_str().unwrap();
            let got: Vec<&str> = tvs
                .iter()
                .chain(&phones)
                .filter(|(_, re)| re.find(name).is_some())
                .map(|(m, _)| *m)
                .collect();
            assert_eq!(json!(got), case[1], "{name:?}");
        }
        assert!(cases.len() > 300);
    }

    #[test]
    fn facts_of_a_tv_name() {
        let f = fixture();
        for case in f["facts"].as_array().unwrap() {
            let name = case[0].as_str().unwrap();
            let got = tv_facts(name)
                .map(|t| json!({"inches": t.inches, "panel": t.panel, "year": t.year, "os": t.os}));
            assert_eq!(got.unwrap_or(Value::Null), case[1], "{name:?}");
        }
    }

    #[test]
    fn picture_sizes() {
        let f = fixture();
        for (inches, case) in f["screen"].as_array().unwrap().iter().enumerate() {
            let got = screen_cm(u32::try_from(inches).unwrap());
            assert_eq!(
                (got.w, got.h),
                (case["w"].as_f64().unwrap(), case["h"].as_f64().unwrap()),
                "{inches}"
            );
        }
    }

    #[test]
    fn a_model_is_found_exact() {
        assert_eq!(home_line_of("55Q6FA").tv.map(|l| l.brand), Some("samsung"));
        assert!(home_line_of("55Q6FA").headphones.is_none());
        assert!(home_line_of("55q6fa").tv.is_none());
        assert_eq!(
            home_line_of("Milton ANC").headphones.map(|l| l.brand),
            Some("marshall")
        );
    }
}
