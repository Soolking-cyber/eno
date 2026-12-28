//! `src/lib/rental-facts.ts`; unit `shared:lib#46`, note `shared-lib-46.md`.
//!
//! A rental's structured facts, read for the listing page. Pure.

use crate::home_facts::{HomeFacts, area_of, bathrooms_of};
use crate::rental_sheet::is_home_rental;
use eno_base::facet_tokens::facet_values;
use eno_base::taxonomy::facets_for;
use js_compat::{date, number, text};
use serde::Deserialize;
use serde::Serialize;
use serde_json::Map;
use serde_json::Value;
use serde_json::json;

/// One of the taxonomy's amenities that a listing carries.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AmenityOption {
    pub value: String,
    pub label: String,
    pub label_vi: String,
}

/// An occupancy row. Exactly one of `count`, `floor` and `date` is set, by `key`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FactRow {
    pub key: &'static str,
    /// `{label, labelVi}`.
    pub name: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<f64>,
    /// A whole number, or a `{label, labelVi}` pair for the ground floor and the mezzanine.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub floor: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct CardFactsInput {
    pub category_slug: Option<String>,
    pub subcategory_slug: Option<String>,
    pub listing_type: Option<String>,
    pub currency: Option<String>,
    /// The parsed `attributes` object.
    pub attributes: Option<Map<String, Value>>,
    pub area_m2: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum Bedrooms {
    Studio {
        studio: bool,
    },
    /// The count as printed: `"6+"` for the facet's top value.
    Count {
        n: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Deposit {
    /// An exact number of months' rent, 1 to 6.
    Months {
        months: f64,
    },
    Amount {
        amount: f64,
    },
}

#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CostRow {
    pub key: String,
    /// `{label, labelVi}`.
    pub name: Value,
    pub amount: f64,
    pub per: Option<Value>,
    pub estimated: bool,
}

/// Marks a guessed electricity price: it holds the guessed figure itself.
pub const ELECTRICITY_ESTIMATED: &str = "electricityEstimated";

/// Every attribute key this module can draw, and the two that only qualify a cost.
pub const RENTAL_FACT_KEYS: [&str; 10] = [
    "deposit",
    "electricityPrice",
    "waterPrice",
    "serviceFee",
    "parkingFee",
    "waterUnit",
    ELECTRICITY_ESTIMATED,
    "maxTenants",
    "floor",
    "availableFrom",
];

/// `(key, floor, ceiling)` in đồng, both inclusive: `RENTAL_FEE_MIN` and `RENTAL_FEE_MAX`.
pub const RENTAL_FEE_RANGE: [(&str, i64, i64); 6] = [
    ("deposit", 100_000, 1_000_000_000),
    ("electricityPrice", 500, 10_000),
    ("waterPrice:person", 10_000, 500_000),
    ("waterPrice:m3", 1_000, 100_000),
    ("serviceFee", 10_000, 5_000_000),
    ("parkingFee", 10_000, 3_000_000),
];

/// The smallest amount read as đồng at all.
const MIN_DONG: i64 = 100;

fn pair(label: &str, label_vi: &str) -> Value {
    json!({ "label": label, "labelVi": label_vi })
}

/// `RENTAL_FACT_LABELS`: `(key, label, labelVi)`.
pub const RENTAL_FACT_LABELS: [(&str, &str, &str); 18] = [
    ("costs", "Costs", "Chi phí"),
    ("amenities", "Amenities", "Tiện ích"),
    ("maxTenants", "Max. occupants", "Số người ở tối đa"),
    ("floor", "Floor", "Tầng"),
    ("availableFrom", "Available from", "Trống từ ngày"),
    ("groundFloor", "Ground floor", "Tầng trệt"),
    ("mezzanineFloor", "Mezzanine", "Tầng lửng"),
    ("estimate", "estimate", "ước tính"),
    ("depositMonth", "Deposit 1 month", "Cọc 1 tháng"),
    ("depositMonths", "Deposit {n} months", "Cọc {n} tháng"),
    ("depositAmount", "Deposit", "Cọc"),
    ("studio", "Studio", "Studio"),
    ("bedroomOne", "1 bedroom", "1 phòng ngủ"),
    ("bedroomsN", "{n} bedrooms", "{n} phòng ngủ"),
    ("statBedroom", "Bedroom", "Phòng ngủ"),
    ("statBedrooms", "Bedrooms", "Phòng ngủ"),
    ("statMonth", "1 month", "1 tháng"),
    ("statMonths", "{n} months", "{n} tháng"),
];

/// The `{label, labelVi}` of one of [`RENTAL_FACT_LABELS`].
#[must_use]
pub fn rental_fact_label(key: &str) -> Value {
    RENTAL_FACT_LABELS
        .iter()
        .find(|(k, _, _)| *k == key)
        .map_or(Value::Null, |(_, label, vi)| pair(label, vi))
}

/// The cost keys in print order. Water's `per` depends on `waterUnit`.
const COSTS: [(&str, [&str; 2], Option<[&str; 2]>); 5] = [
    ("deposit", ["Deposit", "Tiền cọc"], None),
    (
        "electricityPrice",
        ["Electricity", "Tiền điện"],
        Some(["kWh", "kWh"]),
    ),
    ("waterPrice", ["Water", "Tiền nước"], None),
    (
        "serviceFee",
        ["Service / management fee", "Phí dịch vụ"],
        Some(["month", "tháng"]),
    ),
    (
        "parkingFee",
        ["Parking", "Phí giữ xe"],
        Some(["vehicle per month", "xe / tháng"]),
    ),
];

fn water_per(unit: &str) -> Option<[&'static str; 2]> {
    match unit {
        "person" => Some(["person per month", "người / tháng"]),
        "m3" => Some(["m³", "m³"]),
        _ => None,
    }
}

fn digits(s: &str, max: usize) -> bool {
    (1..=max).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())
}

