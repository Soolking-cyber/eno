//! `src/lib/compliance/legal-archive.ts`; unit `shared:lib/compliance#2`, note `shared-lib_compliance-2.md`.
//!
//! The older versions of the terms and the regulations, where each is read and which one took its place when.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::compliance_legal_amendment::{
    AmendedDates, LEGAL_AMENDMENT, LegalAmendment, NotIso, REGULATIONS_AMENDMENT, amended_dates,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LegalDoc {
    Terms,
    Regulations,
}

impl LegalDoc {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Terms => "terms",
            Self::Regulations => "regulations",
        }
    }
}

#[must_use]
pub fn archived_path(doc: LegalDoc, version: &str) -> String {
    format!("/{}/v{version}", doc.as_str())
}

pub const V1: &str = "1";
pub const V2: &str = "2";
pub const V3: &str = "3";
pub const V4: &str = "4";
pub const V5: &str = "5";
pub const V6: &str = "6";
pub const V7: &str = "7";
pub const V8: &str = "8";
pub const V9: &str = "9";
pub const V10: &str = "10";
pub const V11: &str = "11";
pub const V12: &str = "12";
pub const V13: &str = "13";
pub const V14: &str = "14";
pub const V15: &str = "15";

/// `V…_SUPERSEDED_BY`: the version that took the place of an older one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Superseded {
    pub version: &'static str,
    pub by: &'static str,
    pub published: &'static str,
    pub in_force: &'static str,
}

impl Superseded {
    /// `V…_SUPERSEDED`: its dates as a page shows them.
    pub fn dates(&self) -> Result<AmendedDates, NotIso> {
        amended_dates(&LegalAmendment {
            published: self.published,
            in_force: self.in_force,
            immediate: true,
        })
    }
}

const fn on(version: &'static str, by: &'static str, day: &'static str) -> Superseded {
    Superseded {
        version,
        by,
        published: day,
        in_force: day,
    }
}

const fn with(version: &'static str, by: &'static str, a: LegalAmendment) -> Superseded {
    Superseded {
        version,
        by,
        published: a.published,
        in_force: a.in_force,
    }
}

const TERMS: [Superseded; 4] = [
    on(V1, V2, "2026-10-01"),
    on(V2, V3, "2026-10-07"),
    on(V3, V4, "2026-11-25"),
    with(V4, V5, LEGAL_AMENDMENT),
];

const REGULATIONS: [Superseded; 15] = [
    on(V1, V2, "2026-10-01"),
    on(V2, V3, "2026-10-05"),
    on(V3, V4, "2026-10-29"),
    on(V4, V5, "2026-11-03"),
    on(V5, V6, "2026-11-25"),
    on(V6, V7, "2026-11-29"),
    on(V7, V8, "2026-11-30"),
    on(V8, V9, "2026-11-30"),
    on(V9, V10, "2026-11-30"),
    on(V10, V11, "2026-11-30"),
    on(V11, V12, "2026-12-02"),
    on(V12, V13, "2026-12-03"),
    on(V13, V14, "2026-12-09"),
    on(V14, V15, "2027-01-01"),
    with(V15, "16", REGULATIONS_AMENDMENT),
];

/// The archived versions of a document, oldest first. The one in force is not among them.
#[must_use]
pub const fn archive(doc: LegalDoc) -> &'static [Superseded] {
    match doc {
        LegalDoc::Terms => &TERMS,
        LegalDoc::Regulations => &REGULATIONS,
    }
}

#[must_use]
pub fn superseded(doc: LegalDoc, version: &str) -> Option<&'static Superseded> {
    archive(doc).iter().find(|old| old.version == version)
}
