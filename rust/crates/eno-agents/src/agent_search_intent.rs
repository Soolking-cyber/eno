//! `src/lib/agent-search-intent.ts`; unit `shared:lib#4`, note `shared-lib-4.md`.
//!
//! "phòng trọ quận 7 dưới 6 triệu giá rẻ" becomes filters and the words that are left. The patterns are those of TypeScript.
#![warn(unused, clippy::all, clippy::todo)]

use std::ops::Range;
use std::sync::LazyLock;

use eno_base::query_parse::{ParsedQuery, QueryFacetKind, parse_query};
use eno_base::vnd::{MoneyLocale, format_money_full};
use eno_db::DbTime;
use js_compat::number;
use js_compat::text::{is_space, nfc, to_lower_case, trim, utf16_truncate};
use regress::{Match, Regex};
use serde::Serialize;

/// Serialized in the order in which TypeScript writes them, which becomes the order in an address.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct IntentFilters {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub r#type: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subcategory: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price_min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price_max: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<&'static str>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentIntent {
    /// `intentFilters`
    pub filters: IntentFilters,
    /// What is left to search for.
    pub text: String,
    /// What was understood, for the answer.
    pub read: Vec<String>,
}

const L: &str = r"(^|[^\p{L}\p{N}\u2060])";
const R: &str = r"(?=$|[^\p{L}\p{N}\u2060])";
const LEAD_IN: &str = r"^(?:tôi cần tìm|tôi cần|tôi muốn tìm|tôi muốn|cần tìm|tìm kiếm|tìm giúp tôi|tìm giúp|tìm|find me|find|i'm looking for|i am looking for|looking for|search for|show me|i need|i want)\s+";
const RENT: &str = "cho thuê|cho thue|for rent|to rent|for lease|rentals|rental|rent";
const THINGS: &str = "phòng|nhà|căn hộ|chung cư|studio|xe máy|xe tay ga|xe đạp|xe điện|xe tự lái|ô tô tự lái|mặt bằng|văn phòng|biệt thự|villa|homestay|kho|officetel|condotel";
const VEHICLES: [(&str, &str, &str); 4] = [
    (
        "ebike-rental",
        "xe máy điện|xe may dien|xe điện|xe dien|e-bikes?|ebikes?|e-scooters?|electric scooters?|electric motorbikes?",
        "electric scooter rentals",
    ),
    (
        "motorbike-rental",
        "xe máy|xe may|xe tay ga|motorbikes?|motorcycles?|scooters?",
        "motorbike rentals",
    ),
    (
        "car-rental",
        "ô tô tự lái|o to tu lai|xe tự lái|xe tu lai|ô tô|o to|xe hơi|xe hoi|self-drive cars?|cars?",
        "car rentals",
    ),
    (
        "bicycle-rental",
        "xe đạp|xe dap|bicycles?",
        "bicycle rentals",
    ),
];
const HOME: &str = "căn hộ|can ho|chung cư|chung cu|phòng|nhà|biệt thự|biet thu|apartments?|studios?|condos?|flats?|rooms?|house|houses|villas?|homestay|duplex|penthouse|parking|đậu xe|dau xe|gửi xe|gui xe|để xe|de xe";
const ROOM_TO_RENT: &str = "phòng trọ|phong tro|nhà trọ|nha tro|boarding house|boarding room";
const ROOM: &str = r"(\d+\s?|văn\s+|van\s+)?(?:phòng|phong|rooms|room)(?!\s+(?:ngủ|ngu|khách|khach|tắm|tam|bếp|bep|làm việc|lam viec|vệ sinh|ve sinh|nha))";
const CHEAP: &str = "giá rẻ nhất|giá rẻ|gia re nhat|gia re|rẻ nhất|rẻ|cheapest|cheap|affordable|inexpensive|low[- ]cost|low price";
const DONG_NAMES: &str = r"(?:đồng|dong)\s+(?:nai|tháp|thap|khởi|khoi|xoài|xoai)";
const TAIL: &str = r"(\d\s*(?:triệu|trieu|tr|million|mil|tỷ|ty|billion|k|nghìn|ngàn|đồng|đ|vnd|vnđ)?)\s*(?:\/\s*|per\s+|a\s+|mỗi\s+|một\s+)(?:tháng|thang|month|mo)";
const NUM: &str = r"\d{1,3}(?:[.,]\d{3})+|\d+(?:[.,]\d{1,2})?";
const UNIT: &str = "triệu|trieu|tr|millions|million|mil|tỷ|ty|billions|billion|nghìn|nghin|ngàn|ngan|k|đồng|đ|vnd|vnđ";
const FULL: &str = r"\d{1,3}(?:[.,]\d{3}){2,}";

