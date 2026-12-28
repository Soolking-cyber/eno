//! `src/lib/digest-schedule.ts`; unit `shared:lib#9`, note `shared-lib-9.md`.
//!
//! Who gets the digest today. Each person has a fixed day in a cycle, from a hash of the profile's id, and a day sends at most
//! [`DIGEST_DAILY_CAP`]. What is over the cap is left out for that cycle, not delayed.
#![warn(unused, clippy::all, clippy::todo)]

use js_compat::order::compare_utf16;
use js_compat::text::trim;
use sha2::{Digest, Sha256};

pub const DIGEST_DAILY_CAP: usize = 90;
/// Days between one person's digests: the first cycle whose busiest day is within the cap.
const DIGEST_CYCLES: [u32; 3] = [7, 10, 15];
/// 2026-11-26 in Saigon.
const DIGEST_START_DAY: i64 = 20_783;
const DAY_MS: i64 = 86_400_000;
const ICT_OFFSET_MS: i64 = 7 * 3_600_000;

/// `ictDay`: the days from 1970-01-01 to the date in Saigon.
#[must_use]
pub fn ict_day(now_ms: i64) -> i64 {
    now_ms.saturating_add(ICT_OFFSET_MS).div_euclid(DAY_MS)
}

/// `ictDayLabel`: "2026-11-26". Empty for a day JavaScript has no date for, where the TypeScript throws.
#[must_use]
pub fn ict_day_label(day: i64) -> String {
    let iso = js_compat::date::to_iso_string(day.saturating_mul(DAY_MS) as f64).unwrap_or_default();
    iso.get(..10).unwrap_or_default().to_owned()
}

/// The first 32 bits of the text's SHA-256.
fn hash_num(s: &str) -> u32 {
    let hash = Sha256::digest(s);
    hash.iter()
        .take(4)
        .fold(0, |number, byte| number << 8 | u32::from(*byte))
}

/// `digestSlot`: a person's day in a cycle, from 0.
#[must_use]
pub fn digest_slot(id: &str, cycle: u32) -> u32 {
    hash_num(id).checked_rem(cycle).unwrap_or(0)
}

/// `isOwnDomainEmail`: an address at eno.vn, eno.forum or below them, such as the logins that stand in for partners. Never digest mail.
#[must_use]
pub fn is_own_domain_email(e: &str) -> bool {
    let Some((_, domain)) = trim(e).rsplit_once('@') else {
        return false;
    };
    let domain = domain.to_ascii_lowercase();
    let mut labels = domain.rsplit('.');
    matches!(labels.next(), Some("vn" | "forum"))
        && labels.next() == Some("eno")
        && labels.all(|label| {
            !label.is_empty()
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

#[derive(Clone, Debug, PartialEq)]
pub enum DigestDayPlan<T> {
    NotStarted {
        starts_on: String,
    },
    Started {
        cycle_days: u32,
        slot: u32,
        due: Vec<T>,
        skipped_over_capacity: usize,
        over_capacity: bool,
    },
}

/// `planDigestDay`: today's share of the people who may get it, in the order they came. `reserved`: mails another job already sent today
/// from the same quota; they lower the cap of today, never the choice of the cycle.
pub fn plan_digest_day<T: Clone>(
    rows: &[T],
    id: impl Fn(&T) -> &str,
    now_ms: i64,
    reserved: f64,
) -> DigestDayPlan<T> {
    let day = ict_day(now_ms);
    if day < DIGEST_START_DAY {
        return DigestDayPlan::NotStarted {
            starts_on: ict_day_label(DIGEST_START_DAY),
        };
    }
    let hashes: Vec<u32> = rows.iter().map(|row| hash_num(id(row))).collect();
    let busiest = |cycle: u32| {
        let of_slot = |slot| hashes.iter().filter(|hash| *hash % cycle == slot).count();
        (0..cycle).map(of_slot).max().unwrap_or(0)
    };
    let fitting = DIGEST_CYCLES
        .into_iter()
        .find(|cycle| busiest(*cycle) <= DIGEST_DAILY_CAP);
    let [.., longest] = DIGEST_CYCLES;
    let cycle_days = fitting.unwrap_or(longest);

    let since_start = day.abs_diff(DIGEST_START_DAY);
    let round = since_start / u64::from(cycle_days);
    // The remainder is below the cycle.
    let slot = (since_start % u64::from(cycle_days)) as u32;
    let mut today: Vec<&T> = rows
        .iter()
        .zip(&hashes)
        .filter(|(_, hash)| *hash % cycle_days == slot)
        .map(|(row, _)| row)
        .collect();

    // The cast saturates: at most 90. What is no number leaves room for nobody, as `slice(0, NaN)` does.
    let cap = if reserved.is_nan() {
        0
    } else {
        (DIGEST_DAILY_CAP as f64 - reserved.floor().max(0.0)).max(0.0) as usize
    };
    if today.len() > cap {
        // Who waits changes with every cycle.
        today.sort_by_cached_key(|row| Turn(hash_num(&format!("{}:{round}", id(row))), id(row)));
    }
    let skipped_over_capacity = today.len().saturating_sub(cap);
    DigestDayPlan::Started {
        cycle_days,
        slot,
        due: today.into_iter().take(cap).cloned().collect(),
        skipped_over_capacity,
        over_capacity: fitting.is_none(),
    }
}

/// By the number, then by the id in UTF-16 order.
#[derive(PartialEq, Eq)]
struct Turn<'a>(u32, &'a str);

impl Ord for Turn<'_> {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        let by_number = self.0.cmp(&other.0);
        by_number.then_with(|| compare_utf16(self.1, other.1))
    }
}

