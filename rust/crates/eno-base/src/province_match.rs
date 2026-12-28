//! `src/lib/province-match.ts`; unit `shared:lib#42`, note `shared-lib-42.md`.
//!
//! A province or a ward from the picker, as listings spell it: with and without accents, by its old and its new name. The texts are matched
//! as they are stored, letter case included.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use js_compat::text::{to_lower_case, trim};
use serde::Deserialize;

use crate::district_query::districts;
use crate::listing_where::{Column, ListingWhere, Test};

/// A province of today, its wards as `[code, name, name without accents]`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Unit {
    code: String,
    name: String,
    name_en: String,
    wards: Vec<[String; 3]>,
}

/// A province of the picker, which still has those of before July 2025.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Legacy {
    name: String,
    name_en: String,
    /// The [`Unit`] of the same name. `None` for one that was merged into another.
    code: Option<String>,
}

static UNITS: LazyLock<Vec<Unit>> = LazyLock::new(|| {
    #[derive(Deserialize)]
    struct Geo {
        provinces: Vec<Unit>,
    }
    serde_json::from_str(include_str!("../../../contract/geo.json"))
        .map(|geo: Geo| geo.provinces)
        .inspect_err(|error| tracing::error!(%error, "geo.json"))
        .unwrap_or_default()
});

static LEGACY: LazyLock<Vec<Legacy>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contract/picker-provinces.json"))
        .inspect_err(|error| tracing::error!(%error, "picker-provinces.json"))
        .unwrap_or_default()
});

/// `PROVINCE_NAMES_EN`: the 34 provinces, in the order of their codes.
pub static PROVINCE_NAMES_EN: LazyLock<Vec<&'static str>> =
    LazyLock::new(|| UNITS.iter().map(|unit| unit.name_en.as_str()).collect());

fn unit_for(sent: &str) -> Option<&'static Unit> {
    let direct = UNITS.iter().find(|u| u.name_en == sent || u.name == sent);
    direct.or_else(|| {
        let legacy = LEGACY
            .iter()
            .find(|p| p.name == sent || p.name_en == sent)?;
        let code = legacy.code.as_ref()?;
        UNITS.iter().find(|unit| unit.code == *code)
    })
}

/// Adds what is not there yet.
fn push_new<T: PartialEq>(list: &mut Vec<T>, item: T) {
    if !list.contains(&item) {
        list.push(item);
    }
}

/// The other spellings of a province; none for a name nobody knows.
#[must_use]
pub fn province_city_aliases(value: &str) -> Vec<&'static str> {
    let sent = trim(value);
    let mut out = Vec::new();
    if let Some(unit) = unit_for(sent) {
        let legacy = LEGACY
            .iter()
            .find(|p| p.code.as_deref() == Some(&unit.code));
        let legacy = legacy.map(|p| [p.name.as_str(), p.name_en.as_str()]);
        let names = [unit.name.as_str(), &unit.name_en].into_iter();
        for name in names.chain(legacy.into_iter().flatten()) {
            if name != sent {
                push_new(&mut out, name);
            }
        }
    }
    out
}

/// The same question as [`province_where`], for a row at hand.
#[must_use]
pub fn matches_province_row(city: Option<&str>, location: Option<&str>, sent: &str) -> bool {
    let sent = trim(sent);
    let city = city.unwrap_or("");
    city.contains(sent)
        || location.unwrap_or("").contains(sent)
        || province_city_aliases(sent)
            .iter()
            .any(|name| city.contains(name))
}

fn contains(column: Column, text: &str) -> ListingWhere {
    ListingWhere::Is(
        column,
        Test::Contains {
            text: text.to_owned(),
            any_case: false,
        },
    )
}

fn starts_with(column: Column, text: &str) -> ListingWhere {
    ListingWhere::Is(
        column,
        Test::StartsWith {
            text: text.to_owned(),
            any_case: false,
        },
    )
}

/// `clause`, but nothing that contains one of these.
fn without(clause: ListingWhere, column: Column, names: &[String]) -> ListingWhere {
    let not = |name: &String| ListingWhere::Not(Box::new(contains(column, name)));
    ListingWhere::And(
        std::iter::once(clause)
            .chain(names.iter().map(not))
            .collect(),
    )
}

#[must_use]
pub fn province_where(sent: &str) -> ListingWhere {
    let sent = trim(sent);
    let mut any = vec![
        contains(Column::City, sent),
        contains(Column::Location, sent),
    ];
    let aliases = province_city_aliases(sent);
    any.extend(aliases.iter().map(|name| contains(Column::City, name)));
    ListingWhere::Or(any)
}

