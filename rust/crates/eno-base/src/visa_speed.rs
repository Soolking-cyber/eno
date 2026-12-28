//! `src/lib/visa/speed.ts`; unit `shared:lib/visa#6`, note `shared-lib_visa-6.md`.
//!
//! e-Visa processing speed: operational facts, never money. Cutoffs are Vietnam wall-clock times. The zone is the fixed +07:00 of
//! `js_compat`, which is what the zone database says for every instant since 13 June 1975.
//! `src/lib/visa/storage.ts` of the same unit is not ported yet (decision 60).

use js_compat::date;
use js_compat::intl::{self, Zone};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VisaEntryType {
    Single,
    Multiple,
}

impl VisaEntryType {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Single => "single",
            Self::Multiple => "multiple",
        }
    }
}

/// Ordered as [`VISA_SPEED_CODES`]: fastest first, standard last.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum VisaSpeedCode {
    #[serde(rename = "1H")]
    H1,
    #[serde(rename = "2H")]
    H2,
    #[serde(rename = "4H")]
    H4,
    #[serde(rename = "1D")]
    D1,
    #[serde(rename = "2D")]
    D2,
    #[serde(rename = "3D")]
    D3,
    #[serde(rename = "normal")]
    Normal,
}

impl VisaSpeedCode {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::H1 => "1H",
            Self::H2 => "2H",
            Self::H4 => "4H",
            Self::D1 => "1D",
            Self::D2 => "2D",
            Self::D3 => "3D",
            Self::Normal => "normal",
        }
    }
}

pub const VISA_SPEED_CODES: [VisaSpeedCode; 7] = [
    VisaSpeedCode::H1,
    VisaSpeedCode::H2,
    VisaSpeedCode::H4,
    VisaSpeedCode::D1,
    VisaSpeedCode::D2,
    VisaSpeedCode::D3,
    VisaSpeedCode::Normal,
];

pub const VISA_ENTRY_TYPES: [VisaEntryType; 2] = [VisaEntryType::Single, VisaEntryType::Multiple];

/// The desk's working day, start and end.
pub const VISA_BUSINESS_HOURS: (&str, &str) = ("08:00", "17:00");

/// One speed tier. Exactly one of the two turnarounds is set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VisaSpeedSpec {
    pub code: VisaSpeedCode,
    pub label: &'static str,
    pub label_vi: &'static str,
    /// "HH:MM", ascending; empty for a tier with no cutoff.
    pub cutoffs: &'static [&'static str],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turnaround_business_hours: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turnaround_business_days: Option<u32>,
    pub turnaround: &'static str,
    pub turnaround_vi: &'static str,
}

static H1: VisaSpeedSpec = VisaSpeedSpec {
    code: VisaSpeedCode::H1,
    label: "Within 1 hour",
    label_vi: "Trong vòng 1 giờ",
    cutoffs: &["10:00", "16:00"],
    turnaround_business_hours: Some(1),
    turnaround_business_days: None,
    turnaround: "Submitted within 1 hour. The Immigration Department decides the result.",
    turnaround_vi: "Nộp hồ sơ trong vòng 1 giờ. Kết quả do Cục Quản lý xuất nhập cảnh quyết định.",
};

static H2: VisaSpeedSpec = VisaSpeedSpec {
    code: VisaSpeedCode::H2,
    label: "Within 2 hours",
    label_vi: "Trong vòng 2 giờ",
    cutoffs: &["10:00", "15:00"],
    turnaround_business_hours: Some(2),
    turnaround_business_days: None,
    turnaround: "Submitted within 2 hours. The Immigration Department decides the result.",
    turnaround_vi: "Nộp hồ sơ trong vòng 2 giờ. Kết quả do Cục Quản lý xuất nhập cảnh quyết định.",
};

