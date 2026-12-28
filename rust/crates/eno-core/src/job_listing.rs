//! `src/lib/job-listing.ts`; unit `shared:lib#24`, note `shared-lib-24.md`.
//!
//! The job boards, the places a job names, and the screen of a hiring post's text: no visa or residence wording, no discrimination, no
//! adult venues, no fee for the candidate. Boards, places, refusals and the long patterns come from `contract/job-listing.json`.
//!
//! What only the importer (`scripts/import-jobs.ts`) calls stays in TypeScript: `mapStagedJob`, `jobStageProblem`, `jobExternalId`, the
//! reading of addresses and pay, `unshout`; also `isLinkedJobReference`, which only a page calls.

#![warn(unused, clippy::all, clippy::todo)]

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use eno_base::fold::fold;
use eno_base::publish_guard::PublishBlockCode;
use eno_base::rich_text_blocks::rich_text_blocks;
/// `vnToday`: every apply-by is a Vietnamese calendar day.
pub use eno_base::teach_guides_registry::vn_today;
use eno_base::tripping_words::tripping_words;
use js_compat::json;
use js_compat::text::{is_space, nfc, nfd, to_lower_case, trim};
use regress::Regex;
use serde::{Deserialize, Serialize};

#[cfg(test)]
#[path = "job_listing_tests.rs"]
mod tests;

/// One entry of `JOB_BOARDS`. An imported job is filed under the board's own seller with `externalId` `<key>:<the board's id>`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobBoard {
    pub key: String,
    pub seller_id: String,
    pub name: String,
}

/// `JobDenyReason`: which rule of the denylist a text breaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum JobDeny {
    Discriminatory,
    AdultVenue,
    Fee,
}

impl JobDeny {
    const fn code(self) -> PublishBlockCode {
        match self {
            Self::Discriminatory => PublishBlockCode::JobDiscrimination,
            Self::AdultVenue => PublishBlockCode::JobAdultVenue,
            Self::Fee => PublishBlockCode::JobCandidateFee,
        }
    }
}

/// `JOB_TEXT_REFUSAL`: the sentence beside a job-text code.
#[derive(Debug, Deserialize)]
pub struct JobTextRefusal {
    pub en: String,
    pub vi: String,
}

/// How a field is read: as the blocks of rich text the page shows, or as one line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FieldKind {
    #[default]
    Line,
    Rich,
}

/// A field of a hiring post as its page prints it.
#[derive(Clone, Debug, Default)]
pub struct JobTextField<'a> {
    /// What a refusal's `detail` names, such as `title` or `attributes.salary`.
    pub field: Cow<'a, str>,
    pub text: Option<Cow<'a, str>>,
    pub kind: FieldKind,
    /// The key of an attribute row, also read as the identifier it is.
    pub key: Option<&'a str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobTextProblem {
    pub code: PublishBlockCode,
    pub field: String,
    /// The poster's own words that trip the rule.
    pub snippet: String,
}

#[derive(Deserialize)]
struct Pattern {
    source: String,
    flags: String,
}

#[derive(Deserialize)]
#[serde(try_from = "Pattern")]
struct Compiled(Regex);

impl TryFrom<Pattern> for Compiled {
    type Error = regress::Error;

    fn try_from(pattern: Pattern) -> Result<Self, Self::Error> {
        Regex::with_flags(&pattern.source, pattern.flags.as_str()).map(Self)
    }
}

impl Compiled {
    fn hits(&self, text: &str) -> bool {
        self.0.find(text).is_some()
    }

    fn replace_all(&self, text: &str, with: &str) -> String {
        self.0.replace_all(text, with)
    }
}