/// A positive whole number from a stored string or number.
fn whole_positive(v: Option<&Value>) -> Option<i64> {
    let s = match v? {
        Value::String(s) => text::trim(s).to_owned(),
        Value::Number(n) => number::to_string(n.as_f64()?),
        _ => return None,
    };
    if !digits(&s, 12) {
        return None;
    }
    s.parse::<i64>().ok().filter(|n| *n > 0)
}

/// One cost as đồng within its plausible range.
#[must_use]
pub fn plausible_fee(key: &str, v: &Value, water_unit: Option<&Value>) -> Option<i64> {
    let n = whole_positive(Some(v)).filter(|n| *n >= MIN_DONG)?;
    let key = match key {
        "waterPrice" if water_unit.and_then(Value::as_str) == Some("person") => "waterPrice:person",
        "waterPrice" => "waterPrice:m3",
        other => other,
    };
    RENTAL_FEE_RANGE
        .iter()
        .find(|(k, _, _)| *k == key)
        .is_none_or(|(_, min, max)| (*min..=*max).contains(&n))
        .then_some(n)
}

/// Do these sections apply: a place rental priced in đồng.
#[must_use]
pub fn rental_facts_apply(
    category: Option<&str>,
    sub: Option<&str>,
    listing_type: Option<&str>,
    currency: Option<&str>,
) -> bool {
    listing_type == Some("rent")
        && matches!(currency, Some("₫" | "VND"))
        && is_home_rental(category, sub)
}

/// The deposit beside the price: in months only when it is an exact 1 to 6 months' rent. `monthly` is `None` for a rent that is
/// not per month.
#[must_use]
pub fn deposit_summary(r: &[CostRow], monthly: Option<f64>) -> Option<Deposit> {
    let dep = r.iter().find(|row| row.key == "deposit")?;
    if let Some(rent) = monthly.filter(|rent| *rent > 0.0) {
        let n = dep.amount / rent;
        if n.is_finite() && n.fract() == 0.0 && (1.0..=6.0).contains(&n) {
            return Some(Deposit::Months { months: n });
        }
    }
    Some(Deposit::Amount { amount: dep.amount })
}

