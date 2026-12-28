#![allow(clippy::unwrap_used)] // a test that cannot read its recording fails

use super::*;

fn lines() -> impl Iterator<Item = Value> {
    include_str!("../tests/fixtures/shared-lib-46-cities.jsonl")
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
}

/// The matcher the fixtures were recorded with: the value equals the province, or one of two other spellings.
fn matches(stored: &str, province: &str) -> bool {
    stored == province
        || (stored == "Hanoi" && province == "Ha Noi")
        || (stored == "HCM" && province == "Ho Chi Minh")
}

fn slug(c: Option<&'static RentalCity>) -> Value {
    c.map_or(Value::Null, |c| Value::String(c.slug.clone()))
}

#[test]
fn table_as_typescript() {
    let table = lines().find(|v| v["fn"] == "table").unwrap();
    assert_eq!(
        serde_json::to_string(&*RENTAL_CITIES).unwrap(),
        table["out"]
    );
    assert_eq!(HCMC_RENTAL_CITY.slug, "ho-chi-minh-city");
}

#[test]
fn stored_and_majority_as_typescript() {
    let mut n = 0;
    for v in lines() {
        let got = match v["fn"].as_str() {
            Some("stored") => slug(rental_city_of_stored(v["in"].as_str(), &matches)),
            Some("dominant") => {
                let groups: Vec<(Option<String>, i64)> =
                    serde_json::from_value(v["in"].clone()).unwrap();
                slug(dominant_rental_city(&groups, &matches))
            }
            _ => continue,
        };
        assert_eq!(got, v["out"], "{v}");
        n += 1;
    }
    assert!(n > 300, "{n}");
}

#[test]
fn slugs_and_names_as_typescript() {
    let mut n = 0;
    for v in lines() {
        let got = match v["fn"].as_str() {
            Some("slug") => slug(rental_city_for_slug(v["in"].as_str().unwrap())),
            Some("name") => slug(rental_city_of_name(v["in"].as_str())),
            _ => continue,
        };
        assert_eq!(got, v["out"], "{v}");
        n += 1;
    }
    assert!(n > 60, "{n}");
}
