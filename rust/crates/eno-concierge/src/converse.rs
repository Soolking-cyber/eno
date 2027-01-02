//! `src/lib/concierge/converse.ts`: the mascot's short conversation. State in, answer in; next state, results page and the one
//! next question out. Plain rules; the counts come through [`Look`].
#![warn(unused, clippy::all, clippy::todo)]

use std::{collections::HashMap, future::Future, sync::LazyLock, time::Duration};

use eno_base::{
    district_query::districts,
    explorer_url::{ExplorerSort, read_explorer_url},
    rental_homes::HOME_RENTAL_SUBCATS,
    taxonomy::{CATEGORY_BY_SLUG, LISTING_TYPES, TAXONOMY, facets_for, subcategories_for},
    vn_areas::VN_PROVINCES,
};
use eno_listings::price_histogram::PriceHistogram;
use futures_util::future::join_all;
use indexmap::IndexMap;
use js_compat::{
    number,
    text::{nfc, to_lower_case, trim, utf16_len},
    url::Query,
};
use serde::{Deserialize, Serialize};

use crate::{
    categories::{is_concierge_category, is_hidden_subcategory},
    converse_words::{Meant, meant_elsewhere, other_script},
    guards::edition_banned,
    jsre::{Re, group, part},
    understand::{
        Names, Reading, SearchView, digits, one_space, read, say_number, search_words,
        tidy_sentence, view_of,
    },
};

/// In the order the questions are named in; a caller sends them back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Question {
    What,
    Kind,
    Area,
    Price,
    Rooms,
    Condition,
    Period,
    Wider,
}

/// How many questions there are: the most a caller may send back as asked.
pub const QUESTIONS: usize = 8;

/// The longest search a conversation carries.
pub const HREF_MAX: usize = 1_200;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Talk {
    /// The search so far, as its address.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub href: Option<String>,
    /// Asked already, or not to be asked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asked: Option<Vec<Question>>,
    /// `Some(None)` is a sent `null`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asking: Option<Option<Question>>,
}

/// A quick answer. `pick` comes back as given; `min` / `max` are a price, for languages whose money is written another way.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Choice {
    pub pick: String,
    pub en: String,
    pub vi: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Asked {
    pub line: &'static str,
    pub options: Vec<Choice>,
}

#[derive(Clone, Copy)]
pub enum Answer<'a> {
    Text(&'a str),
    Pick(&'a str),
}

pub type Values = HashMap<String, i64>;

/// What a view holds, as the feed counts it.
#[derive(Clone, Debug, Default)]
pub struct Counts {
    /// `category`, `subcategory`, `area`, `province`, `condition`.
    pub facets: HashMap<String, Values>,
    /// The view's own.
    pub attr: HashMap<String, Values>,
    pub prices: Option<PriceHistogram>,
}

impl Counts {
    fn facet(&self, dimension: &str, value: &str) -> i64 {
        self.facets
            .get(dimension)
            .and_then(|v| v.get(value))
            .copied()
            .unwrap_or(0)
    }

    fn of_attr(&self, key: &str, value: &str) -> i64 {
        self.attr
            .get(key)
            .and_then(|v| v.get(value))
            .copied()
            .unwrap_or(0)
    }
}

pub trait Look: Sync {
    /// The results page's own count, or `None`: not in time.
    fn total(&self, href: String) -> impl Future<Output = Option<i64>> + Send;
    fn counts(&self, href: String, prices: bool) -> impl Future<Output = Option<Counts>> + Send;
}

/// What the route answers with.
#[derive(Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Step {
    End {
        end: bool,
    },
    /// Not understood: the question stands.
    Lost {
        href: Option<()>,
        talk: Talk,
    },
    Found {
        href: String,
        said: Vec<crate::understand::Said>,
        total: Option<i64>,
        talk: Talk,
        ask: Option<Asked>,
    },
}

const MAX_QUESTIONS: usize = 4;
/// So few are looked at faster than asked about.
const FEW: i64 = 5;
const OPTIONS: usize = 5;

// ── the state ───────────────────────────────────────────────────────────────

const PLACE: [&str; 3] = ["district", "province", "workIn"];
const PRICE: [&str; 2] = ["priceMin", "priceMax"];
const DETAIL: [&str; 8] = [
    "bedrooms",
    "aptType",
    "furnishing",
    "native",
    "ageGroup",
    "jobtype",
    "condition",
    "rentalPeriod",
];

/// The filters a question fills.
fn fills(q: Question) -> &'static [&'static str] {
    match q {
        Question::Area => &PLACE,
        Question::Price => &PRICE,
        Question::Rooms => &["bedrooms", "aptType"],
        Question::Condition => &["condition"],
        Question::Period => &["rentalPeriod"],
        Question::What | Question::Kind | Question::Wider => &[],
    }
}

fn without(f: &IndexMap<String, String>, keys: &[&str]) -> IndexMap<String, String> {
    f.iter()
        .filter(|(k, _)| !keys.contains(&k.as_str()))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

fn set(filters: &mut IndexMap<String, String>, key: &str, value: impl Into<String>) {
    filters.insert(key.to_owned(), value.into());
}

fn one(key: &str, value: impl Into<String>) -> IndexMap<String, String> {
    IndexMap::from([(key.to_owned(), value.into())])
}

fn is_district(slug: &str) -> bool {
    districts().iter().any(|d| d.slug == slug)
}

fn is_province(code: &str) -> bool {
    VN_PROVINCES.iter().any(|p| p.code == code)
}

fn has_facet(category: &str, subcategory: &str, key: &str) -> bool {
    let sub = Some(subcategory).filter(|s| !s.is_empty());
    facets_for(category, sub).iter().any(|f| f.key == key)
}

/// An address back into the filters it names, each one known; what is not is dropped.
#[must_use]
pub fn reading_of(href: Option<&str>) -> Reading {
    let Some(href) =
        href.filter(|h| utf16_len(h) <= HREF_MAX && (h.starts_with("/?") || h.starts_with("/vi?")))
    else {
        return Reading::default();
    };
    let query = href.split_once('?').map_or("", |(_, q)| q);
    let s = read_explorer_url(&Query::parse(query));
    let category = if is_concierge_category(&s.category) {
        s.category.clone()
    } else {
        String::new()
    };
    let subcategory = if !category.is_empty()
        && !is_hidden_subcategory(&s.subcategory)
        && subcategories_for(&category)
            .iter()
            .any(|x| x.slug == s.subcategory)
    {
        s.subcategory.clone()
    } else {
        String::new()
    };
    let mut filters = IndexMap::new();
    let listing_type = LISTING_TYPES.iter().any(|t| {
        serde_json::to_value(t.value).is_ok_and(|v| v.as_str() == Some(s.listing_type.as_str()))
    });
    if listing_type {
        set(&mut filters, "type", s.listing_type.clone());
    }
    if s.district != "all" && is_district(&s.district) {
        set(&mut filters, "district", s.district.clone());
    }
    if is_province(&s.province) {
        set(&mut filters, "province", s.province.clone());
    }
    if s.condition == "new" || s.condition == "used" {
        set(&mut filters, "condition", s.condition.clone());
    }
    if s.sort != ExplorerSort::Newest {
        set(&mut filters, "sort", s.sort.as_str());
    }
    if s.price_range != "all" {
        let mut ends = s.price_range.split('-');
        let amount = |v: &str| (1..=12).contains(&v.len()) && v.bytes().all(|b| b.is_ascii_digit());
        for key in PRICE {
            if let Some(v) = ends.next().filter(|v| amount(v)) {
                set(&mut filters, key, v);
            }
        }
    }
    if !category.is_empty() {
        for (k, v) in &s.custom_filters {
            if has_facet(&category, &subcategory, k) {
                set(&mut filters, k, v.clone());
            }
        }
    }
    Reading {
        category,
        subcategory,
        filters,
        words: search_words(&s.query),
    }
}

fn is_home(r: &Reading) -> bool {
    r.category == "rentals" && HOME_RENTAL_SUBCATS.contains(&r.subcategory.as_str())
}

const RIDES: [&str; 4] = [
    "motorbike-rental",
    "car-rental",
    "bicycle-rental",
    "ebike-rental",
];

/// The questions a view may still be asked, in the owner's order.
#[must_use]
pub fn questions_for(r: &Reading) -> Vec<Question> {
    use Question::{Area, Condition, Kind, Period, Price, Rooms, What};
    let all: &[Question] = match r.category.as_str() {
        "" if !r.words.is_empty() => &[Price, Condition, Area],
        "" => &[What],
        "rentals" if r.subcategory.is_empty() => &[Kind, Area],
        "rentals" if is_home(r) => &[Area, Price, Rooms],
        "rentals" if RIDES.contains(&r.subcategory.as_str()) => &[Area, Period],
        "rentals" if r.subcategory == "office-rental" => &[Area, Price],
        "rentals" => &[Area],
        "services" | "jobs" | "teachers" => &[Kind, Area],
        _ => &[Kind, Price, Condition, Area],
    };
    all.iter()
        .copied()
        .filter(|q| {
            !fills(*q).iter().any(|k| r.filter(k).is_some())
                && !(*q == Kind && (!r.subcategory.is_empty() || !r.words.is_empty()))
        })
        .collect()
}

fn line_of(q: Question, r: &Reading) -> &'static str {
    match q {
        Question::Kind if r.category == "services" => "ask-service",
        Question::Price if r.category == "rentals" => "ask-month",
        Question::Price => "ask-budget",
        Question::What => "ask-what",
        Question::Kind => "ask-kind",
        Question::Area => "ask-area",
        Question::Rooms => "ask-rooms",
        Question::Condition => "ask-condition",
        Question::Period => "ask-period",
        Question::Wider => "ask-wider",
    }
}

