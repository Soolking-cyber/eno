//! `src/lib/job-pay-label.ts`; unit `shared:lib#25`, note `shared-lib-25.md`.
//!
//! The pay a job's posting states, for its card. For display only: never a price, a filter value or structured data. Never guessed: a line
//! that says anything more than one pay says nothing. `jobPayText` stays in TypeScript, only React components call it.
#![warn(unused, clippy::all, clippy::todo)]

use std::ops::Not;
use std::sync::LazyLock;

use js_compat::{number, text};
use regress::Regex;
use serde::Serialize;
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PayPer {
    Month,
    Hour,
    TeachingHour,
}

/// "Up to …" and "From …". A ceiling is not a wage, so the word is never dropped.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PayBound {
    Max,
    Min,
}

/// `jobPay` in a card's JSON.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct JobPayLabel {
    pub lo: f64,
    /// The upper end, only where it differs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hi: Option<f64>,
    /// Dollars, else đồng. In the JSON `true` or absent.
    #[serde(skip_serializing_if = "Not::not")]
    pub usd: bool,
    pub per: PayPer,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bound: Option<PayBound>,
}

impl JobPayLabel {
    /// Two readings of one pay: an hour and a teaching hour count as the same.
    fn same_figures(&self, other: &Self) -> bool {
        self.lo == other.lo
            && self.hi.unwrap_or(self.lo) == other.hi.unwrap_or(other.lo)
            && self.usd == other.usd
            && (self.per == PayPer::Month) == (other.per == PayPer::Month)
    }
}

const SCALE: &str = r"(k|mil|million|m|triệu|tr)?";
const CUR: &str = r"(us\$|\$|usd|vnđ|vnd|đồng|đ|₫|dong)";
const END: &str = r"(?!\p{L})";
const MAX: &str = r"(?:up to|tối đa|lên đến|lên tới|đến|max(?:imum)?(?: of)?)";
const MIN: &str = r"(?:from|starting (?:at|from)|từ|min(?:imum)?(?: of)?)";
const LEAD: &str = r"(?:(?:salary|pay|income|(?:mức )?lương|thu nhập)\s?:?\s)?";

struct Patterns {
    /// A whole line that states one pay. Groups: 1 max, 2 min, 3 currency, 4 number, 5 scale, 6 currency, 7 number, 8 scale, 9 currency,
    /// 10 unit, 11 "maximum" after it.
    line: Regex,
    /// A limit on money, in words that could not be placed.
    limit: Regex,
    /// The last digit decides, so the expression begins there.
    ends_in_number: Regex,
    grouped: Regex,
    decimal: Regex,
}

fn compile() -> Result<Patterns, regress::Error> {
    let num = format!(r"(\d[\d.,]*)\s?{SCALE}");
    let figure = format!(
        r"(?:{CUR}\s?)?{num}(?:\s?(?:[-–—]|to|đến)\s?(?:{CUR}\s?)?{num})?\s?{CUR}?\s?(?:\/|(?:per|mỗi|một|an|a){END})\s?(teaching hour|teaching hr|giờ dạy|hour|hr|h|giờ|month|mo|tháng){END}"
    );
    let iu = |pattern: &str| Regex::with_flags(pattern, "iu");
    Ok(Patterns {
        line: iu(&format!(
            r"^{LEAD}(?:({MAX})|({MIN}))?\s?{figure}\s?(?:$|([,(]?\s?(?:max(?:imum)?|tối đa)\)?$))"
        ))?,
        limit: iu(&format!(r"(?:^|\P{{L}}){MAX}\s?(?:{CUR}\s?)?\d"))?,
        ends_in_number: iu(&format!(r"\d[.,]*\s?{SCALE}\s?{CUR}?$"))?,
        grouped: Regex::new(r"^\d{1,3}(?:[.,]\d{3})+$")?,
        decimal: Regex::new(r"^\d+(?:[.,]\d{1,2})?$")?,
    })
}

/// The patterns are fixed and a test compiles them, so there is always one.
static PATTERNS: LazyLock<Option<Patterns>> = LazyLock::new(|| {
    compile()
        .inspect_err(|error| tracing::error!(%error, "job pay patterns"))
        .ok()
});

fn amount(p: &Patterns, digits: &str, scale: Option<&str>, usd: bool) -> f64 {
    let s = digits.trim_end_matches(['.', ',']);
    // "1,800" and "500.000" are grouped thousands; "13.5" and "1,2" are decimals.
    let n = if p.grouped.find(s).is_some() {
        number::from_text(&s.replace(['.', ','], ""))
    } else if p.decimal.find(s).is_some() {
        number::from_text(&s.replace(',', "."))
    } else {
        f64::NAN
    };
    let v = match scale.map(text::to_lower_case).as_deref() {
        None => n,
        Some("k") => n * 1_000.0,
        Some(_) => n * 1_000_000.0,
    };
    // "$12.50/hour" keeps its cents: rounded up, the card would offer more than the ad.
    if usd {
        number::round(v * 100.0) / 100.0
    } else {
        number::round(v)
    }
}