static H4: VisaSpeedSpec = VisaSpeedSpec {
    code: VisaSpeedCode::H4,
    label: "Within 4 hours",
    label_vi: "Trong vòng 4 giờ",
    cutoffs: &["08:30", "14:30"],
    turnaround_business_hours: Some(4),
    turnaround_business_days: None,
    turnaround: "Submitted within 4 hours. The Immigration Department decides the result.",
    turnaround_vi: "Nộp hồ sơ trong vòng 4 giờ. Kết quả do Cục Quản lý xuất nhập cảnh quyết định.",
};

static D1: VisaSpeedSpec = VisaSpeedSpec {
    code: VisaSpeedCode::D1,
    label: "1 working day",
    label_vi: "1 ngày làm việc",
    cutoffs: &["09:00", "13:00"],
    turnaround_business_hours: None,
    turnaround_business_days: Some(1),
    turnaround: "Submitted within one working day. The Immigration Department decides the result.",
    turnaround_vi: "Nộp hồ sơ trong vòng một ngày làm việc. Kết quả do Cục Quản lý xuất nhập cảnh quyết định.",
};

static D2: VisaSpeedSpec = VisaSpeedSpec {
    code: VisaSpeedCode::D2,
    label: "2 working days",
    label_vi: "2 ngày làm việc",
    cutoffs: &["15:30"],
    turnaround_business_hours: None,
    turnaround_business_days: Some(2),
    turnaround: "Submitted before 15:30 — the Department typically decides by the following afternoon.",
    turnaround_vi: "Nộp trước 15:30 — Cục thường trả kết quả vào chiều hôm sau.",
};

static D3: VisaSpeedSpec = VisaSpeedSpec {
    code: VisaSpeedCode::D3,
    label: "3 working days",
    label_vi: "3 ngày làm việc",
    cutoffs: &["15:30"],
    turnaround_business_hours: None,
    turnaround_business_days: Some(3),
    turnaround: "Submitted before 15:30 — the Department typically decides by the afternoon of the second day.",
    turnaround_vi: "Nộp trước 15:30 — có kết quả vào chiều ngày thứ hai sau khi nộp hồ sơ.",
};

static NORMAL: VisaSpeedSpec = VisaSpeedSpec {
    code: VisaSpeedCode::Normal,
    label: "Standard",
    label_vi: "Tiêu chuẩn",
    cutoffs: &[],
    turnaround_business_hours: None,
    turnaround_business_days: Some(5),
    turnaround: "Standard processing — submit at any time, no daily cutoff.",
    turnaround_vi: "Xử lý tiêu chuẩn — nộp bất cứ lúc nào, không có giờ chốt.",
};

/// `VISA_SPEED_SPECS[code]`
#[must_use]
pub fn spec(code: VisaSpeedCode) -> &'static VisaSpeedSpec {
    match code {
        VisaSpeedCode::H1 => &H1,
        VisaSpeedCode::H2 => &H2,
        VisaSpeedCode::H4 => &H4,
        VisaSpeedCode::D1 => &D1,
        VisaSpeedCode::D2 => &D2,
        VisaSpeedCode::D3 => &D3,
        VisaSpeedCode::Normal => &NORMAL,
    }
}

/// `VISA_ENTRY_TYPE_LABELS[t]` as (English, Vietnamese).
#[must_use]
pub fn entry_type_label(t: VisaEntryType) -> (&'static str, &'static str) {
    match t {
        VisaEntryType::Single => ("Single entry", "Một lần"),
        VisaEntryType::Multiple => ("Multiple entry", "Nhiều lần"),
    }
}

/// Only the exact code; never a guessed default. A JSON value that is not a string is `None` at the caller.
#[must_use]
pub fn parse_visa_speed_code(s: &str) -> Option<VisaSpeedCode> {
    VISA_SPEED_CODES.into_iter().find(|c| c.as_str() == s)
}