/// `contract/job-listing.json`: the constants of the TypeScript, by name.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Tables {
    boards: Vec<JobBoard>,
    refusals: HashMap<PublishBlockCode, JobTextRefusal>,
    places: Vec<(Compiled, String)>,
    deny: Vec<(Compiled, JobDeny)>,
    residence_phrase: Compiled,
    foreigner_stay_phrase: Compiled,
    visa_word: Compiled,
    visa_hashtag: Compiled,
    thi_thuc_toned: Compiled,
    thi_thuc_unmarked: Compiled,
    sentence_end: Compiled,
    vi_fee_answer: Compiled,
    free_words: Compiled,
    /// The fee negations, then those of age and looks.
    negations: Vec<Compiled>,
    harmless_negations: Vec<Compiled>,
    vi_filler: Compiled,
    vi_filler_aux: Compiled,
    vi_filler_unmarked: Compiled,
    filler: HashSet<String>,
    auxiliaries: HashSet<String>,
    lead: Compiled,
    opens_with_consequence: Compiled,
}

/// The patterns written inside the functions of the TypeScript.
struct Inline {
    permanent_card: Regex,
    temporary_stay: Regex,
    after_registration: Regex,
    trc: Regex,
    trc_words: Regex,
    other_scripts: Regex,
    camel: Regex,
    acronym: Regex,
}

struct Rules {
    tables: Tables,
    inline: Inline,
}

fn inline_patterns() -> Result<Inline, regress::Error> {
    let u = |pattern: &str| Regex::with_flags(pattern, "u");
    Ok(Inline {
        permanent_card: u(r"thẻ[^\p{L}\p{N}]*thường[^\p{L}\p{N}]*trú(?![\p{L}\p{N}])")?,
        temporary_stay: u(r"(^|[^\p{L}\p{N}])tạm[^\p{L}\p{N}]*trú(?![\p{L}\p{N}])")?,
        after_registration: u(r"(đăng k[ýí]|khai báo)[^\p{L}\p{N}]*$")?,
        trc: Regex::new(r"TRC(?!N)|T\.R\.C")?,
        trc_words: Regex::new(r" trc(?!n)|trc | t r c |(the|ho ?tro) ?tam ?tru ")?,
        other_scripts: Regex::with_flags(
            "비자|签证|簽證|ビザ|виза|在留|居留|체류|вид на жительство|ВНЖ|РВП",
            "i",
        )?,
        camel: u(r"(\p{Ll})(\p{Lu})")?,
        acronym: u(r"(\p{Lu})(\p{Lu}\p{Ll})")?,
    })
}

fn load() -> Result<Rules, Box<dyn std::error::Error>> {
    Ok(Rules {
        tables: serde_json::from_str(include_str!("../../../contract/job-listing.json"))?,
        inline: inline_patterns()?,
    })
}

/// The file is compiled in and a test loads it, so the rules are always there. Without them the screen would refuse every text.
static RULES: LazyLock<Option<Rules>> = LazyLock::new(|| {
    load()
        .inspect_err(|error| tracing::error!(%error, "job-listing.json"))
        .ok()
});

/// `JOB_BOARDS`, in its order. `JOB_SELLER_IDS` is their `seller_id`.
#[must_use]
pub fn job_boards() -> &'static [JobBoard] {
    RULES.as_ref().map_or(&[], |rules| &rules.tables.boards)
}

/// `JOB_TEXT_REFUSAL[code]`; `None` for a code of another screen.
#[must_use]
pub fn job_text_refusal(code: PublishBlockCode) -> Option<&'static JobTextRefusal> {
    RULES.as_ref()?.tables.refusals.get(&code)
}

const fn is_plain(c: char) -> bool {
    matches!(c, 'a'..='z' | '0'..='9')
}

/// `replace(/[^a-z0-9]+/g, ' ')` with a space on either side.
fn spaced(folded: &str) -> String {
    let mut out = String::with_capacity(folded.len() + 2);
    out.push(' ');
    let mut in_run = false;
    for c in folded.chars() {
        if is_plain(c) {
            out.push(c);
        } else if !in_run {
            out.push(' ');
        }
        in_run = !is_plain(c);
    }
    out.push(' ');
    out
}

/// `replace(/\s+/g, ' ').trim()`
fn flat(text: &str) -> String {
    let words = text.split(is_space).filter(|word| !word.is_empty());
    words.collect::<Vec<_>>().join(" ")
}