/// `/\$|usd/i`, without the `u` flag: `uſd`, which the line's own pattern takes, is not a dollar.
fn is_dollar(currency: &str) -> bool {
    currency.contains('$') || currency.to_ascii_lowercase().contains("usd")
}

fn read_line(p: &Patterns, line: &str) -> Option<JobPayLabel> {
    let found = p.line.find(line)?;
    let group = |i: usize| found.group(i).map(|range| &line[range]);
    let (n1, n2) = (group(4)?, group(7));
    let (s1, s2) = (group(5), group(8));
    let unit = text::to_lower_case(group(10)?);

    let mut currencies = [3, 6, 9].into_iter().filter_map(group).map(is_dollar);
    let usd = match currencies.next() {
        Some(first) if currencies.all(|other| other == first) => first,
        Some(_) => return None,
        // "20 triệu" alone is đồng; any other bare number is no pay.
        None if [s1, s2]
            .into_iter()
            .flatten()
            .any(|s| matches!(text::to_lower_case(s).as_str(), "tr" | "triệu")) =>
        {
            false
        }
        None => return None,
    };

    // "25–28 million": the scale after the range is both ends'.
    let small = n2.is_some() && number::from_text(&n1.replacen(',', ".", 1)) < 1000.0;
    let lo = amount(p, n1, s1.or(s2.filter(|_| small)), usd);
    let hi = n2.map_or(lo, |n2| amount(p, n2, s2, usd));
    let per = if unit.contains("teach") || unit.contains("dạy") {
        PayPer::TeachingHour
    } else if matches!(unit.as_str(), "month" | "mo" | "tháng") {
        PayPer::Month
    } else {
        PayPer::Hour
    };
    let (least, most) = match (usd, per == PayPer::Month) {
        (false, true) => (1_000_000.0, 500_000_000.0),
        (false, false) => (20_000.0, 5_000_000.0),
        (true, true) => (50.0, 20_000.0),
        (true, false) => (2.0, 200.0),
    };
    if !(lo >= least && hi >= lo && hi <= most) {
        return None;
    }
    let bound = if group(1).or(group(11)).is_some() {
        Some(PayBound::Max)
    } else {
        // "From 15 to 20 million" is a range.
        group(2).filter(|_| hi == lo).map(|_| PayBound::Min)
    };
    Some(JobPayLabel {
        lo,
        hi: (hi > lo).then_some(hi),
        usd,
        per,
        bound,
    })
}

fn read(p: &Patterns, line: &str) -> Option<JobPayLabel> {
    let line = text::nfc(line);
    let words: Vec<&str> = line
        .split(text::is_space)
        .filter(|w| !w.is_empty())
        .collect();
    let line = words.join(" ");
    if text::utf16_len(&line) > 200 {
        return None;
    }
    read_line(p, &line)
}

/// The pay a line states, or none: it states none, or it says anything more.
pub fn read_job_pay_label(text: Option<&str>) -> Option<JobPayLabel> {
    read(PATTERNS.as_ref()?, text?)
}

/// The parts of a title, each with the dash before it: `/\s+[–—-]\s+/`, a dash with space on both sides.
fn parts(title: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    let (mut separator, mut from) = ("", 0);
    for (at, dash) in title.match_indices(['–', '—', '-']) {
        // A dash whose space went to the one before it separates nothing.
        let Some(before) = title.get(from..at) else {
            continue;
        };
        let part = text::trim_end(before);
        let after = &title[at + dash.len()..];
        let rest = text::trim_start(after);
        if part.len() == before.len() || rest.len() == after.len() {
            continue;
        }
        out.push((separator, part));
        let end = title.len() - rest.len();
        (separator, from) = (&title[from + part.len()..end], end);
    }
    out.push((separator, &title[from..]));
    out
}

/// The one pay a title states in the parts after its first. "English Teacher – District 7 – 20 million VND/month" is a place and a pay, but
/// "$400 – $800/month" is one range that looks the same: a pay without a bound after a part that ends in a number says nothing.
fn read_title(p: &Patterns, title: &str) -> Option<JobPayLabel> {
    let mut pays: Vec<JobPayLabel> = Vec::new();
    let mut before = "";
    for (i, (_, part)) in parts(title).into_iter().enumerate() {
        if i > 0
            && let Some(pay) = read(p, part)
        {
            if pay.bound.is_none() && p.ends_in_number.find(before).is_some() {
                return None;
            }
            pays.push(pay);
        }
        before = part;
    }
    let first = pays.first()?;
    if !pays.iter().all(|pay| pay.same_figures(first)) {
        return None;
    }
    pays.iter()
        .find(|pay| pay.bound.is_some())
        .or(Some(first))
        .copied()
}