struct Rules {
    lead_in: Regex,
    rent: Regex,
    thue_thing: Regex,
    vehicles: Vec<(&'static str, Regex, &'static str)>,
    home: Regex,
    room_to_rent: Regex,
    room: Regex,
    cheap: Regex,
    dong_names: Regex,
    tail: Regex,
    lead: Regex,
    range_words: Regex,
    range_full: Regex,
    before_punctuation: Regex,
    edges: Regex,
    doubled: Regex,
}

/// `None` only if one does not compile; a test says they do.
static RULES: LazyLock<Option<Rules>> = LazyLock::new(|| {
    let rule = |source: &str| Regex::with_flags(source, "iu").ok();
    let word = |body: &str| rule(&format!("{L}(?:{body}){R}"));
    let currency = "(?:đồng|đ|vnd|vnđ)?";
    let to = r"\s*(?:đến|den|tới|toi|to|and|-|–)\s*";
    let vehicle = |(sub, body, said)| Some((sub, word(body)?, said));
    Some(Rules {
        lead_in: rule(LEAD_IN)?,
        rent: word(RENT)?,
        thue_thing: rule(&format!(
            r"{L}(?:(?:cần|muốn|tìm)\s+)?thuê(?=\s+(?:{THINGS}){R})"
        ))?,
        vehicles: VEHICLES.into_iter().map(vehicle).collect::<Option<_>>()?,
        home: word(HOME)?,
        room_to_rent: word(ROOM_TO_RENT)?,
        room: rule(&format!("{L}{ROOM}{R}"))?,
        cheap: word(CHEAP)?,
        dong_names: word(DONG_NAMES)?,
        tail: rule(&format!("{TAIL}{R}"))?,
        lead: rule(&format!(r"{L}(?:giá|price)\s*$"))?,
        range_words: rule(&format!(
            r"{L}(?:từ|tu|between|from)\s+({NUM})\s*({UNIT})?{to}({NUM})\s*({UNIT}){R}"
        ))?,
        range_full: rule(&format!(
            r"{L}(?:(?:từ|tu|between|from)\s+)?({FULL})\s*{currency}{to}({FULL})\s*{currency}{R}"
        ))?,
        before_punctuation: rule(r"\s+([,;.])")?,
        edges: rule(r"^[\s,;.\-–]+|[\s,;.\-–]+$")?,
        doubled: rule(r"([,;])(\s*[,;])+")?,
    })
});

fn group<'t>(m: &Match, at: usize, text: &'t str) -> &'t str {
    m.group(at).map_or("", |range| &text[range])
}

/// The match without the character in front of it.
fn inner(m: &Match) -> Range<usize> {
    m.group(1).map_or(m.start(), |edge| edge.end)..m.end()
}

/// Takes the first match out, and says whether there was one.
fn take(s: &mut String, rule: &Regex) -> bool {
    let Some(m) = rule.find(s) else {
        return false;
    };
    s.replace_range(inner(&m), " ");
    true
}

fn one_space(s: &str) -> String {
    let words: Vec<&str> = s.split(is_space).filter(|word| !word.is_empty()).collect();
    words.join(" ")
}

