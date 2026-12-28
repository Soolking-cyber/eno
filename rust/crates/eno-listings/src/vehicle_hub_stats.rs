//! `src/lib/vehicle-hub-stats.ts`; unit `shared:lib#64`, note `shared-lib-64.md`.
//!
//! `hcmcIsoDate` is `js_compat::intl::iso_day(ms, Zone::Vietnam)`.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use eno_base::utils::no_odd_letters;
use indexmap::IndexMap;
use js_compat::{
    number::{from_text, round},
    order::{Collation, LocaleOrder},
    text::{to_lower_case, trim, utf16_len},
};
use regress::Regex;
use serde::Serialize;
use serde_json::{Map, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RentalPeriod {
    Hourly,
    Daily,
    Weekly,
    Monthly,
}

/// A vehicle for rent, its attributes as an object: empty for text that is none.
#[derive(Clone, Debug)]
pub struct HubRow {
    pub id: String,
    pub price: f64,
    pub price_unit: String,
    pub attributes: Map<String, Value>,
    pub title: String,
    pub district: Option<String>,
}

/// `Listing.attributes`, read once.
#[must_use]
pub fn attributes_of(stored: Option<&str>) -> Map<String, Value> {
    let stored = stored.filter(|text| !text.is_empty());
    match stored.and_then(|text| js_compat::json::parse(text).ok()) {
        Some(Value::Object(attributes)) => attributes,
        _ => Map::new(),
    }
}

/// From this many prices on there is a median, from the other on a range.
pub const BAND_MIN: usize = 20;
pub const RANGE_MIN: usize = 5;

impl HubRow {
    fn text(&self, name: &str) -> Option<&str> {
        self.attributes.get(name)?.as_str()
    }

    /// `trustedHubRow`: a day price beside a monthly one counts only from a partner. As in TypeScript the stored text is searched for the
    /// name first, so a key written with a `\\u` escape stays.
    #[must_use]
    pub fn trusted(mut self, partner: bool, stored: Option<&str>) -> Self {
        if !partner && stored.is_some_and(|text| text.contains("dayPrice")) {
            self.attributes.shift_remove("dayPrice");
        }
        self
    }

    /// `periodOf`
    #[must_use]
    pub fn period(&self) -> Option<RentalPeriod> {
        match self.text("rentalPeriod") {
            Some("hourly") => Some(RentalPeriod::Hourly),
            Some("daily") => Some(RentalPeriod::Daily),
            Some("weekly") => Some(RentalPeriod::Weekly),
            Some("monthly") => Some(RentalPeriod::Monthly),
            _ => match self.price_unit.as_str() {
                "VND/hour" => Some(RentalPeriod::Hourly),
                "VND/day" => Some(RentalPeriod::Daily),
                "VND/week" => Some(RentalPeriod::Weekly),
                "VND/month" => Some(RentalPeriod::Monthly),
                _ => None,
            },
        }
    }

    /// `publishedDayPrice`
    #[must_use]
    pub fn day_price(&self) -> Option<f64> {
        let price = match self.period()? {
            RentalPeriod::Daily => self.price,
            RentalPeriod::Monthly => {
                let digits =
                    |s: &&str| (4..=9).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit());
                from_text(self.text("dayPrice").filter(digits)?)
            }
            _ => return None,
        };
        (price > 0.0).then_some(price)
    }

    fn month_price(&self) -> Option<f64> {
        let monthly = self.period() == Some(RentalPeriod::Monthly);
        (monthly && self.price > 0.0).then_some(self.price)
    }

    /// `seatsOf`
    #[must_use]
    pub fn seats(&self) -> Option<&str> {
        self.text("seats")
    }

    /// `transmissionOf`: `automatic` or `manual`.
    #[must_use]
    pub fn transmission(&self) -> Option<&str> {
        let known = |t: &&str| matches!(*t, "automatic" | "manual");
        self.text("transmission").filter(known)
    }

    /// `isVinFast`: an electric one, not a model from before.
    #[must_use]
    pub fn is_vinfast(&self) -> bool {
        let title = self.title.to_ascii_lowercase();
        let petrol = PETROL_VINFAST.as_ref();
        title.contains("vinfast")
            && petrol.is_some_and(|re| re.find(&no_odd_letters(&self.title)).is_none())
    }
}