/// Every province a text names, in the order they appear. The first text that names one decides.
#[must_use]
pub fn job_provinces(texts: &[Option<&str>]) -> Vec<&'static str> {
    let Some(rules) = RULES.as_ref() else {
        return Vec::new();
    };
    for text in texts.iter().flatten() {
        let words = spaced(&fold(text));
        let mut hits: Vec<(usize, &str)> = rules
            .tables
            .places
            .iter()
            .filter_map(|(place, name)| Some((place.0.find(&words)?.start(), name.as_str())))
            .collect();
        if !hits.is_empty() {
            hits.sort_by_key(|(at, _)| *at);
            return hits.into_iter().map(|(_, name)| name).collect();
        }
    }
    Vec::new()
}

/// The rule of the denylist a text breaks, read as it stands: "no training fee" is a fee too.
#[must_use]
pub fn job_deny_reason(text: Option<&str>) -> Option<JobDeny> {
    let text = text.filter(|text| !text.is_empty())?;
    let Some(rules) = RULES.as_ref() else {
        return Some(JobDeny::Discriminatory);
    };
    rules.denied(&format!(" {} ", fold(text)), None)
}

/// The visa test that drops a job: "visa" and "thị thực" anywhere in the letters of the text, and the words for a residence permit.
/// Fail-closed: "revisa" and "siêu thị thực phẩm" count.
#[must_use]
pub fn has_visa_word(raw: &str) -> bool {
    RULES.as_ref().is_none_or(|rules| rules.has_visa_word(raw))
}

/// Only a post that hires is screened, never a `wanted` one.
#[must_use]
pub fn is_hiring_post(category_slug: Option<&str>, listing_type: Option<&str>) -> bool {
    category_slug == Some("jobs") && listing_type == Some("job")
}

/// The first rule a hiring post's text breaks: visa wording in any field, then in an attribute's key, then the denylist.
///
/// ⛔ Call it in `spawn_blocking`, with the few places of decision 28, and keep the caps of the fields.
#[must_use]
pub fn job_text_problem(fields: &[JobTextField<'_>]) -> Option<JobTextProblem> {
    let problem = |code, field: &JobTextField<'_>, snippet| JobTextProblem {
        code,
        field: field.field.clone().into_owned(),
        snippet,
    };
    let Some(rules) = RULES.as_ref() else {
        let field = fields.first()?;
        let code = PublishBlockCode::JobResidenceWording;
        return Some(problem(code, field, String::new()));
    };
    let read: Vec<_> = fields.iter().map(|field| (field, blocks(field))).collect();
    let visa = |text: &str| rules.has_employer_visa_word(text);
    for (field, blocks) in &read {
        if let Some(block) = blocks.iter().find(|block| visa(block)) {
            let snippet = tripping_words(block, visa);
            return Some(problem(
                PublishBlockCode::JobResidenceWording,
                field,
                snippet,
            ));
        }
    }
    for field in fields {
        let Some(key) = field.key.filter(|key| rules.has_visa_word(key)) else {
            continue;
        };
        let label = field
            .text
            .as_deref()
            .and_then(|text| text.split(": ").next());
        let snippet = label.filter(|label| !label.is_empty()).unwrap_or(key);
        let code = PublishBlockCode::JobResidenceWording;
        return Some(problem(code, field, snippet.to_owned()));
    }
    for (field, blocks) in &read {
        let sentences: Vec<&str> = blocks.iter().flat_map(|b| rules.sentences(b)).collect();
        for (i, sentence) in sentences.iter().enumerate() {
            let condition = sentences.get(i + 1).is_some_and(|next| {
                let next = format!(" {} ", fold(next));
                rules.tables.opens_with_consequence.hits(&next)
            });
            if let Some(why) = rules.employer_deny_reason(sentence, None, condition) {
                let snippet = tripping_words(sentence, |words| {
                    rules
                        .employer_deny_reason(words, Some(why), condition)
                        .is_some()
                });
                return Some(problem(why.code(), field, snippet));
            }
        }
    }
    None
}

