//! `src/lib/teacher-cost-index.ts`; unit `shared:lib#58`, note `shared-lib-58.md`.
//!
//! The HCMC Teacher Cost & Pay Index, as far as a server reads a frozen edition: the schema's refinements, the pay model, the
//! figures of a cell, the notes and the CSV. Pure. The freeze (`planEdition` and what only it calls) stays with its script, and
//! the JSON-LD builders and page-only display helpers stay with the pages.
#![warn(unused, clippy::all, clippy::todo)]

use std::sync::LazyLock;

use js_compat::order::compare_utf16;
use js_compat::text::utf16_slice;
use js_compat::{date, number};
use regress::Regex;
use serde::de::{Deserialize, Deserializer, Error as _};
use serde::ser::Serializer;

use crate::rent_index::{APARTMENT_BANDS, ApartmentBand, CsvValue, csv_field};
use crate::teacher_cost_index_editions::Edition;

pub const TEACHER_COST_INDEX_PATH: &str = "/hcmc-teacher-cost-pay-index";
pub const TEACHER_COST_INDEX_CSV_PATH: &str = "/hcmc-teacher-cost-pay-index.csv";
pub const TEACHER_COST_INDEX_NAME: &str = "HCMC Teacher Cost & Pay Index";
/// The one input of an edition, and the only `rent.source` the schema takes.
pub const RENT_INDEX_CSV_URL: &str = "https://eno.vn/hcmc-rent-index.csv";
/// The two guides the index restates and links back to.
pub const TEACHER_COST_INDEX_GUIDES: [&str; 2] = [
    "english-teacher-salary-in-vietnam",
    "cost-of-living-in-ho-chi-minh-city-for-teachers",
];

/// `Number.MAX_SAFE_INTEGER`, the bound of zod's `int()`.
const MAX_SAFE: i64 = 9_007_199_254_740_991;

fn int_at_least(n: i64, min: i64) -> bool {
    (min..=MAX_SAFE).contains(&n)
}

/// A key that must be there and may be `null`.
pub(crate) fn nullable<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    Option::deserialize(d)
}

/// A key that may be missing and, when there, is not `null`.
pub(crate) fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

fn band_out<S: Serializer>(b: &ApartmentBand, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(b.as_str())
}

fn band_in<'de, D: Deserializer<'de>>(d: D) -> Result<ApartmentBand, D::Error> {
    let s = String::deserialize(d)?;
    APARTMENT_BANDS
        .into_iter()
        .find(|b| b.as_str() == s)
        .ok_or_else(|| D::Error::custom("not a band"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    City,
    District,
}

impl Scope {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::City => "city",
            Self::District => "district",
        }
    }
}

/// A correction to a frozen edition, append-only.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Erratum {
    pub edition: String,
    /// A UTC time, not a day.
    pub at: String,
    pub text: String,
}