/// A pattern of the TypeScript. `None` only if it does not compile, and a test says that they do.
type Pattern = LazyLock<Option<Regex>>;

static PETROL_VINFAST: Pattern =
    LazyLock::new(|| Regex::with_flags(r"\b(lux|fadil|president)\b", "i").ok());
static MODEL_TITLE: Pattern = LazyLock::new(|| {
    Regex::with_flags(r"^([^(:|,·]{1,50}?)(?:\s+v\d)?\s*(?:\([^)]*\)\s*)?(?:(?:motorbike|(?:e-)?scooter) rental|for rent · [a-z -]+)$", "i").ok()
});
static MAKES: Pattern = LazyLock::new(|| {
    Regex::with_flags("^(?:Honda|Yamaha|Suzuki|SYM|Kymco|Kawasaki|Vespa|Piaggio|VinFast|Royal Enfield|KTM|Triumph|BMW|Ducati|Dat Bike) ", "i").ok()
});
/// "50cc" and "50" are one model.
static CC: Pattern = LazyLock::new(|| Regex::with_flags(r"(\d)\s?cc$", "i").ok());
static ABS: Pattern = LazyLock::new(|| Regex::with_flags(r"\s+ABS$", "i").ok());

/// The value at this share of a sorted list, between two of them where needed; `NaN` for an empty list.
#[must_use]
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)] // A place in a list.
pub fn quantile(sorted: &[f64], q: f64) -> f64 {
    let at = sorted.len().saturating_sub(1) as f64 * q;
    let value = |at: f64| sorted.get(at as usize).copied().unwrap_or(f64::NAN);
    let low = value(at.floor());
    low + (value(at.ceil()) - low) * (at - at.floor())
}

