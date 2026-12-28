//! `src/lib/home-facts.ts`; unit `shared:lib#19`, note `shared-lib-19.md`.
//!
//! Others also import `HOME_FACT_LABELS`.

use js_compat::number::to_string;
use js_compat::text::trim;
use serde::Deserialize;
use serde::Serialize;
use serde::Serializer;
use serde::ser::Error;
use serde_json::Value;
use serde_json::value::RawValue;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HomeFactLabel {
    pub label: &'static str,
    pub label_vi: &'static str,
}

#[derive(Clone, Copy, Debug)]
pub struct HomeFactLabels {
    pub studio: HomeFactLabel,
    pub bedroom_one: HomeFactLabel,
    pub bedrooms_n: HomeFactLabel,
    pub bathroom_one: HomeFactLabel,
    pub bathrooms_n: HomeFactLabel,
}

const fn pair(label: &'static str, label_vi: &'static str) -> HomeFactLabel {
    HomeFactLabel { label, label_vi }
}

pub const HOME_FACT_LABELS: HomeFactLabels = HomeFactLabels {
    studio: pair("Studio", "Studio"),
    bedroom_one: pair("1 bedroom", "1 phòng ngủ"),
    bedrooms_n: pair("{n} bedrooms", "{n} phòng ngủ"),
    bathroom_one: pair("1 bathroom", "1 toilet"),
    bathrooms_n: pair("{n} bathrooms", "{n} toilet"),
};

/// The facts line's separator: no-break space, middle dot, space.
pub const HOME_FACT_SEP: &str = "\u{a0}\u{b7} ";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HomeFacts {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub beds: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub baths: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "as_js_number"
    )]
    pub area: Option<f64>,
}

/// The number as `JSON.stringify` writes it: `70`, not `70.0`.
fn as_js_number<S: Serializer>(n: &Option<f64>, s: S) -> Result<S::Ok, S::Error> {
    match n.filter(|n| n.is_finite()) {
        Some(n) => RawValue::from_string(to_string(n))
            .map_err(S::Error::custom)?
            .serialize(s),
        None => s.serialize_none(),
    }
}

/// The bathroom count, from the `bathrooms` attribute.
#[must_use]
pub fn bathrooms_of(attrs: Option<&Value>) -> Option<String> {
    let s = match attrs?.get("bathrooms")? {
        Value::Number(n) => to_string(n.as_f64()?),
        Value::String(v) => trim(v).to_owned(),
        _ => return None,
    };
    if !(1..=2).contains(&s.len()) || !s.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    match s.parse::<u8>().ok()? {
        0 => None,
        6 => Some("6+".to_owned()),
        n => Some(n.to_string()),
    }
}

/// The floor area when it is a real one.
#[must_use]
pub fn area_of(m2: Option<f64>) -> Option<f64> {
    m2.filter(|n| n.is_finite() && *n > 0.0)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn as_typescript() {
        let mut n = 0;
        for line in include_str!("../tests/fixtures/shared-lib-19-home-facts.jsonl").lines() {
            let v: Value = serde_json::from_str(line).unwrap();
            if let Some(area) = v.get("area") {
                let out = area_of(area.as_f64());
                let facts = HomeFacts {
                    beds: None,
                    baths: None,
                    area: out,
                };
                assert_eq!(
                    serde_json::to_string(&facts).unwrap(),
                    v["out"].as_str().unwrap(),
                    "{area}"
                );
            } else {
                let got = bathrooms_of(v.get("in"));
                assert_eq!(got.as_deref(), v["out"].as_str(), "{v}");
            }
            n += 1;
        }
        assert!(n > 50, "{n}");
        assert_eq!(area_of(Some(f64::NAN)), None);
        assert_eq!(area_of(Some(f64::INFINITY)), None);
        assert_eq!(bathrooms_of(None), None);
    }

    #[test]
    fn labels_as_typescript() {
        let l = HOME_FACT_LABELS;
        let got = [
            l.studio,
            l.bedroom_one,
            l.bedrooms_n,
            l.bathroom_one,
            l.bathrooms_n,
        ]
        .map(|p| [p.label, p.label_vi]);
        let want: Value = serde_json::from_str(include_str!(
            "../tests/fixtures/shared-lib-19-home-labels.json"
        ))
        .unwrap();
        assert_eq!(serde_json::json!(got), want["labels"]);
        assert_eq!(HOME_FACT_SEP, want["sep"].as_str().unwrap());
    }
}
