//! `src/lib/trips/itinerary-wizard.ts`: what `/api/itineraries/generate` accepts, and the same fields cut into the five steps of the
//! wizard in the chat. The answers to a bad body are zod's own issues, word for word, because the page reads them.

use serde::Serialize;
use serde_json::{Map, Value, json};

/// The number of a step, one of [`TRIP_WIZARD_STEPS`].
pub type TripWizardStep = u8;

pub const TRIP_WIZARD_STEPS: [TripWizardStep; 5] = [1, 2, 3, 4, 5];
pub const LAST_TRIP_WIZARD_STEP: TripWizardStep = 5;
pub const MAX_ROUTE_CITIES: usize = 15;

/// What the chip above the composer offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TripWizardChip {
    None,
    Start,
    Resume,
}

/// A running wizard changes what the chip means and never hides it: its card may be far above the last message.
#[must_use]
pub fn trip_wizard_chip(eligible: bool, live_wizard_message_id: Option<&str>) -> TripWizardChip {
    match live_wizard_message_id {
        _ if !eligible => TripWizardChip::None,
        Some(id) if !id.is_empty() => TripWizardChip::Resume,
        _ => TripWizardChip::Start,
    }
}

/// Every field of the request but `locale`, which no step asks for, belongs to one step. Step 1 has the three fields of the route rule,
/// and step 5 the only free texts, so nothing typed freely outlives a card.
const STEP_FIELDS: [&[&str]; 5] = [
    &["cityIds", "cityDays", "days"],
    &["startDate", "travelers"],
    &["budgetId", "budgetDailyVnd", "pace"],
    &["accommodation", "interests"],
    &["flight", "origin", "notes"],
];

/// The request without `locale`, in the order in which zod reads it: issues and output come in this order.
pub const ITINERARY_REQUEST_FIELDS: [&str; 13] = [
    "origin",
    "startDate",
    "days",
    "travelers",
    "cityIds",
    "cityDays",
    "budgetId",
    "budgetDailyVnd",
    "pace",
    "interests",
    "accommodation",
    "flight",
    "notes",
];

// The ids of `LANGS` (i18n/langs.ts) and of the tables in itinerary-data.ts, in their order: the messages list them. The recorded answers
// in the tests below name every list, so a list that moved fails there.
const LOCALES: &[&str] = &[
    "en", "vi", "zh-Hans", "zh-Hant", "ko", "ja", "ru", "km", "ms", "th", "fr", "hi", "fil", "id",
    "lo", "de", "pl", "ta", "es", "my", "tr", "ar", "he",
];
const CITIES: &[&str] = &[
    "hanoi",
    "halong",
    "ninhbinh",
    "sapa",
    "hagiang",
    "caobang",
    "puluong",
    "hue",
    "danang",
    "hoian",
    "phongnha",
    "quynhon",
    "nhatrang",
    "dalat",
    "buonmathuot",
    "hochiminh",
    "mekong",
    "cantho",
    "muine",
    "phuquoc",
    "condao",
];
const BUDGETS: &[&str] = &["smart", "comfort", "premium"];
const PACES: &[&str] = &["slow", "balanced", "full"];
const INTERESTS: &[&str] = &[
    "food",
    "culture",
    "nature",
    "beaches",
    "adventure",
    "nightlife",
    "wellness",
    "family",
];
const ACCOMMODATIONS: &[&str] = &[
    "hotel",
    "boutique",
    "resort",
    "apartment",
    "homestay",
    "hostel",
];
const CABINS: &[&str] = &["economy", "premium_economy", "business"];
const STOPS: &[&str] = &["direct", "one_stop", "any"];

/// The fields a step owns; none for a number that is no step.
#[must_use]
pub fn trip_wizard_step_fields(step: TripWizardStep) -> &'static [&'static str] {
    usize::from(step)
        .checked_sub(1)
        .and_then(|at| STEP_FIELDS.get(at))
        .copied()
        .unwrap_or_default()
}