/// The other spellings of a ward, all its namesakes in the province among them.
#[must_use]
pub fn ward_aliases(sent_ward: &str, sent_province: Option<&str>) -> Vec<String> {
    let ward = trim(sent_ward);
    let province = trim(sent_province.unwrap_or(""));
    let mut out = Vec::new();
    if ward.is_empty() || province.is_empty() {
        return out;
    }
    for [_, name, name_en] in unit_for(province).into_iter().flat_map(|unit| &unit.wards) {
        if name == ward || name_en == ward {
            for name in [name, name_en] {
                if name != ward {
                    push_new(&mut out, name.clone());
                }
            }
        }
    }
    out
}

/// Every known place whose name contains one of these spellings and more: "Phú Mỹ" is not "Phú Mỹ Hưng".
#[must_use]
pub fn longer_place_names(spellings: &[String], sent_province: Option<&str>) -> Vec<String> {
    let Some(unit) = unit_for(trim(sent_province.unwrap_or(""))) else {
        return Vec::new();
    };
    let folded: Vec<String> = spellings.iter().map(|s| to_lower_case(s)).collect();
    let curated = districts().iter().filter(|_| unit.code == HCMC);
    let curated = curated.flat_map(|d| [&d.name, &d.name_en].into_iter().chain(&d.spellings));
    let wards = unit
        .wards
        .iter()
        .flat_map(|[_, name, name_en]| [name, name_en]);
    let mut out = Vec::new();
    for name in curated.chain(wards) {
        let lower = to_lower_case(name);
        let longer = |s: &String| !s.is_empty() && lower != *s && lower.contains(s.as_str());
        if folded.iter().any(longer) {
            push_new(&mut out, name.clone());
        }
    }
    out
}

const HCMC: &str = "79";
const CITY_LEVEL_PREFIXES: [&str; 9] = [
    "TP. ",
    "TP.",
    "TP ",
    "Tp. ",
    "Tp.",
    "Tp ",
    "Thành phố ",
    "Thành Phố ",
    "THÀNH PHỐ ",
];
/// Wards of the new Ho Chi Minh City that bear the name of a former city.
const FORMER_CITY_WARDS_HCM: [&str; 9] = [
    "Thủ Đức",
    "Thủ Dầu Một",
    "Dĩ An",
    "Thuận An",
    "Tân Uyên",
    "Bến Cát",
    "Vũng Tàu",
    "Bà Rịa",
    "Phú Mỹ",
];
const WARD_LEADS: [&str; 6] = ["Phường ", "phường ", "(P. ", "(P.", " P. ", " P."];
const WARD_START_LEADS: [&str; 3] = ["P. ", "P.", "Phường "];

/// "Phường Thủ Đức": the ward itself, whatever else the text says.
fn named_outright(
    column: Column,
    ward: &str,
    longer: &[&str],
) -> impl Iterator<Item = ListingWhere> {
    let clause = |lead: &str, first: ListingWhere| {
        let names: Vec<String> = longer.iter().map(|name| format!("{lead}{name}")).collect();
        without(first, column, &names)
    };
    let inside = WARD_LEADS.map(|lead| clause(lead, contains(column, &format!("{lead}{ward}"))));
    let start = WARD_START_LEADS;
    let start = start.map(|lead| clause(lead, starts_with(column, &format!("{lead}{ward}"))));
    inside.into_iter().chain(start)
}