// ── the quick answers ───────────────────────────────────────────────────────

struct Counted {
    choice: Choice,
    count: i64,
}

fn counted(pick: String, en: &str, vi: &str, count: i64) -> Counted {
    Counted {
        choice: Choice {
            pick,
            en: en.to_owned(),
            vi: vi.to_owned(),
            min: None,
            max: None,
        },
        count,
    }
}

fn most(mut o: Vec<Counted>) -> Vec<Counted> {
    o.retain(|x| x.count > 0);
    o.sort_by_key(|o| std::cmp::Reverse(o.count));
    o.truncate(OPTIONS);
    o
}

/// Money as short as a button: 500k, 5M, 1.5B; 500k, 5 tr, 1,5 tỷ.
fn short(n: f64, vi: bool) -> String {
    let (v, unit) = if n >= 1e9 {
        (n / 1e9, if vi { " tỷ" } else { "B" })
    } else if n >= 1e6 {
        (n / 1e6, if vi { " tr" } else { "M" })
    } else {
        (n / 1e3, "k")
    };
    let s = number::to_string(number::from_text(&number::to_fixed(v, 1)));
    let s = if vi { s.replacen('.', ",", 1) } else { s };
    format!("{s}{unit}")
}

fn price_choice(min: Option<f64>, max: Option<f64>) -> Choice {
    let say = |vi: bool| match (min, max) {
        (None, Some(max)) => format!("{} {}", if vi { "Dưới" } else { "Under" }, short(max, vi)),
        (Some(min), None) => format!("{} {}", if vi { "Trên" } else { "Over" }, short(min, vi)),
        (Some(min), Some(max)) => format!("{}–{}", short(min, vi), short(max, vi)),
        (None, None) => String::new(),
    };
    let text = |n: Option<f64>| n.map(number::to_string).unwrap_or_default();
    // Prices are whole đồng.
    #[allow(clippy::cast_possible_truncation)]
    let whole = |n: Option<f64>| n.map(|n| n as i64);
    Choice {
        pick: format!("price={}-{}", text(min), text(max)),
        en: say(false),
        vi: say(true),
        min: whole(min),
        max: whole(max),
    }
}

/// `countInRange(h, lo, hi).count`.
#[allow(clippy::cast_precision_loss)]
fn count_in_range(h: &PriceHistogram, lo: Option<f64>, hi: Option<f64>) -> f64 {
    let raw_l = lo.filter(|v| v.is_finite()).unwrap_or(f64::NEG_INFINITY);
    let raw_h = hi.filter(|v| v.is_finite()).unwrap_or(f64::INFINITY);
    let bins = h.counts.len();
    if bins == 0 || raw_l > raw_h || raw_l > h.max || raw_h < h.min {
        return 0.0;
    }
    let low = if raw_l <= h.min {
        f64::NEG_INFINITY
    } else {
        raw_l
    };
    let high = if raw_h >= h.max { f64::INFINITY } else { raw_h };
    let mut n = 0.0;
    for (b, &count) in h.counts.iter().enumerate() {
        if count == 0 {
            continue;
        }
        let (Some(&a), Some(&c)) = (h.edges.get(b), h.edges.get(b + 1)) else {
            continue;
        };
        let last = b == bins - 1;
        // The bin's known prices and their exact counts; min or max can be the opening edge, counted once.
        let holds = |p: f64| p >= a && if last { p <= c } else { p < c };
        let mut points: Vec<(f64, i64)> = vec![(a, h.at_edge.get(b).copied().unwrap_or(0))];
        for (p, k) in [(h.min, h.at_min), (h.max, h.at_max)] {
            if holds(p) {
                match points.iter_mut().find(|(at, _)| at.total_cmp(&p).is_eq()) {
                    Some(point) => point.1 = k,
                    None => points.push((p, k)),
                }
            }
        }
        let mut known = 0;
        for (p, k) in points {
            known += k;
            if p >= low && p <= high {
                n += k as f64;
            }
        }
        let rest = count - known;
        if rest <= 0 {
            continue;
        }
        let s = a.max(h.min);
        let e = c.min(h.max);
        if low <= s && high >= e {
            n += rest as f64;
        } else if high <= s || low >= e {
        } else {
            n += (rest as f64 * (high.min(e) - low.max(s))) / (e - s);
        }
    }
    n
}

const RENTAL_PRICE_BANDS: [(Option<f64>, Option<f64>); 4] = [
    (None, Some(5e6)),
    (Some(5e6), Some(1e7)),
    (Some(1e7), Some(2e7)),
    (Some(2e7), None),
];

/// A home's price buttons are the site's own; anything else is cut in three where its own prices lie.
#[allow(clippy::cast_precision_loss)]
fn price_options(h: Option<&PriceHistogram>, rent: bool) -> Vec<Counted> {
    let Some(h) = h.filter(|h| h.total > 0) else {
        return Vec::new();
    };
    let mut bands = RENTAL_PRICE_BANDS.to_vec();
    if !rent {
        let mut sum = 0.0;
        let mut cuts: Vec<f64> = Vec::new();
        for (i, &n) in h.counts.iter().enumerate() {
            sum += n as f64;
            if cuts.len() < 2
                && sum >= (h.total as f64 * (cuts.len() + 1) as f64) / 3.0
                && i + 2 < h.edges.len()
                && let Some(&edge) = h.edges.get(i + 1)
            {
                cuts.push(edge);
            }
        }
        let (Some(&first), Some(&last)) = (cuts.first(), cuts.last()) else {
            return Vec::new();
        };
        bands = vec![(None, Some(first))];
        if let Some(&second) = cuts.get(1) {
            bands.push((Some(first), Some(second)));
        }
        bands.push((Some(last), None));
    }
    bands
        .into_iter()
        .map(|(min, max)| {
            #[allow(clippy::cast_possible_truncation)]
            let count = number::round(count_in_range(h, min, max)) as i64;
            Counted {
                choice: price_choice(min, max),
                count,
            }
        })
        .filter(|o| o.count > 0)
        .collect()
}

/// "Go Vap District", "Thu Duc City" on a button.
fn no_note(s: &str) -> String {
    static NOTE: LazyLock<Re> = LazyLock::new(|| Re::new(r" \(.*\)$| (?:District|City)$"));
    // Without the `i` flag in TypeScript, and every name is spelled so.
    NOTE.blank(s, "")
}

fn facet_options(category: &str, sub: &str, key: &str) -> Vec<eno_base::taxonomy::FacetOption> {
    let sub = Some(sub).filter(|s| !s.is_empty());
    facets_for(category, sub)
        .into_iter()
        .find(|f| f.key == key)
        .map(|f| f.options)
        .unwrap_or_default()
}

fn area_options(r: &Reading, c: &Counts) -> Vec<Counted> {
    if r.category == "teachers" {
        return most(
            facet_options("teachers", &r.subcategory, "workIn")
                .iter()
                .map(|o| {
                    counted(
                        format!("workIn={}", o.value),
                        &o.label,
                        &o.label_vi,
                        c.of_attr("workIn", &o.value),
                    )
                })
                .collect(),
        );
    }
    // Districts 2 and 9 are part of Thủ Đức and counted with it.
    let found: Vec<Counted> = districts()
        .iter()
        .filter(|d| !["all", "d2", "d9"].contains(&d.slug.as_str()))
        .map(|d| {
            counted(
                format!("district={}", d.slug),
                &no_note(&d.name_en),
                &no_note(&d.name),
                c.facet("area", &d.slug),
            )
        })
        .collect();
    // The city itself only where most of its listings name no district.
    let known: i64 = found.iter().map(|d| d.count).sum();
    let cities = VN_PROVINCES
        .iter()
        .map(|p| {
            counted(
                format!("province={}", p.code),
                p.name_en,
                p.name,
                c.facet("province", p.name_en),
            )
        })
        .filter(|x| x.choice.pick != "province=79" || known.saturating_mul(2) < x.count);
    let mut all = found;
    all.extend(cities);
    most(all)
}