fn round_to_thousand(n: f64) -> f64 {
    round(n / 1000.0) * 1000.0
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum PriceSummary {
    Band {
        n: usize,
        median: f64,
        p25: f64,
        p75: f64,
        min: f64,
        max: f64,
    },
    Range {
        n: usize,
        min: f64,
        max: f64,
    },
    TooFew {
        n: usize,
    },
}

#[must_use]
pub fn summarize(prices: impl IntoIterator<Item = f64>) -> PriceSummary {
    let mut clean: Vec<f64> = prices
        .into_iter()
        .filter(|p| p.is_finite() && *p > 0.0)
        .collect();
    clean.sort_by(f64::total_cmp);
    let n = clean.len();
    let (&[lowest, ..], &[.., highest]) = (clean.as_slice(), clean.as_slice()) else {
        return PriceSummary::TooFew { n };
    };
    if n < RANGE_MIN {
        return PriceSummary::TooFew { n };
    }
    let (min, max) = (round_to_thousand(lowest), round_to_thousand(highest));
    if n < BAND_MIN {
        return PriceSummary::Range { n, min, max };
    }
    let at = |q: f64| round_to_thousand(quantile(&clean, q));
    PriceSummary::Band {
        n,
        median: at(0.5),
        p25: at(0.25),
        p75: at(0.75),
        min,
        max,
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Cohort {
    pub key: &'static str,
    pub summary: PriceSummary,
}

/// Prices a day.
#[must_use]
pub fn car_cohorts(rows: &[HubRow]) -> Vec<Cohort> {
    let cohort = |key, takes: &dyn Fn(&HubRow) -> bool| {
        let daily = |r: &&HubRow| r.period() == Some(RentalPeriod::Daily) && takes(r);
        Cohort {
            key,
            summary: summarize(rows.iter().filter(daily).map(|r| r.price)),
        }
    };
    vec![
        cohort("all", &|_| true),
        cohort("seats-4-5", &|r| matches!(r.seats(), Some("4" | "5"))),
        cohort("seats-7", &|r| r.seats() == Some("7")),
        cohort("vinfast", &HubRow::is_vinfast),
    ]
}

/// Prices a day, then a month.
#[must_use]
pub fn bike_cohorts(rows: &[HubRow]) -> Vec<Cohort> {
    let cohort = |key, monthly: bool, transmission: Option<&str>| {
        let takes = |r: &&HubRow| transmission.is_none() || r.transmission() == transmission;
        let prices = rows.iter().filter(takes).filter_map(|r| {
            if monthly {
                r.month_price()
            } else {
                r.day_price()
            }
        });
        Cohort {
            key,
            summary: summarize(prices),
        }
    };
    vec![
        cohort("daily-all", false, None),
        cohort("daily-automatic", false, Some("automatic")),
        cohort("daily-manual", false, Some("manual")),
        cohort("monthly-all", true, None),
        cohort("monthly-automatic", true, Some("automatic")),
        cohort("monthly-manual", true, Some("manual")),
    ]
}

#[derive(Clone, Debug)]
pub struct Shop {
    pub name: String,
    pub href: String,
    pub partner: bool,
}

/// A partner's shop; without a name all the others together.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShopLine {
    pub name: Option<String>,
    pub href: Option<String>,
    pub count: usize,
    pub day_from: Option<f64>,
    pub month_from: Option<f64>,
}

fn lower(a: Option<f64>, b: Option<f64>) -> Option<f64> {
    match (a, b) {
        (Some(a), Some(b)) => Some(if b < a { b } else { a }),
        (a, b) => a.or(b),
    }
}

#[must_use]
pub fn shop_lines<'a>(rows: impl IntoIterator<Item = (&'a HubRow, &'a Shop)>) -> Vec<ShopLine> {
    let mut lines: IndexMap<&str, ShopLine> = IndexMap::new();
    for (row, shop) in rows {
        let key = if shop.partner { shop.href.as_str() } else { "" };
        let line = lines.entry(key).or_insert_with(|| ShopLine {
            name: shop.partner.then(|| shop.name.clone()),
            href: shop.partner.then(|| shop.href.clone()),
            ..ShopLine::default()
        });
        line.count += 1;
        line.day_from = lower(line.day_from, row.day_price().map(round_to_thousand));
        line.month_from = lower(line.month_from, row.month_price().map(round_to_thousand));
    }
    let mut lines: Vec<ShopLine> = lines.into_values().collect();
    let order = LocaleOrder::new(Collation::Default);
    let name = |line: &ShopLine| line.name.clone().unwrap_or_default();
    lines.sort_by(|a, b| {
        (a.name.is_none().cmp(&b.name.is_none()))
            .then(b.count.cmp(&a.count))
            .then_with(|| compare(order.as_ref(), &name(a), &name(b)))
    });
    lines
}

pub(crate) fn compare(order: Option<&LocaleOrder>, a: &str, b: &str) -> std::cmp::Ordering {
    order.map_or_else(|| a.cmp(b), |order| order.compare(a, b))
}

/// The cheapest offer of a model.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ModelLine {
    pub name: String,
    pub href: String,
    pub day: Option<f64>,
    pub month: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct ModelRow<'a> {
    pub row: &'a HubRow,
    pub partner: bool,
    pub imported: bool,
}

const MODELS_MIN: usize = 3;
/// `{1,50}` of [`MODEL_TITLE`], which counts UTF-16 units in JavaScript and characters here.
const NAME_UNITS: usize = 50;