/// `attributes[key]` of a facet written as a number or a string of one or two digits.
fn small_count(v: Option<&Value>) -> Option<u32> {
    let s = match v? {
        Value::Number(n) => number::to_string(n.as_f64()?),
        Value::String(s) => text::trim(s).to_owned(),
        _ => return None,
    };
    if !digits(&s, 2) {
        return None;
    }
    s.parse().ok()
}

/// The bedroom count the facts line prints. Call only where [`rental_facts_apply`] holds.
#[must_use]
pub fn bedrooms_of(a: Option<&Map<String, Value>>) -> Option<Bedrooms> {
    Some(match small_count(a?.get("bedrooms"))? {
        0 => Bedrooms::Studio { studio: true },
        6 => Bedrooms::Count { n: "6+".to_owned() },
        n => Bedrooms::Count { n: n.to_string() },
    })
}

/// The rentals card's facts: a whole home (or a stored studio) with two facts at least.
#[must_use]
pub fn card_home_facts(l: &CardFactsInput) -> Option<HomeFacts> {
    let sub = l.subcategory_slug.as_deref();
    if !rental_facts_apply(
        l.category_slug.as_deref(),
        sub,
        l.listing_type.as_deref(),
        l.currency.as_deref(),
    ) {
        return None;
    }
    let beds = bedrooms_of(l.attributes.as_ref());
    if !matches!(sub, Some("apartment-rental" | "house-rental"))
        && !matches!(beds, Some(Bedrooms::Studio { .. }))
    {
        return None;
    }
    let beds = beds.map(|b| match b {
        Bedrooms::Studio { .. } => "0".to_owned(),
        Bedrooms::Count { n } => n,
    });
    let attributes = l.attributes.clone().map(Value::Object);
    let baths = bathrooms_of(attributes.as_ref());
    let area = area_of(l.area_m2);
    let count =
        usize::from(beds.is_some()) + usize::from(baths.is_some()) + usize::from(area.is_some());
    (count >= 2).then_some(HomeFacts { beds, baths, area })
}

/// The floor as printed: `'0'` ground, `'mezzanine'`, a whole number.
fn floor_of(v: Option<&Value>) -> Option<Value> {
    let s = text::trim(v?.as_str()?);
    if s == "mezzanine" {
        return Some(rental_fact_label("mezzanineFloor"));
    }
    if !digits(s, 3) {
        return None;
    }
    let n = s.parse::<u32>().ok()?;
    Some(if n == 0 {
        rental_fact_label("groundFloor")
    } else {
        Value::from(n)
    })
}

/// A real calendar day `YYYY-MM-DD`: it must survive a round trip.
fn calendar_day(v: Option<&Value>) -> Option<String> {
    let s = text::trim(v?.as_str()?);
    let shaped = s.len() == 10
        && s.bytes().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        });
    if !shaped {
        return None;
    }
    let t = date::parse(&format!("{s}T00:00:00Z")).ok()?;
    let back = date::to_iso_string(t)?;
    (back.get(..10) == Some(s)).then(|| s.to_owned())
}

/// A cost's amount: plausible đồng, and for water a known unit as well.
fn cost_amount(key: &str, a: &Map<String, Value>) -> Option<i64> {
    let unit = a.get("waterUnit");
    if key == "waterPrice" && unit.and_then(Value::as_str).and_then(water_per).is_none() {
        return None;
    }
    plausible_fee(key, a.get(key)?, unit)
}