/// Only the exact word, as [`parse_visa_speed_code`].
#[must_use]
pub fn parse_visa_entry_type(s: &str) -> Option<VisaEntryType> {
    VISA_ENTRY_TYPES.into_iter().find(|t| t.as_str() == s)
}

/// Where "now" sits against a tier's cutoffs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VisaWindow {
    pub accepting_now: bool,
    pub next_cutoff_iso: Option<String>,
    pub next_opens_iso: Option<String>,
}

/// Nothing accepted, nothing scheduled.
#[must_use]
pub fn closed_visa_window() -> VisaWindow {
    VisaWindow {
        accepting_now: false,
        next_cutoff_iso: None,
        next_opens_iso: None,
    }
}

/// Always accepting, nothing to count down to.
#[must_use]
pub fn always_open_visa_window() -> VisaWindow {
    VisaWindow {
        accepting_now: true,
        next_cutoff_iso: None,
        next_opens_iso: None,
    }
}

/// Only the hour tiers can ever close. Half of the gate: the other half is `submissionGate` of `eta.ts`.
#[must_use]
pub fn tier_gates_submission(c: VisaSpeedCode) -> bool {
    spec(c).turnaround_business_hours.is_some()
}

/// "HH:MM"
fn parse_cutoff(value: &str) -> Option<(u32, u32)> {
    let (hour, minute) = value.split_once(':')?;
    let two = |part: &str| {
        let digits = part.len() == 2 && part.bytes().all(|b| b.is_ascii_digit());
        digits.then(|| part.parse::<u32>().ok()).flatten()
    };
    let (hour, minute) = (two(hour)?, two(minute)?);
    (hour <= 23 && minute <= 59).then_some((hour, minute))
}

/// The window at `now_ms` (a JavaScript time value). A cutoff is a strict deadline. An invalid instant is closed.
#[must_use]
pub fn submission_window(c: VisaSpeedCode, now_ms: f64) -> VisaWindow {
    let cutoffs = spec(c).cutoffs;
    let now_ms = date::time_clip(now_ms);
    let Some(today) = hcm_wall_clock_at(now_ms) else {
        return closed_visa_window();
    };
    if cutoffs.is_empty() {
        return always_open_visa_window();
    }
    let at = |days_on: i64, (hour, minute): (u32, u32)| {
        let day = i64::from(today.day) + days_on;
        hcm_utc_ms_for_wall_clock(today.year, today.month, day, hour, minute)
    };
    // The table is ascending, so the first later cutoff is the next one.
    for cutoff in cutoffs.iter().filter_map(|c| parse_cutoff(c)) {
        let next = at(0, cutoff);
        if next > now_ms {
            return VisaWindow {
                accepting_now: true,
                next_cutoff_iso: date::to_iso_string(next),
                next_opens_iso: None,
            };
        }
    }
    let Some(first) = cutoffs.iter().find_map(|c| parse_cutoff(c)) else {
        return closed_visa_window();
    };
    VisaWindow {
        accepting_now: false,
        next_cutoff_iso: date::to_iso_string(at(1, first)),
        next_opens_iso: date::to_iso_string(at(1, (0, 0))),
    }
}

/// A Vietnam wall clock; `month` is 1 to 12.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HcmWallClock {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

/// `None` for an invalid date, where JavaScript throws a `RangeError`.
#[must_use]
pub fn hcm_wall_clock_at(ms: f64) -> Option<HcmWallClock> {
    let f = intl::fields_in(ms, Zone::Vietnam)?;
    Some(HcmWallClock {
        year: f.year,
        month: u32::from(f.month) + 1,
        day: u32::from(f.day),
        hour: u32::from(f.hour),
        minute: u32::from(f.minute),
        second: u32::from(f.second),
    })
}

