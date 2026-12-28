//! `src/app/[lang]/regulations/change-log.ts`; unit `shared:app/[lang]/regulations#1`, note `shared-app_lang_regulations-1.md`.
//!
//! Article 17 of the Operating Regulations. The words are legal text and are never typed here: they are
//! `rust/contract/regulations-change-log.json`, exported from the TypeScript (decision 8), and the marketplace's alone (decision 1).
//! `ARTICLE_17` is not ported: only the React page prints it (decision 9).

use eno_base::edition::Edition;
use serde::Deserialize;
use std::borrow::Cow;
use std::fmt;
use std::sync::LazyLock;

/// The log holds no entry for the version that was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoEntry {
    pub version: String,
}

impl fmt::Display for NoEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Article 17 has no entry for version {}", self.version)
    }
}

impl std::error::Error for NoEntry {}

#[derive(Clone, Debug, Deserialize)]
pub struct ChangeLogEntry {
    /// The version the entry brought in; `None` for an amendment of /prohibited, which is not a version.
    pub version: Option<&'static str>,
    pub vi: Cow<'static, str>,
    pub en: Cow<'static, str>,
}

/// Published addresses depend on it: an entry keeps its page.
pub const CHANGE_LOG_PER_PAGE: usize = 20;

#[derive(Default, Deserialize)]
#[serde(
    rename_all = "camelCase",
    deny_unknown_fields,
    bound(deserialize = "'de: 'static")
)]
struct File {
    per_page: usize,
    entries: Vec<ChangeLogEntry>,
}

fn read_file() -> serde_json::Result<File> {
    serde_json::from_str(include_str!(
        "../../../contract/regulations-change-log.json"
    ))
}

/// The file is compiled in and a test reads it, so the empty log is never served.
static LOG: LazyLock<File> = LazyLock::new(|| {
    read_file().unwrap_or_else(|error| {
        tracing::error!(%error, "regulations-change-log.json");
        File::default()
    })
});

/// `CHANGE_LOG`, oldest first. There is one log, the marketplace's, whichever `edition` asks (decision 1).
pub fn change_log(_edition: Edition) -> &'static [ChangeLogEntry] {
    &LOG.entries
}

/// `changeLogSince`: the first entry of `version` and every later one.
pub fn change_log_since<'a>(
    version: &str,
    log: &'a [ChangeLogEntry],
) -> Result<&'a [ChangeLogEntry], NoEntry> {
    log.iter()
        .position(|e| e.version == Some(version))
        .and_then(|from| log.get(from..))
        .ok_or_else(|| NoEntry {
            version: version.to_owned(),
        })
}

/// `changeLogParts`: the log in pages, oldest first. An empty log has no page.
pub fn change_log_parts(log: &[ChangeLogEntry]) -> std::slice::Chunks<'_, ChangeLogEntry> {
    log.chunks(CHANGE_LOG_PER_PAGE)
}

/// `changeLogPath`: part 1 is the oldest.
pub fn change_log_path(n: usize) -> String {
    if n == 1 {
        "/regulations/changes".to_owned()
    } else {
        format!("/regulations/changes/{n}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the TypeScript answered (`oracle/record.ts`), one case a line.
    const ENTRIES: &str = include_str!("../tests/fixtures/regulations_change_log_entries.jsonl");
    const CASES: &str = include_str!("../tests/fixtures/regulations_change_log_cases.jsonl");

    #[derive(Deserialize)]
    #[serde(tag = "kind", rename_all = "camelCase")]
    enum Case {
        Since {
            log: Vec<Option<String>>,
            version: String,
            ok: Option<Vec<String>>,
            error: Option<String>,
        },
        SinceReal {
            version: String,
            ok: Option<Vec<Option<String>>>,
            error: Option<String>,
        },
        Parts {
            n: usize,
            ok: Vec<Vec<usize>>,
        },
        PartsReal {
            ok: Vec<Vec<Option<String>>>,
        },
        Path {
            n: usize,
            ok: String,
        },
    }

    /// Entry `i` says `i` in `vi`, as in the recording. The leak is a test's.
    fn made(versions: &[Option<String>]) -> Vec<ChangeLogEntry> {
        versions
            .iter()
            .enumerate()
            .map(|(i, v)| ChangeLogEntry {
                version: v.clone().map(|v| &*v.leak()),
                vi: format!("v{i}").into(),
                en: format!("e{i}").into(),
            })
            .collect()
    }

    fn versions(log: &[ChangeLogEntry]) -> Vec<Option<String>> {
        log.iter().map(|e| e.version.map(str::to_owned)).collect()
    }

    #[test]
    fn the_log_equals_the_typescript_one() -> serde_json::Result<()> {
        assert_eq!(read_file()?.per_page, CHANGE_LOG_PER_PAGE);
        let log = change_log(Edition::Marketplace);
        let recorded = ENTRIES
            .lines()
            .map(serde_json::from_str)
            .collect::<serde_json::Result<Vec<serde_json::Value>>>()?;
        assert_eq!(recorded.len(), 14);
        // A later amendment adds an entry at the end and changes none of these.
        assert!(log.len() >= recorded.len());
        for (e, want) in log.iter().zip(&recorded) {
            assert_eq!(e.version, want["version"].as_str());
            assert_eq!(Some(&*e.vi), want["vi"].as_str());
            assert_eq!(Some(&*e.en), want["en"].as_str());
        }
        Ok(())
    }

    #[test]
    fn the_functions_answer_as_the_typescript_ones() -> serde_json::Result<()> {
        let real = &change_log(Edition::Marketplace)[..14];
        let mut count = 0;
        for line in CASES.lines() {
            count += 1;
            match serde_json::from_str(line)? {
                Case::Since {
                    log,
                    version,
                    ok,
                    error,
                } => {
                    let log = made(&log);
                    let got = change_log_since(&version, &log);
                    assert_eq!(got.as_ref().err().map(NoEntry::to_string), error, "{line}");
                    let got = got
                        .ok()
                        .map(|s| s.iter().map(|e| e.vi.to_string()).collect::<Vec<_>>());
                    assert_eq!(got, ok, "{line}");
                }
                Case::SinceReal { version, ok, error } => {
                    let got = change_log_since(&version, real);
                    assert_eq!(got.as_ref().err().map(NoEntry::to_string), error, "{line}");
                    assert_eq!(got.ok().map(versions), ok, "{line}");
                }
                Case::Parts { n, ok } => {
                    let log = made(&vec![Some("1".to_owned()); n]);
                    let got: Vec<Vec<String>> = change_log_parts(&log)
                        .map(|p| p.iter().map(|e| e.vi.to_string()).collect())
                        .collect();
                    let want: Vec<Vec<String>> = ok
                        .iter()
                        .map(|p| p.iter().map(|i| format!("v{i}")).collect())
                        .collect();
                    assert_eq!(got, want, "{line}");
                }
                Case::PartsReal { ok } => {
                    let got: Vec<_> = change_log_parts(real).map(versions).collect();
                    assert_eq!(got, ok, "{line}");
                }
                Case::Path { n, ok } => assert_eq!(change_log_path(n), ok, "{line}"),
            }
        }
        assert!(count > 200, "{count}");
        Ok(())
    }
}