fn tidy(rules: &Rules, s: &str) -> String {
    let s = js_replace_spaces(&s.replace('\u{2060}', " "));
    let s = rules.before_punctuation.replace_all(&s, "$1");
    let s = rules.edges.replace_all(&s, "");
    let s = rules.doubled.replace_all(&s, "$1");
    trim(&s).to_owned()
}

/// `replace(/\s+/g, ' ')`
fn js_replace_spaces(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if !is_space(c) {
            out.push(c);
        } else if !out.ends_with(' ') {
            out.push(' ');
        }
    }
    out
}

/// "2 phòng" is a size and "văn phòng" an office: only a room alone counts, and only the first in the text is looked at.
fn take_room(rules: &Rules, s: &mut String) -> bool {
    let first = rules.room.find(s).and_then(|m| m.group(2));
    first.is_none_or(|size| size.is_empty()) && take(s, &rules.room)
}

/// "đồng tháp" is a province and no currency: its words are tied together.
fn hold_names(rules: &Rules, s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut from = 0;
    for m in rules.dong_names.find_iter(s) {
        let name = inner(&m);
        out.push_str(&s[from..name.start]);
        out.push_str(&one_space(&s[name.clone()]).replace(' ', "\u{2060}"));
        from = name.end;
    }
    out.push_str(&s[from..]);
    out
}

fn scale(unit: &str) -> f64 {
    let unit = to_lower_case(unit);
    let starts = |words: &[&str]| words.iter().any(|word| unit.starts_with(word));
    if starts(&["tỷ", "ty", "billion"]) {
        1e9
    } else if starts(&["triệu", "trieu", "tr", "million", "mil"]) {
        1e6
    } else if ["nghìn", "nghin", "ngàn", "ngan", "k"].contains(&unit.as_str()) {
        1e3
    } else {
        1.0
    }
}

fn amount(s: &str, scale: f64) -> f64 {
    let groups: Vec<&str> = s.split(['.', ',']).collect();
    let (first, rest) = groups
        .split_first()
        .map_or((0, &[][..]), |(f, r)| (f.len(), r));
    let grouped = (1..=3).contains(&first) && !rest.is_empty() && rest.iter().all(|g| g.len() == 3);
    // "2.250 tỷ" is two and a quarter.
    let decimal = scale.to_bits() == 1e9_f64.to_bits() && rest.len() == 1;
    let plain = if grouped && !decimal {
        s.replace(['.', ','], "")
    } else {
        s.replacen(',', ".", 1)
    };
    number::from_text(&plain)
}

/// The text without this range, nor a "giá" or "price" before it.
fn cut(rules: &Rules, s: &str, range: Range<usize>) -> String {
    let before = rules.lead.replace(&s[..range.start], "$1");
    format!("{before} {}", &s[range.end..])
}

struct Price {
    text: String,
    min: Option<f64>,
    max: Option<f64>,
}

const PRICE_FLOOR: f64 = 50_000.0;

fn read_price(rules: &Rules, s: &str, parse: &dyn Fn(&str) -> ParsedQuery) -> Option<Price> {
    let t = hold_names(rules, s);
    let t = rules.tail.replace_all(&t, "$1");
    let words = rules.range_words.find(&t).map(|m| {
        let last = group(&m, 5, &t);
        let first = Some(group(&m, 3, &t)).filter(|unit| !unit.is_empty());
        let (a, b) = (scale(first.unwrap_or(last)), scale(last));
        let low = amount(group(&m, 2, &t), a) * a;
        (low, amount(group(&m, 4, &t), b) * b, inner(&m))
    });
    let range = words.or_else(|| {
        let m = rules.range_full.find(&t)?;
        let plain = |at: usize| amount(group(&m, at, &t), 1.0);
        Some((plain(2), plain(3), inner(&m)))
    });
    if let Some((low, high, at)) = range
        && low >= PRICE_FLOOR
        && low <= high
    {
        return Some(Price {
            text: cut(rules, &t, at),
            min: Some(low),
            max: Some(high),
        });
    }
    let parsed = parse(&t);
    let is_year = |kind| kind == QueryFacetKind::Year;
    let mut bounds = parsed.facets.iter().filter(|f| !is_year(f.kind)).peekable();
    if bounds.peek().is_none()
        || parsed
            .facets
            .iter()
            .any(|f| !is_year(f.kind) && !f.explicit)
    {
        return None;
    }
    let mut rest = t.clone();
    for facet in bounds {
        // The words of the facet are joined by one space each: they may stand otherwise in the text.
        let Some(at) = rest.find(&facet.source) else {
            let year = parsed.facets.iter().find(|f| is_year(f.kind));
            rest = match year {
                Some(year) => format!("{} {}", parsed.text, year.source),
                None => parsed.text.clone(),
            };
            break;
        };
        rest = cut(rules, &rest, at..at + facet.source.len());
    }
    Some(Price {
        text: rest,
        min: parsed.price_min,
        max: parsed.price_max,
    })
}