impl Erratum {
    pub(crate) fn is_valid(&self) -> bool {
        is_edition_id(&self.edition) && is_iso_datetime(&self.at) && !self.text.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RentCell {
    pub scope: Scope,
    /// `all` for the city row.
    pub district_slug: String,
    pub district_name: String,
    #[serde(deserialize_with = "nullable")]
    pub part_of: Option<String>,
    #[serde(serialize_with = "band_out", deserialize_with = "band_in")]
    pub band: ApartmentBand,
    pub n: i64,
    /// `None` under the floor.
    #[serde(deserialize_with = "nullable")]
    pub median_vnd: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PerMille {
    pub pension: i64,
    pub health: i64,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelInputs {
    pub year: i64,
    pub law: String,
    pub assumptions: String,
    pub reference_gross_vnd: Vec<i64>,
    pub insurance_per_mille: PerMille,
    pub insurance_salary_cap_vnd: i64,
    pub personal_deduction_vnd: i64,
    /// `[top of the bracket, rate %]`, the last one open-ended.
    pub tax_brackets: Vec<(Option<i64>, f64)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TakeHome {
    pub gross_vnd: i64,
    pub insurance_vnd: i64,
    pub tax_vnd: i64,
    pub take_home_vnd: i64,
}

/// One published cell at one reference income.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Output {
    pub scope: Scope,
    pub district_slug: String,
    #[serde(serialize_with = "band_out", deserialize_with = "band_in")]
    pub band: ApartmentBand,
    pub gross_vnd: i64,
    pub share_pct: f64,
    pub share_pct_whole: i64,
    /// Negative when the rent asks more than the pay.
    pub left_after_rent_vnd: i64,
}

/// A published cell with its figures across the reference incomes, lowest first.
#[derive(Clone, Debug, PartialEq)]
pub struct CellFigures {
    pub cell: RentCell,
    pub share_whole: (i64, i64),
    pub left_after_rent_vnd: (i64, i64),
}

// ── The schema ──

/// `^\d{4}-(0[1-9]|1[0-2])$`.
fn is_edition_id(s: &str) -> bool {
    match s.as_bytes() {
        [a, b, c, d, b'-', m, n] => {
            [a, b, c, d].iter().all(|x| x.is_ascii_digit())
                && matches!((m, n), (b'0', b'1'..=b'9') | (b'1', b'0'..=b'2'))
        }
        _ => false,
    }
}

/// `^[a-z0-9]+(-[a-z0-9]+)*$`.
fn is_slug(s: &str) -> bool {
    s.split('-').all(|part| {
        !part.is_empty()
            && part
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    })
}

/// zod's `iso.datetime()`: a real day, `T`, a time with seconds, any decimals, `Z`.
fn is_iso_datetime(s: &str) -> bool {
    static SHAPE: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(r"^\d{4}-\d{2}-\d{2}T(?:[01]\d|2[0-3]):[0-5]\d:[0-5]\d(?:\.\d+)?Z$").ok()
    });
    if !SHAPE.as_ref().is_some_and(|re| re.find(s).is_some()) {
        return false;
    }
    let part = |from: usize, to: usize| s.get(from..to).and_then(|p| p.parse::<u32>().ok());
    let (Some(y), Some(m), Some(d)) = (part(0, 4), part(5, 7), part(8, 10)) else {
        return false;
    };
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let days = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&d)
}

/// Only the Rent Index's own source labels, joined by ` · `.
fn is_sources_line(s: &str) -> bool {
    static LABEL: LazyLock<Option<Regex>> = LazyLock::new(|| {
        const KIND: &str =
            r"(?:listings imported from that site|an official eno\.vn partner['’]s own listings)";
        Regex::new(&format!(
            r"^(?:listings posted by eno\.vn members|{KIND}|[^()·]+ \({KIND}\))$"
        ))
        .ok()
    });
    LABEL
        .as_ref()
        .is_some_and(|re| s.split(" · ").all(|part| re.find(part).is_some()))
}

fn is_hex_sha256(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

impl Edition {
    /// What `editionSchema` checks beyond the shape the types already hold.
    pub(crate) fn is_valid(&self) -> bool {
        let rent = &self.rent;
        let inputs = &self.model.inputs;
        let text = |t: &Option<String>| t.as_ref().is_none_or(|t| !t.is_empty());
        let cell = |c: &RentCell| {
            is_slug(&c.district_slug)
                && !c.district_name.is_empty()
                && c.part_of.as_deref().is_none_or(is_slug)
                && int_at_least(c.n, 0)
                && c.median_vnd.is_none_or(|m| int_at_least(m, 1))
        };
        let pay = |t: &TakeHome| {
            int_at_least(t.gross_vnd, 1)
                && int_at_least(t.insurance_vnd, 0)
                && int_at_least(t.tax_vnd, 0)
                && int_at_least(t.take_home_vnd, 1)
        };
        let output = |o: &Output| {
            is_slug(&o.district_slug)
                && int_at_least(o.gross_vnd, 1)
                && o.share_pct >= 0.0
                && int_at_least(o.share_pct_whole, 0)
                && int_at_least(o.left_after_rent_vnd, -MAX_SAFE)
        };
        is_edition_id(&self.edition)
            && is_iso_datetime(&self.frozen_at)
            && text(&self.note)
            && text(&self.series_break)
            && rent.source == RENT_INDEX_CSV_URL
            && is_hex_sha256(&rent.csv_sha256)
            && is_iso_datetime(&rent.snapshot_utc)
            && int_at_least(rent.rules_version, 1)
            && rent.sources.as_deref().is_none_or(
                |s| // zod 4.6 counts a maximum in code points, not UTF-16 units.
                !s.is_empty() && s.chars().count() <= 1_000 && is_sources_line(s),
            )
            && int_at_least(rent.min_cell_n, 1)
            && !rent.cells.is_empty()
            && rent.cells.iter().all(cell)
            && int_at_least(self.model.version, 1)
            && int_at_least(inputs.year, 2025)
            && !inputs.law.is_empty()
            && !inputs.assumptions.is_empty()
            && !inputs.reference_gross_vnd.is_empty()
            && inputs
                .reference_gross_vnd
                .iter()
                .all(|g| int_at_least(*g, 1))
            && int_at_least(inputs.insurance_per_mille.pension, 0)
            && int_at_least(inputs.insurance_per_mille.health, 0)
            && int_at_least(inputs.insurance_salary_cap_vnd, 1)
            && int_at_least(inputs.personal_deduction_vnd, 0)
            && !inputs.tax_brackets.is_empty()
            && inputs
                .tax_brackets
                .iter()
                .all(|(top, pct)| top.is_none_or(|t| int_at_least(t, 1)) && *pct >= 0.0)
            && !self.model.take_home.is_empty()
            && self.model.take_home.iter().all(pay)
            && self.outputs.iter().all(output)
    }
}

// ── The pay model ──

pub fn edition_path(id: &str) -> String {
    format!("{TEACHER_COST_INDEX_PATH}/{id}")
}

/// Đồng as the `number` TypeScript computes with: exact below 2^53.
#[expect(clippy::cast_precision_loss, reason = "a JavaScript number")]
fn num(n: i64) -> f64 {
    n as f64
}

/// A whole `number` back as an integer (`NaN` is 0, the ends saturate).
#[expect(clippy::cast_possible_truncation, reason = "a whole number")]
fn whole(n: f64) -> i64 {
    n as i64
}

/// Monthly take-home pay: gross minus employee insurance and income tax, whole đồng.
pub fn take_home(gross: i64, m: &ModelInputs) -> TakeHome {
    let per_mille = num(m.insurance_per_mille.pension) + num(m.insurance_per_mille.health);
    let capped = num(gross.min(m.insurance_salary_cap_vnd));
    let insurance = number::round(capped * per_mille / 1000.0);
    let taxable = f64::max(0.0, num(gross) - insurance - num(m.personal_deduction_vnd));
    let mut tax = 0.0;
    let mut below = 0.0;
    for (top, pct) in &m.tax_brackets {
        let top = top.map(num);
        let up_to = top.map_or(taxable, |t| f64::min(taxable, t));
        if up_to > below {
            tax += (up_to - below) * pct / 100.0;
        }
        match top {
            Some(t) if taxable > t => below = t,
            _ => break,
        }
    }
    let tax = number::round(tax);
    TakeHome {
        gross_vnd: gross,
        insurance_vnd: whole(insurance),
        tax_vnd: whole(tax),
        take_home_vnd: whole(num(gross) - insurance - tax),
    }
}

/// Half up, from whole numbers.
fn half_up(top: f64, den: f64) -> f64 {
    ((2.0 * top + den) / (2.0 * den)).floor()
}

/// The page's share: whole percent. A pay of 0, which the schema refuses, gives the largest number and not `Infinity`.
pub fn share_pct_whole(rent: i64, pay: i64) -> i64 {
    whole(half_up(num(rent) * 100.0, num(pay)))
}

/// The CSV's share: to 0.1 percentage point.
pub fn share_pct(rent: i64, pay: i64) -> f64 {
    half_up(num(rent) * 1_000.0, num(pay)) / 10.0
}

// ── Reading an edition ──

/// `None` under the floor, or with no output.
pub fn cell_figures(
    e: &Edition,
    scope: Scope,
    slug: &str,
    band: ApartmentBand,
) -> Option<CellFigures> {
    let cell = e
        .rent
        .cells
        .iter()
        .find(|c| c.scope == scope && c.district_slug == slug && c.band == band)?;
    if cell.median_vnd.is_none() || cell.n < e.rent.min_cell_n {
        return None;
    }
    let at = || {
        e.outputs
            .iter()
            .filter(|o| o.scope == scope && o.district_slug == slug && o.band == band)
    };
    let share = at().map(|o| o.share_pct_whole);
    let left = at().map(|o| o.left_after_rent_vnd);
    Some(CellFigures {
        cell: cell.clone(),
        share_whole: (share.clone().min()?, share.max()?),
        left_after_rent_vnd: (left.clone().min()?, left.max()?),
    })
}

/// `17–19%`, or `17%` when both ends are the same.
pub fn share_text(lo: i64, hi: i64) -> String {
    if lo == hi {
        format!("{lo}%")
    } else {
        format!("{lo}–{hi}%")
    }
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// `October 2026` for `2026-10`; a month that is none prints `undefined`, as the array lookup does.
pub fn edition_month(id: &str) -> String {
    let month = number::from_text(&utf16_slice(id, 5, Some(7)));
    let name = (1_u8..)
        .zip(MONTHS)
        .find(|(n, _)| f64::from(*n) == month)
        .map_or("undefined", |(_, name)| name);
    format!("{name} {}", utf16_slice(id, 0, Some(4)))
}

/// `Date.parse`, `NaN` for a text it does not read. zod takes any number of decimals and JavaScript reads three of them, but
/// `js_compat` refuses more than nine, because Bun then gets the millisecond wrong (never the second): here it is the right one.
fn time(iso: &str) -> f64 {
    let read = |iso: &str| date::parse(iso).unwrap_or(f64::NAN);
    if let Some((head, tail)) = iso.split_once('.')
        && let zone = tail.trim_start_matches(|c: char| c.is_ascii_digit())
        && tail.len() - zone.len() > 9
        && let Some(ms) = tail.get(..3)
    {
        return read(&format!("{head}.{ms}{zone}"));
    }
    read(iso)
}

/// The day of a UTC time in Ho Chi Minh City, `21 October 2026`.
pub fn saigon_day(iso: &str) -> String {
    let fields = date::utc_fields(time(iso) + 7.0 * 3_600_000.0);
    match fields.and_then(|f| Some((f, MONTHS.get(usize::from(f.month))?))) {
        Some((f, month)) => format!("{} {month} {}", f.day, f.year),
        None => "NaN undefined NaN".to_owned(),
    }
}

fn later<'a>(a: &'a str, b: &'a str) -> &'a str {
    if time(b) > time(a) { b } else { a }
}

/// An edition's freeze, or a later erratum to it: the original text of whichever it is.
pub fn edition_lastmod<'a>(e: &'a Edition, errata: &'a [Erratum]) -> &'a str {
    errata
        .iter()
        .filter(|x| x.edition == e.edition)
        .map(|x| x.at.as_str())
        .fold(&e.frozen_at, later)
}

/// The newest freeze or erratum of the series; `None` for no editions, where TypeScript throws.
pub fn series_lastmod<'a>(es: &'a [Edition], errata: &'a [Erratum]) -> Option<&'a str> {
    es.iter().map(|e| edition_lastmod(e, errata)).reduce(later)
}

/// Series break, note, sources, then the errata by date.
pub fn edition_notes(e: &Edition, errata: &[Erratum]) -> Vec<String> {
    let filled = |t: &Option<String>| t.clone().filter(|t| !t.is_empty());
    let mut out = Vec::new();
    if let Some(why) = filled(&e.series_break) {
        out.push(format!("Series break: {why}"));
    }
    out.extend(filled(&e.note));
    if let Some(sources) = filled(&e.rent.sources) {
        out.push(format!(
            "Sources in the Rent Index snapshot these rents are from: {sources}. The figures are always pooled and never broken down by source."
        ));
    }
    let mut own: Vec<&Erratum> = errata.iter().filter(|x| x.edition == e.edition).collect();
    own.sort_by(|a, b| {
        time(&a.at)
            .partial_cmp(&time(&b.at))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    out.extend(
        own.into_iter()
            .map(|x| format!("Erratum ({}): {}", saigon_day(&x.at), x.text)),
    );
    out
}

// ── The CSV ──

pub const TEACHER_COST_INDEX_CSV_COLUMNS: [&str; 16] = [
    "edition",
    "rent_snapshot_utc",
    "rent_rules_version",
    "model_version",
    "scope",
    "district_slug",
    "district_name",
    "part_of",
    "bedrooms",
    "n",
    "median_rent_vnd_month",
    "gross_vnd_month",
    "take_home_vnd_month",
    "rent_share_pct",
    "left_after_rent_vnd_month",
    "note",
];

/// `BEDROOMS_CSV`: the band as a reader names it.
pub const fn bedrooms_csv(band: ApartmentBand) -> &'static str {
    match band {
        ApartmentBand::Studio => "studio",
        ApartmentBand::Br1 => "1",
        ApartmentBand::Br2 => "2",
        ApartmentBand::Br3plus => "3+",
    }
}

/// One long table of every edition, oldest first: edition, cell, reference income.
pub fn teacher_cost_index_csv(es: &[Edition], errata: &[Erratum]) -> String {
    let mut lines = vec![TEACHER_COST_INDEX_CSV_COLUMNS.join(",")];
    let mut sorted: Vec<&Edition> = es.iter().collect();
    sorted.sort_by(|a, b| compare_utf16(&b.edition, &a.edition));
    for e in sorted.into_iter().rev() {
        let note = edition_notes(e, errata).join(" | ");
        let note = if note.is_empty() {
            CsvValue::Null
        } else {
            CsvValue::Text(&note)
        };
        let int = |n: i64| CsvValue::Num(num(n));
        for c in &e.rent.cells {
            for t in &e.model.take_home {
                let o = e.outputs.iter().find(|x| {
                    x.scope == c.scope
                        && x.district_slug == c.district_slug
                        && x.band == c.band
                        && x.gross_vnd == t.gross_vnd
                });
                let share = o.map(|o| number::to_fixed(o.share_pct, 1));
                let fields = [
                    CsvValue::Text(&e.edition),
                    CsvValue::Text(&e.rent.snapshot_utc),
                    int(e.rent.rules_version),
                    int(e.model.version),
                    CsvValue::Text(c.scope.as_str()),
                    CsvValue::Text(&c.district_slug),
                    CsvValue::Text(&c.district_name),
                    c.part_of.as_deref().map_or(CsvValue::Null, CsvValue::Text),
                    CsvValue::Text(bedrooms_csv(c.band)),
                    int(c.n),
                    o.and(c.median_vnd).map_or(CsvValue::Null, int),
                    int(t.gross_vnd),
                    int(t.take_home_vnd),
                    share.as_deref().map_or(CsvValue::Null, CsvValue::Text),
                    o.map_or(CsvValue::Null, |o| int(o.left_after_rent_vnd)),
                    note.clone(),
                ];
                lines.push(fields.map(csv_field).join(","));
            }
        }
    }
    lines.join("\r\n") + "\r\n"
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::teacher_cost_index_editions::{EDITIONS, ERRATA, edition_by_id};
    use serde_json::{Value, json};

    fn cases(text: &str) -> impl Iterator<Item = Value> {
        text.lines().map(|l| serde_json::from_str(l).unwrap())
    }

    fn s(v: &Value) -> &str {
        v.as_str().unwrap()
    }

    fn i(v: &Value) -> i64 {
        v.as_i64().unwrap()
    }

    #[test]
    fn arithmetic_and_texts_as_typescript() {
        let mut n = 0;
        for case in cases(include_str!(
            "../tests/fixtures/teacher-cost-index-math.jsonl"
        )) {
            match s(&case[0]) {
                "take" => {
                    let m: ModelInputs = serde_json::from_value(case[2].clone()).unwrap();
                    let got = serde_json::to_value(take_home(i(&case[1]), &m)).unwrap();
                    assert_eq!(got, case[3], "{case}");
                }
                "share" => {
                    let (rent, pay) = (i(&case[1]), i(&case[2]));
                    assert_eq!(share_pct_whole(rent, pay), i(&case[3]), "{case}");
                    assert_eq!(share_pct(rent, pay), case[4].as_f64().unwrap(), "{case}");
                }
                "text" => assert_eq!(share_text(i(&case[1]), i(&case[2])), s(&case[3])),
                "month" => assert_eq!(edition_month(s(&case[1])), s(&case[2]), "{case}"),
                "day" => assert_eq!(saigon_day(s(&case[1])), s(&case[2]), "{case}"),
                other => assert_eq!(other, "", "{case}"),
            }
            n += 1;
        }
        assert!(n > 200, "{n}");
    }

    #[test]
    fn the_committed_editions_as_typescript() {
        let fixture: Value = serde_json::from_str(include_str!(
            "../tests/fixtures/teacher-cost-index-csv.json"
        ))
        .unwrap();
        let mut csv = s(&fixture["csv"]).to_owned();
        for (n, note) in fixture["notes"].as_array().unwrap().iter().enumerate() {
            csv = csv.replace(&format!("<note {n}>"), s(note));
        }
        // The fixture holds the two editions there were when it was written, and no errata.
        let old: Vec<Edition> = ["2026-12", "2026-10"]
            .iter()
            .map(|id| edition_by_id(id).unwrap().clone())
            .collect();
        assert_eq!(teacher_cost_index_csv(&old, &[]), csv);
        assert_eq!(csv.matches("\r\n").count(), 269);
        if EDITIONS.len() == 2 && ERRATA.is_empty() {
            assert_eq!(teacher_cost_index_csv(&EDITIONS, &ERRATA), csv);
            assert_eq!(
                series_lastmod(&EDITIONS, &ERRATA),
                Some("2026-12-07T05:57:05.666Z")
            );
        }
        let mut n = 0;
        for case in cases(include_str!(
            "../tests/fixtures/teacher-cost-index-cells.jsonl"
        )) {
            let e = edition_by_id(s(&case[0])).unwrap();
            let scope: Scope = serde_json::from_value(case[1].clone()).unwrap();
            let band = APARTMENT_BANDS
                .into_iter()
                .find(|b| b.as_str() == s(&case[3]))
                .unwrap();
            let got = cell_figures(e, scope, s(&case[2]), band).map(|f| {
                json!([
                    f.cell.n,
                    f.cell.median_vnd,
                    [f.share_whole.0, f.share_whole.1],
                    [f.left_after_rent_vnd.0, f.left_after_rent_vnd.1]
                ])
            });
            assert_eq!(got.unwrap_or(Value::Null), case[4], "{case}");
            n += 1;
        }
        assert!(n > 100, "{n}");
    }

    /// Editions made to be ugly: formulas, quotes, errata out of order, a cell without outputs.
    #[test]
    fn made_up_editions_as_typescript() {
        let mut n = 0;
        let made = [
            include_str!("../tests/fixtures/teacher-cost-index-made-1.jsonl"),
            include_str!("../tests/fixtures/teacher-cost-index-made-2.jsonl"),
        ];
        for case in made.into_iter().flat_map(cases) {
            let es: Vec<Edition> = serde_json::from_value(case["editions"].clone()).unwrap();
            let errata: Vec<Erratum> = serde_json::from_value(case["errata"].clone()).unwrap();
            assert_eq!(teacher_cost_index_csv(&es, &errata), s(&case["csv"]));
            assert_eq!(json!(series_lastmod(&es, &errata)), case["series"]);
            for (e, want) in es.iter().zip(case["per"].as_array().unwrap()) {
                assert_eq!(edition_lastmod(e, &errata), s(&want[0]));
                assert_eq!(json!(edition_notes(e, &errata)), want[1]);
            }
            n += 1;
        }
        assert!(n >= 8, "{n}");
        assert_eq!(series_lastmod(&[], &[]), None);
    }

    #[test]
    fn paths() {
        assert_eq!(
            edition_path("2026-10"),
            "/hcmc-teacher-cost-pay-index/2026-10"
        );
        assert_eq!(
            TEACHER_COST_INDEX_CSV_PATH,
            edition_path("x").replace("/x", ".csv")
        );
    }
}
