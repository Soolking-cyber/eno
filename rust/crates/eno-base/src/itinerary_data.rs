//! `src/lib/itinerary-data.ts`; unit `shared:lib#23`, note `shared-lib-23.md`.
//!
//! The tables are `rust/contract/itinerary-data.json`, exported from the TypeScript. `addDays` is not ported: nothing imports it.

use std::sync::LazyLock;

use indexmap::IndexMap;
use serde::Deserialize;
use serde::Deserializer;
use serde::Serialize;

/// Trip length every planner opens on.
pub const DEFAULT_TRIP_DAYS: i64 = 3;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct City {
    pub id: String,
    pub name: String,
    pub name_vi: String,
    pub region: String,
    pub region_label: String,
    pub region_label_vi: String,
    pub description: String,
    pub description_vi: String,
    pub airports: Vec<String>,
    pub recommended_days: String,
    /// The destination's centre: places of a city are checked against it.
    pub lat: f64,
    pub lng: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Budget {
    pub id: String,
    pub label: String,
    pub label_vi: String,
    pub daily: i64,
    pub detail: String,
    pub detail_vi: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OptionLabel {
    pub label: String,
    pub label_vi: String,
}

/// Id to names, in the order TypeScript declares them.
pub type Labels = IndexMap<String, OptionLabel>;

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
struct Tables {
    cities: Vec<City>,
    budgets: Vec<Budget>,
    interest_labels: Labels,
    accommodation_labels: Labels,
    pace_labels: Labels,
    cabin_labels: Labels,
    stops_labels: Labels,
}

static TABLES: LazyLock<Tables> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../contract/itinerary-data.json")).unwrap_or_else(
        |error| {
            tracing::error!(%error, "itinerary tables");
            Tables::default()
        },
    )
});

pub fn cities() -> &'static [City] {
    &TABLES.cities
}

/// `CITY_MAP.get(id)`.
pub fn city(id: &str) -> Option<&'static City> {
    cities().iter().find(|city| city.id == id)
}

pub fn budgets() -> &'static [Budget] {
    &TABLES.budgets
}

pub fn interest_labels() -> &'static Labels {
    &TABLES.interest_labels
}

pub fn accommodation_labels() -> &'static Labels {
    &TABLES.accommodation_labels
}

pub fn pace_labels() -> &'static Labels {
    &TABLES.pace_labels
}

pub fn cabin_labels() -> &'static Labels {
    &TABLES.cabin_labels
}

pub fn stops_labels() -> &'static Labels {
    &TABLES.stops_labels
}

static CITY_ID_LIST: LazyLock<Vec<&'static str>> =
    LazyLock::new(|| cities().iter().map(|c| c.id.as_str()).collect());
static BUDGET_ID_LIST: LazyLock<Vec<&'static str>> =
    LazyLock::new(|| budgets().iter().map(|b| b.id.as_str()).collect());

fn keys(labels: &'static Labels) -> Vec<&'static str> {
    labels.keys().map(String::as_str).collect()
}

pub fn city_ids() -> &'static [&'static str] {
    &CITY_ID_LIST
}

pub fn budget_ids() -> &'static [&'static str] {
    &BUDGET_ID_LIST
}

pub fn interest_ids() -> Vec<&'static str> {
    keys(interest_labels())
}

pub fn accommodation_ids() -> Vec<&'static str> {
    keys(accommodation_labels())
}

pub fn pace_ids() -> Vec<&'static str> {
    keys(pace_labels())
}

pub fn cabin_ids() -> Vec<&'static str> {
    keys(cabin_labels())
}