/// The names, never the values, that a card may record as answered.
#[must_use]
pub fn is_trip_wizard_field_name(name: &str) -> bool {
    trip_wizard_step_for_field(name).is_some()
}

/// The step that asks for a field, `None` for `locale` and for what is no field.
#[must_use]
pub fn trip_wizard_step_for_field(field: &str) -> Option<TripWizardStep> {
    TRIP_WIZARD_STEPS
        .into_iter()
        .find(|step| trip_wizard_step_fields(*step).contains(&field))
}

/// A body that passed: trimmed, with the defaults, without the keys nobody knows. Every id is one of the lists above.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItineraryRequest {
    pub locale: &'static str,
    pub origin: String,
    /// `YYYY-MM-DD`, a day that exists.
    pub start_date: String,
    pub days: u32,
    pub travelers: u32,
    pub city_ids: Vec<&'static str>,
    pub city_days: Vec<CityDays>,
    pub budget_id: &'static str,
    /// The traveller's own figure for one person and day. `budget_id` is then the nearest of the three.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub budget_daily_vnd: Option<u32>,
    pub pace: &'static str,
    pub interests: Vec<&'static str>,
    pub accommodation: &'static str,
    pub flight: FlightWish,
    pub notes: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CityDays {
    pub city_id: &'static str,
    pub days: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FlightWish {
    pub include: bool,
    pub cabin: &'static str,
    pub max_stops: &'static str,
    pub checked_bags: bool,
}

/// `itineraryRequestSchema.safeParse(body)`. `body` as `js_compat::json::parse` gives it.
///
/// # Errors
/// zod's issues, as they stand in the 400 answer.
pub fn parse_itinerary_request(body: &Value, now_ms: i64) -> Result<ItineraryRequest, Vec<Value>> {
    let mut check = Check::default();
    let mut draft = Draft::default();
    if let Some(body) = check.object(body) {
        for name in std::iter::once("locale").chain(ITINERARY_REQUEST_FIELDS) {
            check.field(&mut draft, name, body.get(name));
        }
    }
    if !check.stopped {
        check.start_date_rule(&draft, now_ms);
        check.route_rule(&draft);
        check.flight_rule(&draft);
    }
    if check.issues.is_empty() {
        Ok(draft.into_request())
    } else {
        Err(check.issues)
    }
}

/// Whether the answers of one step pass: its own fields, no other key, and the rules that need nothing but its fields. The start date's
/// distance from today is left to the whole request: a card must not turn bad while it waits.
#[must_use]
pub fn validate_wizard_step(step: TripWizardStep, answers: &Value) -> bool {
    TRIP_WIZARD_STEPS.contains(&step) && step_issues(step, answers).is_empty()
}

fn step_issues(step: TripWizardStep, answers: &Value) -> Vec<Value> {
    let mut check = Check::default();
    let mut draft = Draft::default();
    let fields = trip_wizard_step_fields(step);
    if let Some(answers) = check.object(answers) {
        for name in fields {
            check.field(&mut draft, name, answers.get(*name));
        }
        check.strict(fields, answers);
    }
    match step {
        1 if !check.stopped => check.route_rule(&draft),
        5 if !check.stopped => check.flight_rule(&draft),
        _ => {}
    }
    check.issues
}

/// The first step whose fields do not pass, `None` when the draft can be sent.
#[must_use]
pub fn first_incomplete_trip_wizard_step(draft: &Map<String, Value>) -> Option<TripWizardStep> {
    TRIP_WIZARD_STEPS
        .into_iter()
        .find(|step| !validate_wizard_step(*step, &Value::Object(pick_step_fields(draft, *step))))
}

/// The part of a draft that a step owns.
#[must_use]
pub fn pick_step_fields(draft: &Map<String, Value>, step: TripWizardStep) -> Map<String, Value> {
    trip_wizard_step_fields(step)
        .iter()
        .filter_map(|name| Some(((*name).to_owned(), draft.get(*name)?.clone())))
        .collect()
}

/// The names of the fields answered so far.
pub fn answered_trip_wizard_fields(draft: &Map<String, Value>) -> impl Iterator<Item = &str> {
    draft
        .keys()
        .map(String::as_str)
        .filter(|name| is_trip_wizard_field_name(name))
}

/// What was read so far. Numbers stay doubles: the rules between fields also run on one that is out of its range.
#[derive(Default)]
struct Draft<'a> {
    locale: &'static str,
    origin: &'a str,
    start_date: &'a str,
    days: f64,
    travelers: f64,
    city_ids: Vec<&'static str>,
    city_days: Vec<(&'static str, f64)>,
    budget_id: &'static str,
    budget_daily_vnd: Option<f64>,
    pace: &'static str,
    interests: Vec<&'static str>,
    accommodation: &'static str,
    flight: FlightWish,
    notes: &'a str,
}

impl Draft<'_> {
    fn into_request(self) -> ItineraryRequest {
        ItineraryRequest {
            locale: self.locale,
            origin: self.origin.to_owned(),
            start_date: self.start_date.to_owned(),
            days: whole(self.days),
            travelers: whole(self.travelers),
            city_ids: self.city_ids,
            city_days: self
                .city_days
                .into_iter()
                .map(|(city_id, days)| CityDays {
                    city_id,
                    days: whole(days),
                })
                .collect(),
            budget_id: self.budget_id,
            budget_daily_vnd: self.budget_daily_vnd.map(whole),
            pace: self.pace,
            interests: self.interests,
            accommodation: self.accommodation,
            flight: self.flight,
            notes: self.notes.to_owned(),
        }
    }
}

