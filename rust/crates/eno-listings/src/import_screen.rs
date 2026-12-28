//! `src/lib/import-screen.ts`; unit `shared:lib#22`, note `shared-lib-22.md`.
//!
//! Only `screenImportRow`. The `ImportScreen` class is used by the importer scripts, which stay TypeScript.

use eno_base::ad_banned::{
    AdBanInput, AdBanResult, AdBanRule, AdBanVerdict, classify_ad_banned, is_book_listing,
};
use eno_base::publish_guard::find_banned_word_accent_aware;

#[derive(Clone, Debug)]
pub struct ScreenRow<'a> {
    pub title: Option<&'a str>,
    pub title_vi: Option<&'a str>,
    pub description: Option<&'a str>,
    pub description_vi: Option<&'a str>,
    pub category: Option<&'a str>,
    pub subcategory: Option<&'a str>,
    pub merchant: Option<&'a str>,
    pub extra_texts: &'a [Option<&'a str>],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkipReason {
    BannedWord,
    AdBanned,
    AdReview,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ScreenOutcome {
    Import,
    Skip {
        reason: SkipReason,
        rule: String,
        matched: String,
    },
}

/// The decision for one row, before anything is known about the database.
pub fn screen_import_row(row: &ScreenRow<'_>) -> ScreenOutcome {
    decide(
        row,
        is_book_listing(row.title, row.title_vi, row.category),
        |t| find_banned_word_accent_aware(t).map(str::to_owned),
        classify_ad_banned,
    )
}

/// `screenImportRow` with the answers of its three dependencies handed in.
fn decide(
    row: &ScreenRow<'_>,
    book: bool,
    find: impl Fn(&str) -> Option<String>,
    classify: impl FnOnce(&AdBanInput<'_>) -> AdBanResult,
) -> ScreenOutcome {
    // A book whose title names a weapon or a drug is a book: its words are not screened.
    if !book {
        let texts = [row.title, row.title_vi];
        let texts = texts.iter().chain(row.extra_texts);
        if let Some(matched) = texts.copied().flatten().find_map(find) {
            return ScreenOutcome::Skip {
                reason: SkipReason::BannedWord,
                rule: "banned_word".to_owned(),
                matched,
            };
        }
    }
    let r = classify(&AdBanInput {
        title: row.title,
        title_vi: row.title_vi,
        description: row.description,
        description_vi: row.description_vi,
        category: row.category,
        subcategory: row.subcategory,
        merchant: row.merchant,
    });
    let (reason, fallback) = match r.verdict {
        AdBanVerdict::Ban => (SkipReason::AdBanned, "ad_banned"),
        AdBanVerdict::Review => (SkipReason::AdReview, "ad_review"),
        AdBanVerdict::Ok => return ScreenOutcome::Import,
    };
    ScreenOutcome::Skip {
        reason,
        rule: r.rule.map_or(fallback, rule_name).to_owned(),
        matched: r.matched.unwrap_or_default(),
    }
}

fn rule_name(rule: AdBanRule) -> &'static str {
    match rule {
        AdBanRule::Spirits => "spirits",
        AdBanRule::Tobacco => "tobacco",
        AdBanRule::Vape => "vape",
        AdBanRule::InfantFormula => "infant_formula",
        AdBanRule::FeedingBottle => "feeding_bottle",
        AdBanRule::Teat => "teat",
        AdBanRule::RxDrug => "rx_drug",
        AdBanRule::VetDrug => "vet_drug",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;
    use std::collections::HashMap;

    /// One line of `tests/fixtures/import-screen.jsonl`, recorded by `w/shared-lib-22/oracle/pure.ts`: the row, what the
    /// TypeScript's three dependencies said about it, and what `screenImportRow` answered.
    #[derive(Deserialize)]
    struct Case {
        row: Row,
        book: bool,
        words: HashMap<String, String>,
        ban: Ban,
        out: Out,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Row {
        title: Option<String>,
        title_vi: Option<String>,
        description: Option<String>,
        description_vi: Option<String>,
        category: Option<String>,
        subcategory: Option<String>,
        merchant: Option<String>,
        #[serde(default)]
        extra_texts: Vec<Option<String>>,
    }

    #[derive(Deserialize)]
    struct Ban {
        verdict: AdBanVerdict,
        rule: Option<AdBanRule>,
        matched: Option<String>,
    }

    #[derive(Deserialize)]
    struct Out {
        action: String,
        reason: Option<String>,
        rule: Option<String>,
        matched: Option<String>,
    }

    fn check(answer: impl Fn(&ScreenRow<'_>, &Case) -> ScreenOutcome) {
        let mut n = 0;
        for line in include_str!("../tests/fixtures/import-screen.jsonl").lines() {
            let Ok(c) = serde_json::from_str::<Case>(line) else {
                unreachable!("bad case: {line}")
            };
            let extra: Vec<Option<&str>> = c.row.extra_texts.iter().map(Option::as_deref).collect();
            let row = ScreenRow {
                title: c.row.title.as_deref(),
                title_vi: c.row.title_vi.as_deref(),
                description: c.row.description.as_deref(),
                description_vi: c.row.description_vi.as_deref(),
                category: c.row.category.as_deref(),
                subcategory: c.row.subcategory.as_deref(),
                merchant: c.row.merchant.as_deref(),
                extra_texts: &extra,
            };
            let want = match c.out.action.as_str() {
                "import" => ScreenOutcome::Import,
                _ => ScreenOutcome::Skip {
                    reason: match c.out.reason.as_deref() {
                        Some("banned_word") => SkipReason::BannedWord,
                        Some("ad_banned") => SkipReason::AdBanned,
                        Some("ad_review") => SkipReason::AdReview,
                        _ => unreachable!("bad reason: {line}"),
                    },
                    rule: c.out.rule.clone().unwrap_or_default(),
                    matched: c.out.matched.clone().unwrap_or_default(),
                },
            };
            assert_eq!(answer(&row, &c), want, "{line}");
            n += 1;
        }
        assert!(n > 100);
    }

    #[test]
    fn decides_as_the_type_script_from_the_same_answers() {
        check(|row, c| {
            decide(
                row,
                c.book,
                |t| c.words.get(t).cloned(),
                |_| AdBanResult {
                    verdict: c.ban.verdict,
                    rule: c.ban.rule,
                    matched: c.ban.matched.clone(),
                },
            )
        });
    }

    #[test]
    fn screens_rows_as_the_type_script() {
        check(|row, _| screen_import_row(row));
    }
}
