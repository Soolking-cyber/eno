//! `src/lib/kyc/identity.ts`: the one reader of identity rows, for every feature that asks whether a person is verified.
//!
//! It does not decide that: `derive_verification` does, and it needs every row of a person whatever its status. A revoked one outranks all
//! others, and a verified one survives a later refusal. ⛔ Never filter these reads by status, and never keep an answer from one request to
//! the next: a revocation counts at once.

use std::collections::{BTreeSet, HashMap, HashSet};

use eno_base::{
    compliance_account_state::VerificationStatus, log::log_warn, payments_eligibility::iso_alpha3,
};
use eno_db::{Db, DbError, DbTime, sqlx::PgExecutor};
use js_compat::text;
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::compliance_declaration_text::VerificationFacts;
use crate::compliance_derive_verification::derive_verification;
use crate::identity_verify_decision::{fold_name, name_within_document};
use crate::kyc_person_gate::KycConfig;

/// Who may say where somebody lives. The first needs no setting.
const ADDRESS_SOURCES: [&str; 2] = ["provider_kyc", "admin_document_review"];

/// A document whose type contains one of these shows that its holder lives in Vietnam. ⚠️ `trc` and `tạm trú`, the card of foreigners, are
/// left out on purpose; `thường trú` is a record of citizens. All in NFC.
const VN_RESIDENCE_DOC_STEMS: [&str; 8] = [
    "cccd",
    "cmnd",
    "can cuoc",
    "căn cước",
    "chung minh",
    "chứng minh",
    "thuong tru",
    "thường trú",
];

#[derive(Clone, PartialEq, Eq)]
pub struct VerifiedIdentity {
    pub profile_id: Uuid,
    /// `A` is VNeID, `B` a passport.
    pub tier: String,
    pub full_name: Option<String>,
    /// As the row has it: a short code is padded to three characters.
    pub nationality: Option<String>,
    /// Of every verified document, lapsed ones too: a passport ends, a nationality does not.
    pub nationalities: Vec<String>,
    /// `None` is not "abroad": nobody who may say so has said it.
    pub residence_country: Option<&'static str>,
    pub document_expires_at: Option<DbTime>,
    pub verified_at: Option<DbTime>,
}

/// It names a person, which must not reach a log.
impl std::fmt::Debug for VerifiedIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VerifiedIdentity").finish_non_exhaustive()
    }
}

/// The sources whose word on a residence counts. ⚠️ Warns at every call about a name in the setting that is unknown, as TypeScript does.
#[must_use]
pub fn address_verifying_sources(cfg: &KycConfig) -> BTreeSet<&'static str> {
    sources_in(cfg.address_sources.as_deref(), |name| {
        let mut ctx = Map::new();
        ctx.insert("value".to_owned(), Value::from(name));
        ctx.insert("known".to_owned(), Value::from(ADDRESS_SOURCES.join(",")));
        log_warn("payments.address_source_ignored", ctx);
    })
}

fn sources_in(setting: Option<&str>, mut unknown: impl FnMut(&str)) -> BTreeSet<&'static str> {
    let mut out = BTreeSet::from([ADDRESS_SOURCES[0]]);
    for part in setting.unwrap_or_default().split(',') {
        let name = norm(Some(part));
        match ADDRESS_SOURCES.into_iter().find(|known| *known == name) {
            Some(known) => _ = out.insert(known),
            None if name.is_empty() => {}
            None => unknown(&name),
        }
    }
    out
}

/// The ISO form of the nationality in a passport, or `None` for a code this app cannot judge.
#[must_use]
pub fn iso_nationality(raw: Option<&str>) -> Option<&'static str> {
    match upper(raw).as_str() {
        // Germany writes one letter in its passports.
        "D" => iso_code("DEU"),
        code => iso_code(code),
    }
}

fn iso_code(code: &str) -> Option<&'static str> {
    iso_alpha3().iter().copied().find(|iso| *iso == code)
}

fn upper(v: Option<&str>) -> String {
    text::to_upper_case(text::trim(&text::nfc(v.unwrap_or_default())))
}

fn norm(v: Option<&str>) -> String {
    text::to_lower_case(text::trim(&text::nfc(v.unwrap_or_default())))
}

#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct IdentityRow {
    tier: String,
    status: String,
    decided_at: Option<DbTime>,
    document_expires_at: Option<DbTime>,
    full_name: Option<String>,
    nationality: Option<String>,
    residence_country: Option<String>,
    residence_source: Option<String>,
    document_type: Option<String>,
}

/// A row of one of several people. The two names are those the reviewer's decision was made on, and only strings count.
#[derive(sqlx::FromRow)]
#[sqlx(rename_all = "camelCase")]
struct PersonRow {
    profile_id: Uuid,
    status: String,
    decided_at: Option<DbTime>,
    document_expires_at: Option<DbTime>,
    #[sqlx(default)]
    surname: Option<String>,
    #[sqlx(default)]
    given_names: Option<String>,
}