/// A number that passed: whole and between 1 and 100 million.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "its range was checked"
)]
fn whole(n: f64) -> u32 {
    n as u32
}

/// zod's collector. A value that is missing or refused leaves the draft's default behind, which nobody reads: either `stopped` or an
/// issue keeps the draft from being used.
#[derive(Default)]
struct Check {
    issues: Vec<Value>,
    /// An issue came up after which zod does not run the rules between fields: a wrong type, an id not in its list, a fraction or a list
    /// that is too long. Text and numbers out of range, and a list that is too short, do not stop them.
    stopped: bool,
}

impl Check {
    fn issue(&mut self, issue: Value, path: &[Value], message: String) {
        if let Value::Object(mut issue) = issue {
            issue.insert("path".to_owned(), Value::Array(path.to_vec()));
            issue.insert("message".to_owned(), Value::String(message));
            self.issues.push(Value::Object(issue));
        }
    }

    fn stop(&mut self, issue: Value, path: &[Value], message: String) {
        self.stopped = true;
        self.issue(issue, path, message);
    }

    fn wrong_type(&mut self, expected: &str, value: Option<&Value>, path: &[Value]) {
        let received = match value {
            None => "undefined",
            Some(Value::Null) => "null",
            Some(Value::Bool(_)) => "boolean",
            Some(Value::Number(_)) => "number",
            Some(Value::String(_)) => "string",
            Some(Value::Array(_)) => "array",
            Some(Value::Object(_)) => "object",
        };
        self.stop(
            json!({ "expected": expected, "code": "invalid_type" }),
            path,
            format!("Invalid input: expected {expected}, received {received}"),
        );
    }

