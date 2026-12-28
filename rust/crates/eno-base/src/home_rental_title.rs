//! `src/lib/home-rental-title.ts`; unit `shared:lib#19`, note `shared-lib-19.md`.

use std::sync::LazyLock;

use js_compat::text::{is_space, nfc, trim};
use regress::Regex;
use serde::Deserialize;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HomeRentalShelf {
    #[serde(rename = "house-rental")]
    HouseRental,
    #[serde(rename = "apartment-rental")]
    ApartmentRental,
    #[serde(rename = "room-rental")]
    RoomRental,
}

use HomeRentalShelf::{ApartmentRental, HouseRental, RoomRental};

/// The end of a word in either language.
const END: &str = r"(?![\p{L}\p{N}])";
const EN: [(HomeRentalShelf, &str); 3] = [
    (
        ApartmentRental,
        r"apartments?|condos?|condominiums?|studios?(?![\p{L}\p{N}])(?!\s+(?:lights?|lighting|lamps?|flash\w*|strobes?|mics?|microphones?|monitors?|speakers?|headphones?|equipment|gear|kits?|stands?|backdrops?|softbox\w*|sessions?|time|hire|space))|penthouses?|duplex",
    ),
    (HouseRental, r"houses?|villas?|townhouses?"),
    (RoomRental, r"rooms?|bedrooms?"),
];
const VI: [(HomeRentalShelf, &str); 3] = [
    (
        ApartmentRental,
        r"căn hộ|chung cư|studio(?!\s+(?:chụp|ảnh|thu|quay|ghi|livestream|make|trang|tập|nhảy|yoga|đèn|thiết bị))|penthouse|duplex",
    ),
    (
        HouseRental,
        r"nhà(?!\s+(?:bạt|phao|hơi|lều|rạp|bóng|chó|mèo|búp bê|kho|xưởng|máy|hàng|xe|kính|vệ sinh|container|di động|tiền chế|lắp ghép|sách))|biệt thự|villa",
    ),
    (RoomRental, r"phòng trọ|phòng ngủ|phòng cho thuê|phòng ở"),
];
const OPEN: &str = r"^[^\p{L}\p{N}]*";

fn iu(source: &str) -> Option<Regex> {
    Regex::with_flags(source, "iu").ok()
}

/// Things named with a home word that nobody lives in.
static NOT_A_HOME: LazyLock<Option<Regex>> = LazyLock::new(|| {
    iu(
        r"(?:^|[^\p{L}\p{N}])(?:doll|dog|cat|bird|play|tree|bounc\w*|inflatable|party|meeting|tent|karaoke|storage|store|recording|music|rehearsal|practice|conference|function|event|class|server|cold|green|boat|photo|photography|dance|yoga|film|video|podcast|tattoo|art|pilates)\s*-?\s*(?:house|room|studio)s?(?![\p{L}\p{N}])",
    )
});
/// The home itself is for sale too.
static FOR_SALE: LazyLock<Option<Regex>> =
    LazyLock::new(|| iu(r"(?:^|[^\p{L}\p{N}])(?:sale|sell|selling|bán|nhượng)(?![\p{L}\p{N}])"));
/// …but a house to let where a shop can trade.
static TRADING: LazyLock<Option<Regex>> = LazyLock::new(|| iu("buôn bán|bán hàng"));