pub fn stops_ids() -> Vec<&'static str> {
    keys(stops_labels())
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityPlan {
    pub time: String,
    pub title: String,
    pub place: String,
    pub details: String,
    pub travel_minutes: f64,
    pub estimated_cost_vnd: f64,
    pub booking_advice: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanBudget {
    pub per_traveler_low_vnd: f64,
    pub per_traveler_high_vnd: f64,
    pub group_low_vnd: f64,
    pub group_high_vnd: f64,
    pub flights_included: bool,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RouteLeg {
    pub from: String,
    pub to: String,
    pub mode: String,
    pub duration: String,
    pub advice: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Flight {
    /// `outbound`, `return` or `domestic`.
    pub direction: String,
    pub label: String,
    pub route: String,
    pub airlines: Vec<String>,
    pub date: String,
    pub departure_window: String,
    pub duration: String,
    pub stops: f64,
    pub price_low_vnd: f64,
    pub price_high_vnd: f64,
    pub fare_note: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stay {
    pub city: String,
    pub name: String,
    pub area: String,
    pub category: String,
    pub why: String,
    pub nightly_low_vnd: f64,
    pub nightly_high_vnd: f64,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Day {
    pub day_number: f64,
    pub date: String,
    pub city: String,
    pub title: String,
    pub focus: String,
    pub pace_note: String,
    pub morning: ActivityPlan,
    pub afternoon: ActivityPlan,
    pub evening: ActivityPlan,
    pub food_note: String,
    pub estimated_daily_cost_vnd: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Practical {
    pub arrival: String,
    pub local_transport: String,
    pub connectivity: String,
    pub money: String,
    pub weather: String,
    pub safety: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChecklistItem {
    pub when: String,
    pub item: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneratedPlan {
    pub title: String,
    pub summary: String,
    pub route_summary: String,
    pub route_rationale: String,
    pub budget: PlanBudget,
    pub route_legs: Vec<RouteLeg>,
    pub flights: Vec<Flight>,
    pub stays: Vec<Stay>,
    pub days: Vec<Day>,
    pub practical: Practical,
    pub booking_checklist: Vec<ChecklistItem>,
    pub assumptions: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Source {
    pub title: String,
    pub url: String,
    pub domain: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneratedItineraryResponse {
    pub plan: GeneratedPlan,
    pub model: String,
    pub generated_at: String,
    pub sources: Vec<Source>,
    pub search_queries: Vec<String>,
    /// Absent and `null` are different answers: `Some(None)` is `null`.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
    pub saved_itinerary_id: Option<Option<String>>,
}

fn present<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(d).map(Some)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    /// `fixtures/shared-lib-23-itinerary.json`: the TypeScript module's own values, as `JSON.stringify` prints them.
    #[test]
    fn the_same_tables_as_typescript() {
        let ts: Value = serde_json::from_str(include_str!(
            "../tests/fixtures/shared-lib-23-itinerary.json"
        ))
        .unwrap();
        let ours = json!({
            "CITIES": cities(),
            "BUDGETS": budgets(),
            "DEFAULT_TRIP_DAYS": DEFAULT_TRIP_DAYS,
            "INTEREST_LABELS": interest_labels(),
            "ACCOMMODATION_LABELS": accommodation_labels(),
            "PACE_LABELS": pace_labels(),
            "CABIN_LABELS": cabin_labels(),
            "STOPS_LABELS": stops_labels(),
            "CITY_IDS": city_ids(),
            "BUDGET_IDS": budget_ids(),
            "INTEREST_IDS": interest_ids(),
            "ACCOMMODATION_IDS": accommodation_ids(),
            "PACE_IDS": pace_ids(),
            "CABIN_IDS": cabin_ids(),
            "STOPS_IDS": stops_ids(),
        });
        // Text, so that the order of keys counts too.
        assert_eq!(
            js_compat::json::stringify(&ours).unwrap(),
            js_compat::json::stringify(&ts).unwrap()
        );
        assert_eq!(city("hue").map(|c| c.name.as_str()), Some("Hue"));
        assert_eq!(city("Hue"), None);
    }

    #[test]
    fn a_saved_id_may_be_absent_or_null() {
        let plan = |extra: &str| {
            let empty = r#""title":"","summary":"","routeSummary":"","routeRationale":"","routeLegs":[],"flights":[],"stays":[],"days":[],"bookingChecklist":[],"assumptions":[]"#;
            format!(
                r#"{{"plan":{{{empty},"budget":{{"perTravelerLowVnd":1,"perTravelerHighVnd":1.5,"groupLowVnd":1,"groupHighVnd":1,"flightsIncluded":false,"note":""}},"practical":{{"arrival":"","localTransport":"","connectivity":"","money":"","weather":"","safety":""}}}},"model":"m","generatedAt":"g","sources":[],"searchQueries":[]{extra}}}"#
            )
        };
        for extra in [
            "",
            r#","savedItineraryId":null"#,
            r#","savedItineraryId":"x""#,
        ] {
            let read: GeneratedItineraryResponse = serde_json::from_str(&plan(extra)).unwrap();
            let written = serde_json::to_value(&read).unwrap();
            let id = written.get("savedItineraryId").map(Value::to_string);
            let expected = extra.split_once(':').map(|(_, v)| v.to_owned());
            assert_eq!(id, expected);
        }
    }
}