    /// The bounds of a text or a list. zod also asks them of a value that is neither, if it has a `length`: a text where a list should
    /// be, or an object with a field of that name, whatever that holds.
    #[expect(
        clippy::cast_precision_loss,
        reason = "a body is far shorter than 2^53"
    )]
    fn length(&mut self, min: Option<usize>, max: usize, value: Option<&Value>, path: &[Value]) {
        let (origin, verb, unit, length) = match value {
            Some(Value::String(text)) => {
                ("string", "have", " characters", text.chars().count() as f64)
            }
            Some(Value::Array(items)) => ("array", "have", " items", items.len() as f64),
            Some(Value::Object(object)) if object.contains_key("length") => {
                let length = js_compat::value::to_number(object.get("length"));
                ("unknown", "be", "", length)
            }
            _ => return,
        };
        // NaN fails both.
        let at_least = |bound: usize| length >= bound as f64;
        let at_most = |bound: usize| length <= bound as f64;
        if let Some(min) = min.filter(|min| !at_least(*min)) {
            self.issue(
                json!({ "origin": origin, "code": "too_small", "minimum": min, "inclusive": true }),
                path,
                format!("Too small: expected {origin} to {verb} >={min}{unit}"),
            );
        }
        if !at_most(max) {
            self.issue(
                json!({ "origin": origin, "code": "too_big", "maximum": max, "inclusive": true }),
                path,
                format!("Too big: expected {origin} to {verb} <={max}{unit}"),
            );
        }
    }

    fn object<'v>(&mut self, value: &'v Value) -> Option<&'v Map<String, Value>> {
        let object = value.as_object();
        if object.is_none() {
            self.wrong_type("object", Some(value), &[]);
        }
        object
    }

    fn strict(&mut self, known: &[&str], answers: &Map<String, Value>) {
        let unknown: Vec<&String> = answers
            .keys()
            .filter(|key| !known.contains(&key.as_str()))
            .collect();
        if unknown.is_empty() {
            return;
        }
        let quoted: Vec<String> = unknown.iter().map(|key| format!("\"{key}\"")).collect();
        let plural = if unknown.len() > 1 { "s" } else { "" };
        let message = format!("Unrecognized key{plural}: {}", quoted.join(", "));
        self.issue(
            json!({ "code": "unrecognized_keys", "keys": unknown }),
            &[],
            message,
        );
    }

    fn one_of(
        &mut self,
        ids: &'static [&'static str],
        value: Option<&Value>,
        path: &[Value],
    ) -> &'static str {
        let given = value.and_then(Value::as_str);
        if let Some(id) = ids.iter().find(|id| Some(**id) == given) {
            return id;
        }
        let quoted: Vec<String> = ids.iter().map(|id| format!("\"{id}\"")).collect();
        self.stop(
            json!({ "code": "invalid_value", "values": ids }),
            path,
            format!("Invalid option: expected one of {}", quoted.join("|")),
        );
        ""
    }

    fn boolean(&mut self, value: Option<&Value>, path: &[Value]) -> bool {
        match value {
            Some(Value::Bool(yes)) => *yes,
            _ => {
                self.wrong_type("boolean", value, path);
                false
            }
        }
    }

    fn integer(&mut self, range: (u32, u32), value: Option<&Value>, path: &[Value]) -> f64 {
        const SAFE: f64 = 9_007_199_254_740_991.0;
        const NOTE: &str = "Integers must be within the safe integer range.";
        let Some(n) = value.and_then(Value::as_f64) else {
            self.wrong_type("number", value, path);
            return 0.0;
        };
        if n.fract() != 0.0 {
            self.stop(
                json!({ "expected": "int", "format": "safeint", "code": "invalid_type" }),
                path,
                "Invalid input: expected int, received number".to_owned(),
            );
            return n;
        }
        if n > SAFE {
            self.issue(
                json!({ "code": "too_big", "maximum": 9_007_199_254_740_991_i64, "note": NOTE, "origin": "int", "inclusive": true }),
                path,
                "Too big: expected int to be <=9007199254740991".to_owned(),
            );
        } else if n < -SAFE {
            self.issue(
                json!({ "code": "too_small", "minimum": -9_007_199_254_740_991_i64, "note": NOTE, "origin": "int", "inclusive": true }),
                path,
                "Too small: expected int to be >=-9007199254740991".to_owned(),
            );
        }
        let (min, max) = range;
        if n < f64::from(min) {
            self.issue(
                json!({ "origin": "number", "code": "too_small", "minimum": min, "inclusive": true }),
                path,
                format!("Too small: expected number to be >={min}"),
            );
        }
        if n > f64::from(max) {
            self.issue(
                json!({ "origin": "number", "code": "too_big", "maximum": max, "inclusive": true }),
                path,
                format!("Too big: expected number to be <={max}"),
            );
        }
        n
    }

    /// Trimmed, and measured in code points as zod does. Absent means empty.
    fn text<'v>(&mut self, max: usize, value: Option<&'v Value>, path: &[Value]) -> &'v str {
        match value {
            None => "",
            Some(Value::String(text)) => {
                let text = js_compat::text::trim(text);
                self.length(None, max, Some(&json!(text)), path);
                text
            }
            Some(_) => {
                self.wrong_type("string", value, path);
                self.length(None, max, value, path);
                ""
            }
        }
    }

    /// The items of a list within its bounds. One that is too long gets this single issue: zod does not look at its items.
    fn list<'v>(
        &mut self,
        min: Option<usize>,
        max: usize,
        value: Option<&'v Value>,
        path: &[Value],
    ) -> &'v [Value] {
        let items = value.and_then(Value::as_array);
        if items.is_none() {
            self.wrong_type("array", value, path);
        }
        self.length(min, max, value, path);
        let fits = items.filter(|items| items.len() <= max);
        self.stopped |= fits.is_none();
        fits.map_or(&[], Vec::as_slice)
    }

    /// A list of ids that must have at least one.
    fn ids(
        &mut self,
        ids: &'static [&'static str],
        max: usize,
        value: Option<&Value>,
        name: &str,
    ) -> Vec<&'static str> {
        let items = self.list(Some(1), max, value, &[json!(name)]);
        let read = items.iter().enumerate();
        read.map(|(at, item)| self.one_of(ids, Some(item), &[json!(name), json!(at)]))
            .collect()
    }

    fn date<'v>(&mut self, value: Option<&'v Value>, path: &[Value]) -> &'v str {
        let Some(Value::String(date)) = value else {
            self.wrong_type("string", value, path);
            return "";
        };
        let shaped = date.len() == 10
            && date.bytes().enumerate().all(|(at, b)| match at {
                4 | 7 => b == b'-',
                _ => b.is_ascii_digit(),
            });
        if !shaped {
            const PATTERN: &str = r"/^\d{4}-\d{2}-\d{2}$/";
            self.issue(
                json!({ "origin": "string", "code": "invalid_format", "format": "regex", "pattern": PATTERN }),
                path,
                format!("Invalid string: must match pattern {PATTERN}"),
            );
        }
        date
    }

    fn city_days(&mut self, value: Option<&Value>) -> Vec<(&'static str, f64)> {
        if value.is_none() {
            return Vec::new();
        }
        let list = json!("cityDays");
        let items = self.list(None, MAX_ROUTE_CITIES, value, std::slice::from_ref(&list));
        let mut read = Vec::with_capacity(items.len());
        for (at, item) in items.iter().enumerate() {
            let at = json!(at);
            let Some(item) = item.as_object() else {
                self.wrong_type("object", Some(item), &[list.clone(), at]);
                continue;
            };
            let city = self.one_of(
                CITIES,
                item.get("cityId"),
                &[list.clone(), at.clone(), json!("cityId")],
            );
            let days = self.integer(
                (1, 30),
                item.get("days"),
                &[list.clone(), at, json!("days")],
            );
            read.push((city, days));
        }
        read
    }

    fn flight(&mut self, value: Option<&Value>) -> FlightWish {
        let path = |name: &str| [json!("flight"), json!(name)];
        let Some(Value::Object(flight)) = value else {
            self.wrong_type("object", value, &[json!("flight")]);
            return FlightWish::default();
        };
        FlightWish {
            include: self.boolean(flight.get("include"), &path("include")),
            cabin: self.one_of(CABINS, flight.get("cabin"), &path("cabin")),
            max_stops: self.one_of(STOPS, flight.get("maxStops"), &path("maxStops")),
            checked_bags: self.boolean(flight.get("checkedBags"), &path("checkedBags")),
        }
    }

    fn field<'v>(&mut self, draft: &mut Draft<'v>, name: &str, value: Option<&'v Value>) {
        let path = &[json!(name)];
        match name {
            "locale" if value.is_none() => draft.locale = "en",
            "locale" => draft.locale = self.one_of(LOCALES, value, path),
            "origin" => draft.origin = self.text(120, value, path),
            "startDate" => draft.start_date = self.date(value, path),
            "days" => draft.days = self.integer((1, 30), value, path),
            "travelers" => draft.travelers = self.integer((1, 100), value, path),
            "cityIds" => draft.city_ids = self.ids(CITIES, MAX_ROUTE_CITIES, value, name),
            "cityDays" => draft.city_days = self.city_days(value),
            "budgetId" => draft.budget_id = self.one_of(BUDGETS, value, path),
            "budgetDailyVnd" => {
                draft.budget_daily_vnd =
                    value.map(|_| self.integer((100_000, 100_000_000), value, path));
            }
            "pace" => draft.pace = self.one_of(PACES, value, path),
            "interests" => draft.interests = self.ids(INTERESTS, INTERESTS.len(), value, name),
            "accommodation" => draft.accommodation = self.one_of(ACCOMMODATIONS, value, path),
            "flight" => draft.flight = self.flight(value),
            "notes" => draft.notes = self.text(600, value, path),
            _ => {}
        }
    }

    fn rule(&mut self, path: &[Value], message: &str) {
        self.issue(json!({ "code": "custom" }), path, message.to_owned());
    }

    fn start_date_rule(&mut self, draft: &Draft<'_>, now_ms: i64) {
        const DAY: i64 = 86_400_000;
        #[expect(
            clippy::cast_precision_loss,
            reason = "a clock's milliseconds are far below 2^53"
        )]
        let today = (now_ms - now_ms.rem_euclid(DAY)) as f64;
        // 29 February in two years is 1 March.
        let latest = js_compat::date::utc_fields(today).map_or(f64::NAN, |f| {
            #[expect(clippy::cast_precision_loss, reason = "a year")]
            let year = f.year as f64 + 2.0;
            js_compat::date::utc(year, f.month.into(), f.day.into(), 0.0, 0.0, 0.0, 0.0)
        });
        let start = day_start(draft.start_date);
        let message = match start {
            None => "Invalid date",
            Some(start) if start < today => "Start date cannot be in the past",
            Some(start) if start > latest => "Start date must be within two years",
            Some(_) => return,
        };
        self.rule(&[json!("startDate")], message);
    }

    fn route_rule(&mut self, draft: &Draft<'_>) {
        fn repeats(ids: &[&str]) -> bool {
            ids.iter()
                .enumerate()
                .any(|(at, id)| ids[..at].contains(id))
        }
        let cities = &draft.city_ids;
        let allocated: Vec<&str> = draft.city_days.iter().map(|(city, _)| *city).collect();
        if repeats(cities) {
            self.rule(&[json!("cityIds")], "Cities must be unique");
        }
        if repeats(&allocated) {
            self.rule(&[json!("cityDays")], "City day allocations must be unique");
        }
        for (at, city) in allocated.iter().enumerate() {
            if !cities.contains(city) {
                self.rule(
                    &[json!("cityDays"), json!(at), json!("cityId")],
                    "Allocated city must be in the selected route",
                );
            }
        }
        // Every city without days of its own needs at least one.
        let needed = draft.city_days.iter().map(|(_, days)| days).sum::<f64>()
            + cities
                .iter()
                .filter(|city| !allocated.contains(*city))
                .map(|_| 1.0)
                .sum::<f64>();
        if needed > draft.days {
            self.rule(
                &[json!("cityDays")],
                "City day allocations exceed the total trip length",
            );
        }
    }

    fn flight_rule(&mut self, draft: &Draft<'_>) {
        if draft.flight.include && js_compat::text::utf16_len(draft.origin) < 2 {
            self.rule(&[json!("origin")], "Origin is required for flight research");
        }
    }
}