/// `jobTextDetail`: a refusal's `detail` on the wire.
#[must_use]
pub fn job_text_detail(p: &JobTextProblem) -> String {
    format!("{}:{}", p.field, p.snippet)
}

/// Whether a linked job's apply-by has passed. A job without a readable day counts as expired; the day itself does not.
#[must_use]
pub fn is_expired_job(attributes: Option<&str>, now_ms: i64) -> bool {
    let attributes = attributes.and_then(|text| json::parse(text).ok());
    let day = attributes.as_ref().and_then(|a| a.get("applyBy")?.as_str());
    day.is_none_or(|day| !is_iso_day(day) || day < vn_today(now_ms).as_str())
}

/// `/^\d{4}-\d{2}-\d{2}$/`
fn is_iso_day(day: &str) -> bool {
    let digits = |(i, b): (usize, u8)| match i {
        4 | 7 => b == b'-',
        _ => b.is_ascii_digit(),
    };
    day.len() == 10 && day.bytes().enumerate().all(digits)
}

/// A field as the reader sees it: white space is one space, empty blocks are none.
fn blocks(field: &JobTextField<'_>) -> Vec<String> {
    let text = field.text.as_deref().unwrap_or_default();
    let mut blocks = match field.kind {
        FieldKind::Rich => rich_text_blocks(text).iter().map(|b| flat(b)).collect(),
        FieldKind::Line => vec![flat(text)],
    };
    blocks.retain(|block| !block.is_empty());
    blocks
}

/// Whether the text carries a Vietnamese mark: a tone, a vowel mark or đ.
fn has_marks(text: &str) -> bool {
    nfd(text)
        .chars()
        .any(|c| matches!(c, '\u{300}'..='\u{36f}' | 'đ' | 'Đ'))
}

impl Rules {
    fn denied(&self, folded: &str, only: Option<JobDeny>) -> Option<JobDeny> {
        self.tables
            .deny
            .iter()
            .filter(|(_, why)| only.is_none_or(|only| only == *why))
            .find(|(rule, _)| rule.hits(folded))
            .map(|(_, why)| *why)
    }

    fn has_visa_word(&self, raw: &str) -> bool {
        let folded = fold(raw);
        let glued: String = folded.chars().filter(|c| is_plain(*c)).collect();
        glued.contains("visa") || glued.contains("thithuc") || self.has_visa_kin(raw, &folded)
    }

    /// What both visa tests share: residence permits in English and Vietnamese, TRC, and the words in other scripts.
    fn has_visa_kin(&self, raw: &str, folded: &str) -> bool {
        self.tables.residence_phrase.hits(folded)
            || self.inline.trc.find(raw).is_some()
            || self.inline.trc_words.find(&spaced(folded)).is_some()
            || self.has_foreigner_stay(&to_lower_case(&nfc(raw)))
            || self.inline.other_scripts.find(raw).is_some()
    }

    /// Thẻ thường trú, the other names of the card, or tạm trú where nobody registers it. `vi` is NFC in small letters.
    fn has_foreigner_stay(&self, vi: &str) -> bool {
        self.inline.permanent_card.find(vi).is_some()
            || self.tables.foreigner_stay_phrase.hits(vi)
            || self.inline.temporary_stay.find_iter(vi).any(|found| {
                let from = found.group(1).map_or(found.start(), |before| before.end);
                let before = vi.get(..from).unwrap_or_default();
                self.inline.after_registration.find(before).is_none()
            })
    }

    /// The visa test for a poster's own words, which reads "visa" and "thị thực" as words, on one block.
    fn has_employer_visa_word(&self, raw: &str) -> bool {
        let t = &self.tables;
        let folded = fold(raw);
        // As typed, then with the joins of camelCase and of ACRONYMWord split.
        let camel = self.inline.camel.replace_all(raw, "$1 $2");
        let split = [
            fold(&camel),
            fold(&self.inline.acronym.replace_all(&camel, "$1 $2")),
        ];
        let any = |re: &Compiled| re.hits(&folded) || split.iter().any(|s| re.hits(s));
        any(&t.visa_word)
            || split.iter().any(|s| t.visa_hashtag.hits(s))
            || t.thi_thuc_toned.hits(&to_lower_case(&nfc(raw)))
            || (!has_marks(raw) && any(&t.thi_thuc_unmarked))
            || self.has_visa_kin(raw, &folded)
    }