macro_rules! facts {
    ($row:ty) => {
        impl VerificationFacts for $row {
            fn status(&self) -> &str {
                &self.status
            }
            fn decided_at(&self) -> Option<DbTime> {
                self.decided_at
            }
            fn document_expires_at(&self) -> Option<DbTime> {
                self.document_expires_at
            }
        }
    };
}
facts!(IdentityRow);
facts!(PersonRow);

/// The live identity of a person, or `None`. Also `verifiedIdentityFor`, whose memory lasts only while React renders a page.
pub async fn read_verified_identity(
    db: &Db,
    cfg: &KycConfig,
    profile: Uuid,
) -> Result<Option<VerifiedIdentity>, DbError> {
    let rows: Vec<IdentityRow> = sqlx::query_as(
        r#"SELECT "tier", "status", "decidedAt", "documentExpiresAt", "fullName", "nationality", "residenceCountry", "residenceSource", "documentType"
           FROM "identity_verifications" WHERE "profileId" = $1 ORDER BY "id""#,
    )
    .bind(profile)
    .fetch_all(db)
    .await?;
    let sources = || address_verifying_sources(cfg);
    Ok(identity_from_rows(profile, &rows, DbTime::now(), sources))
}

fn identity_from_rows(
    profile: Uuid,
    rows: &[IdentityRow],
    now: DbTime,
    sources: impl FnOnce() -> BTreeSet<&'static str>,
) -> Option<VerifiedIdentity> {
    if rows.is_empty() {
        return None;
    }
    let (VerificationStatus::Verified, Some(row)) = derive_verification(rows, now) else {
        return None;
    };
    Some(VerifiedIdentity {
        profile_id: profile,
        tier: row.tier.clone(),
        full_name: row.full_name.clone(),
        nationality: row.nationality.clone(),
        nationalities: nationalities_in(rows),
        residence_country: residence_from(rows, sources),
        document_expires_at: row.document_expires_at,
        verified_at: row.decided_at,
    })
}

/// Of verified rows only: one refused upload with a garbled code must not count against its owner for ever.
fn nationalities_in(rows: &[IdentityRow]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for row in rows.iter().filter(|row| row.status == "verified") {
        let code = upper(row.nationality.as_deref());
        if !code.is_empty() && !out.contains(&code) {
            out.push(code);
        }
    }
    out
}

/// Where the person lives. A Vietnamese document decides it in a row of any status, refused ones too; otherwise the newest verified row of a
/// trusted source does. So what closes a door may read everything, what opens one only what was verified.
fn residence_from(
    rows: &[IdentityRow],
    sources: impl FnOnce() -> BTreeSet<&'static str>,
) -> Option<&'static str> {
    let in_vietnam = |row: &IdentityRow| {
        let document = norm(row.document_type.as_deref());
        norm(Some(&row.tier)) == "a"
            || VN_RESIDENCE_DOC_STEMS
                .iter()
                .any(|stem| document.contains(stem))
    };
    if rows.iter().any(in_vietnam) {
        return Some("VNM");
    }
    let sources = sources();
    let newest = rows
        .iter()
        .filter(|row| {
            row.status == "verified"
                && sources.contains(norm(row.residence_source.as_deref()).as_str())
        })
        // `max_by_key` keeps the last of equals and TypeScript the first.
        .rev()
        .max_by_key(|row| row.decided_at.map_or(0, DbTime::millis))?;
    // Not `iso_nationality`: the `D` of passports is no country of residence.
    iso_code(&text::to_upper_case(&norm(
        newest.residence_country.as_deref(),
    )))
}

pub async fn has_verified_identity(
    db: &Db,
    cfg: &KycConfig,
    profile: Uuid,
) -> Result<bool, DbError> {
    Ok(read_verified_identity(db, cfg, profile).await?.is_some())
}

/// Which of these people are verified at `now`. With `as_of`, by the decisions made until then; a revocation counts whenever it came.
pub async fn verified_profile_ids(
    db: &Db,
    ids: &[Uuid],
    now: DbTime,
    as_of: Option<DbTime>,
) -> Result<HashSet<Uuid>, DbError> {
    if ids.is_empty() {
        return Ok(HashSet::new());
    }
    let mut rows: Vec<PersonRow> = sqlx::query_as(
        r#"SELECT "profileId", status, "decidedAt", "documentExpiresAt" FROM public.identity_decisions_of($1)"#,
    )
    .bind(ids)
    .fetch_all(db)
    .await?;
    if let Some(as_of) = as_of {
        rows.retain(|row| {
            row.status == "revoked" || row.decided_at.is_some_and(|decided| decided <= as_of)
        });
    }
    Ok(by_person(rows)
        .into_iter()
        .filter(|(_, rows)| derive_verification(rows, now).0 == VerificationStatus::Verified)
        .map(|(profile, _)| profile)
        .collect())
}

fn by_person(rows: Vec<PersonRow>) -> HashMap<Uuid, Vec<PersonRow>> {
    let mut out: HashMap<Uuid, Vec<PersonRow>> = HashMap::new();
    for row in rows {
        out.entry(row.profile_id).or_default().push(row);
    }
    out
}