/// Midnight UTC of a day, if the text is how JavaScript writes that day. The pattern is only an issue of its own and does not stop this
/// rule, so a month of a six-digit year (`+010000-01`) gets here too and counts, as it does in JavaScript.
fn day_start(date: &str) -> Option<f64> {
    let ms = js_compat::date::parse(&format!("{date}T00:00:00.000Z")).ok()?;
    js_compat::date::to_iso_string(ms)?
        .get(..10)
        .is_some_and(|day| day == date)
        .then_some(ms)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use js_compat::json::{parse, stringify};
    use serde::Deserialize;

    /// Written by the TypeScript (zod 4.6.7).
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Fixture {
        steps: Vec<u8>,
        last: u8,
        max: usize,
        step_fields: Vec<Vec<String>>,
        request_fields: Vec<String>,
        names: Vec<(String, bool, Option<u8>)>,
        chips: Vec<(bool, Option<String>, String)>,
        requests: Vec<Verdict>,
        answers: Vec<Verdict>,
        drafts: Vec<DraftCase>,
    }

    #[derive(Deserialize)]
    struct Verdict {
        #[serde(default)]
        now: i64,
        #[serde(default)]
        step: u8,
        body: String,
        data: Option<String>,
        issues: Option<String>,
    }

    #[derive(Deserialize)]
    struct DraftCase {
        body: String,
        first: Option<u8>,
        answered: Vec<String>,
        picked: Vec<String>,
    }

    fn fixture() -> Fixture {
        serde_json::from_str(include_str!("../tests/fixtures/shared-lib_trips-1.json")).unwrap()
    }

    #[test]
    fn a_request_gets_the_answer_of_zod() {
        let cases = fixture().requests;
        assert!(cases.len() > 50);
        for case in cases {
            let body = parse(&case.body).unwrap();
            let (data, issues) = match parse_itinerary_request(&body, case.now) {
                Ok(request) => (Some(stringify(&request).unwrap()), None),
                Err(issues) => (None, Some(stringify(&issues).unwrap())),
            };
            assert_eq!(
                (data, issues),
                (case.data, case.issues),
                "{} at {}",
                case.body,
                case.now
            );
        }
    }

    #[test]
    fn a_step_gets_the_answer_of_zod() {
        for case in fixture().answers {
            let body = parse(&case.body).unwrap();
            assert_eq!(
                stringify(&step_issues(case.step, &body)).unwrap(),
                case.issues.as_deref().unwrap_or("[]"),
                "step {}: {}",
                case.step,
                case.body
            );
            assert_eq!(
                validate_wizard_step(case.step, &body),
                case.data.is_some(),
                "step {}: {}",
                case.step,
                case.body
            );
        }
        for step in [0, 6, 255] {
            assert!(!validate_wizard_step(step, &json!({})));
        }
    }

    #[test]
    fn a_draft_is_read_as_the_card_reads_it() {
        for case in fixture().drafts {
            let Value::Object(draft) = parse(&case.body).unwrap() else {
                panic!("{}", case.body)
            };
            assert_eq!(
                first_incomplete_trip_wizard_step(&draft),
                case.first,
                "{}",
                case.body
            );
            assert_eq!(
                answered_trip_wizard_fields(&draft).collect::<Vec<_>>(),
                case.answered
            );
            let picked = TRIP_WIZARD_STEPS.map(|step| stringify(&pick_step_fields(&draft, step)));
            assert_eq!(picked.map(Result::unwrap).to_vec(), case.picked);
        }
    }

    #[test]
    fn the_partition_and_the_chip() {
        let f = fixture();
        assert_eq!(f.steps, TRIP_WIZARD_STEPS);
        assert_eq!((f.last, f.max), (LAST_TRIP_WIZARD_STEP, MAX_ROUTE_CITIES));
        assert_eq!(f.step_fields, STEP_FIELDS);
        assert_eq!(f.request_fields, ITINERARY_REQUEST_FIELDS);
        for (name, known, step) in f.names {
            assert_eq!(is_trip_wizard_field_name(&name), known, "{name}");
            assert_eq!(trip_wizard_step_for_field(&name), step, "{name}");
        }
        for (eligible, id, chip) in f.chips {
            assert_eq!(
                json!(trip_wizard_chip(eligible, id.as_deref())),
                json!(chip)
            );
        }
    }
}