fn model_name(title: &str) -> Option<String> {
    let title = trim(title);
    let name = MODEL_TITLE
        .as_ref()?
        .find(&no_odd_letters(title))?
        .group(1)?;
    // The shortest name that fits: one that is too long in units has no shorter one.
    let name = title.get(name).filter(|n| utf16_len(n) <= NAME_UNITS)?;
    let end = ABS.as_ref()?.find(&no_odd_letters(name));
    let end = end.map_or(name.len(), |abs| abs.start());
    let name = name.get(..end)?;
    let digit = CC.as_ref()?.find(&no_odd_letters(name));
    let digit = digit.and_then(|cc| cc.group(1));
    let end = digit.map_or(name.len(), |digit| digit.end);
    Some(trim(name.get(..end)?).to_owned())
}

/// The models of the partners' vehicles by name, or none when there are too few.
#[must_use]
pub fn model_lines<'a>(rows: impl IntoIterator<Item = ModelRow<'a>>) -> Vec<ModelLine> {
    let infinite = |price: Option<f64>| price.unwrap_or(f64::INFINITY);
    let a_month = |line: &ModelLine| line.month.unwrap_or(infinite(line.day) * 30.0);
    let mut lines: IndexMap<String, ModelLine> = IndexMap::new();
    for ModelRow {
        row,
        partner,
        imported,
    } in rows
    {
        let has_make = |name: &str| {
            MAKES
                .as_ref()
                .is_some_and(|re| re.find(&no_odd_letters(name)).is_some())
        };
        let name = model_name(&row.title).filter(|_| partner);
        let Some(name) = name.filter(|name| name.contains(' ') && (imported || has_make(name)))
        else {
            continue;
        };
        let line = ModelLine {
            href: format!("/listings/{}", row.id),
            day: row.day_price().map(round_to_thousand),
            month: row.month_price().map(round_to_thousand),
            name,
        };
        if line.day.is_none() && line.month.is_none() {
            continue;
        }
        let key = to_lower_case(&line.name);
        let cheaper = lines.get(&key).is_none_or(|was| {
            let (new, old) = (a_month(&line), a_month(was));
            new < old || (new.total_cmp(&old).is_eq() && infinite(line.day) < infinite(was.day))
        });
        if cheaper {
            lines.insert(key, line);
        }
    }
    if lines.len() < MODELS_MIN {
        return Vec::new();
    }
    let mut lines: Vec<ModelLine> = lines.into_values().collect();
    let order = LocaleOrder::new(Collation::Numeric);
    lines.sort_by(|a, b| compare(order.as_ref(), &a.name, &b.name));
    lines
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DistrictCount {
    pub district: String,
    pub count: usize,
}

/// The districts as they are stored, the fullest first.
#[must_use]
pub fn district_counts(rows: &[HubRow], limit: usize) -> Vec<DistrictCount> {
    let mut counts: IndexMap<&str, usize> = IndexMap::new();
    let districts = rows.iter().filter_map(|r| r.district.as_deref());
    for district in districts.filter(|district| !district.is_empty()) {
        *counts.entry(district).or_insert(0) += 1;
    }
    let count = |(district, count): (&str, usize)| DistrictCount {
        district: district.to_owned(),
        count,
    };
    let mut counts: Vec<DistrictCount> = counts.into_iter().map(count).collect();
    let order = LocaleOrder::new(Collation::Default);
    counts.sort_by(|a, b| {
        let by_name = || compare(order.as_ref(), &a.district, &b.district);
        b.count.cmp(&a.count).then_with(by_name)
    });
    counts.truncate(limit);
    counts
}

/// How many of the listings lead to the shop's own page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LinkState {
    All,
    Some,
    None,
}

#[must_use]
pub fn link_state(total: usize, linked: usize) -> LinkState {
    if total > 0 && linked == total {
        LinkState::All
    } else if linked > 0 {
        LinkState::Some
    } else {
        LinkState::None
    }
}

/// A shop's name, its listings and how many of them lead to its own page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub name: String,
    pub count: usize,
    pub linked_count: usize,
}

