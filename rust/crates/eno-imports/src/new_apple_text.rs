//! `src/lib/new-apple-text.ts`; unit `shared:lib#33`, note `shared-lib-33.md`.
//!
//! The words of a new-Apple listing, written by code: no model, no translation, no site name, no price in the text, and
//! "chính hãng" only when the shop says it.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use eno_base::feed_text::decode_entities;
use eno_base::new_home_lines::{Ears, home_line_of, screen_cm, tv_facts};
use eno_listings::new_apple::{LineKind, NewAppleLine};
use js_compat::text::{is_space, nfc, trim, utf16_truncate};
use regress::Regex;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewAppleText {
    pub title: String,
    pub title_vi: String,
    pub description: String,
    pub description_vi: String,
}

/// `decodeEntities`, handed down so that a test can stand in for the unit that owns it.
type Decode<'a> = &'a dyn Fn(&str) -> String;

fn squeeze(s: &str) -> String {
    s.split(is_space)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn clean(s: &str, decode: Decode) -> String {
    let dashed: String = nfc(&decode(s))
        .chars()
        .map(|c| {
            if ('\u{2010}'..='\u{2015}').contains(&c) {
                '-'
            } else {
                c
            }
        })
        .collect();
    squeeze(&dashed)
}

struct Patterns {
    genuine: Option<Regex>,
    vi_letter: Option<Regex>,
    genuine_tail: Option<Regex>,
    /// Each is replaced everywhere, in this order.
    words: [(Option<Regex>, &'static str); 6],
    parts: Option<Regex>,
    earbuds: Option<Regex>,
}

static PATTERNS: LazyLock<Patterns> = LazyLock::new(|| {
    let re = |source: &str, flags: &str| Regex::with_flags(source, flags).ok();
    let word = |source: &str, with: &'static str| (re(source, "iu"), with);
    Patterns {
        genuine: re(r"chính\s*hãng|(?<![\p{L}])VN\/A(?![\p{L}])", "iu"),
        vi_letter: re(
            "[àáạảãâầấậẩẫăằắặẳẵèéẹẻẽêềếệểễìíịỉĩòóọỏõôồốộổỗơờớợởỡùúụủũưừứựửữỳýỵỷỹđ]",
            "iu",
        ),
        genuine_tail: re(
            r"\s*[|\-–]\s*chính\s*hãng(?:\s*apple)?(?:\s*việt\s*nam)?(?:\s*\(?VN\/A\)?)?\s*$",
            "iu",
        ),
        words: [
            word(
                r"(?<![\p{L}])sạc\s*nhanh\s*(\d+\s*W)(?![\p{L}])",
                "$1 fast charger",
            ),
            word(r"(?<![\p{L}])sạc\s*(\d+\s*W)(?![\p{L}])", "$1 charger"),
            word(
                r"(?<![\p{L}])(?:màn|mặt kính)\s*nano(?![\p{L}])",
                "Nano-texture",
            ),
            word(r"(?<![\p{L}])macbook(?![\p{L}])", "MacBook"),
            word(r"(?<![\p{L}])imac(?![\p{L}])", "iMac"),
            word(r"(?<![\p{L}])iphone(?![\p{L}])", "iPhone"),
        ],
        parts: re(r"\s+[|]\s+|\s+-\s+", ""),
        earbuds: re("earbuds", "i"),
    }
});

fn hit(re: &Option<Regex>, s: &str) -> bool {
    re.as_ref().is_some_and(|re| re.find(s).is_some())
}

/// The shop says it is Apple Vietnam stock (the VN/A distribution).
fn says_genuine(name: &str) -> bool {
    hit(&PATTERNS.genuine, name)
}

fn split<'a>(re: &Option<Regex>, s: &'a str) -> Vec<&'a str> {
    let mut parts = Vec::new();
    let mut from = 0;
    if let Some(re) = re {
        for m in re.find_iter(s) {
            parts.push(&s[from..m.start()]);
            from = m.end();
        }
    }
    parts.push(&s[from..]);
    parts
}

/// The English title: the shop's name without its Vietnamese parts. A title that would still carry a Vietnamese letter falls back
/// to the cleaned name less ONLY ITS FIRST such letter, as the TypeScript does (decision 3).
#[must_use]
pub fn english_title(raw: &str) -> String {
    english_with(raw, &decode_entities)
}

fn english_with(raw: &str, decode: Decode) -> String {
    let p = &*PATTERNS;
    let mut t = clean(raw, decode);
    if let Some(re) = &p.genuine_tail {
        t = re.replace(&t, "");
    }
    for (re, with) in &p.words {
        if let Some(re) = re {
            t = re.replace_all(&t, with);
        }
    }
    let mut t = trim(&t).to_owned();
    if hit(&p.vi_letter, &t) {
        let kept: Vec<&str> = split(&p.parts, &t)
            .into_iter()
            .filter(|part| !hit(&p.vi_letter, part))
            .collect();
        t = trim(&kept.join(" - ")).to_owned();
    }
    if t.is_empty() || hit(&p.vi_letter, &t) {
        let whole = clean(raw, decode);
        let less = p
            .vi_letter
            .as_ref()
            .map_or_else(|| whole.clone(), |re| re.replace(&whole, ""));
        return squeeze(&less);
    }
    t
}

fn ears(e: Ears) -> (&'static str, &'static str) {
    match e {
        Ears::Over => ("headphones", "tai nghe chụp tai"),
        Ears::Buds => ("wireless earbuds", "tai nghe không dây"),
        Ears::Open => ("open-ear headphones", "tai nghe mở"),
    }
}

struct HomeWords {
    title: String,
    en: String,
    vi: String,
}

/// A TV's or headphones' English title and our one sentence beside the shop's facts: only what the shop's name states, plus the
/// picture's size. Every kind other than headphones is looked up among the TVs, so a phone or a Mac finds nothing.
fn home_words(name: &str, line: &NewAppleLine) -> Option<HomeWords> {
    if line.kind == LineKind::Headphones {
        let h = home_line_of(line.model).headphones?;
        let (en, vi) = ears(h.ears);
        let title = if hit(&PATTERNS.earbuds, h.model) {
            format!("{} {}", h.name, h.model)
        } else {
            format!("{} {} {en}", h.name, h.model)
        };
        return Some(HomeWords {
            title,
            en: format!("Brand: {}. Model: {}. Type: {en}.", h.name, h.model),
            vi: format!("Hãng: {}. Mẫu: {}. Loại: {vi}.", h.name, h.model),
        });
    }
    let t = home_line_of(line.model).tv?;
    let f = tv_facts(name)?;
    let cm = screen_cm(f.inches);
    let year = f.year.map(|y| format!(" {y}")).unwrap_or_default();
    let (inches, w, h) = (f.inches, cm.w, cm.h);
    Some(HomeWords {
        title: format!(
            "{} {inches}-inch {} {}{year} ({})",
            t.name, f.panel, f.os, t.model
        ),
        en: format!(
            "The {inches}-inch picture is about {w} cm wide and {h} cm high. The frame and the stand add to that, so check the full size on the shop's page and measure your wall or cabinet first."
        ),
        vi: format!(
            "Phần hình {inches} inch rộng khoảng {w} cm và cao khoảng {h} cm. Viền và chân đế chiếm thêm chỗ, vì vậy hãy xem kích thước đầy đủ trên trang của cửa hàng và đo tường hoặc kệ trước."
        ),
    })
}

/// The one place a line's English title is made: the importer compares it before it reads a page.
#[must_use]
pub fn title_of(name: &str, l: &NewAppleLine) -> String {
    title_with(name, l, &decode_entities)
}

fn title_with(name: &str, l: &NewAppleLine, decode: Decode) -> String {
    match home_words(&clean(name, decode), l) {
        Some(home) => home.title,
        None => english_with(name, decode),
    }
}

/// Both titles are cut at 180 UTF-16 units.
#[must_use]
pub fn describe(name: &str, l: &NewAppleLine, shop_name: &str) -> NewAppleText {
    describe_with(name, l, shop_name, &decode_entities)
}

fn describe_with(name: &str, line: &NewAppleLine, shop: &str, decode: Decode) -> NewAppleText {
    let name = clean(name, decode);
    let home = home_words(&name, line);
    let title = utf16_truncate(&title_with(&name, line, decode), 180);
    let title_vi = utf16_truncate(&name, 180);
    let genuine = says_genuine(&name);
    let thing = match line.kind {
        LineKind::Iphone | LineKind::Galaxy => "phone",
        LineKind::Mac => "Mac",
        LineKind::Tv => "TV",
        LineKind::Headphones => "product",
    };
    let (stock_en, stock_vi) = match line.kind {
        LineKind::Iphone | LineKind::Mac => (
            ", Apple Vietnam (VN/A) stock",
            ", chính hãng Apple Việt Nam (VN/A)",
        ),
        LineKind::Galaxy | LineKind::Tv | LineKind::Headphones => ("", ", hàng chính hãng"),
    };
    let (stock_en, stock_vi) = if genuine {
        (stock_en, stock_vi)
    } else {
        ("", "")
    };
    let thing_vi = match line.kind {
        LineKind::Tv => "tivi",
        LineKind::Headphones => "sản phẩm",
        LineKind::Iphone | LineKind::Mac | LineKind::Galaxy => "máy",
    };
    let home_en = home
        .as_ref()
        .map(|h| format!(" {}", h.en))
        .unwrap_or_default();
    let home_vi = home
        .as_ref()
        .map(|h| format!(" {}", h.vi))
        .unwrap_or_default();
    let description = [
        format!("{title}: new{stock_en}, listed by {shop}.{home_en}"),
        format!("To buy it, use the Buy button on this page: it opens {shop}'s own page for this {thing}. You can also message {shop} here to ask about colours, stock and delivery."),
        "The price is the shop's and it can change: the shop's page shows the current one. We may earn a commission when you buy through that button.".to_owned(),
    ]
    .join("\n\n");
    let description_vi = [
        format!("{title_vi}: hàng mới{stock_vi}, do {shop} đăng bán.{home_vi}"),
        format!("Để mua, hãy bấm nút Mua trên trang này: nút mở trang của {shop} cho {thing_vi} này. Bạn cũng có thể nhắn tin cho {shop} tại đây để hỏi về màu, tồn kho và giao hàng."),
        "Giá do cửa hàng đặt và có thể thay đổi: giá hiện tại có trên trang của cửa hàng. Chúng tôi có thể nhận hoa hồng khi bạn mua qua nút đó.".to_owned(),
    ]
    .join("\n\n");
    NewAppleText {
        title,
        title_vi,
        description,
        description_vi,
    }
}

/// Apple Vietnam's entry price per iPhone line. The TypeScript holds this table twice (here and in the price guard of the
/// iPhone page) and a test holds the two equal.
fn apple_vn_from(model: &str) -> Option<f64> {
    match model {
        "iPhone 18 Pro" => Some(38_999_000.0),
        "iPhone 18 Pro Max" => Some(41_999_000.0),
        "iPhone Duo" => Some(64_999_000.0),
        _ => None,
    }
}

const MAC_BAND: (f64, f64) = (12_000_000.0, 250_000_000.0);

/// CellphoneS' own price for the smallest tier in stock on 2026-12-24.
fn galaxy_from(model: &str) -> Option<f64> {
    match model {
        "Galaxy S26 Ultra" => Some(31_990_000.0),
        "Galaxy S26 Plus" => Some(24_490_000.0),
        "Galaxy S26" => Some(24_120_000.0),
        "Galaxy S26 FE" => Some(16_490_000.0),
        "Galaxy S25 Ultra" => Some(29_990_000.0),
        "Galaxy S25 Plus" => Some(19_990_000.0),
        "Galaxy S25 FE" => Some(13_590_000.0),
        "Galaxy Z Fold8 Ultra" => Some(47_490_000.0),
        "Galaxy Z Fold8" => Some(41_190_000.0),
        "Galaxy Z Fold7" => Some(39_990_000.0),
        "Galaxy Z Flip8" => Some(26_490_000.0),
        "Galaxy A57" => Some(11_490_000.0),
        "Galaxy A27" => Some(8_490_000.0),
        "Galaxy A17" => Some(7_290_000.0),
        _ => None,
    }
}

/// A shop's price outside its line's band is a typo, a deposit or an accessory.
#[must_use]
pub fn plausible_new_price(l: &NewAppleLine, price: f64) -> bool {
    if !price.is_finite() || price <= 0.0 {
        return false;
    }
    let within = |from: Option<f64>, low: f64, high: f64| {
        from.is_some_and(|from| price >= from * low && price <= from * high)
    };
    let home = || home_line_of(l.model);
    match l.kind {
        LineKind::Mac => price >= MAC_BAND.0 && price <= MAC_BAND.1,
        LineKind::Galaxy => within(galaxy_from(l.model), 0.6, 2.0),
        #[allow(clippy::cast_precision_loss)]
        LineKind::Tv => within(home().tv.map(|t| t.from as f64), 0.5, 2.0),
        #[allow(clippy::cast_precision_loss)]
        LineKind::Headphones => within(home().headphones.map(|h| h.from as f64), 0.5, 2.0),
        LineKind::Iphone => within(apple_vn_from(l.model), 0.8, 3.0),
    }
}

/// A night's new price against the stored one: a move of more than 40 % either way is read as unknown, never written.
#[must_use]
pub fn plausible_move(stored: f64, next: f64) -> bool {
    stored > 0.0 && next >= stored * 0.6 && next <= stored * 1.4
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use eno_listings::new_apple::line_of_model;
    use serde_json::Value;

    fn fixture() -> Value {
        serde_json::from_str(include_str!("../tests/fixtures/shared-lib-33.json")).unwrap()
    }

    /// `decode_entities` belongs to another unit: the recorded answers stand in for it.
    fn decoder(f: &Value) -> impl Fn(&str) -> String {
        let map = f["decoded"].as_object().unwrap().clone();
        move |s| map.get(s).and_then(Value::as_str).unwrap_or(s).to_owned()
    }

    fn line(model: &Value) -> NewAppleLine {
        line_of_model(model.as_str()).unwrap()
    }

    /// A number JSON cannot hold is written as text.
    fn number(v: &Value) -> f64 {
        v.as_f64()
            .unwrap_or_else(|| v.as_str().unwrap().parse().unwrap())
    }

    #[test]
    fn every_pattern_compiles() {
        let p = &*PATTERNS;
        assert!(
            [
                &p.genuine,
                &p.vi_letter,
                &p.genuine_tail,
                &p.parts,
                &p.earbuds
            ]
            .iter()
            .all(|re| re.is_some())
        );
        assert!(p.words.iter().all(|(re, _)| re.is_some()));
    }

    #[test]
    fn english_titles_and_genuine() {
        let f = fixture();
        let decode = decoder(&f);
        let cases = f["english"].as_array().unwrap();
        for c in cases {
            let raw = c[0].as_str().unwrap();
            assert_eq!(
                english_with(raw, &decode),
                c[1].as_str().unwrap(),
                "{raw:?}"
            );
            assert_eq!(Some(says_genuine(raw)), c[2].as_bool(), "{raw:?}");
        }
        assert!(cases.len() > 150);
    }

    #[test]
    fn descriptions() {
        let f = fixture();
        let decode = decoder(&f);
        let cases = f["describe"].as_array().unwrap();
        for c in cases {
            let name = c["name"].as_str().unwrap();
            let shop = c["shop"].as_str().unwrap();
            let l = line(&c["model"]);
            assert_eq!(
                title_with(name, &l, &decode),
                c["titleOf"].as_str().unwrap(),
                "{name:?} {}",
                l.model
            );
            let got = describe_with(name, &l, shop, &decode);
            let want = |k: &str| c["out"][k].as_str().unwrap().to_owned();
            let want = NewAppleText {
                title: want("title"),
                title_vi: want("titleVi"),
                description: want("description"),
                description_vi: want("descriptionVi"),
            };
            assert_eq!(got, want, "{name:?} {}", l.model);
        }
        assert!(cases.len() > 20);
    }

    /// The same words through the real function of the other unit.
    #[test]
    fn words_through_the_real_function() {
        let f = fixture();
        for c in f["english"].as_array().unwrap() {
            assert_eq!(Some(&*english_title(c[0].as_str().unwrap())), c[1].as_str());
        }
        for c in f["describe"].as_array().unwrap() {
            let (name, shop) = (c["name"].as_str().unwrap(), c["shop"].as_str().unwrap());
            let l = line(&c["model"]);
            assert_eq!(Some(&*title_of(name, &l)), c["titleOf"].as_str(), "{name}");
            let got = describe(name, &l, shop);
            assert_eq!(Some(&*got.title), c["out"]["title"].as_str());
            assert_eq!(Some(&*got.title_vi), c["out"]["titleVi"].as_str());
            assert_eq!(Some(&*got.description), c["out"]["description"].as_str());
            assert_eq!(
                Some(&*got.description_vi),
                c["out"]["descriptionVi"].as_str()
            );
        }
    }

    #[test]
    fn prices() {
        let f = fixture();
        for c in f["prices"].as_array().unwrap() {
            assert_eq!(
                Some(plausible_new_price(&line(&c[0]), number(&c[1]))),
                c[2].as_bool(),
                "{} {}",
                c[0],
                c[1]
            );
        }
        for c in f["moves"].as_array().unwrap() {
            assert_eq!(
                Some(plausible_move(number(&c[0]), number(&c[1]))),
                c[2].as_bool(),
                "{} {}",
                c[0],
                c[1]
            );
        }
        let unknown = |kind| NewAppleLine {
            model: "constructor",
            kind,
        };
        for kind in [
            LineKind::Iphone,
            LineKind::Galaxy,
            LineKind::Tv,
            LineKind::Headphones,
        ] {
            assert!(!plausible_new_price(&unknown(kind), 20_000_000.0));
        }
    }
}
