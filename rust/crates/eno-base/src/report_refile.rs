//! `src/lib/report-refile.ts`; unit `shared:lib#47`, note `shared-lib-47.md`.
#![warn(unused, clippy::all, clippy::todo)]

use eno_db::DbTime;

/// How long a rejected report holds back another one by the same person about the same thing.
pub const REFILE_COOLDOWN_MS: i64 = 86_400_000;

/// The statuses of a rejected report. `confirmed` is left out on purpose.
pub const REFILE_COOLDOWN_STATUSES: [&str; 2] = ["dismissed", "abusive"];

/// Whether a rejected report still holds back a new one. `rows`: when each was settled, if known, and when it was made.
///
/// The latest settled time counts, not that of the latest row.
#[must_use]
pub fn refile_suppressed(rows: &[(Option<DbTime>, DbTime)], now_ms: i64) -> bool {
    rows.iter()
        .map(|(resolved, created)| resolved.unwrap_or(*created).millis())
        .max()
        .is_some_and(|settled| now_ms - settled < REFILE_COOLDOWN_MS)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn as_typescript() {
        let lines = include_str!("../tests/fixtures/shared-lib-47-refile.jsonl");
        let mut lines = lines.lines();
        let head: (i64, Vec<String>) = serde_json::from_str(lines.next().unwrap_or("")).unwrap();
        assert_eq!(
            (head.0, head.1),
            (
                REFILE_COOLDOWN_MS,
                REFILE_COOLDOWN_STATUSES.map(str::to_owned).to_vec()
            )
        );
        let mut n = 0;
        for line in lines {
            let (rows, now, out): (Vec<(Option<i64>, i64)>, i64, bool) =
                serde_json::from_str(line).unwrap();
            let at = |ms| DbTime::from_millis(ms).unwrap();
            let rows: Vec<_> = rows.iter().map(|&(r, c)| (r.map(at), at(c))).collect();
            assert_eq!(refile_suppressed(&rows, now), out, "{line}");
            n += 1;
        }
        assert!(n > 200);
    }
}