/// The nearest home word decides: one pattern per word gap.
static RULES: LazyLock<Vec<(HomeRentalShelf, Regex)>> = LazyLock::new(|| {
    let gaps = (0..4).flat_map(|gap| {
        EN.iter().map(move |(s, w)| {
            (
                *s,
                format!(
                    r"{OPEN}for (?:rent|lease)[^\p{{L}}\p{{N}}]+(?:[\p{{L}}\p{{N}}.'-]+\s+){{{gap}}}(?:{w}){END}"
                ),
            )
        })
    });
    let before = EN.iter().map(|(s, w)| {
        (
            *s,
            format!(r"{OPEN}(?:[\p{{L}}\p{{N}}.'-]+\s+){{0,3}}(?:{w})\s+for\s+(?:rent|lease){END}"),
        )
    });
    let vietnamese = VI.iter().map(|(s, w)| {
        (
            *s,
            format!(
                r"{OPEN}(?:cần\s+)?cho\s+thuê[^\p{{L}}\p{{N}}]+(?:nguyên\s+(?:căn\s+)?|gấp\s+)?(?:{w}){END}"
            ),
        )
    });
    gaps.chain(before)
        .chain(vietnamese)
        .filter_map(|(s, source)| iu(&source).map(|re| (s, re)))
        .collect()
});

fn test(re: &LazyLock<Option<Regex>>, s: &str) -> bool {
    re.as_ref().is_some_and(|re| re.find(s).is_some())
}

/// `.replace(/\s+/g, ' ').trim()`.
fn one_space(s: &str) -> String {
    trim(s)
        .split(is_space)
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn without_trading(s: &str) -> String {
    let mut out = String::new();
    let mut last = 0;
    if let Some(re) = TRADING.as_ref() {
        for m in re.find_iter(s) {
            out.push_str(s.get(last..m.start()).unwrap_or(""));
            out.push(' ');
            last = m.end();
        }
    }
    out.push_str(s.get(last..).unwrap_or(""));
    out
}

/// Every rule asks for "for rent", "for lease" or "cho thuê"; few titles have it. (`s` and `ê` are left out: they have other forms.)
fn may_offer(t: &str) -> bool {
    let t = t.to_ascii_lowercase();
    ["for rent", "for lea", "cho thu"]
        .iter()
        .any(|words| t.contains(words))
}

/// Which home a title offers for rent, or `None` when it does not plainly offer one.
#[must_use]
pub fn home_for_rent(titles: &[Option<&str>]) -> Option<HomeRentalShelf> {
    titles.iter().flatten().find_map(|raw| {
        let t = one_space(&nfc(raw));
        if !may_offer(&t) || test(&NOT_A_HOME, &t) || test(&FOR_SALE, &without_trading(&t)) {
            return None;
        }
        RULES
            .iter()
            .find(|(_, re)| re.find(&t).is_some())
            .map(|(shelf, _)| *shelf)
    })
}

/// Is this row a home for rent filed as goods?
#[must_use]
pub fn home_filed_as_goods(
    category: &str,
    listing_type: &str,
    title: &str,
    title_vi: Option<&str>,
) -> bool {
    !matches!(category, "rentals" | "property")
        && matches!(listing_type, "sell" | "wholesale" | "free")
        && home_for_rent(&[Some(title), title_vi]).is_some()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn every_pattern_compiles() {
        assert_eq!(RULES.len(), 18);
        assert!(NOT_A_HOME.is_some() && FOR_SALE.is_some() && TRADING.is_some());
    }

    #[test]
    fn as_typescript() {
        let mut n = 0;
        for line in include_str!("../tests/fixtures/shared-lib-19-rental-title.jsonl").lines() {
            let v: Value = serde_json::from_str(line).unwrap();
            let titles: Vec<Option<&str>> =
                v[0].as_array().unwrap().iter().map(Value::as_str).collect();
            let got = serde_json::json!(home_for_rent(&titles));
            assert_eq!(got, v[1], "{}", v[0]);
            n += 1;
        }
        assert!(n > 200, "{n}");
        for line in include_str!("../tests/fixtures/shared-lib-19-filed.jsonl").lines() {
            let v: Value = serde_json::from_str(line).unwrap();
            let got = home_filed_as_goods(
                v[0].as_str().unwrap(),
                v[1].as_str().unwrap(),
                v[2].as_str().unwrap(),
                v[3].as_str(),
            );
            assert_eq!(got, v[4].as_bool().unwrap(), "{v}");
        }
    }
}