fn say_price(min: Option<f64>, max: Option<f64>, money: &dyn Fn(f64) -> String) -> String {
    match (min, max) {
        (Some(min), Some(max)) if min.total_cmp(&max).is_eq() => money(max),
        (Some(min), Some(max)) => format!("{} to {}", money(min), money(max)),
        (_, Some(max)) => format!("up to {}", money(max)),
        (min, None) => format!("from {}", money(min.unwrap_or(f64::NAN))),
    }
}

/// `readPrice`, for the mascot's rules: the text without its price, and the two ends. The year of the clock says which years a
/// text can mean.
#[must_use]
pub fn read_price_of(s: &str) -> Option<(String, Option<f64>, Option<f64>)> {
    let year = DbTime::now().as_utc().year();
    let price = read_price(RULES.as_ref()?, s, &|text| parse_query(text, year))?;
    Some((price.text, price.min, price.max))
}

/// The year of the clock says which years a text can mean.
#[must_use]
pub fn read_intent(q: &str) -> AgentIntent {
    let year = DbTime::now().as_utc().year();
    intent(q, &|text| parse_query(text, year), &|n| {
        format_money_full(n, "₫", MoneyLocale::En)
    })
}

fn intent(
    q: &str,
    parse: &dyn Fn(&str) -> ParsedQuery,
    money: &dyn Fn(f64) -> String,
) -> AgentIntent {
    let mut out = AgentIntent::default();
    let mut s = one_space(&nfc(q));
    let Some(rules) = RULES.as_ref() else {
        out.text = s;
        return out;
    };
    s = rules.lead_in.replace(&s, "");
    let filters = &mut out.filters;
    let mut say = |what: &str| out.read.push(what.to_owned());

    let rent = take(&mut s, &rules.rent) || take(&mut s, &rules.thue_thing);
    if rent {
        filters.r#type = Some("rent");
        say("for rent");
        while take(&mut s, &rules.rent) {}
    }
    if rent && rules.home.find(&s).is_none() {
        let vehicle = rules
            .vehicles
            .iter()
            .find(|(_, rule, _)| take(&mut s, rule));
        if let Some((sub, _, said)) = vehicle {
            filters.category = Some("rentals");
            filters.subcategory = Some(sub);
            say(said);
        }
    }
    if filters.subcategory.is_none()
        && (take(&mut s, &rules.room_to_rent) || (rent && take_room(rules, &mut s)))
    {
        filters.category = Some("rentals");
        say("rentals");
    }
    if let Some(price) = read_price(rules, &s, parse) {
        s = price.text;
        filters.price_min = price.min;
        filters.price_max = price.max;
        say(&say_price(price.min, price.max, money));
    }
    if take(&mut s, &rules.cheap) {
        filters.sort = Some("price-low");
        say("cheapest first");
    }
    out.text = tidy(rules, &s);
    out
}

pub const FILTER_PARAMS: [&str; 6] = [
    "type",
    "category",
    "subcategory",
    "price_min",
    "price_max",
    "sort",
];

/// `NaN` for a price that is no number.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Field {
    Text(String),
    Num(f64),
}