#[must_use]
pub fn ward_where(ward: &str, province: Option<&str>) -> ListingWhere {
    let ward = trim(ward);
    let mut spellings = vec![ward.to_owned()];
    spellings.extend(ward_aliases(ward, province));
    let columns = [Column::District, Column::Location];

    let unit = unit_for(trim(province.unwrap_or("")));
    let is_it = |[_, name, name_en]: &[String; 3]| name == ward || name_en == ward;
    let unit = unit.filter(|unit| unit.wards.iter().any(is_it));
    let mut longer = Vec::new();
    let mut city_named = false;
    if let Some(unit) = unit {
        longer = longer_place_names(&spellings, province);
        let is_former = |s: &String| FORMER_CITY_WARDS_HCM.contains(&s.as_str());
        city_named = unit.code == HCMC && spellings.iter().any(is_former);
        if city_named {
            for spelling in &spellings {
                for prefix in CITY_LEVEL_PREFIXES {
                    push_new(&mut longer, format!("{prefix}{spelling}"));
                }
            }
        }
    }

    let mut any = Vec::new();
    for spelling in &spellings {
        let named = columns.map(|column| contains(column, spelling));
        if longer.is_empty() {
            any.extend(named);
            continue;
        }
        let clean = named.into_iter().zip(columns);
        any.extend(clean.map(|(clause, column)| without(clause, column, &longer)));
        if city_named {
            let wards = unit.into_iter().flat_map(|unit| &unit.wards);
            let more = |name: &&str| {
                let rest = name.strip_prefix(spelling.as_str());
                rest.is_some_and(|rest| rest.starts_with(' '))
            };
            let names = wards.flat_map(|[_, name, name_en]| [name.as_str(), name_en.as_str()]);
            let namesakes: Vec<&str> = names.filter(more).collect();
            for column in columns {
                any.extend(named_outright(column, spelling, &namesakes));
            }
        }
    }
    ListingWhere::Or(any)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};

    /// The filter as Prisma is given it.
    fn prisma(clause: &ListingWhere) -> Value {
        let all = |list: &[ListingWhere]| list.iter().map(prisma).collect::<Vec<_>>();
        match clause {
            ListingWhere::And(list) => json!({ "AND": all(list) }),
            ListingWhere::Or(list) => json!({ "OR": all(list) }),
            ListingWhere::Not(clause) => json!({ "NOT": prisma(clause) }),
            ListingWhere::Is(column, test) => {
                let column = match column {
                    Column::City => "city",
                    Column::District => "district",
                    Column::Location => "location",
                    other => panic!("{other:?}"),
                };
                match test {
                    Test::Contains {
                        text,
                        any_case: false,
                    } => json!({ column: { "contains": text } }),
                    Test::StartsWith {
                        text,
                        any_case: false,
                    } => json!({ column: { "startsWith": text } }),
                    other => panic!("{other:?}"),
                }
            }
            ListingWhere::CategorySlug(_) => panic!("{clause:?}"),
        }
    }

    fn sha(value: &Value) -> String {
        let hash = Sha256::digest(js_compat::json::stringify(value).unwrap());
        hash.iter().take(8).map(|b| format!("{b:02x}")).collect()
    }

    /// `SHARED_LIB_42_FULL`: the folder of the whole recording, unpacked.
    #[test]
    fn as_typescript() {
        let full = std::env::var("SHARED_LIB_42_FULL")
            .ok()
            .map(|dir| std::fs::read_to_string(format!("{dir}/province.jsonl")).unwrap());
        let kept = include_str!("../tests/fixtures/shared-lib-42-province.jsonl");
        let mut n = 0;
        for line in full.as_deref().unwrap_or(kept).lines() {
            let case: Value = serde_json::from_str(line).unwrap();
            let text = |key: &str| case[key].as_str();
            match text("f").unwrap() {
                "province" => {
                    let sent = text("sent").unwrap();
                    assert_eq!(
                        json!(province_city_aliases(sent)),
                        case["aliases"],
                        "{line}"
                    );
                    assert_eq!(prisma(&province_where(sent)), case["where"], "{line}");
                }
                "row" => {
                    let got =
                        matches_province_row(text("city"), text("location"), text("sent").unwrap());
                    assert_eq!(json!(got), case["out"], "{line}");
                }
                "ward" => {
                    let (ward, province) = (text("ward").unwrap(), text("province"));
                    let mut spellings = ward_aliases(ward, province);
                    assert_eq!(json!(spellings), case["aliases"], "{line}");
                    spellings.insert(0, trim(ward).to_owned());
                    let longer = longer_place_names(&spellings, province);
                    assert_eq!(json!(longer), case["longer"], "{line}");
                    assert_eq!(
                        sha(&prisma(&ward_where(ward, province))),
                        text("where").unwrap(),
                        "{line}"
                    );
                }
                "longer" => {
                    let list: Vec<String> = serde_json::from_value(case["list"].clone()).unwrap();
                    assert_eq!(
                        json!(longer_place_names(&list, text("p"))),
                        case["out"],
                        "{line}"
                    );
                }
                "names" => assert_eq!(json!(*PROVINCE_NAMES_EN), case["out"]),
                other => panic!("{other}"),
            }
            n += 1;
        }
        assert!(n > 300, "{n}");
        assert_eq!(LEGACY.len(), 63);
    }
}