/// The names of the sources with a link.
#[must_use]
pub fn reference_sources(sources: &[Source]) -> Vec<&str> {
    let linked = sources.iter().filter(|s| s.linked_count > 0);
    linked.map(|s| s.name.as_str()).collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::listing_jsonld::tests::{cases, plain};
    use serde_json::json;

    #[test]
    fn as_typescript() {
        let kept = include_str!("../tests/fixtures/shared-lib-3-hub-stats.jsonl");
        let names = include_str!("../tests/fixtures/shared-lib-3-hub-names.jsonl");
        let mut models = 0;
        for case in [cases("hub-stats", kept), cases("hub-names", names)].concat() {
            // [price, unit, attributes, title, district, shop, partner, imported]
            let rows: Vec<(HubRow, Shop, bool)> = case["rows"]
                .as_array()
                .unwrap()
                .iter()
                .enumerate()
                .map(|(at, r)| {
                    let partner = r[6] == true;
                    let row = HubRow {
                        id: at.to_string(),
                        price: r[0].as_f64().unwrap(),
                        price_unit: r[1].as_str().unwrap().to_owned(),
                        attributes: attributes_of(r[2].as_str()),
                        title: r[3].as_str().unwrap().to_owned(),
                        district: r[4].as_str().map(str::to_owned),
                    };
                    let shop = Shop {
                        name: r[5].as_str().unwrap().to_owned(),
                        href: format!("/{}", r[5].as_str().unwrap()),
                        partner,
                    };
                    (row.trusted(partner, r[2].as_str()), shop, r[7] == true)
                })
                .collect();
            let plain_rows: Vec<HubRow> = rows.iter().map(|(row, ..)| row.clone()).collect();
            let lines = model_lines(rows.iter().map(|(row, shop, imported)| ModelRow {
                row,
                partner: shop.partner,
                imported: *imported,
            }));
            models += lines.len();
            let got = json!([
                car_cohorts(&plain_rows),
                bike_cohorts(&plain_rows),
                shop_lines(rows.iter().map(|(row, shop, _)| (row, shop))),
                lines,
                district_counts(&plain_rows, 8),
                plain_rows
                    .iter()
                    .map(|r| json!([r.day_price(), r.seats(), r.transmission(), r.is_vinfast()]))
                    .collect::<Vec<_>>(),
            ]);
            assert_eq!(plain(&got), plain(&case["out"]), "{}", case["rows"]);
        }
        assert!(models > 10, "{models}");
    }

    #[test]
    fn small_ones() {
        assert!(quantile(&[], 0.5).is_nan());
        assert!((quantile(&[1.0, 2.0, 3.0, 4.0], 0.5) - 2.5).abs() < f64::EPSILON);
        let states = [(0, 0), (2, 2), (2, 1), (2, 0)].map(|(t, l)| link_state(t, l));
        assert_eq!(
            states,
            [
                LinkState::None,
                LinkState::All,
                LinkState::Some,
                LinkState::None
            ]
        );
        let source = |name: &str, linked_count| Source {
            name: name.to_owned(),
            count: 2,
            linked_count,
        };
        assert_eq!(reference_sources(&[source("a", 0), source("b", 1)]), ["b"]);
    }

    #[test]
    fn with_and_without_cc_is_one_model() {
        for (title, name) in [
            (
                "Kymco Candy 50cc (2025-2026) motorbike rental",
                "Kymco Candy 50",
            ),
            (
                "Kymco Candy 50 (2023-2026) motorbike rental",
                "Kymco Candy 50",
            ),
            ("Honda Wave 110 CC motorbike rental", "Honda Wave 110"),
            ("Yamaha NVX 155cc ABS motorbike rental", "Yamaha NVX 155"),
            ("Honda Wave cc motorbike rental", "Honda Wave cc"),
        ] {
            assert_eq!(model_name(title).as_deref(), Some(name), "{title}");
        }
    }
}