    /// The sentences of a block, without their stops.
    fn sentences<'a>(&self, block: &'a str) -> Vec<&'a str> {
        let mut out = Vec::new();
        let mut from = 0;
        for stop in self.tables.sentence_end.0.find_iter(block) {
            // The two characters before the stop belong to the sentence.
            let end = stop.group(1).map_or(stop.start(), |before| before.end);
            out.extend(block.get(from..end));
            from = stop.end();
        }
        out.extend(block.get(from..));
        out.into_iter()
            .map(trim)
            .filter(|s| !s.is_empty())
            .collect()
    }

    /// The rule a sentence breaks once its honest negations are out. They count only when the rest of the sentence is filler, and never
    /// where the next sentence makes this one a `condition`.
    fn employer_deny_reason(
        &self,
        text: &str,
        only: Option<JobDeny>,
        condition: bool,
    ) -> Option<JobDeny> {
        let folded = format!(" {} ", fold(text));
        if condition {
            return self.denied(&folded, only);
        }
        let rest = self.without_negations(&folded);
        if rest != folded && self.is_only_filler(text) {
            return self.denied(&rest, only);
        }
        self.denied(&folded, only)
    }

    /// A folded sentence with its honest negations as " | ". The order of the patterns is behaviour.
    fn without_negations(&self, folded: &str) -> String {
        let t = &self.tables;
        let answered = t.vi_fee_answer.replace_all(folded, " | ");
        // "không … miễn phí" is not free: it stays.
        let free = t.free_words.0.replace_all_with(&answered, |found| {
            let negated = found.group(1).is_some();
            let words = if negated {
                found.as_str(&answered)
            } else {
                " | "
            };
            words.to_owned()
        });
        t.negations
            .iter()
            .fold(free, |text, negation| negation.replace_all(&text, " | "))
    }

    /// `onlyFiller` of the sentence without its negations, its harmless ones and what a form puts before a line.
    fn is_only_filler(&self, sentence: &str) -> bool {
        let t = &self.tables;
        let probe = format!(" {} ", fold(&self.with_vi_filler(sentence)));
        let probe = self.without_negations(&probe);
        // Anchored at the start and never without a match, though it may be empty.
        let lead = t.lead.0.find(&probe).map_or(0, |lead| lead.end());
        let probe = format!(" {}", probe.get(lead..).unwrap_or_default());
        let probe = t
            .harmless_negations
            .iter()
            .fold(probe, |text, negation| negation.replace_all(&text, " "));
        let words = |text: &str, allowed: &dyn Fn(&str) -> bool| {
            text.split(|c| !is_plain(c))
                .all(|word| word.is_empty() || allowed(word))
        };
        let (before, after) = probe.split_once('|').unwrap_or((&probe, ""));
        // An auxiliary after the first negation hands the fee on: "we don't charge a fee, the school does".
        words(before, &|word| t.filler.contains(word))
            && words(after, &|word| {
                t.filler.contains(word) && !t.auxiliaries.contains(word)
            })
    }

    /// The sentence with its Vietnamese filler, matched with its tones, as the tokens the filler list knows.
    fn with_vi_filler(&self, sentence: &str) -> String {
        let t = &self.tables;
        let small = to_lower_case(&nfc(sentence));
        let toned = t.vi_filler.replace_all(&small, "$1 vifiller ");
        let toned = t.vi_filler_aux.replace_all(&toned, "$1 vifilleraux ");
        if has_marks(&small) {
            toned
        } else {
            t.vi_filler_unmarked.replace_all(&toned, "$1 vifiller ")
        }
    }
}