impl PartialOrd for Turn<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use serde::Deserialize;
    use serde_json::{Value, json};

    use super::*;

    #[derive(Deserialize)]
    struct Fixture {
        cap: usize,
        cycles: Vec<u32>,
        start: i64,
        days: Vec<(i64, i64, String)>,
        slots: Vec<(String, u32, u32)>,
        emails: Vec<(String, bool)>,
        plans: Vec<(Vec<String>, i64, Option<f64>, Value)>,
        /// The people are `<word><number>`; what is due is given as a hash.
        many: Vec<(String, u32, i64, Option<f64>, Value)>,
    }

    /// Of numbers JSON has none for: `null` is what is no number.
    fn plan(ids: &[String], now: i64, reserved: Option<f64>, hashed: bool) -> Value {
        match plan_digest_day(ids, |id| id.as_str(), now, reserved.unwrap_or(f64::NAN)) {
            DigestDayPlan::NotStarted { starts_on } => {
                json!({ "started": false, "startsOn": starts_on })
            }
            DigestDayPlan::Started {
                cycle_days,
                slot,
                due,
                skipped_over_capacity,
                over_capacity,
            } => {
                let due = if hashed {
                    json!([due.len(), due.first(), hash_num(&due.join(","))])
                } else {
                    json!(due)
                };
                json!({ "started": true, "cycleDays": cycle_days, "slot": slot, "due": due,
                    "skippedOverCapacity": skipped_over_capacity, "overCapacity": over_capacity })
            }
        }
    }

    #[test]
    fn answers_as_the_typescript_does() {
        let fixture = std::env::var("ENO_LIB9_FULL").map_or_else(
            |_| include_str!("../tests/fixtures/shared-lib-9-digest.json").to_owned(),
            |dir| std::fs::read_to_string(format!("{dir}/digest.json")).unwrap(),
        );
        let recorded: Fixture = serde_json::from_str(&fixture).unwrap();
        assert_eq!(recorded.cap, DIGEST_DAILY_CAP);
        assert_eq!(recorded.cycles, DIGEST_CYCLES);
        assert_eq!(recorded.start, DIGEST_START_DAY);
        for (now, day, label) in recorded.days {
            assert_eq!(ict_day(now), day, "{now}");
            assert_eq!(ict_day_label(day), label, "{now}");
        }
        for (id, cycle, slot) in recorded.slots {
            assert_eq!(digest_slot(&id, cycle), slot, "{id:?} {cycle}");
        }
        for (email, own) in recorded.emails {
            assert_eq!(is_own_domain_email(&email), own, "{email:?}");
        }
        for (ids, now, reserved, want) in recorded.plans {
            assert_eq!(plan(&ids, now, reserved, false), want, "{ids:?} {now}");
        }
        assert!(recorded.many.len() > 30);
        for (word, count, now, reserved, want) in recorded.many {
            let ids: Vec<String> = (0..count).map(|n| format!("{word}{n}")).collect();
            let got = plan(&ids, now, reserved, true);
            assert_eq!(got, want, "{word} {count} {now} {reserved:?}");
        }
    }

    #[test]
    fn numbers_no_clock_gives_do_not_panic() {
        assert_eq!(ict_day_label(i64::MAX), "");
        assert_eq!(digest_slot("a", 0), 0);
        assert!(ict_day(i64::MAX) > 0 && ict_day(i64::MIN) < 0);
        let all = plan_digest_day(&["a"], |id| id, i64::MAX, f64::INFINITY);
        assert!(matches!(all, DigestDayPlan::Started { due, .. } if due.is_empty()));
    }
}