fn options_for(q: Question, r: &Reading, c: &Counts) -> Vec<Counted> {
    match q {
        Question::What => most(
            TAXONOMY
                .iter()
                .filter(|x| is_concierge_category(&x.slug))
                .map(|x| {
                    counted(
                        format!("category={}", x.slug),
                        &x.name,
                        &x.name_vi,
                        c.facet("category", &x.slug),
                    )
                })
                .collect(),
        ),
        Question::Kind => most(
            subcategories_for(&r.category)
                .iter()
                .filter(|x| {
                    !is_hidden_subcategory(&x.slug) && !to_lower_case(&x.slug).ends_with("other")
                })
                .map(|x| {
                    counted(
                        format!("subcategory={}", x.slug),
                        &x.name,
                        &x.name_vi,
                        c.facet("subcategory", &x.slug),
                    )
                })
                .collect(),
        ),
        Question::Area => area_options(r, c),
        Question::Price => price_options(c.prices.as_ref(), r.category == "rentals"),
        Question::Condition => most(vec![
            counted(
                "condition=used".to_owned(),
                "Used",
                "Đã sử dụng",
                c.facet("condition", "used"),
            ),
            counted(
                "condition=new".to_owned(),
                "New",
                "Mới",
                c.facet("condition", "new"),
            ),
        ]),
        Question::Rooms => {
            let mut rooms = most(
                (1..=6)
                    .map(|n| {
                        let word = if n == 1 { "bedroom" } else { "bedrooms" };
                        counted(
                            format!("bedrooms={n}"),
                            &format!("{n} {word}"),
                            &format!("{n} phòng ngủ"),
                            c.of_attr("bedrooms", &n.to_string()),
                        )
                    })
                    .collect(),
            );
            rooms.sort_by(|a, b| a.choice.pick.cmp(&b.choice.pick));
            rooms
        }
        Question::Period => most(
            facet_options("rentals", &r.subcategory, "rentalPeriod")
                .iter()
                .map(|o| {
                    counted(
                        format!("rentalPeriod={}", o.value),
                        &o.label,
                        &o.label_vi,
                        c.of_attr("rentalPeriod", &o.value),
                    )
                })
                .collect(),
        ),
        Question::Wider => Vec::new(),
    }
}

/// Two answers at least, one of them leaving clearly fewer results.
#[allow(clippy::cast_precision_loss)]
fn splits(o: &[Counted], total: f64) -> bool {
    o.len() >= 2 && o.iter().any(|x| x.count as f64 <= total * 0.9)
}

// ── wider ───────────────────────────────────────────────────────────────────

/// What to let go of when nothing is there: what costs the person least first. `(pick, en, vi)`.
const WIDER: [(&str, &str, &str); 5] = [
    ("wide=area", "Any area", "Khu vực nào cũng được"),
    ("wide=price", "Any price", "Giá nào cũng được"),
    ("wide=detail", "Fewer details", "Bớt chi tiết"),
    ("wide=words", "Without the extra words", "Bỏ bớt từ khóa"),
    ("wide=all", "Show all of this kind", "Xem tất cả loại này"),
];

fn drop_for(pick: &str, r: &Reading) -> Reading {
    let keep = r.clone();
    match pick {
        "wide=area" => Reading {
            filters: without(&r.filters, &PLACE),
            ..keep
        },
        "wide=price" => Reading {
            filters: without(&r.filters, &PRICE),
            ..keep
        },
        "wide=detail" => Reading {
            filters: without(&r.filters, &DETAIL),
            ..keep
        },
        "wide=words" if !r.category.is_empty() || !r.filters.is_empty() => Reading {
            words: String::new(),
            ..keep
        },
        "wide=all" if !r.category.is_empty() => Reading {
            category: r.category.clone(),
            subcategory: r.subcategory.clone(),
            ..Reading::default()
        },
        _ => keep,
    }
}

async fn wider<L: Look>(r: &Reading, lang: &str, look: &L) -> Vec<Choice> {
    let here = view_of(r, lang).map(|v| v.href);
    let mut seen: Vec<String> = here.into_iter().collect();
    let mut tries = Vec::new();
    for w in WIDER {
        let Some(view) = view_of(&drop_for(w.0, r), lang) else {
            continue;
        };
        if !seen.contains(&view.href) {
            seen.push(view.href.clone());
            tries.push((w, view.href));
        }
    }
    let found = join_all(tries.iter().map(|(_, href)| look.total(href.clone()))).await;
    let some: Vec<_> = tries
        .iter()
        .zip(found)
        .filter(|(_, n)| n.unwrap_or(0) > 0)
        .map(|((w, _), _)| *w)
        .collect();
    // "Show all" only where no single thing helps.
    let many = some.len() > 1;
    some.into_iter()
        .filter(|w| !many || w.0 != "wide=all")
        .take(4)
        .map(|(pick, en, vi)| Choice {
            pick: pick.to_owned(),
            en: en.to_owned(),
            vi: vi.to_owned(),
            min: None,
            max: None,
        })
        .collect()
}

// ── an answer, in the context of the question ───────────────────────────────

