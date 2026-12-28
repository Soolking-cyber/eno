//! `src/lib/calls/sdp-guard.ts`; unit `area:calls#2`, note `area-calls-2.md`. The rules are in `eno-rules`, written for a proof tool.

pub use eno_rules::sdp::*;

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde::Deserialize;

    /// Recorded from the TypeScript: every input of its own two test files, then random ones.
    const SDP: &str = include_str!("../tests/fixtures/area-calls-2-sdp.jsonl");
    const CANDIDATES: &str = include_str!("../tests/fixtures/area-calls-2-candidates.jsonl");
    /// The descriptions of `lib/calls/__fixtures__`, by their number in the recording.
    const BASES: &str = include_str!("../tests/fixtures/area-calls-2-bases.json");

    /// A text, or how it differs from another one: which, bytes kept in front, the text between, bytes kept behind.
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Text {
        Whole(String),
        Near(i64, usize, String, usize),
    }

    impl Text {
        fn write(&self, bases: &[String], input: &str) -> String {
            match self {
                Self::Whole(text) => text.clone(),
                Self::Near(base, front, between, behind) => {
                    let base = usize::try_from(*base).map_or(input, |at| &bases[at]);
                    let end = &base[base.len() - behind..];
                    format!("{}{between}{end}", &base[..*front])
                }
            }
        }
    }

    fn relays(entries: &[String]) -> Relays {
        Relays::new(entries.iter().map(String::as_str))
    }

    #[test]
    fn descriptions_as_in_typescript() {
        type Case = (
            Text,
            usize,
            Vec<String>,
            Vec<(String, Option<usize>, Option<usize>)>,
            Text,
        );
        let bases: Vec<String> = serde_json::from_str(BASES).unwrap();
        let mut good = 0;
        for line in SDP.lines() {
            let (sdp, most, entries, expected, clean): Case = serde_json::from_str(line).unwrap();
            let sdp = sdp.write(&bases, "");
            let found: Vec<_> = problems(&sdp, most)
                .iter()
                .map(|p| (format!("{:?}", p.fault), p.section, p.line))
                .collect();
            assert_eq!(found, expected, "{line}");
            assert_eq!(
                sanitize(&sdp, &relays(&entries)),
                clean.write(&bases, &sdp),
                "{line}"
            );
            good += usize::from(found.is_empty());
        }
        assert!(good > 20 && good < SDP.lines().count() - 100);
    }

    #[test]
    fn candidates_as_in_typescript() {
        let mut kept = 0;
        for line in CANDIDATES.lines() {
            let (text, entries, expected): (String, Vec<String>, Option<String>) =
                serde_json::from_str(line).unwrap();
            assert_eq!(candidate(&text, &relays(&entries)), expected, "{line}");
            kept += usize::from(expected.is_some());
        }
        assert!(kept > 50 && kept < CANDIDATES.lines().count() - 50);
    }
}