/// What a job card carries: the pay of the stored pay line, else of the title; none when `price` already says it whole or disagrees.
pub fn card_job_pay(
    title: &str,
    salary_text: Option<&Value>,
    price: f64,
    price_unit: &str,
) -> Option<JobPayLabel> {
    let p = PATTERNS.as_ref()?;
    let line = text::trim(salary_text.and_then(Value::as_str).unwrap_or_default());
    let stated = read(p, line);
    let titled = read_title(p, title);
    // A pay line with a figure this cannot read may limit the title's: neither is shown. "Negotiable" limits nothing.
    let has_figure = line.contains(|c: char| c.is_ascii_digit());
    let mut pay = stated.or(titled.filter(|_| !has_figure))?;
    if titled.is_none() && pay.bound.is_none() && p.limit.find(title).is_some() {
        return None;
    }
    // "Up to 40,000,000 VND/month" in the title makes the same bare figure of the line a ceiling.
    if let (Some(stated), Some(titled)) = (stated, titled)
        && stated.bound.is_none()
        && stated.same_figures(&titled)
    {
        pay.bound = titled.bound;
    }
    if price > 0.0 {
        let by_month = pay.per == PayPer::Month;
        if pay.usd || pay.lo != price || by_month != price_unit.contains("month") {
            return None;
        }
        if pay.hi.is_none() && pay.bound.is_none() && pay.per != PayPer::TeachingHour {
            return None;
        }
    }
    Some(pay)
}

/// A card's title without the pay its tag already shows. Only a whole part that states that pay and nothing else; never the first part.
pub fn drop_stated_pay(title: &str, shown: Option<&JobPayLabel>) -> String {
    let (Some(p), Some(shown)) = (PATTERNS.as_ref(), shown) else {
        return title.to_owned();
    };
    // Only a title that states one pay, plainly: half of a range is never cut off.
    if read_title(p, title).is_none() {
        return title.to_owned();
    }
    let said_by_tag = |part: &str| {
        read(p, part).is_some_and(|said| {
            said.same_figures(shown)
                && said.per == shown.per
                && (said.bound.is_none() || said.bound == shown.bound)
        })
    };
    let mut out = String::with_capacity(title.len());
    for (i, (dash, part)) in parts(title).into_iter().enumerate() {
        if i == 0 || !said_by_tag(part) {
            out.push_str(dash);
            out.push_str(part);
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use js_compat::json::stringify;
    use serde::Deserialize;

    #[derive(Deserialize)]
    struct Fixture {
        read: Vec<(Option<String>, Value)>,
        card: Vec<(String, Value, f64, String, Value)>,
        #[serde(rename = "drop")]
        dropped: Vec<(String, Value, String)>,
    }

    /// Recorded from the TypeScript. The labels are compared as JSON text, so the order of their fields counts.
    fn fixture() -> Fixture {
        let text = include_str!("../tests/fixtures/shared-lib-25-pay.json");
        serde_json::from_str(text).unwrap()
    }

    fn json(pay: Option<&JobPayLabel>) -> String {
        stringify(&pay).unwrap()
    }

    fn label(v: &Value) -> Option<JobPayLabel> {
        let v = v.as_object()?;
        Some(JobPayLabel {
            lo: v["lo"].as_f64().unwrap(),
            hi: v.get("hi").and_then(Value::as_f64),
            usd: v.contains_key("usd"),
            per: match v["per"].as_str().unwrap() {
                "month" => PayPer::Month,
                "hour" => PayPer::Hour,
                _ => PayPer::TeachingHour,
            },
            bound: v.get("bound").map(|bound| match bound.as_str().unwrap() {
                "max" => PayBound::Max,
                _ => PayBound::Min,
            }),
        })
    }

    #[test]
    fn reads_a_line_as_typescript_does() {
        for (line, expected) in fixture().read {
            let got = read_job_pay_label(line.as_deref());
            assert_eq!(
                json(got.as_ref()),
                stringify(&expected).unwrap(),
                "{line:?}"
            );
        }
    }

    #[test]
    fn a_card_carries_what_typescript_gives_it() {
        for (title, line, price, unit, expected) in fixture().card {
            let got = card_job_pay(&title, Some(&line), price, &unit);
            let case = format!("{title:?} {line} {price} {unit:?}");
            assert_eq!(json(got.as_ref()), stringify(&expected).unwrap(), "{case}");
        }
        assert_eq!(card_job_pay("Teacher", None, 0.0, ""), None);
    }

    #[test]
    fn a_title_loses_only_the_pay_its_tag_shows() {
        for (title, shown, expected) in fixture().dropped {
            let got = drop_stated_pay(&title, label(&shown).as_ref());
            assert_eq!(got, expected, "{title:?} {shown}");
        }
    }

    #[test]
    fn a_hostile_title_is_read_at_once() {
        for title in [
            "9".repeat(5_000),
            format!("a – {}x – $25/hour", "9".repeat(5_000)),
            " ".repeat(5_000),
            " –".repeat(3_000),
            "to ".repeat(2_000),
        ] {
            let began = std::time::Instant::now();
            card_job_pay(&title, None, 0.0, "");
            assert!(began.elapsed().as_secs() < 5, "{}", &title[..9]);
        }
    }
}