struct Patterns {
    filler: Re,
    tail: Re,
    end: Re,
    any: Re,
    yes: Re,
    no: Re,
    cheaper: Re,
    than_a_number: Re,
    age: Re,
    dearer: Re,
    bigger: Re,
    smaller: Re,
    afresh: Re,
    wants: Re,
    district_no: Re,
    either: Re,
    either_condition: Re,
    not_this: Re,
    my_place: Re,
    first_number: Re,
    rooms: Re,
    lone: Re,
    numbers: Re,
    condition: [(Re, &'static str); 2],
    period: [(Re, &'static str); 4],
    dots: Re,
    odd_dots: Re,
    curly: Re,
    digits_only: Re,
    commas: Re,
    end_marks: Re,
    polite: Re,
    about_area: Re,
    about_price: Re,
    the_ones: Re,
    worded: Re,
    number_word: Re,
    room_word: Re,
    money_word: Re,
    district_word: Re,
    bound: Re,
    over_word: Re,
    room_number: Re,
    article: Re,
    buys: Re,
    instead: Re,
    filler_word: Re,
    with_word: Re,
    marks_out: Re,
    last_marks: Re,
    plain_do: Re,
    round_split: Re,
    buy_or_rent: Re,
    no_name: Re,
}

fn whole(body: &str) -> Re {
    Re::new(&format!("^(?:{body})$"))
}

static P: LazyLock<Patterns> = LazyLock::new(|| {
    Patterns {
    filler: Re::new(r"^(?:(?:um+|uh+|er+|erm|ok(?:ay)?|well|oh|so|yes|yeah|yep|maybe|probably|(?:i|we) (?:can|could|want to|would|will) (?:pay|spend|afford)|(?:my |our |the )?budget(?: is)?|ngân sách|i think|i guess|about|around|like|just|please|ừm*|à|ờ|dạ|vâng|ừ|chắc|chắc là|có lẽ|tầm|khoảng|cỡ|ở|in|for)[\s,]+)+"),
    tail: Re::new(r"[\s,]+(?:please|thanks|thank you|nhé|nha|ạ|đi|thôi|yet|for now|chưa|is (?:fine|enough)|là đủ|is ok(?:ay)?|would be (?:good|fine|nice)|cũng được)$"),
    end: whole("(?:no[, ]*)?(?:stop|that'?s (?:all|it|enough|fine|good)(?: for now)?|that is (?:all|it)|enough|done|i'?m (?:done|good|fine)|we'?re done|finished|no more(?: questions)?|no thanks?|no thank you|thanks?(?: you)?(?: very much| so much)?|(?:good)?bye|cancel|quit|nothing(?: else)?|never ?mind|(?:thôi|được rồi|dạ|vâng|ừ|ok)?[, ]*(?:thôi|được rồi thôi|thôi được(?: rồi)?|đủ rồi|vậy là đủ|thế là đủ|vậy thôi|thế thôi|xong|xong rồi|hết rồi|dừng|dừng lại|kết thúc|không cần nữa|không hỏi nữa|cảm ơn|cám ơn|không,? cảm ơn|tạm biệt)(?: (?:nhé|bạn|nha|em|ạ))?)"),
    any: Re::new(r"^(?:(?:it )?(?:does ?n[o']?t|does not|don'?t|do not) (?:really )?(?:matter|mind|care)|i (?:don'?t|do not) (?:mind|care|know)|any(?:thing|where|one| (?:area|place|district|price|budget|kind|type|one|condition|of them))?(?: is (?:fine|ok(?:ay)?|good))?|no (?:preference|limit|budget|matter)|whatever|whichever|either(?: one)?|both|all(?: of them)?|everything|everywhere|not sure|no idea|skip(?: (?:it|this|that))?|next(?: question)?|(?:sao|gì|đâu|nào|thế nào|loại nào|khu nào|khu vực nào|chỗ nào|quận nào|giá nào|bao nhiêu|cái nào)(?: cũng)?(?: được)?|bất kỳ(?: .{1,12})?|không quan trọng|tùy(?: bạn)?|tuỳ(?: bạn)?|không biết|chưa biết|chưa rõ|cả hai|tất cả|bỏ qua|không giới hạn|thoải mái)$"),
    yes: whole("yes|yeah|yep|sure|ok(?:ay)?|please(?: do)?|do it|go ahead|yes please|look wider|wider|có|ừ|ừm|vâng|dạ|được|đồng ý|ok nhé|tìm rộng hơn|rộng hơn|được chứ|tìm đi"),
    no: whole("(?:no|not)(?: really)?|nope|nah|không|ko|không cần(?: đâu)?|khỏi"),
    cheaper: Re::new(r"(?:^|\s)(?:cheaper|less(?: expensive)?|lower(?: price)?|too expensive|too much|rẻ hơn|thấp hơn|ít tiền hơn|mắc quá|đắt quá|cao quá|re hon)(?=\s|$)"),
    than_a_number: Re::new(r"(?:^|\s)(?:(?:less|cheaper|lower|more|higher) than|rẻ hơn|thấp hơn|ít hơn|cao hơn|đắt hơn) (?:a hundred|one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|fifteen|twenty|thirty|một|hai|ba|bốn|năm|sáu|bảy|tám|chín|mười)(?=\s|$)"),
    age: Re::new(r"(?:^|\s|-)(?:years?|yrs?|months?|weeks?)[\s-]olds?(?=\s|$)"),
    dearer: Re::new(r"(?:^|\s)(?:more expensive|pricier|higher(?: price)?|too cheap|đắt hơn|mắc hơn|cao cấp hơn|cao hơn|rẻ quá)(?=\s|$)"),
    bigger: Re::new(r"(?:^|\s)(?:bigger|larger|more (?:space|rooms?|bedrooms?)|too small|rộng hơn|to hơn|lớn hơn|nhỏ quá|chật quá|nhiều phòng hơn)(?=\s|$)"),
    smaller: Re::new(r"(?:^|\s)(?:smaller|fewer (?:rooms?|bedrooms?)|too big|nhỏ hơn|bé hơn|to quá|rộng quá|ít phòng hơn)(?=\s|$)"),
    afresh: Re::new(r"^(?:(?:no|wait|không|à|à không|khoan)[, ]+)*(?:actually|instead|rather|i(?:'m| am) (?:now )?looking for|i (?:now )?(?:want|need) (?:to (?:find|rent|buy|hire) )?(?:an? |some )|looking for|find me|show me|thật ra|thực ra|thay vào đó|(?:tôi|mình) (?:muốn|cần) (?:tìm|thuê|mua)|đổi sang|chuyển sang|tìm)(?:\b|(?=\s|$))"),
    wants: Re::new(r"^(?:(?:no|not|không)[, ]+)*(?:i (?:now )?(?:want|need)|(?:tôi|mình) (?:muốn|cần))"),
    district_no: Re::new(r"^(?:district|quận|quan|q\.?|d)\s?(\d{1,2})$"),
    either: Re::new(r"(?:^|\s)(\S+) (?:or|hoặc|hay) (\S+)"),
    either_condition: Re::new(r"(?:^|\s)(?:(?:new|mới) (?:or|hoặc|hay) (?:used|old|second[- ]?hand|cũ)|(?:used|old|cũ) (?:or|hoặc|hay) (?:new|mới))(?=\s|$)"),
    not_this: Re::new(r"(?:^|\s)(?:not|no|don'?t (?:want|need)|nothing|không(?: cần| phải| muốn| lấy)?|đừng)(?: an?)?(?: brand)?\s+$"),
    my_place: Re::new("^(?:at |to |near |ở |tại |gần )?(?:my |our )?(?:home|house|place|nhà)(?: (?:tôi|mình|em|của tôi|của mình))?$"),
    first_number: Re::new(r"^(one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|fifteen|twenty|thirty|một|hai|ba|bốn|năm|sáu|bảy|tám|chín|mười|hai mươi|ba mươi)(?= (?:to|đến|tới) )"),
    rooms: Re::new(r"(?:^|\s)([1-6])\s*-?\s*(?:bed ?rooms?|beds?|rooms?|br|bdr|pn|phòng ngủ|phòng)(?=\s|$)"),
    lone: Re::new(r"^(?:district |quận |q\.? ?|d|số )?(\d+(?:[.,]\d+)?)(?: (?:million|millions|triệu|tr|m))?$"),
    numbers: Re::new(r"^(?:from |từ |between )?(\d+(?:[.,]\d+)?)\s*(?:-|–|to|and|đến|tới)\s*(\d+(?:[.,]\d+)?)$"),
    condition: [
        (Re::new(r"(?:^|\s)(?:used|second[- ]?hand|pre-?owned|old|cũ|đã (?:qua )?(?:sử dụng|dùng)|2nd hand|xài rồi)(?=\s|$)(?!\s(?:navy|spice|school)(?:\s|$))"), "used"),
        (Re::new(r"(?:^|\s)(?:brand[- ]new|new|mới(?: tinh)?|chưa (?:dùng|sử dụng))(?=\s|$)(?!\s(?:balance|era|york|zealand)(?:\s|$))"), "new"),
    ],
    period: [
        ("hour|hours|hourly|giờ", "hourly"),
        ("day|days|daily|ngày", "daily"),
        ("week|weeks|weekly|tuần", "weekly"),
        ("month|months|monthly|tháng", "monthly"),
    ]
    .map(|(w, to)| {
        let source = format!(r"(?:^|\s)(?:(?:by|for|per|less than|about|theo|mỗi|thuê|khoảng) )?(?:(?:the|a|an|one|two|three|four|five|six|seven|ten|một|hai|ba|bốn|năm|sáu|bảy|mười|a few|vài|\d+) )?(?:{w})(?=\s|$)");
        (Re::new(&source), to)
    }),
    dots: Re::new(r"[?!…。.]+(?=\s|$)"),
    odd_dots: Re::new(r#"[?!…。？！"“”.]+(?=\s|$)"#),
    curly: Re::new("’"),
    digits_only: Re::new(r"^\d+$"),
    commas: Re::new(","),
    end_marks: Re::new(r"[\s,]+$"),
    polite: Re::new(r"^(?:dạ|ok(?:ay)?|oh|well|um+|uh+|yes|yeah|vâng) (?=\S)"),
    about_area: Re::new("area|place|district|where|khu|quận|đâu|chỗ"),
    about_price: Re::new("price|budget|giá|bao nhiêu"),
    the_ones: Re::new(r"(?:^|\s)(?:an?|the|ones?|something|somewhere|anything|it|that|cái|chỗ|nào|gì)(?=\s|$)"),
    worded: Re::new(r"^[\p{L}\s-]+$"),
    number_word: Re::new(r"^(?:one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve|fifteen|twenty|thirty|một|hai|ba|bốn|năm|sáu|bảy|tám|chín|mười)(?=\s|$)"),
    room_word: Re::new("room|phòng"),
    money_word: Re::new("million|triệu|tr$|m$"),
    district_word: Re::new("^(?:district|quận)"),
    bound: Re::new(r"^(under|below|less than|cheaper than|lower than|up to|max(?:imum)?|dưới|rẻ hơn|thấp hơn|ít hơn|tối đa|không quá|over|above|more than|from|trên|từ) (\d+(?:[.,]\d+)?|[\p{L} ]{2,12})$"),
    over_word: Re::new("over|above|more|from|trên|từ"),
    room_number: Re::new(r"^(một|hai|ba|bốn|năm|sáu|one|two|three|four|five|six)(?=\s(?:phòng|rooms?)(?:\s|$))"),
    article: Re::new(r"(?:^|\s)(?:an?|some)\s*$"),
    buys: Re::new(r"(?:^|\s)(?:buy|buying|for sale|mua|bán)(?=\s|$)"),
    instead: Re::new(r"(?:^|\s)(?:instead|actually|thay vào đó|thật ra|thực ra)(?=\s|$)"),
    filler_word: Re::new("^(?:instead|actually|rather|thật|ra|sang|đổi|chuyển|tìm|one|ones|rent|for|cái|đó|đi|yes|có|vâng|dạ|là|not|no|không)$"),
    with_word: Re::new(r"^(?:with|near|has|have|có|gần|kèm)\s"),
    marks_out: Re::new(r"[^\p{L}\p{M}\p{N}]+"),
    last_marks: Re::new(r"[.!?]+$"),
    plain_do: Re::new("^đồ (?=.{4})"),
    round_split: Re::new(r"^\d{1,3}(?:[.,]\d{3})+$"),
    buy_or_rent: Re::new(r"(?:^|[^\p{L}\p{M}])(?:buy|buying|bought|purchase|sale|sell|selling|used|second[- ]?hand|(?:pre[- ]?)?owned|new|under|below|mua|bán|ban|cũ|cu|mới|dưới|rent|rental|rentals|renting|hire|thuê|thue|(?:по)?куп\p{L}*|прод\p{L}*|аренд\p{L}*)(?![\p{L}\p{M}])"),
    no_name: Re::new("^(?:a|an|the|as|in|on|of|so|and|or|but|if|is|its|it's|i|im|i'm|you|your|youre|you're|we|were|we're|he|she|they|there|here|this|that|these|those|what|when|where|are|am|was|does|can|could|would|will|just|like|please|inside|within|around|anywhere|somewhere|area|um+|uh+|ah|oh|hmm+|yeah|yes|well|là|thì|mà|ạ|nhé|nha|ừ|à|đó|này|bạn|tôi|mình|đi)$"),
}
});

/// A price nobody would name to the đồng: two figures.
fn round_price(n: f64) -> f64 {
    let step = 10f64.powf((n.log10().floor() - 1.0).max(0.0));
    number::round(n / step) * step
}

/// "2,5" and "2.5" are a half; "50.000" and "1,500,000" have a thousand's mark.
fn figure(s: &str) -> f64 {
    let s = if P.round_split.test(s) {
        s.replace(['.', ','], "")
    } else {
        s.replacen(',', ".", 1)
    };
    number::from_text(&s)
}

/// A bare number as a budget: millions of đồng; for things, three figures are thousands. `None`: no price anyone pays.
fn budget(n: f64, r: &Reading) -> Option<f64> {
    if n >= 10_000.0 {
        return Some(n);
    }
    match r.category.as_str() {
        "rentals" => (0.5..500.0).contains(&n).then_some(n * 1e6),
        // For a car "500" is million, for a phone thousand.
        "vehicles" => (n > 0.0 && n < 5_000.0).then_some(n * 1e6),
        _ if (100.0..1_000.0).contains(&n) => Some(n * 1e3),
        _ => (n > 0.0 && n < 100.0).then_some(n * 1e6),
    }
}

enum Heard {
    End,
    Unclear,
    Yes,
    Any(Question),
    Ask(Question),
    More(Reading),
    New(Reading),
}

fn put(r: &Reading, q: Question, to: IndexMap<String, String>) -> Reading {
    let mut filters = without(&r.filters, fills(q));
    filters.extend(to);
    Reading {
        filters,
        ..r.clone()
    }
}

/// Another shelf under the search so far; what the new one does not take is dropped by the view.
fn shelf(r: &Reading, category: &str, subcategory: &str) -> Reading {
    Reading {
        category: category.to_owned(),
        subcategory: subcategory.to_owned(),
        filters: without(&r.filters, &["type"]),
        words: String::new(),
    }
}

fn folded(s: &str) -> String {
    trim(&P.marks_out.blank(&nfc(&to_lower_case(s)), " ")).to_owned()
}

/// The answer names one of the shelves the question offers, in its own words.
fn named_shelf(t: &str, asking: Option<Question>, r: &Reading) -> Option<Reading> {
    let said = P.plain_do.replace_one(&folded(t), |_, _| String::new());
    if utf16_len(&said) < 3 {
        return None;
    }
    let has = |names: [&str; 2]| {
        names.iter().any(|n| {
            let f = folded(n);
            f == said || (utf16_len(&said) > 3 && f.split(' ').count() > 1 && f.contains(&said))
        })
    };
    match asking {
        Some(Question::Kind) => subcategories_for(&r.category)
            .iter()
            .find(|x| !is_hidden_subcategory(&x.slug) && has([&x.name, &x.name_vi]))
            .map(|s| shelf(r, &r.category, &s.slug)),
        Some(Question::What) => TAXONOMY
            .iter()
            .find(|x| is_concierge_category(&x.slug) && has([&x.name, &x.name_vi]))
            .map(|c| shelf(r, &c.slug, "")),
        _ => None,
    }
}

/// `/pattern/.exec(t)[1]`.
fn first_group(re: &Re, t: &str) -> Option<String> {
    re.exec(t).map(|m| group(&m, t, 1).to_owned())
}

fn says_number(w: &str) -> bool {
    P.digits_only.test(w) || say_number(w).is_some()
}

fn spoken_out(n: Option<f64>) -> String {
    n.map_or_else(|| "null".to_owned(), number::to_string)
}

fn hear(talk: &Talk, r: &Reading, sentence: &str, names: &Names) -> Heard {
    let p = &*P;
    let asking = talk.asking.flatten();
    let raw = one_space(&p.dots.blank(&nfc(sentence), " "));
    if let Some(m) = p.either.exec(&raw)
        && says_number(group(&m, &raw, 1))
        && says_number(group(&m, &raw, 2))
    {
        return Heard::Unclear;
    }
    let spelled = p
        .first_number
        .replace_one(&raw, |m, s| spoken_out(say_number(group(m, s, 0))));
    let flat = p.curly.blank(&nfc(&spelled), "'");
    let flat = one_space(&p.odd_dots.blank(&flat, " "));
    let mut t = p.end_marks.blank(&digits(&flat), "");
    if p.end.test(&t) {
        return Heard::End;
    }
    let meant = meant_elsewhere(&raw);
    match meant {
        Some(Meant::End) => return Heard::End,
        Some(Meant::No) if asking == Some(Question::Wider) => return Heard::End,
        Some(_) if asking == Some(Question::Wider) => return Heard::Yes,
        Some(Meant::Any | Meant::No) => return asking.map_or(Heard::Unclear, Heard::Any),
        Some(Meant::Yes) => return Heard::Unclear,
        None => {}
    }
    // "yes, please", "dạ không ạ": the politeness around it says nothing.
    let short = one_space_keep_ends(&p.commas.blank(&t, " "));
    let short = trim(&p.tail.replace_one(&short, |_, _| String::new())).to_owned();
    let bare = p.polite.replace_one(&short, |_, _| String::new());
    let is = |re: &Re| re.test(&t) || re.test(&short) || re.test(&bare);
    if asking == Some(Question::Wider) {
        if is(&p.no) {
            return Heard::End;
        }
        if is(&p.yes) {
            return Heard::Yes;
        }
    }
    if let Some(asking) = asking
        && is(&p.no)
    {
        return Heard::Any(asking);
    }
    if p.either_condition.test(&t) {
        return Heard::Any(Question::Condition);
    }
    if p.any.test(&t) {
        let about = if p.about_area.test(&t) {
            Some(Question::Area)
        } else if p.about_price.test(&t) {
            Some(Question::Price)
        } else {
            None
        };
        // "Shall I look wider?" "Doesn't matter." is a yes.
        if asking == Some(Question::Wider) && about.is_none() {
            return Heard::Yes;
        }
        return about.or(asking).map_or(Heard::Unclear, Heard::Any);
    }
    loop {
        let next = p.filler.replace_one(&t, |_, _| String::new());
        let next = trim(&p.tail.replace_one(&next, |_, _| String::new())).to_owned();
        if next == t {
            break;
        }
        t = next;
    }
    if p.end.test(&t) {
        return Heard::End;
    }
    if let Some(asking) = asking
        && p.any.test(&t)
    {
        return Heard::Any(asking);
    }
    if t.is_empty() {
        return Heard::Unclear;
    }

    let mut fresh = p.afresh.test(&t);
    let mut adds = false;
    if fresh {
        let rest = trim(&p.afresh.replace_one(&t, |_, _| " ".to_owned())).to_owned();
        let wish = read(&rest, names);
        let answers = wish.words.is_empty()
            || p.lone.test(&rest)
            || say_number(&rest).is_some()
            || p.rooms.test(&rest)
            || p.condition.iter().any(|(w, _)| w.test(&rest));
        // Said about the home, the ride or the service on screen; among things for sale, any name is another thing.
        if !rest.is_empty()
            && wish.category.is_empty()
            && (answers
                || (p.wants.test(&t)
                    && matches!(
                        r.category.as_str(),
                        "rentals" | "services" | "jobs" | "teachers"
                    )))
        {
            t = rest;
            fresh = false;
            adds = true;
        }
    }
    if asking == Some(Question::Area) && p.my_place.test(&t) {
        return Heard::Unclear;
    }
    let value = |key: &str| {
        r.filters
            .get(key)
            .map_or(f64::NAN, |v| number::from_text(v))
    };
    let truthy = |v: f64| !v.is_nan() && v != 0.0;
    let (max, min, beds) = (value("priceMax"), value("priceMin"), value("bedrooms"));
    // Relative to what is on screen, when nothing else is named.
    if t.split(' ').count() <= 6
        && !t.bytes().any(|b| b.is_ascii_digit())
        && !p.than_a_number.test(&t)
        && !(asking == Some(Question::Period) && p.period.iter().any(|(w, _)| w.test(&t)))
    {
        // "something cheaper in Binh Thanh": the place too.
        let there = |re: &Re, to: Reading| {
            let rest = re.replace_one(&t, |_, _| " ".to_owned());
            let place: IndexMap<String, String> = read(trim(&rest), names)
                .filters
                .into_iter()
                .filter(|(k, _)| PLACE.contains(&k.as_str()))
                .collect();
            merge(&to, &place, "")
        };
        // "a higher floor", "less noisy": a word that is left says it is not about the price.
        let price = |re: &Re| {
            re.test(&t) && {
                let rest = re.replace_one(&t, |_, _| " ".to_owned());
                let rest = p.the_ones.blank(&rest, " ");
                read(trim(&rest), names).words.is_empty()
            }
        };
        let sorted = |sort: &str| {
            let mut to = r.clone();
            set(&mut to.filters, "sort", sort);
            to
        };
        if price(&p.cheaper) {
            let to = if !truthy(max) && truthy(min) {
                put(r, Question::Price, one("priceMax", number::to_string(min)))
            } else if truthy(max) {
                let mut to = one("priceMax", number::to_string(round_price(max * 0.75)));
                if truthy(min) && min < max * 0.75 {
                    set(&mut to, "priceMin", number::to_string(min));
                }
                put(r, Question::Price, to)
            } else {
                sorted("price-low")
            };
            return Heard::More(there(&p.cheaper, to));
        }
        if price(&p.dearer) {
            let to = if truthy(max) {
                put(r, Question::Price, one("priceMin", number::to_string(max)))
            } else {
                sorted("price-high")
            };
            return Heard::More(there(&p.dearer, to));
        }
        if is_home(r) && (p.bigger.test(&t) || p.smaller.test(&t)) {
            let to = beds + if p.bigger.test(&t) { 1.0 } else { -1.0 };
            return if !truthy(beds) {
                Heard::Ask(Question::Rooms)
            } else if !(1.0..=6.0).contains(&to) && !to.is_nan() {
                Heard::Unclear
            } else {
                Heard::More(put(
                    r,
                    Question::Rooms,
                    one("bedrooms", number::to_string(to)),
                ))
            };
        }
    }
    if !fresh {
        if let Some(d) = first_group(&p.district_no, &t) {
            let slug = format!("d{d}");
            let key = if r.category == "teachers" {
                "workIn"
            } else {
                "district"
            };
            return if is_district(&slug) {
                Heard::More(put(r, Question::Area, one(key, slug)))
            } else {
                Heard::Unclear
            };
        }
        if asking == Some(Question::Period)
            && let Some((re, to)) = p.period.iter().find(|(w, _)| w.test(&t))
            && trim(&re.replace_one(&t, |_, _| String::new())).is_empty()
        {
            return Heard::More(put(r, Question::Period, one("rentalPeriod", *to)));
        }
        let lone = first_group(&p.lone, &t).or_else(|| {
            let n = say_number(&t)?;
            (p.worded.test(&t)
                && p.number_word.test(&t)
                && t.split(' ').count() <= 3
                && !p.room_word.test(&t))
            .then(|| number::to_string(n))
        });
        let v = lone.as_deref().map_or(f64::NAN, figure);
        let money = lone.is_some() && p.money_word.test(&t);
        if truthy(v) && !money {
            let whole = v.fract() == 0.0;
            if asking == Some(Question::Area) {
                let slug = format!("d{}", number::to_string(v));
                return if whole && is_district(&slug) {
                    Heard::More(put(r, Question::Area, one("district", slug)))
                } else {
                    Heard::Unclear
                };
            }
            if asking == Some(Question::Rooms) {
                return if whole && (1.0..=6.0).contains(&v) {
                    Heard::More(put(
                        r,
                        Question::Rooms,
                        one("bedrooms", number::to_string(v)),
                    ))
                } else {
                    Heard::Unclear
                };
            }
        }
        if truthy(v) && (asking == Some(Question::Price) || money) {
            let b = if money { Some(v * 1e6) } else { budget(v, r) };
            return match b.filter(|b| truthy(*b)) {
                Some(b) => Heard::More(put(
                    r,
                    Question::Price,
                    one("priceMax", number::to_string(b)),
                )),
                None => Heard::Unclear,
            };
        }
        if truthy(v) && !p.district_word.test(&t) {
            return Heard::Unclear;
        }
        if asking == Some(Question::Price)
            && let Some(m) = p.numbers.exec(&t)
            && let (Some(a), Some(b)) = (
                budget(figure(group(&m, &t, 1)), r),
                budget(figure(group(&m, &t, 2)), r),
            )
            && a < b
        {
            let mut to = one("priceMin", number::to_string(a));
            set(&mut to, "priceMax", number::to_string(b));
            return Heard::More(put(r, Question::Price, to));
        }
        // "under 10" with no unit, asked for a budget.
        if asking == Some(Question::Price)
            && let Some(m) = p.bound.exec(&t)
        {
            let said = group(&m, &t, 2);
            let figured = figure(said);
            let amount = if truthy(figured) {
                figured
            } else {
                say_number(said).unwrap_or(0.0)
            };
            if let Some(b) = budget(amount, r).filter(|b| truthy(*b)) {
                let key = if p.over_word.test(group(&m, &t, 1)) {
                    "priceMin"
                } else {
                    "priceMax"
                };
                return Heard::More(put(r, Question::Price, one(key, number::to_string(b))));
            }
        }
        if let Some(named) = named_shelf(&t, asking, r) {
            return Heard::More(named);
        }
    }

    // Rooms and condition are read here: alone, they mean a home and a thing to the rules.
    let (mut rooms, mut condition, mut period) = (None::<String>, None::<&str>, None::<&str>);
    // "monthly in district 7 under 2 million": the rest is read as well.
    if asking == Some(Question::Period)
        && !fresh
        && let Some((re, to)) = p.period.iter().find(|(w, _)| w.test(&t))
    {
        period = Some(to);
        t = one_space(&re.replace_one(&t, |_, _| " ".to_owned()));
    }
    if r.category == "rentals" {
        t = p
            .room_number
            .replace_one(&t, |m, s| spoken_out(say_number(group(m, s, 0))));
        if let Some(m) = p.rooms.exec(&t)
            && (is_home(r) || r.subcategory.is_empty())
        {
            rooms = Some(group(&m, &t, 1).to_owned());
            t = trim(&format!(
                "{} {}",
                part(&t, 0..m.range.start),
                part(&t, m.range.end..t.len())
            ))
            .to_owned();
        }
    }
    let things = !matches!(
        r.category.as_str(),
        "rentals" | "services" | "jobs" | "teachers"
    );
    if things
        && !fresh
        && !p.age.test(&t)
        && let Some((re, state)) = p.condition.iter().find(|(w, _)| w.test(&t))
        && t.split(' ').count() <= 5
        && let Some(spot) = re.exec(&t)
    {
        let found = part(&t, spot.range.clone());
        // Past the one space the match may begin with.
        let lead = found
            .chars()
            .next()
            .filter(|c| js_compat::text::is_space(*c))
            .map_or(0, char::len_utf8);
        let before = part(&t, 0..spot.range.start + lead).to_owned();
        let no = p.not_this.exec(&before);
        condition = Some(match (&no, *state) {
            (Some(_), "new") => "used",
            (Some(_), _) => "new",
            (None, state) => state,
        });
        // "a new bed" is no home with one bedroom: the article goes with the word.
        let head = no
            .as_ref()
            .map_or(before.as_str(), |no| part(&before, 0..no.range.start));
        let head = p.article.replace_one(head, |_, _| " ".to_owned());
        t = one_space(&format!("{head} {}", part(&t, spot.range.end..t.len())));
    }
    // A renter who names a motorbike wants to rent it.
    let buys = p.buys.test(&t);
    let n = if t.is_empty() {
        Reading::default()
    } else {
        let said = p.instead.blank(&t, " ");
        if r.category == "rentals" && !buys {
            read(&format!("{said} for rent"), names)
        } else {
            read(&said, names)
        }
    };
    let mut n = n;
    if r.category == "rentals" && !buys && n.filters.get("type").is_some_and(|v| v == "rent") {
        n.filters.shift_remove("type");
    }
    let words = n
        .words
        .split(' ')
        .filter(|w| !w.is_empty() && !p.filler_word.test(w))
        .collect::<Vec<_>>()
        .join(" ");
    let mut facts = n.filters.clone();
    if let Some(rooms) = rooms {
        set(&mut facts, "bedrooms", rooms);
    }
    if let Some(condition) = condition {
        set(&mut facts, "condition", condition);
    }
    if let Some(period) = period {
        set(&mut facts, "rentalPeriod", period);
    }

    if !n.category.is_empty()
        && !(n.category == "rentals" && n.subcategory.is_empty() && r.category == "rentals")
    {
        let same = n.category == r.category;
        let next = Reading {
            category: n.category.clone(),
            subcategory: n.subcategory.clone(),
            filters: facts.clone(),
            words: words.clone(),
        };
        if same
            && (n.subcategory == r.subcategory || n.subcategory.is_empty())
            && !(fresh && !words.is_empty())
        {
            return Heard::More(merge(r, &facts, &words));
        }
        // The answer to "which kind?", or one home for another: what was said before stays.
        let answers = (r.category.is_empty() || (same && r.subcategory.is_empty()))
            && (matches!(asking, Some(Question::Kind | Question::What))
                || r.category.is_empty()
                || same);
        if (answers && !(r.category.is_empty() && !r.words.is_empty()))
            || (is_home(r) && is_home(&next))
        {
            return Heard::More(merge(
                &shelf(r, &next.category, &next.subcategory),
                &facts,
                &words,
            ));
        }
        return Heard::New(next);
    }
    if fresh && !words.is_empty() {
        return Heard::New(Reading {
            category: n.category,
            subcategory: n.subcategory,
            filters: facts,
            words,
        });
    }
    let count = if words.is_empty() {
        0
    } else {
        words.split(' ').count()
    };
    // "type" alone ("for rent") says nothing new here.
    if facts.keys().any(|k| k != "type") {
        return Heard::More(merge(r, &facts, if count <= 3 { &words } else { "" }));
    }
    // Only words: the name of a thing or a place; to a question with closed answers, only what "with …" adds.
    let open = matches!(
        asking,
        Some(Question::What | Question::Kind | Question::Area | Question::Wider) | None
    );
    // Nothing asked any more: a name is that something else.
    if count > 0 && asking.is_none() && !adds && !p.with_word.test(&t) {
        return Heard::New(Reading {
            words,
            ..Reading::default()
        });
    }
    // Letters no place and no shelf here is written in: it is no search word.
    if count > 0
        && !matches!(asking, None | Some(Question::What | Question::Kind))
        && other_script(&words)
    {
        return Heard::Unclear;
    }
    if count > 0 && count <= 4 && (open || adds || p.with_word.test(&t)) {
        return Heard::More(merge(r, &IndexMap::new(), &words));
    }
    Heard::Unclear
}

/// `replace(/\s+/g, ' ')`, the ends kept as one space.
fn one_space_keep_ends(s: &str) -> String {
    static SPACES: LazyLock<Re> = LazyLock::new(|| Re::new(r"\s+"));
    SPACES.blank(s, " ")
}

/// What was said now over what was said before: a place replaces a place, a price a price.
fn merge(r: &Reading, facts: &IndexMap<String, String>, words: &str) -> Reading {
    let mut filters = r.filters.clone();
    for group in [&PLACE[..], &PRICE[..]] {
        if group
            .iter()
            .any(|k| facts.get(*k).is_some_and(|v| !v.is_empty()))
        {
            filters = without(&filters, group);
        }
    }
    filters.extend(facts.iter().map(|(k, v)| (k.clone(), v.clone())));
    // Teachers say where they can teach.
    if r.category == "teachers"
        && let Some(code) = filters.get("province").filter(|c| !c.is_empty()).cloned()
    {
        let name = VN_PROVINCES
            .iter()
            .find(|p| p.code == code)
            .map_or("", |p| p.name_en);
        set(&mut filters, "workIn", name);
        filters.shift_remove("province");
    }
    if !r.category.is_empty() {
        filters.shift_remove("type");
    }
    let all = if !words.is_empty() && !to_lower_case(&r.words).contains(&to_lower_case(words)) {
        trim(&format!("{} {words}", r.words)).to_owned()
    } else {
        r.words.clone()
    };
    let words = if utf16_len(&all) > 60 {
        r.words.clone()
    } else {
        all
    };
    Reading {
        filters,
        words,
        ..r.clone()
    }
}

/// A quick answer, checked against what this view knows. `None`: none of ours.
fn picked(r: &Reading, pick: &str) -> Option<(Reading, Question)> {
    use Question::{Area, Condition, Kind, Period, Price, Rooms, What, Wider};
    let mut halves = pick.split('=');
    let key = halves.next().unwrap_or_default();
    let value = halves.next().unwrap_or_default();
    let facet = |k: &str| {
        !r.category.is_empty()
            && facet_options(&r.category, &r.subcategory, k)
                .iter()
                .any(|o| o.value == value)
    };
    let to = |q: Question, key: &str| Some((put(r, q, one(key, value)), q));
    match key {
        "type" if value == "sell" => {
            return Some((
                Reading {
                    filters: one("type", "sell"),
                    ..Reading::default()
                },
                Wider,
            ));
        }
        "category" if is_concierge_category(value) && CATEGORY_BY_SLUG.contains_key(value) => {
            return Some((shelf(r, value, ""), What));
        }
        "subcategory"
            if !is_hidden_subcategory(value)
                && subcategories_for(&r.category)
                    .iter()
                    .any(|s| s.slug == value) =>
        {
            let mut next = shelf(r, &r.category, value);
            next.words.clone_from(&r.words);
            return Some((next, Kind));
        }
        "district" if value != "all" && is_district(value) => return to(Area, "district"),
        "province" if is_province(value) => return to(Area, "province"),
        "workIn" if facet("workIn") => return to(Area, "workIn"),
        "bedrooms" if facet("bedrooms") => return to(Rooms, "bedrooms"),
        "rentalPeriod" if facet("rentalPeriod") => return to(Period, "rentalPeriod"),
        "condition" if value == "new" || value == "used" => return to(Condition, "condition"),
        _ => {}
    }
    if key == "price" {
        let (min, max) = value.split_once('-')?;
        let digits = |v: &str| v.len() <= 12 && v.bytes().all(|b| b.is_ascii_digit());
        if digits(min) && digits(max) && !(min.is_empty() && max.is_empty()) {
            let mut set_ = IndexMap::new();
            if !min.is_empty() {
                set(&mut set_, "priceMin", min);
            }
            if !max.is_empty() {
                set(&mut set_, "priceMax", max);
            }
            return Some((put(r, Price, set_), Price));
        }
    }
    let w = WIDER.iter().find(|x| key == "wide" && x.0 == pick)?;
    let q = match value {
        "area" => Area,
        "price" => Price,
        _ => Wider,
    };
    Some((drop_for(w.0, r), q))
}

// ── one step ────────────────────────────────────────────────────────────────

const QUESTION_TIME: Duration = Duration::from_millis(2_000);
const SECOND_COUNT_TIME: Duration = Duration::from_millis(800);

fn to_rent(subcategory: &str) -> Option<&'static str> {
    match subcategory {
        "motorbike" => Some("motorbike-rental"),
        "car" => Some("car-rental"),
        _ => None,
    }
}

fn add(asked: &mut Vec<Question>, q: Question) {
    if !asked.contains(&q) {
        asked.push(q);
    }
}

fn has_place(filters: &IndexMap<String, String>) -> bool {
    PLACE
        .iter()
        .any(|k| filters.get(*k).is_some_and(|v| !v.is_empty()))
}

/// `converse`: one step.
pub async fn converse<L: Look>(
    talk: &Talk,
    answer: Answer<'_>,
    lang: &str,
    names: &Names,
    look: &L,
) -> Step {
    let before = reading_of(talk.href.as_deref());
    let asking = talk.asking.flatten();
    let mut asked: Vec<Question> = Vec::new();
    for q in talk.asked.iter().flatten() {
        add(&mut asked, *q);
    }
    let mut r = before.clone();
    // What this answer is added to: nothing, for a new wish.
    let mut base = before.clone();
    let mut force = None;
    let lost = || Step::Lost {
        href: None,
        talk: talk.clone(),
    };

    match answer {
        Answer::Pick("end") => return Step::End { end: true },
        Answer::Pick("any") => match asking {
            Some(q) => add(&mut asked, q),
            None => return lost(),
        },
        Answer::Pick(pick) => {
            let Some((next, q)) = picked(&before, pick) else {
                return lost();
            };
            r = next;
            if q != Question::Wider {
                add(&mut asked, q);
            }
            if asking.is_none() && q == Question::What {
                asked.clear();
            }
        }
        Answer::Text(text) => {
            let said = tidy_sentence(text);
            if said.is_empty() {
                return lost();
            }
            // What eno.vn does not offer: the person's own words in the plain search.
            let heard = if edition_banned(&said) {
                Heard::New(Reading {
                    words: search_words(&said),
                    ..Reading::default()
                })
            } else if talk.href.as_deref().is_some_and(|h| !h.is_empty()) {
                hear(talk, &before, &said, names)
            } else if P
                .end
                .test(&P.last_marks.replace_one(&said, |_, _| String::new()))
                || meant_elsewhere(&said) == Some(Meant::End)
            {
                Heard::End
            } else {
                Heard::New(read(&said, names))
            };
            match heard {
                Heard::End => return Step::End { end: true },
                Heard::Unclear => return lost(),
                Heard::Any(q) => {
                    add(&mut asked, q);
                    r.filters = without(&before.filters, fills(q));
                }
                Heard::Ask(q) => {
                    force = Some(q);
                    asked.retain(|a| *a != q);
                }
                Heard::Yes => {
                    let first = wider(&before, lang, look).await.into_iter().next();
                    let Some((next, q)) = first.and_then(|f| picked(&before, &f.pick)) else {
                        return lost();
                    };
                    r = next;
                    if q != Question::Wider {
                        add(&mut asked, q);
                    }
                }
                Heard::More(next) => {
                    r = next;
                    if let Some(q) = asking.filter(|q| *q != Question::Wider)
                        && (fills(q)
                            .iter()
                            .any(|k| r.filters.get(*k) != before.filters.get(*k))
                            || (q == Question::Area && r.words != before.words)
                            || (fills(q).is_empty()
                                && (r.category != before.category
                                    || r.subcategory != before.subcategory)))
                    {
                        add(&mut asked, q);
                    }
                }
                Heard::New(next) => {
                    r = next;
                    base = Reading::default();
                    asked.clear();
                }
            }
        }
    }

    // A place, and beside it only words that name nothing ("As youre inside Hochimin City", misheard): they are no search.
    // Any word that could be a wish stays, and then nothing found is said.
    if let Answer::Text(text) = answer
        && r.words != base.words
        && !edition_banned(text)
        && has_place(&read(text, names).filters)
    {
        let own = if base.words.is_empty() {
            r.words.as_str()
        } else {
            r.words
                .strip_prefix(base.words.as_str())
                .unwrap_or(&r.words)
        };
        let own = one_space(own);
        if !own.is_empty() && own.split(' ').all(|w| P.no_name.test(w)) {
            r.words.clone_from(&base.words);
        }
    }
    // Everything let go of again: the shelf of everything.
    let Some(mut view) = view_of(&r, lang) else {
        return lost();
    };
    // What the view really holds: a filter this shelf has not is gone from it.
    r = reading_of(Some(&view.href));
    let mut total = look.total(view.href.clone()).await;
    let banned = edition_banned(&r.words);
    // "Motorbikes in Ho Chi Minh City", neither to buy nor to rent: the shelf that has them.
    if let (Some(n), Answer::Text(text), Some(rented)) = (total, answer, to_rent(&r.subcategory))
        && n <= FEW
        && !banned
        && base.category.is_empty()
        && before.category != "vehicles"
        && r.category == "vehicles"
        && r.words.is_empty()
        && r.filters.keys().all(|k| PLACE.contains(&k.as_str()))
        && !P.buy_or_rent.test(&nfc(text))
    {
        let to = Reading {
            category: "rentals".to_owned(),
            subcategory: rented.to_owned(),
            ..r.clone()
        };
        if let Some(rent) = view_of(&to, lang) {
            let counting = tokio::time::timeout(SECOND_COUNT_TIME, look.total(rent.href.clone()));
            let some = counting.await.ok().flatten();
            if let Some(some) = some.filter(|some| *some > 0 && *some > n.saturating_mul(3)) {
                r = reading_of(Some(&rent.href));
                view = rent;
                total = Some(some);
            }
        }
    }
    let step = |asking: Option<Question>, ask: Option<Asked>| Step::Found {
        href: view.href.clone(),
        said: view.said.clone(),
        total,
        talk: Talk {
            href: Some(view.href.clone()),
            asked: Some(asked.clone()),
            asking: Some(asking),
        },
        ask,
    };
    // Nothing is asked on about what eno.vn does not offer.
    let Some(n) = total.filter(|_| !banned) else {
        return step(None, None);
    };
    if n == 0 {
        let options = wider(&r, lang, look).await;
        return if options.is_empty() {
            step(None, None)
        } else {
            step(
                Some(Question::Wider),
                Some(Asked {
                    line: "ask-wider",
                    options,
                }),
            )
        };
    }
    let due: Vec<Question> = match force {
        Some(q) => vec![q],
        None if n <= FEW || asked.len() >= MAX_QUESTIONS => Vec::new(),
        None => questions_for(&r)
            .into_iter()
            .filter(|q| !asked.contains(q))
            .collect(),
    };
    if due.is_empty() {
        return step(None, None);
    }
    // What was found never waits long for the next question.
    let next = next_question(&view, &r, &due, force, n, lang, look);
    match tokio::time::timeout(QUESTION_TIME, next).await {
        Ok(Some((q, ask))) => step(Some(q), Some(ask)),
        _ => step(None, None),
    }
}

async fn next_question<L: Look>(
    view: &SearchView,
    r: &Reading,
    due: &[Question],
    force: Option<Question>,
    total: i64,
    lang: &str,
    look: &L,
) -> Option<(Question, Asked)> {
    let prices = due.contains(&Question::Price);
    let counts = look.counts(view.href.clone(), prices).await?;
    let mut counted = 0;
    for &q in due {
        let mut options = options_for(q, r, &counts);
        // The feed's facet counts leave the search words out; the prices do not. With words each answer is counted itself.
        if !r.words.is_empty() && q != Question::Price && splits(&options, f64::INFINITY) {
            counted += 1;
            // Two questions' worth at most.
            if counted > 2 {
                break;
            }
            let hrefs: Vec<Option<String>> = options
                .iter()
                .map(|o| {
                    let (next, _) = picked(r, &o.choice.pick)?;
                    view_of(&next, lang).map(|v| v.href)
                })
                .collect();
            let counts = join_all(hrefs.into_iter().map(|href| async move {
                match href {
                    Some(href) => look.total(href).await.unwrap_or(0),
                    None => 0,
                }
            }))
            .await;
            for (option, count) in options.iter_mut().zip(counts) {
                option.count = count;
            }
            options.retain(|o| o.count > 0);
        }
        #[allow(clippy::cast_precision_loss)]
        let splitting = splits(&options, total as f64);
        if !splitting && force != Some(q) {
            continue;
        }
        if options.is_empty() {
            continue;
        }
        let options = options.into_iter().map(|o| o.choice).collect();
        return Some((
            q,
            Asked {
                line: line_of(q, r),
                options,
            },
        ));
    }
    None
}

/// Every pattern compiles: a test asks.
#[cfg(test)]
pub(crate) fn everything_loads() -> bool {
    let p = &*P;
    [
        &p.filler,
        &p.tail,
        &p.end,
        &p.any,
        &p.yes,
        &p.no,
        &p.cheaper,
        &p.than_a_number,
        &p.age,
        &p.dearer,
        &p.bigger,
        &p.smaller,
        &p.afresh,
        &p.wants,
        &p.district_no,
        &p.either,
        &p.either_condition,
        &p.not_this,
        &p.my_place,
        &p.first_number,
        &p.rooms,
        &p.lone,
        &p.numbers,
        &p.dots,
        &p.odd_dots,
        &p.curly,
        &p.digits_only,
        &p.commas,
        &p.end_marks,
        &p.polite,
        &p.about_area,
        &p.about_price,
        &p.the_ones,
        &p.worded,
        &p.number_word,
        &p.room_word,
        &p.money_word,
        &p.district_word,
        &p.bound,
        &p.over_word,
        &p.room_number,
        &p.article,
        &p.buys,
        &p.instead,
        &p.filler_word,
        &p.with_word,
        &p.marks_out,
        &p.last_marks,
        &p.plain_do,
        &p.round_split,
        &p.buy_or_rent,
        &p.no_name,
    ]
    .iter()
    .all(|r| r.compiled())
        && p.condition.iter().all(|(r, _)| r.compiled())
        && p.period.iter().all(|(r, _)| r.compiled())
}

#[cfg(test)]
#[path = "converse_tests.rs"]
mod tests;