/// The keys the page hides from the generic Details table. Call only where [`rental_facts_apply`] holds.
#[must_use]
pub fn rental_fact_hidden_keys(a: Option<&Map<String, Value>>) -> Vec<&'static str> {
    let Some(a) = a else {
        return Vec::new();
    };
    let mut out: Vec<&'static str> = COSTS
        .iter()
        .filter(|(key, _, _)| cost_amount(key, a).is_some())
        .map(|(key, _, _)| *key)
        .collect();
    if cost_amount("waterPrice", a).is_some() {
        out.push("waterUnit");
    }
    if whole_positive(a.get(ELECTRICITY_ESTIMATED)).is_some() {
        out.push(ELECTRICITY_ESTIMATED);
    }
    if whole_positive(a.get("maxTenants")).is_some_and(|n| n <= 50) {
        out.push("maxTenants");
    }
    if floor_of(a.get("floor")).is_some() {
        out.push("floor");
    }
    if calendar_day(a.get("availableFrom")).is_some() {
        out.push("availableFrom");
    }
    out
}

/// The monthly-cost rows a listing states, in print order.
#[must_use]
pub fn rental_cost_rows(a: Option<&Map<String, Value>>) -> Vec<CostRow> {
    let Some(a) = a else {
        return Vec::new();
    };
    COSTS
        .iter()
        .filter_map(|&(key, [name, name_vi], per)| {
            let amount = cost_amount(key, a)?;
            let estimated = key == "electricityPrice"
                && whole_positive(a.get(ELECTRICITY_ESTIMATED)) == Some(amount);
            let per = if key == "waterPrice" {
                a.get("waterUnit")
                    .and_then(Value::as_str)
                    .and_then(water_per)
            } else {
                per
            };
            Some(CostRow {
                key: key.to_owned(),
                name: pair(name, name_vi),
                amount: amount as f64,
                per: per.map(|[label, vi]| pair(label, vi)),
                estimated,
            })
        })
        .collect()
}

/// The occupancy rows: max occupants, floor, available-from (only while still ahead in Vietnam's calendar).
#[must_use]
pub fn rental_fact_rows(a: Option<&Map<String, Value>>, now_ms: i64) -> Vec<FactRow> {
    let Some(a) = a else {
        return Vec::new();
    };
    let row = |key: &'static str| FactRow {
        key,
        name: rental_fact_label(key),
        count: None,
        floor: None,
        date: None,
    };
    let mut rows = Vec::new();
    if let Some(n) = whole_positive(a.get("maxTenants")).filter(|n| *n <= 50) {
        rows.push(FactRow {
            count: Some(n as f64),
            ..row("maxTenants")
        });
    }
    if let Some(floor) = floor_of(a.get("floor")) {
        rows.push(FactRow {
            floor: Some(floor),
            ..row("floor")
        });
    }
    if let Some(day) = calendar_day(a.get("availableFrom")) {
        // JavaScript throws for a `now` outside its range; no caller passes one.
        let today = date::to_iso_string((now_ms + 7 * 3_600_000) as f64).unwrap_or_default();
        if day.as_str() > today.get(..10).unwrap_or_default() {
            rows.push(FactRow {
                date: Some(day),
                ..row("availableFrom")
            });
        }
    }
    rows
}

/// The listing's `amenities:*` tokens as the taxonomy's options, in the taxonomy's order.
#[must_use]
pub fn amenity_options(
    tokens: Option<&str>,
    category: &str,
    sub: Option<&str>,
) -> Vec<AmenityOption> {
    let held = facet_values(tokens, "amenities");
    if held.is_empty() {
        return Vec::new();
    }
    facets_for(category, sub)
        .into_iter()
        .find(|f| f.key == "amenities")
        .map(|facet| {
            facet
                .options
                .into_iter()
                .filter(|o| held.contains(&o.value.as_str()))
                .map(|o| AmenityOption {
                    value: o.value,
                    label: o.label,
                    label_vi: o.label_vi,
                })
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
#[path = "rental_facts_tests.rs"]
mod tests;
