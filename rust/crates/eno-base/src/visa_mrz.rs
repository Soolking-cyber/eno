//! `src/lib/visa/mrz.ts`: the two lines of letters at the foot of a passport (ICAO 9303, TD3).

use js_compat::{date, text};
use serde::Serialize;

/// A line of a passport has this many characters.
const LINE: usize = 44;
/// Nobody was born longer ago than this.
const OLDEST: i32 = 120;

/// Which check digits hold.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MrzChecks {
    pub passport_number: bool,
    pub date_of_birth: bool,
    pub expiry_date: bool,
    pub optional_data: bool,
    pub composite: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum MrzSex {
    Male,
    Female,
}

/// In the order of the TypeScript object; what could not be read is left out of the JSON. ⚠️ No check digit covers `nationality_code`,
/// `issuing_state` and `sex`: they are here even when every check fails.
#[derive(Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MrzFields {
    /// Can be empty: a number of nothing but fillers has a right check digit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub passport_number: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date_of_birth: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub passport_expiry_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sex: Option<MrzSex>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nationality_code: Option<String>,
    /// Who issued the passport, which is not always the holder's nationality.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issuing_state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub surname: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub given_names: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct PassportMrz {
    /// The number, both dates and the composite hold. The digit of the optional data does not count.
    pub valid: bool,
    pub checks: MrzChecks,
    pub fields: MrzFields,
}

/// Prints none of its values: they are a person's.
impl std::fmt::Debug for MrzFields {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MrzFields")
    }
}

/// Capitals, digits and fillers; everything else is dropped, so the text is ASCII.
fn clean(line: &str) -> String {
    text::to_upper_case(line)
        .chars()
        .filter(|c| matches!(c, 'A'..='Z' | '0'..='9' | '<'))
        .collect()
}

fn check_digit(value: &str, digit: &str) -> bool {
    let sum: u32 = value
        .bytes()
        .zip([7, 3, 1].into_iter().cycle())
        .map(|(c, weight)| {
            let worth = match c {
                b'0'..=b'9' => c - b'0',
                b'A'..=b'Z' => c - b'A' + 10,
                _ => 0,
            };
            u32::from(worth) * weight
        })
        .sum();
    digit.parse() == Ok(sum % 10)
}

enum When {
    Birth,
    Expiry,
}

/// `YYMMDD` as `YYYY-MM-DD`, `None` for a day no calendar has.
fn date_of(value: &str, when: &When, current_year: i32) -> Option<String> {
    if !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let part = |from: usize| value.get(from..from + 2)?.parse::<i32>().ok();
    let (yy, month, day) = (part(0)?, part(2)?, part(4)?);
    let centuries = [1900 + yy, 2000 + yy, 2100 + yy];
    let year = match when {
        When::Birth => centuries
            .into_iter()
            .rev()
            .find(|y| *y <= current_year && current_year - y <= OLDEST),
        // The first of two years that are equally near: the earlier one.
        When::Expiry => centuries
            .into_iter()
            .min_by_key(|y| (y - current_year).abs()),
    }?;
    let ms = date::utc(
        f64::from(year),
        f64::from(month) - 1.0,
        f64::from(day),
        0.0,
        0.0,
        0.0,
        0.0,
    );
    let real = date::utc_fields(ms)?;
    (real.year == i64::from(year)
        && i32::from(real.month) + 1 == month
        && i32::from(real.day) == day)
        .then(|| format!("{year}-{month:02}-{day:02}"))
}

/// A digit in a name is always a misread filler.
fn name(part: Option<&str>) -> Option<String> {
    let letters: String = part?
        .chars()
        .filter(|c| !c.is_ascii_digit())
        .map(|c| if c == '<' { ' ' } else { c })
        .collect();
    let words: Vec<&str> = letters.split_whitespace().collect();
    filled(words.join(" "))
}

fn filled(s: String) -> Option<String> {
    Some(s).filter(|s| !s.is_empty())
}

/// Reads both lines as a camera or a person typed them. `current_year` is today's year in UTC: it decides the century of the dates.
pub fn parse_passport_mrz(line1: &str, line2: &str, current_year: i32) -> PassportMrz {
    let (line1, line2) = (clean(line1), clean(line2));
    if line1.len() != LINE || line2.len() != LINE || !line1.starts_with('P') {
        return PassportMrz::default();
    }
    let (number, birth, expiry, optional) =
        (&line2[..9], &line2[13..19], &line2[21..27], &line2[28..42]);
    // ICAO 9303 allows a filler for the digit of the optional data, and of nothing else.
    let optional_digit = match &line2[42..43] {
        "<" => "0",
        digit => digit,
    };
    let covered = [&line2[..10], &line2[13..20], &line2[21..43]].concat();
    let checks = MrzChecks {
        passport_number: check_digit(number, &line2[9..10]),
        date_of_birth: check_digit(birth, &line2[19..20]),
        expiry_date: check_digit(expiry, &line2[27..28]),
        optional_data: check_digit(optional, optional_digit),
        composite: check_digit(&covered, &line2[43..]),
    };
    let own_digits = checks.passport_number && checks.date_of_birth && checks.expiry_date;
    let mut fields = MrzFields {
        passport_number: checks
            .passport_number
            .then(|| number.trim_end_matches('<').to_owned()),
        date_of_birth: checks
            .date_of_birth
            .then(|| date_of(birth, &When::Birth, current_year))
            .flatten(),
        passport_expiry_date: checks
            .expiry_date
            .then(|| date_of(expiry, &When::Expiry, current_year))
            .flatten(),
        sex: match &line2[20..21] {
            "M" => Some(MrzSex::Male),
            "F" => Some(MrzSex::Female),
            _ => None,
        },
        nationality_code: filled(line2[10..13].replace('<', "")),
        issuing_state: filled(line1[2..5].replace('<', "")),
        ..MrzFields::default()
    };
    if checks.composite || own_digits {
        // Behind the given names there are only fillers, often misread as letters: a third part is never a name.
        let mut parts = line1[5..].split("<<");
        fields.surname = name(parts.next());
        fields.given_names = name(parts.next());
    }
    PassportMrz {
        valid: own_digits && checks.composite,
        checks,
        fields,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::value::RawValue;

    /// Written by `mrz.ts` itself, with its clock set to the year of each case. The answers are compared as text, so the order of the
    /// fields counts too.
    #[test]
    fn reads_every_line_as_the_typescript_does() {
        let cases: Vec<(i32, String, String, Box<RawValue>)> =
            serde_json::from_str(include_str!("../tests/fixtures/shared-lib_visa-4-mrz.json"))
                .unwrap();
        assert!(cases.len() > 200);
        for (year, line1, line2, expected) in cases {
            let read = parse_passport_mrz(&line1, &line2, year);
            assert_eq!(
                serde_json::to_string(&read).unwrap(),
                expected.get(),
                "{year} {line1:?} {line2:?}"
            );
        }
    }

    #[test]
    fn a_passport_prints_none_of_its_values() {
        let fields = MrzFields {
            passport_number: Some("X0000001".to_owned()),
            surname: Some("SPECIMEN".to_owned()),
            ..MrzFields::default()
        };
        let read = PassportMrz {
            fields,
            ..PassportMrz::default()
        };
        let printed = format!("{read:?}");
        assert!(!printed.contains("X0000001") && !printed.contains("SPECIMEN"));
    }
}