/// The instant of a Vietnam wall-clock time. `day` may run over its month. NaN out of range.
#[must_use]
pub fn hcm_utc_ms_for_wall_clock(y: i64, month: u32, day: i64, hour: u32, minute: u32) -> f64 {
    #[expect(
        clippy::cast_precision_loss,
        reason = "calendar years and days are far below 2^52"
    )]
    let (y, day) = (y as f64, day as f64);
    let naive = date::utc(
        y,
        f64::from(month) - 1.0,
        day,
        f64::from(hour),
        f64::from(minute),
        0.0,
        0.0,
    );
    date::time_clip(naive - 7.0 * 3_600_000.0)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    /// Made by `oracle/fixtures.ts` from the TypeScript.
    fn fixture() -> Value {
        serde_json::from_str(include_str!("../tests/fixtures/shared-lib_visa-6.json")).unwrap()
    }

    fn rows<'a>(all: &'a Value, name: &str) -> &'a Vec<Value> {
        let rows = all[name].as_array().unwrap();
        assert!(!rows.is_empty(), "{name}");
        rows
    }

    fn text<T: Serialize>(value: &T) -> String {
        serde_json::to_string(value).unwrap()
    }

    fn whole(v: &Value) -> i64 {
        v.as_i64().unwrap()
    }

    fn small(v: &Value) -> u32 {
        u32::try_from(whole(v)).unwrap()
    }

    #[test]
    fn the_tables_are_the_typescript_ones() {
        let all = fixture();
        assert_eq!(text(&VISA_SPEED_CODES), text(&all["codes"]));
        assert_eq!(text(&VISA_ENTRY_TYPES), text(&all["entryTypes"]));
        let (start, end) = VISA_BUSINESS_HOURS;
        assert_eq!(json!({ "start": start, "end": end }), all["hours"]);
        for code in VISA_SPEED_CODES {
            assert_eq!(text(spec(code)), text(&all["specs"][code.as_str()]));
            assert_eq!(
                Value::from(tier_gates_submission(code)),
                all["gates"][code.as_str()]
            );
        }
        for t in VISA_ENTRY_TYPES {
            let (en, vi) = entry_type_label(t);
            assert_eq!(
                json!({ "en": en, "vi": vi }),
                all["entryLabels"][t.as_str()]
            );
        }
        assert_eq!(text(&closed_visa_window()), text(&all["closed"]));
        assert_eq!(text(&always_open_visa_window()), text(&all["open"]));
    }

    #[test]
    fn the_parsers_agree() {
        for row in rows(&fixture(), "parsed") {
            let word = row[0].as_str().unwrap();
            let speed = json!(parse_visa_speed_code(word));
            let entry = json!(parse_visa_entry_type(word));
            assert_eq!((&speed, &entry), (&row[1], &row[2]), "{word:?}");
        }
    }

    #[test]
    fn the_windows_agree() {
        for row in rows(&fixture(), "windows") {
            let code = parse_visa_speed_code(row[0].as_str().unwrap()).unwrap();
            // A string stands for what JSON cannot hold.
            let now = row[1]
                .as_f64()
                .unwrap_or_else(|| row[1].as_str().unwrap().parse().unwrap());
            assert_eq!(
                text(&submission_window(code, now)),
                text(&row[2]),
                "{code:?} {now}"
            );
        }
    }

    #[test]
    fn the_wall_clock_agrees() {
        let all = fixture();
        for row in rows(&all, "clocks") {
            let c = hcm_wall_clock_at(row[0].as_f64().unwrap()).unwrap();
            let got = json!([c.year, c.month, c.day, c.hour, c.minute, c.second]);
            assert_eq!(got, row[1], "{}", row[0]);
        }
        for row in rows(&all, "instants") {
            let a = &row[0];
            let got = hcm_utc_ms_for_wall_clock(
                whole(&a[0]),
                small(&a[1]),
                whole(&a[2]),
                small(&a[3]),
                small(&a[4]),
            );
            assert_eq!(Some(got), row[1].as_f64(), "{a}");
        }
        assert_eq!(hcm_wall_clock_at(f64::NAN), None);
    }
}