/// The name a person shows against the one on their document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameFact {
    Match,
    Mismatch,
    /// Nobody verified, or no name was kept.
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IdentityMarkFacts {
    pub status: VerificationStatus,
    /// Another document waits for a reviewer.
    pub resubmitted: bool,
    pub name: NameFact,
}

impl IdentityMarkFacts {
    /// `NO_IDENTITY_MARK_FACTS`: of somebody who never sent a document.
    pub const NONE: Self = Self {
        status: VerificationStatus::Unverified,
        resubmitted: false,
        name: NameFact::None,
    };
}

/// The facts of every person in `entries`, each with the name they show. Of two entries of one person the last counts.
///
/// ⚠️ The names come from the evidence and never from the column `fullName`. They are picked out in the database, so that nothing else of the
/// evidence leaves it.
pub async fn identity_mark_facts<'e>(
    ex: impl PgExecutor<'e>,
    entries: &[(Uuid, &str)],
    now: DbTime,
) -> Result<HashMap<Uuid, IdentityMarkFacts>, DbError> {
    if entries.is_empty() {
        return Ok(HashMap::new());
    }
    let ids: Vec<Uuid> = entries.iter().map(|(profile, _)| *profile).collect();
    let rows: Vec<PersonRow> = sqlx::query_as(
        r#"SELECT "profileId", "status", "decidedAt", "documentExpiresAt",
             CASE WHEN jsonb_typeof("evidence" #> '{decisionInput,surname}') = 'string' THEN "evidence" #>> '{decisionInput,surname}' END AS "surname",
             CASE WHEN jsonb_typeof("evidence" #> '{decisionInput,givenNames}') = 'string' THEN "evidence" #>> '{decisionInput,givenNames}' END AS "givenNames"
           FROM "identity_verifications" WHERE "profileId" = ANY($1) ORDER BY "id""#,
    )
    .bind(ids)
    .fetch_all(ex)
    .await?;
    let people = by_person(rows);
    let facts = |(profile, shown): &(Uuid, &str)| {
        let rows = people.get(profile).map_or(&[][..], Vec::as_slice);
        (*profile, facts_of(rows, shown, now))
    };
    Ok(entries.iter().map(facts).collect())
}

/// The same for one teacher, through a function of the database (scripts/rust-login-timers-2.sql): the nightly job's login reads no identity check.
/// It hands out the names only where a mark may show, so elsewhere [`NameFact::None`] says nothing.
pub(crate) async fn teacher_identity_facts<'e>(
    ex: impl PgExecutor<'e>,
    teacher: Uuid,
    shown: &str,
    now: DbTime,
) -> Result<IdentityMarkFacts, DbError> {
    let rows: Vec<PersonRow> = sqlx::query_as(
        r#"SELECT "profileId", status, "decidedAt", "documentExpiresAt", surname, "givenNames" FROM identity_checks_of_teacher($1)"#,
    )
    .bind(teacher)
    .fetch_all(ex)
    .await?;
    Ok(facts_of(&rows, shown, now))
}

fn facts_of(rows: &[PersonRow], shown: &str, now: DbTime) -> IdentityMarkFacts {
    if rows.is_empty() {
        return IdentityMarkFacts::NONE;
    }
    let (status, source) = derive_verification(rows, now);
    let name = match source {
        Some(row) if status == VerificationStatus::Verified => {
            let part = |v: &Option<String>| v.clone().unwrap_or_default();
            name_on_document(&part(&row.surname), &part(&row.given_names), shown)
        }
        _ => NameFact::None,
    };
    IdentityMarkFacts {
        status,
        resubmitted: rows.iter().any(|row| row.status == "pending"),
        name,
    }
}

fn name_on_document(surname: &str, given_names: &str, shown: &str) -> NameFact {
    if fold_name(surname).is_empty() {
        NameFact::None
    } else if name_within_document(surname, given_names, shown) {
        NameFact::Match
    } else {
        NameFact::Mismatch
    }
}

/// Held or suspended accounts that sent the same document as this one, in any submission of either, from at most twenty rows.
/// The hashes stay in the database.
pub async fn sanctioned_profiles_sharing_identity(
    db: &Db,
    profile: Uuid,
) -> Result<Vec<Uuid>, DbError> {
    let linked: Vec<Uuid> = sqlx::query_scalar(
        r#"SELECT i."profileId" FROM "identity_verifications" i JOIN "Profile" p ON p."id" = i."profileId"
           WHERE i."subjectHash" = ANY(ARRAY(SELECT "subjectHash" FROM "identity_verifications" WHERE "profileId" = $1))
             AND i."profileId" <> $1 AND p."enforcementState" IN ('held', 'suspended')
           ORDER BY i."id" LIMIT 20"#,
    )
    .bind(profile)
    .fetch_all(db)
    .await?;
    let mut seen = HashSet::new();
    Ok(linked.into_iter().filter(|id| seen.insert(*id)).collect())
}

#[cfg(test)]
#[path = "kyc_identity_tests.rs"]
mod tests;