/// The filters of an address, in the order of [`FILTER_PARAMS`]; `None` without any.
#[must_use]
pub fn filters_from_params(sp: &[(String, String)]) -> Option<Vec<(&'static str, Field)>> {
    let mut out = Vec::new();
    for name in FILTER_PARAMS {
        let value = sp.iter().find(|(key, _)| key == name);
        let value = value.map_or("", |(_, value)| trim(value));
        if !value.is_empty() {
            let field = if name.starts_with("price_") {
                Field::Num(number::from_text(value))
            } else {
                Field::Text(utf16_truncate(value, 60))
            };
            out.push((name, field));
        }
    }
    (!out.is_empty()).then_some(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(crate) mod tests {
    use super::*;
    use eno_base::query_parse::QueryFacet;
    use js_compat::intl::{Locale, format_number};
    use serde_json::{Value, json};

    /// `formatMoneyFull(n, '₫', 'en')`, until `eno_base::vnd` has its body.
    fn money(n: f64) -> String {
        format!("{} đ", format_number(number::round(n), Locale::En, 0, 0))
    }

    pub fn cases(name: &str, kept: &str) -> Vec<Value> {
        let full = std::env::var("SHARED_LIB_4_FULL").ok();
        let full = full.map(|dir| std::fs::read_to_string(format!("{dir}/{name}.jsonl")).unwrap());
        let text = full.as_deref().unwrap_or(kept);
        text.lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn parsed(v: &Value) -> ParsedQuery {
        let facet = |f: &Value| QueryFacet {
            kind: match f["kind"].as_str().unwrap() {
                "year" => QueryFacetKind::Year,
                "priceMin" => QueryFacetKind::PriceMin,
                _ => QueryFacetKind::PriceMax,
            },
            value: f["value"].as_f64().unwrap(),
            source: f["source"].as_str().unwrap().to_owned(),
            explicit: f["explicit"] == true,
        };
        ParsedQuery {
            text: v["text"].as_str().unwrap().to_owned(),
            year: v["year"].as_f64(),
            price_min: v["priceMin"].as_f64(),
            price_max: v["priceMax"].as_f64(),
            facets: v["facets"].as_array().unwrap().iter().map(facet).collect(),
        }
    }

    fn all_cases(parse: &dyn Fn(&Value, &str) -> ParsedQuery) {
        let kept = include_str!("../tests/fixtures/shared-lib-4-intent.jsonl");
        let mut n = 0;
        for case in cases("intent", kept) {
            let q = case["q"].as_str().unwrap();
            let got = intent(q, &|text| parse(&case["parsed"], text), &money);
            let got = json!([got.filters, got.text, got.read]);
            let plain = |v: &Value| js_compat::json::stringify(v).unwrap();
            assert_eq!(plain(&got), plain(&case["out"]), "{q:?}");
            n += 1;
        }
        assert!(n > 200, "{n}");
    }

    /// With the answer `parseQuery` gave in TypeScript, and only for the text TypeScript asked about.
    #[test]
    fn as_typescript_reads_them() {
        all_cases(&|recorded, text| {
            assert_eq!(recorded[0].as_str(), Some(text));
            parsed(&recorded[1])
        });
    }

    #[test]
    fn as_typescript_with_the_real_parser() {
        all_cases(&|_, text| parse_query(text, 2026));
    }

    #[test]
    fn filters() {
        let sp = |q: &str| js_compat::url::parse_query(q);
        assert_eq!(filters_from_params(&sp("q=x&page=2&type=%20")), None);
        let got = filters_from_params(&sp(
            "price_max=0x10&type=+rent&sort=a&price_max=5&price_min=x",
        ));
        let got = got.unwrap();
        assert_eq!(got[0], ("type", Field::Text("rent".into())));
        assert!(matches!(got[1], ("price_min", Field::Num(n)) if n.is_nan()));
        assert_eq!(got[2], ("price_max", Field::Num(16.0)));
        assert_eq!(got[3], ("sort", Field::Text("a".into())));
    }
}
